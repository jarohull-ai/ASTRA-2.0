//! NDJSON Unix domain socket server and shared daemon state for `astrad`.

use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use chrono::Utc;
use memory::{EventRecorder, EventType, SystemEvent};
use router::l1_client::{sanitize_prompt, L1Client};
use rusqlite::{Connection, OpenFlags};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::config::{is_valid_target, AstraConfig};
use crate::guard_engine::{ActionKind, GuardEngine, GuardSnapshot};
use crate::paradox_runner::{verify_chain, ParadoxEngine, ParadoxSnapshot};
use crate::runtime_guard::{clean_runtime_dir, collect_snapshot, RuntimeGuardSnapshot};
use crate::telemetry::SystemTelemetry;

pub const PROTOCOL_VERSION: u32 = 2;

#[derive(Debug, Clone, Serialize)]
pub struct L1Status {
    pub enabled: bool,
    pub endpoint: String,
    pub model: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct DaemonSnapshot {
    #[serde(rename = "type")]
    pub kind: &'static str,
    pub version: u32,
    pub ts: String,
    pub system: SystemTelemetry,
    pub guard: GuardSnapshot,
    pub paradox: ParadoxSnapshot,
    pub runtime_guard: RuntimeGuardSnapshot,
    pub l1: L1Status,
}

#[derive(Debug, Clone, Serialize)]
pub struct StoredEvent {
    pub id: i64,
    pub timestamp: i64,
    pub event_type: String,
    pub target_pid: Option<u32>,
    pub process_name: Option<String>,
    pub ram_usage_mb: Option<f64>,
    pub cpu_usage_pct: Option<f64>,
    pub vram_usage_mb: Option<f64>,
    pub details: Option<String>,
}

#[derive(Debug, Deserialize)]
#[serde(tag = "cmd", rename_all = "snake_case")]
pub enum ClientCommand {
    Subscribe,
    Snapshot,
    SetAutoFreeze { enabled: bool },
    RequestAction { kind: ActionKind, pid: u32 },
    ConfirmAction { confirm_id: String },
    CancelAction { confirm_id: String },
    ThawAll,
    CleanRuntime,
    SetParadoxTarget { target: String },
    VerifyChain,
    AskL1 { prompt: String },
    RecentEvents { limit: Option<usize> },
}

#[derive(Debug, Deserialize)]
struct CommandEnvelope {
    #[serde(default)]
    id: Option<Value>,
    #[serde(flatten)]
    command: ClientCommand,
}

pub struct SharedState {
    pub cfg: AstraConfig,
    pub system: Mutex<SystemTelemetry>,
    pub latest_sentinel: Mutex<Option<sentinel::SystemSnapshot>>,
    pub guard: Mutex<GuardEngine>,
    pub paradox: Mutex<ParadoxEngine>,
    pub subscribers: Mutex<Vec<UnixStream>>,
    pub recorder: Option<EventRecorder>,
    pub events_db_path: PathBuf,
    pub shutdown: AtomicBool,
}

impl SharedState {
    pub fn build_snapshot(&self) -> DaemonSnapshot {
        let system = self.system.lock().unwrap().clone();
        let guard = self.guard.lock().unwrap().snapshot();
        let paradox = self.paradox.lock().unwrap().snapshot();
        let runtime_guard = collect_snapshot();
        DaemonSnapshot {
            kind: "snapshot",
            version: PROTOCOL_VERSION,
            ts: Utc::now().to_rfc3339(),
            system,
            guard,
            paradox,
            runtime_guard,
            l1: L1Status {
                enabled: self.cfg.l1.enabled,
                endpoint: self.cfg.l1.endpoint.clone(),
                model: self.cfg.l1.model.clone(),
            },
        }
    }

    pub fn broadcast_snapshot(&self) {
        let snap = self.build_snapshot();
        let Ok(mut payload) = serde_json::to_string(&snap) else {
            return;
        };
        payload.push('\n');
        let bytes = payload.as_bytes();

        let mut subs = self.subscribers.lock().unwrap();
        subs.retain_mut(|stream| stream.write_all(bytes).is_ok());
    }

