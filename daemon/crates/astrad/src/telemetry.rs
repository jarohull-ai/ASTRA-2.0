//! System telemetry collector combining SEED-SAC's Sampler with Linux
//! thermal, GPU busy %, disk capacity + physical I/O, and network throughput.

use std::fs;
use std::path::Path;
use std::time::Instant;

use nix::sys::statvfs::statvfs;
use serde::Serialize;

#[derive(Debug, Clone, Default, Serialize)]
pub struct SystemTelemetry {
    pub cpu_pct: f32,
    pub cpu_cores: usize,
    pub ram_used_bytes: u64,
    pub ram_total_bytes: u64,
    pub ram_avail_bytes: u64,
    pub gpu_available: bool,
    pub gpu_card: Option<String>,
    pub gpu_busy_pct: Option<f32>,
    pub vram_used_bytes: Option<u64>,
    pub vram_total_bytes: Option<u64>,
    pub temp_c: Option<f32>,
    pub temp_sensor: Option<String>,
    pub disk_total_bytes: u64,
    pub disk_used_bytes: u64,
    pub disk_avail_bytes: u64,
    pub disk_io_mibs: f64,
    pub disk_io_ready: bool,
    pub net_down_mibs: f64,
    pub net_up_mibs: f64,
    pub net_ready: bool,
    pub net_interfaces: Vec<String>,
}

pub struct TelemetryCollector {
    last_tick: Instant,
    last_disk_sectors: u64,
    last_rx: u64,
    last_tx: u64,
    cpu_cores: usize,
}

impl TelemetryCollector {
    pub fn new() -> Self {
        let cpu_cores = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1);
        Self {
            last_tick: Instant::now(),
            last_disk_sectors: 0,
            last_rx: 0,
            last_tx: 0,
            cpu_cores,
        }
    }

    pub fn collect(&mut self, snap: &sentinel::SystemSnapshot) -> SystemTelemetry {
        let secs = self.last_tick.elapsed().as_secs_f64().max(0.001);
        self.last_tick = Instant::now();

        let (gpu_card, gpu_busy_pct) = read_gpu_busy();
        let (temp_c, temp_sensor) = read_cpu_temp();
        let (disk_total_bytes, disk_used_bytes, disk_avail_bytes) = read_root_disk();

        let disk_sectors = read_physical_disk_sectors();
        let (disk_io_ready, disk_io_mibs) =
            if self.last_disk_sectors > 0 && disk_sectors >= self.last_disk_sectors {
                let delta = disk_sectors - self.last_disk_sectors;
                (true, (delta as f64) * 512.0 / secs / 1_048_576.0)
            } else {
                (false, 0.0)
            };
        self.last_disk_sectors = disk_sectors;

        let (rx, tx, net_interfaces) = read_network_bytes();
        let net_ready = self.last_rx > 0 && rx >= self.last_rx && tx >= self.last_tx;
        let net_down_mibs = if net_ready {
            (rx - self.last_rx) as f64 / secs / 1_048_576.0
        } else {
            0.0
        };
        let net_up_mibs = if net_ready {
            (tx - self.last_tx) as f64 / secs / 1_048_576.0
        } else {
            0.0
        };
        self.last_rx = rx;
        self.last_tx = tx;

        let ram_avail_bytes = snap.ram_total_bytes.saturating_sub(snap.ram_used_bytes);

        SystemTelemetry {
            cpu_pct: snap.cpu_usage_pct.clamp(0.0, 100.0),
            cpu_cores: self.cpu_cores,
            ram_used_bytes: snap.ram_used_bytes,
            ram_total_bytes: snap.ram_total_bytes,
            ram_avail_bytes,
            gpu_available: gpu_busy_pct.is_some(),
            gpu_card,
            gpu_busy_pct,
            vram_used_bytes: snap.vram_used_bytes,
            vram_total_bytes: snap.vram_total_bytes,
            temp_c,
            temp_sensor,
            disk_total_bytes,
            disk_used_bytes,
            disk_avail_bytes,
            disk_io_mibs,
            disk_io_ready,
            net_down_mibs,
            net_up_mibs,
            net_ready,
            net_interfaces,
        }
    }
}

