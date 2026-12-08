//! Native `/run/user/$UID` (`$XDG_RUNTIME_DIR`) tmpfs monitor and safe leak cleaner.
//!
//! Scans `$XDG_RUNTIME_DIR` usage via `libc::statvfs` and inspects `/proc/<pid>/fd/*`
//! for user processes holding large open `(deleted)` file descriptors without spawning
//! external subprocesses (`lsof`/`df`).

use std::collections::HashSet;
use std::ffi::CString;
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::thread;
use std::time::{Duration, Instant, SystemTime};

use serde::Serialize;

const MIN_LEAK_BYTES: u64 = 20 * 1024 * 1024; // 20 MiB
const STALE_FILE_AGE_SECS: u64 = 10 * 60; // 10 minutes
const CACHE_TTL_SECS: u64 = 5;

const PROTECTED_COMMS: &[&str] = &[
    "systemd",
    "Hyprland",
    "omarchy-shell",
    "quickshell",
    "pipewire",
    "wireplumber",
    "dbus-daemon",
    "dbus-broker",
    "uwsm",
    "Xwayland",
    "astrad",
    "astra2",
];

#[derive(Debug, Clone, Serialize)]
pub struct RuntimeGuardSnapshot {
    pub runtime_dir: String,
    pub used_bytes: u64,
    pub total_bytes: u64,
    pub avail_bytes: u64,
    pub used_pct: u8,
    pub deleted_count: usize,
    pub deleted_bytes: u64,
    pub top_culprit: String,
    pub status: &'static str,
}

#[derive(Debug, Clone, Serialize)]
pub struct RuntimeCleanResult {
    pub killed: usize,
    pub removed_files: usize,
    pub freed_mb: u64,
    pub snapshot: RuntimeGuardSnapshot,
}

struct CachedSnapshot {
    at: Instant,
    snap: RuntimeGuardSnapshot,
}

static CACHE: Mutex<Option<CachedSnapshot>> = Mutex::new(None);

fn current_uid() -> u32 {
    // SAFETY: getuid() has no preconditions and never fails.
    unsafe { libc::getuid() }
}

pub fn runtime_dir_path() -> PathBuf {
    if let Ok(dir) = std::env::var("XDG_RUNTIME_DIR") {
        if !dir.trim().is_empty() {
            return PathBuf::from(dir);
        }
    }
    PathBuf::from(format!("/run/user/{}", current_uid()))
}

fn read_statvfs(path: &Path) -> (u64, u64, u64) {
    let Ok(cpath) = CString::new(path.to_string_lossy().as_bytes()) else {
        return (0, 0, 0);
    };
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    // SAFETY: cpath is a valid NUL-terminated string, stat is a valid mutable pointer.
    let rc = unsafe { libc::statvfs(cpath.as_ptr(), &mut stat) };
    if rc != 0 {
        return (0, 0, 0);
    }
    let frsize = stat.f_frsize as u64;
    let total = (stat.f_blocks as u64).saturating_mul(frsize);
    let avail = (stat.f_bavail as u64).saturating_mul(frsize);
    let free = (stat.f_bfree as u64).saturating_mul(frsize);
    let used = total.saturating_sub(free);
    (total, used, avail)
}

fn is_protected_comm(comm: &str) -> bool {
    PROTECTED_COMMS.iter().any(|&p| p == comm)
}

struct DeletedLeak {
    pid: i32,
    comm: String,
    bytes: u64,
}

fn scan_deleted_leaks(runtime_dir: &Path) -> Vec<DeletedLeak> {
    let uid = current_uid();
    let prefix = runtime_dir.to_string_lossy().into_owned();
    let mut leaks = Vec::new();

    let Ok(proc_entries) = fs::read_dir("/proc") else {
        return leaks;
    };

    for entry in proc_entries.flatten() {
        let name = entry.file_name();
        let Some(pid_str) = name.to_str() else { continue };
        let Ok(pid) = pid_str.parse::<i32>() else { continue };

        let proc_path = entry.path();
        let Ok(meta) = fs::metadata(&proc_path) else { continue };
        if meta.uid() != uid {
            continue;
        }

        let fd_dir = proc_path.join("fd");
        let Ok(fds) = fs::read_dir(&fd_dir) else { continue };

        let mut proc_bytes = 0u64;
        for fd in fds.flatten() {
            let Ok(target) = fs::read_link(fd.path()) else { continue };
            let target_s = target.to_string_lossy();
            if !target_s.starts_with(&prefix) || !target_s.ends_with(" (deleted)") {
                continue;
            }
            if let Ok(fd_meta) = fs::metadata(fd.path()) {
                let sz = fd_meta.len();
                if sz >= MIN_LEAK_BYTES {
                    proc_bytes = proc_bytes.saturating_add(sz);
                }
            }
        }

        if proc_bytes >= MIN_LEAK_BYTES {
            let comm = fs::read_to_string(proc_path.join("comm"))
                .unwrap_or_default()
                .trim()
                .to_owned();
            leaks.push(DeletedLeak {
                pid,
                comm,
                bytes: proc_bytes,
            });
        }
    }

    leaks
}