    pub fn handle_command(&self, raw: &str) -> Result<(Value, bool), String> {
        let env: CommandEnvelope =
            serde_json::from_str(raw).map_err(|e| format!("invalid command JSON: {e}"))?;
        let id = env.id;

        let (res, subscribed) = match env.command {
            ClientCommand::Subscribe => (Ok(json!({ "subscribed": true })), true),
            ClientCommand::Snapshot => {
                let snap = self.build_snapshot();
                (
                    serde_json::to_value(snap).map_err(|e| e.to_string()),
                    false,
                )
            }
            ClientCommand::SetAutoFreeze { enabled } => {
                {
                    let mut g = self.guard.lock().unwrap();
                    g.set_auto_freeze(enabled);
                }
                self.broadcast_snapshot();
                (Ok(json!({ "auto_freeze": enabled })), false)
            }
            ClientCommand::RequestAction { kind, pid } => {
                let r = self.guard.lock().unwrap().request_action(kind, pid);
                match r {
                    Ok(view) => {
                        self.broadcast_snapshot();
                        (
                            serde_json::to_value(view).map_err(|e| e.to_string()),
                            false,
                        )
                    }
                    Err(e) => (Err(e), false),
                }
            }
            ClientCommand::ConfirmAction { confirm_id } => {
                let latest = self.latest_sentinel.lock().unwrap().clone();
                let r = self
                    .guard
                    .lock()
                    .unwrap()
                    .confirm_action(&confirm_id, latest.as_ref());
                self.broadcast_snapshot();
                (r.map(|msg| json!({ "message": msg })), false)
            }
            ClientCommand::CancelAction { confirm_id } => {
                let cancelled = self.guard.lock().unwrap().cancel_action(&confirm_id);
                self.broadcast_snapshot();
                (Ok(json!({ "cancelled": cancelled })), false)
            }
            ClientCommand::ThawAll => {
                let count = self.guard.lock().unwrap().thaw_all("manual thaw_all");
                self.broadcast_snapshot();
                (Ok(json!({ "thawed": count })), false)
            }
            ClientCommand::CleanRuntime => {
                let result = clean_runtime_dir();
                self.broadcast_snapshot();
                (serde_json::to_value(result).map_err(|e| e.to_string()), false)
            }
            ClientCommand::SetParadoxTarget { target } => {
                if !is_valid_target(&target) {
                    (Err("invalid target hostname or IP".to_owned()), false)
                } else {
                    let trimmed = target.trim().to_owned();
                    self.paradox.lock().unwrap().set_target(trimmed.clone());
                    self.broadcast_snapshot();
                    (Ok(json!({ "target": trimmed })), false)
                }
            }
            ClientCommand::VerifyChain => {
                let path = self.paradox.lock().unwrap().proof_path().to_path_buf();
                let v = verify_chain(&path);
                (serde_json::to_value(v).map_err(|e| e.to_string()), false)
            }
            ClientCommand::AskL1 { prompt } => (self.handle_ask_l1(&prompt), false),
            ClientCommand::RecentEvents { limit } => {
                let lim = limit.unwrap_or(25).clamp(1, 200);
                let events = read_recent_events(&self.events_db_path, lim);
                (
                    serde_json::to_value(events).map_err(|e| e.to_string()),
                    false,
                )
            }
        };

        let response = match res {
            Ok(result) => json!({
                "type": "response",
                "id": id,
                "ok": true,
                "result": result,
            }),
            Err(error) => json!({
                "type": "response",
                "id": id,
                "ok": false,
                "error": error,
            }),
        };

        Ok((response, subscribed))
    }