fn read_gpu_busy() -> (Option<String>, Option<f32>) {
    let Ok(entries) = fs::read_dir("/sys/class/drm") else {
        return (None, None);
    };
    let mut cards: Vec<String> = entries
        .flatten()
        .filter_map(|e| e.file_name().into_string().ok())
        .filter(|name| name.starts_with("card") && !name.contains('-'))
        .collect();
    cards.sort();

    for card in cards {
        let path = format!("/sys/class/drm/{card}/device/gpu_busy_percent");
        if let Ok(raw) = fs::read_to_string(&path) {
            if let Ok(val) = raw.trim().parse::<f32>() {
                return (Some(card), Some(val.clamp(0.0, 100.0)));
            }
        }
    }
    (None, None)
}

fn read_cpu_temp() -> (Option<f32>, Option<String>) {
    let Ok(entries) = fs::read_dir("/sys/class/hwmon") else {
        return (None, None);
    };
    let mut best_temp: Option<f32> = None;
    let mut best_sensor: Option<String> = None;

    for entry in entries.flatten() {
        let base = entry.path();
        let Ok(name) = fs::read_to_string(base.join("name")) else {
            continue;
        };
        let name = name.trim().to_owned();
        if !matches!(name.as_str(), "coretemp" | "k10temp" | "zenpower") {
            continue;
        }
        let Ok(files) = fs::read_dir(&base) else {
            continue;
        };
        for file in files.flatten() {
            let fname = file.file_name();
            let fname = fname.to_string_lossy();
            if !(fname.starts_with("temp") && fname.ends_with("_input")) {
                continue;
            }
            if let Ok(raw) = fs::read_to_string(file.path()) {
                if let Ok(milli) = raw.trim().parse::<f32>() {
                    let temp = milli / 1000.0;
                    if temp > 0.0 && temp < 160.0 && best_temp.is_none_or(|b| temp > b) {
                        best_temp = Some(temp);
                        best_sensor = Some(name.clone());
                    }
                }
            }
        }
    }
    (best_temp, best_sensor)
}

fn read_root_disk() -> (u64, u64, u64) {
    let Ok(st) = statvfs("/") else {
        return (0, 0, 0);
    };
    let bsize = st.fragment_size() as u64;
    let total = st.blocks().saturating_mul(bsize);
    let free = st.blocks_free().saturating_mul(bsize);
    let avail = st.blocks_available().saturating_mul(bsize);
    let used = total.saturating_sub(free);
    (total, used, avail)
}

fn read_physical_disk_sectors() -> u64 {
    let Ok(raw) = fs::read_to_string("/proc/diskstats") else {
        return 0;
    };
    let mut sectors = 0u64;
    for line in raw.lines() {
        let parts: Vec<&str> = line.split_whitespace().collect();
        if parts.len() < 10 {
            continue;
        }
        let dev = parts[2];
        // Count only physical whole-disk devices to avoid double-counting partitions/dm/zram.
        if !Path::new(&format!("/sys/block/{dev}/device")).exists() {
            continue;
        }
        let read_sec = parts[5].parse::<u64>().unwrap_or(0);
        let write_sec = parts[9].parse::<u64>().unwrap_or(0);
        sectors = sectors.saturating_add(read_sec).saturating_add(write_sec);
    }
    sectors
}

fn read_network_bytes() -> (u64, u64, Vec<String>) {
    let Ok(raw) = fs::read_to_string("/proc/net/dev") else {
        return (0, 0, Vec::new());
    };
    let mut rx = 0u64;
    let mut tx = 0u64;
    let mut ifaces = Vec::new();
    for line in raw.lines() {
        let Some((name, rest)) = line.split_once(':') else {
            continue;
        };
        let name = name.trim();
        if name == "lo" {
            continue;
        }
        let oper = fs::read_to_string(format!("/sys/class/net/{name}/operstate"))
            .unwrap_or_default();
        if oper.trim() != "up" {
            continue;
        }
        let parts: Vec<&str> = rest.split_whitespace().collect();
        if parts.len() < 9 {
            continue;
        }
        rx = rx.saturating_add(parts[0].parse::<u64>().unwrap_or(0));
        tx = tx.saturating_add(parts[8].parse::<u64>().unwrap_or(0));
        ifaces.push(name.to_owned());
    }
    (rx, tx, ifaces)
}