pub fn collect_snapshot_fresh() -> RuntimeGuardSnapshot {
    let dir = runtime_dir_path();
    let (total_bytes, used_bytes, avail_bytes) = read_statvfs(&dir);
    let used_pct = if total_bytes > 0 {
        ((used_bytes.saturating_mul(100)) / total_bytes).min(100) as u8
    } else {
        0
    };

    let leaks = scan_deleted_leaks(&dir);
    let deleted_count = leaks.len();
    let mut deleted_bytes = 0u64;
    let mut top_culprit = String::new();
    let mut max_bytes = 0u64;

    for leak in &leaks {
        deleted_bytes = deleted_bytes.saturating_add(leak.bytes);
        if leak.bytes > max_bytes {
            max_bytes = leak.bytes;
            top_culprit = leak.comm.clone();
        }
    }

    let status = if used_pct >= 80 {
        "RED"
    } else if used_pct >= 50 || deleted_count > 0 {
        "YELLOW"
    } else {
        "GREEN"
    };

    let snap = RuntimeGuardSnapshot {
        runtime_dir: dir.to_string_lossy().into_owned(),
        used_bytes,
        total_bytes,
        avail_bytes,
        used_pct,
        deleted_count,
        deleted_bytes,
        top_culprit,
        status,
    };

    if let Ok(mut guard) = CACHE.lock() {
        *guard = Some(CachedSnapshot {
            at: Instant::now(),
            snap: snap.clone(),
        });
    }

    snap
}

pub fn collect_snapshot() -> RuntimeGuardSnapshot {
    if let Ok(guard) = CACHE.lock() {
        if let Some(cached) = guard.as_ref() {
            if cached.at.elapsed() < Duration::from_secs(CACHE_TTL_SECS) {
                return cached.snap.clone();
            }
        }
    }
    collect_snapshot_fresh()
}

pub fn clean_runtime_dir() -> RuntimeCleanResult {
    let dir = runtime_dir_path();
    let (_, before_used, _) = read_statvfs(&dir);

    let leaks = scan_deleted_leaks(&dir);
    let mut targets = HashSet::new();
    for leak in leaks {
        if !is_protected_comm(&leak.comm) {
            targets.insert(leak.pid);
        }
    }

    for &pid in &targets {
        // SAFETY: sending SIGTERM to a verified same-UID non-protected process.
        unsafe {
            libc::kill(pid, libc::SIGTERM);
        }
    }

    if !targets.is_empty() {
        thread::sleep(Duration::from_millis(350));
        for &pid in &targets {
            // SAFETY: kill(pid, 0) checks existence; SIGKILL terminates stuck leaker.
            unsafe {
                if libc::kill(pid, 0) == 0 {
                    libc::kill(pid, libc::SIGKILL);
                }
            }
        }
    }

    // Remove stale large *.wav / *.tmp files directly in runtime_dir (never subdirs or sockets).
    let mut removed_files = 0usize;
    let now = SystemTime::now();
    if let Ok(entries) = fs::read_dir(&dir) {
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = fs::symlink_metadata(&path) else { continue };
            if !meta.file_type().is_file() || meta.len() < MIN_LEAK_BYTES {
                continue;
            }
            let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("");
            if ext != "wav" && ext != "tmp" {
                continue;
            }
            if let Ok(modified) = meta.modified() {
                if let Ok(age) = now.duration_since(modified) {
                    if age.as_secs() >= STALE_FILE_AGE_SECS && fs::remove_file(&path).is_ok() {
                        removed_files += 1;
                    }
                }
            }
        }
    }

    let snapshot = collect_snapshot_fresh();
    let freed_bytes = before_used.saturating_sub(snapshot.used_bytes);
    RuntimeCleanResult {
        killed: targets.len(),
        removed_files,
        freed_mb: freed_bytes / (1024 * 1024),
        snapshot,
    }
}