    fn handle_ask_l1(&self, prompt: &str) -> Result<Value, String> {
        if !self.cfg.l1.enabled {
            return Err("L1 provider is disabled in configuration".to_owned());
        }
        if prompt.trim().is_empty() {
            return Err("prompt cannot be empty".to_owned());
        }

        // Always attach concise live telemetry + top processes + recent SQLite events,
        // then run DLP redaction before anything leaves the process.
        let snap = self.build_snapshot();
        let top_procs: Vec<String> = snap
            .guard
            .top_processes
            .iter()
            .take(5)
            .map(|p| {
                format!(
                    "{}(pid={}, rss={:.0}MiB, delta={:.1}MiB/s, frozen={})",
                    p.name, p.pid, p.rss_mb, p.delta_mb_s, p.frozen
                )
            })
            .collect();
        let recent_ev: Vec<String> = read_recent_events(&self.events_db_path, 5)
            .into_iter()
            .map(|e| {
                format!(
                    "{}({:?}, {:?})",
                    e.event_type, e.process_name, e.details
                )
            })
            .collect();
        let ram_pct = if snap.system.ram_total_bytes > 0 {
            snap.system.ram_used_bytes as f64 / snap.system.ram_total_bytes as f64 * 100.0
        } else {
            0.0
        };
        let vram_pct = match (snap.system.vram_used_bytes, snap.system.vram_total_bytes) {
            (Some(u), Some(t)) if t > 0 => Some(u as f64 / t as f64 * 100.0),
            _ => None,
        };
        let mut guard_reasons = Vec::new();
        if ram_pct >= f64::from(self.cfg.guard.ram_red_pct) {
            guard_reasons.push(format!("RAM {:.1}% >= red {:.0}%", ram_pct, self.cfg.guard.ram_red_pct));
        } else if ram_pct >= f64::from(self.cfg.guard.ram_yellow_pct) {
            guard_reasons.push(format!("RAM {:.1}% >= warn {:.0}%", ram_pct, self.cfg.guard.ram_yellow_pct));
        }
        if let Some(vp) = vram_pct {
            if vp >= f64::from(self.cfg.guard.vram_red_pct) {
                guard_reasons.push(format!("VRAM {:.1}% >= red {:.0}%", vp, self.cfg.guard.vram_red_pct));
            } else if vp >= f64::from(self.cfg.guard.vram_yellow_pct) {
                guard_reasons.push(format!("VRAM {:.1}% >= warn {:.0}%", vp, self.cfg.guard.vram_yellow_pct));
            }
        }
        if f64::from(snap.system.cpu_pct) >= f64::from(self.cfg.guard.cpu_yellow_pct) {
            guard_reasons.push(format!("CPU {:.1}% >= warn {:.0}%", snap.system.cpu_pct, self.cfg.guard.cpu_yellow_pct));
        }

        let context = format!(
            "System: CPU {:.1}% (warn>={:.0}%), RAM {:.1}/{:.1} GiB ({:.1}%, warn>={:.0}%, red>={:.0}%), VRAM {} (warn>={:.0}%, red>={:.0}%), Temp {:.1}C, Disk I/O {:.1} MiB/s.\nGuard: state={} (auto_freeze={}), breached_thresholds=[{}].\nParadox: state={} ({:.0}/100, icmp={:.1}ms, tcp={:?}ms, jitter={:.1}ms, loss={:.1}%).\nTop processes: {}\nRecent events: {}\nUser question: {}",
            snap.system.cpu_pct,
            self.cfg.guard.cpu_yellow_pct,
            snap.system.ram_used_bytes as f64 / 1_073_741_824.0,
            snap.system.ram_total_bytes as f64 / 1_073_741_824.0,
            ram_pct,
            self.cfg.guard.ram_yellow_pct,
            self.cfg.guard.ram_red_pct,
            snap.system
                .vram_used_bytes
                .map(|u| format!(
                    "{:.1}/{:.1} GiB ({:.1}%)",
                    u as f64 / 1_073_741_824.0,
                    snap.system.vram_total_bytes.unwrap_or(0) as f64 / 1_073_741_824.0,
                    vram_pct.unwrap_or(0.0)
                ))
                .unwrap_or_else(|| "unavailable".to_owned()),
            self.cfg.guard.vram_yellow_pct,
            self.cfg.guard.vram_red_pct,
            snap.system.temp_c.unwrap_or(0.0),
            snap.system.disk_io_mibs,
            snap.guard.state,
            snap.guard.auto_freeze,
            if guard_reasons.is_empty() { "none".to_owned() } else { guard_reasons.join(", ") },
            snap.paradox.state,
            snap.paradox.score,
            snap.paradox.latency_ms,
            snap.paradox.tcp_latency_ms,
            snap.paradox.jitter_ms,
            snap.paradox.loss_pct,
            if top_procs.is_empty() { "none".to_owned() } else { top_procs.join("; ") },
            if recent_ev.is_empty() { "none".to_owned() } else { recent_ev.join("; ") },
            prompt
        );

        let (sanitized, dlp_report) = sanitize_prompt(&context);
        if dlp_report.redaction_count > 0 {
            if let Some(recorder) = &self.recorder {
                let _ = recorder.record(SystemEvent {
                    timestamp: Utc::now().timestamp_millis(),
                    event_type: EventType::DLPRedactionApplied,
                    target_pid: None,
                    process_name: None,
                    ram_usage_mb: None,
                    cpu_usage_pct: None,
                    vram_usage_mb: None,
                    details: Some(format!(
                        "redacted {} item(s): {}",
                        dlp_report.redaction_count,
                        dlp_report.rules_applied.join(", ")
                    )),
                });
            }
        }

        let client = L1Client::new(self.cfg.to_l1_config()).map_err(|e| e.to_string())?;
        let answer = client
            .complete_sanitized(&context, &sanitized)
            .map_err(|e| e.to_string())?;

        Ok(json!({
            "answer": answer,
            "dlp_redactions": dlp_report.redaction_count,
            "dlp_rules": dlp_report.rules_applied,
            "model": self.cfg.l1.model,
        }))
    }
}

pub fn bind_socket(path: &Path) -> std::io::Result<UnixListener> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    if path.exists() {
        // Only remove a stale socket; refuse if another astrad instance is actively listening.
        if UnixStream::connect(path).is_ok() {
            return Err(std::io::Error::new(
                std::io::ErrorKind::AddrInUse,
                format!("socket {} is already active", path.display()),
            ));
        }
        let _ = fs::remove_file(path);
    }
    let listener = UnixListener::bind(path)?;
    // Restrict control socket to the owning user (0600) because it accepts process signals.
    let _ = fs::set_permissions(path, fs::Permissions::from_mode(0o600));
    listener.set_nonblocking(true)?;
    Ok(listener)
}

pub fn serve_socket(listener: UnixListener, state: Arc<SharedState>) {
    while !state.shutdown.load(Ordering::Relaxed) {
        match listener.accept() {
            Ok((stream, _addr)) => {
                let st = Arc::clone(&state);
                let _ = thread::Builder::new()
                    .name("astra-client".to_owned())
                    .spawn(move || handle_client(stream, st));
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(50));
            }
            Err(_) => {
                thread::sleep(Duration::from_millis(100));
            }
        }
    }
}

fn handle_client(mut stream: UnixStream, state: Arc<SharedState>) {
    let _ = stream.set_nonblocking(false);
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    let Ok(read_clone) = stream.try_clone() else {
        return;
    };
    let reader = BufReader::new(read_clone);

    for line in reader.lines() {
        let Ok(raw) = line else {
            break;
        };
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            continue;
        }
        let reply = match state.handle_command(trimmed) {
            Ok((resp, subscribe)) => {
                if subscribe {
                    if let Ok(sub_stream) = stream.try_clone() {
                        let _ = sub_stream.set_write_timeout(Some(Duration::from_millis(500)));
                        state.subscribers.lock().unwrap().push(sub_stream);
                    }
                }
                resp
            }
            Err(err) => json!({
                "type": "response",
                "id": null,
                "ok": false,
                "error": err,
            }),
        };

        if let Ok(mut text) = serde_json::to_string(&reply) {
            text.push('\n');
            if stream.write_all(text.as_bytes()).is_err() {
                break;
            }
        }

        // Immediately send an initial snapshot right after subscribe.
        if reply.pointer("/result/subscribed") == Some(&Value::Bool(true)) {
            let snap = state.build_snapshot();
            if let Ok(mut text) = serde_json::to_string(&snap) {
                text.push('\n');
                if stream.write_all(text.as_bytes()).is_err() {
                    break;
                }
            }
        }
    }
}

fn read_recent_events(db_path: &Path, limit: usize) -> Vec<StoredEvent> {
    let Ok(conn) = Connection::open_with_flags(db_path, OpenFlags::SQLITE_OPEN_READ_ONLY) else {
        return Vec::new();
    };
    let Ok(mut stmt) = conn.prepare(
        "SELECT id, timestamp, event_type, target_pid, process_name,
                ram_usage_mb, cpu_usage_pct, vram_usage_mb, details
         FROM system_events
         ORDER BY id DESC
         LIMIT ?1",
    ) else {
        return Vec::new();
    };
    let Ok(rows) = stmt.query_map([limit as i64], |row| {
        Ok(StoredEvent {
            id: row.get(0)?,
            timestamp: row.get(1)?,
            event_type: row.get(2)?,
            target_pid: row.get::<_, Option<i64>>(3)?.map(|v| v as u32),
            process_name: row.get(4)?,
            ram_usage_mb: row.get(5)?,
            cpu_usage_pct: row.get(6)?,
            vram_usage_mb: row.get(7)?,
            details: row.get(8)?,
        })
    }) else {
        return Vec::new();
    };
    rows.flatten().collect()
}
