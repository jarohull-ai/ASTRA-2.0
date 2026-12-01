//! JFP Paradox network governance runner powered directly by `jfp-paradox-core`.
//!
//! Uses both Governor and Supervisor `approve_action()` gates, tracks latency
//! trend over the Supervisor window, measures TCP connect latency, and writes
//! a SHA-256 tamper-evident proof chain compatible with `jfp-paradox verify-chain`.

use std::collections::VecDeque;
use std::fs::{self, File};
use std::io::{Read, Seek, SeekFrom};
use std::net::{TcpStream, ToSocketAddrs};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use chrono::Utc;
use jfp_paradox_core::{GovernorConstitution, NetworkMetrics, ProofLogger, SensorHealth, Supervisor};
use serde::Serialize;
use sha2::{Digest, Sha256};

#[derive(Debug, Clone, Serialize)]
pub struct ParadoxSnapshot {
    pub ready: bool,
    pub target: String,
    pub tcp_port: u16,
    pub score: f64,
    pub state: String,
    pub reason: String,
    pub breached: Vec<String>,
    pub latency_ms: f64,
    pub tcp_latency_ms: Option<f64>,
    pub loss_pct: f64,
    pub jitter_ms: f64,
    pub bandwidth_pct: f64,
    pub link_known: bool,
    pub interfaces: Vec<String>,
    pub gradient: f64,
    pub latency_trend: f64,
    pub streak: u32,
    pub level: String,
    pub action: Option<String>,
    pub action_reason: Option<String>,
    pub governor_approved: bool,
    pub supervisor_approved: bool,
    pub approval_reason: Option<String>,
    pub armed: bool,
    pub dry_run: bool,
    pub proof_path: String,
    pub proof_entries: u64,
    pub history: Vec<f64>,
    pub latency_history: Vec<f64>,
    pub sensors: ParadoxSensors,
}

#[derive(Debug, Clone, Serialize)]
pub struct ParadoxSensors {
    pub ping: bool,
    pub tcp: bool,
    pub interfaces: bool,
    pub routes: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct ChainVerification {
    pub valid: bool,
    pub entries: u64,
    pub proof_path: String,
    pub error: Option<String>,
}

pub struct ParadoxEngine {
    governor: GovernorConstitution,
    supervisor: Supervisor,
    logger: ProofLogger,
    target: String,
    tcp_port: u16,
    proof_path: PathBuf,
    last_state: String,
    prev_metrics: Option<NetworkMetrics>,
    streak: u32,
    last_bytes: u64,
    bw_clock: Instant,
    health_history: VecDeque<f64>,
    latency_history: VecDeque<f64>,
    latest: ParadoxSnapshot,
}

impl ParadoxEngine {
    pub fn new(target: String, tcp_port: u16, proof_path: PathBuf) -> Self {
        let (prev_hash, counter, last_state) = load_chain_tip(&proof_path);
        let mut logger = ProofLogger::new(proof_path.clone(), prev_hash);
        logger.counter = counter;

        let latest = ParadoxSnapshot {
            ready: false,
            target: target.clone(),
            tcp_port,
            score: 0.0,
            state: "measuring".to_owned(),
            reason: "initializing".to_owned(),
            breached: Vec::new(),
            latency_ms: 0.0,
            tcp_latency_ms: None,
            loss_pct: 0.0,
            jitter_ms: 0.0,
            bandwidth_pct: 0.0,
            link_known: false,
            interfaces: Vec::new(),
            gradient: 0.0,
            latency_trend: 0.0,
            streak: 0,
            level: "L0".to_owned(),
            action: None,
            action_reason: None,
            governor_approved: false,
            supervisor_approved: false,
            approval_reason: None,
            armed: false,
            dry_run: true,
            proof_path: proof_path.display().to_string(),
            proof_entries: counter,
            history: Vec::new(),
            latency_history: Vec::new(),
            sensors: ParadoxSensors {
                ping: false,
                tcp: false,
                interfaces: false,
                routes: false,
            },
        };

        Self {
            governor: GovernorConstitution::default(),
            supervisor: Supervisor::default(),
            logger,
            target,
            tcp_port,
            proof_path,
            last_state,
            prev_metrics: None,
            streak: 0,
            last_bytes: 0,
            bw_clock: Instant::now(),
            health_history: VecDeque::with_capacity(90),
            latency_history: VecDeque::with_capacity(90),
            latest,
        }
    }

    pub fn snapshot(&self) -> ParadoxSnapshot {
        self.latest.clone()
    }

    pub fn proof_path(&self) -> &Path {
        &self.proof_path
    }

    pub fn set_target(&mut self, host: String) {
        self.target = host.clone();
        self.latest.target = host;
    }

    /// Execute one real ICMP + TCP + local interface probe and ingest results.
    pub fn probe_once(&mut self) -> ParadoxSnapshot {
        let (ping_ok, avg_ms, jitter_ms, loss_pct) = run_ping(&self.target);
        let tcp_latency_ms = run_tcp_probe(&self.target, self.tcp_port, Duration::from_millis(1500));
        let tcp_ok = tcp_latency_ms.is_some();

        let (interfaces_ok, up_ifaces, bytes, link_mbps) = read_interface_stats();
        let routes_ok = has_default_route();

        let secs = self.bw_clock.elapsed().as_secs_f64().max(0.001);
        self.bw_clock = Instant::now();
        let bandwidth_pct = if self.last_bytes > 0 && bytes >= self.last_bytes && link_mbps > 0.0 {
            (((bytes - self.last_bytes) as f64) * 8.0 / secs / 1e6 / link_mbps * 100.0)
                .clamp(0.0, 100.0)
        } else {
            0.0
        };
        self.last_bytes = bytes;

        let metrics = NetworkMetrics {
            ts: Utc::now().to_rfc3339(),
            latency_ms: avg_ms,
            packet_loss_pct: loss_pct,
            jitter_ms,
            bandwidth_utilization_pct: bandwidth_pct,
            sensor_health: SensorHealth {
                ping_ok,
                tcp_ok,
                interfaces_ok,
                routes_ok,
                latency_ok: ping_ok,
                loss_ok: ping_ok,
                jitter_ok: tcp_ok,
                bandwidth_ok: bandwidth_pct < self.governor.bandwidth_utilization_critical_pct,
            },
        };

        self.ingest(metrics, tcp_latency_ms, link_mbps > 0.0, up_ifaces)
    }

    /// Ingest a `NetworkMetrics` sample through the full Governor + Supervisor
    /// pipeline (including both `approve_action()` gates) and update the proof chain.
    pub fn ingest(
        &mut self,
        metrics: NetworkMetrics,
        tcp_latency_ms: Option<f64>,
        link_known: bool,
        interfaces: Vec<String>,
    ) -> ParadoxSnapshot {
        let verdict = self.governor.evaluate(&metrics);
        let gradient = self
            .prev_metrics
            .as_ref()
            .map(|p| GovernorConstitution::gradient(p, &metrics))
            .unwrap_or(0.0);
        self.prev_metrics = Some(metrics.clone());

        self.supervisor.update(metrics.clone());
        let latency_trend = self.supervisor.latency_trend();
        let rec = self.supervisor.recommend(&metrics);

        let (level, action, action_reason, gov_ok, sup_ok, approval_reason) = match rec {
            Some(r) => {
                let (g_ok, g_reason) = self.governor.approve_action(&r.name, &metrics);
                let (s_ok, s_reason) = self.supervisor.approve_action(&r.name, &metrics);
                let combined = if !g_ok {
                    g_reason
                } else if !s_ok {
                    s_reason
                } else {
                    format!("{g_reason} + {s_reason}")
                };
                (
                    r.level,
                    Some(r.name),
                    Some(r.reason),
                    g_ok,
                    s_ok,
                    Some(combined),
                )
            }
            None => ("L0".to_owned(), None, None, false, false, None),
        };

        self.streak = if verdict.critical {
            self.streak.saturating_add(1)
        } else {
            0
        };

        let state = if verdict.critical {
            "critical"
        } else if verdict.thresholds_breached.is_empty() {
            "healthy"
        } else {
            "degraded"
        };

        let approved = gov_ok && sup_ok;
        let armed = self.streak >= 3 && action.is_some() && approved;

        if self.health_history.len() >= 90 {
            self.health_history.pop_front();
        }
        self.health_history.push_back(verdict.health_score);

        if self.latency_history.len() >= 90 {
            self.latency_history.pop_front();
        }
        self.latency_history.push_back(if metrics.sensor_health.ping_ok {
            metrics.latency_ms
        } else {
            0.0
        });

        let state_changed = state != self.last_state;
        let just_armed = armed && self.streak == 3;
        if state_changed || just_armed {
            let record = serde_json::json!({
                "event": if state_changed { "state_change" } else { "action_recommended" },
                "ts": Utc::now().to_rfc3339(),
                "state": state,
                "reason": verdict.reason,
                "health_score": format!("{:.1}", verdict.health_score),
                "latency_ms": format!("{:.2}", metrics.latency_ms),
                "packet_loss_pct": format!("{:.1}", metrics.packet_loss_pct),
                "jitter_ms": format!("{:.2}", metrics.jitter_ms),
                "action": if approved { action.as_deref().unwrap_or("none") } else { "none" },
                "approved": approved,
                "dry_run": true,
            });
            let _ = self.logger.append(record);
            self.last_state = state.to_owned();
        }

        self.latest = ParadoxSnapshot {
            ready: true,
            target: self.target.clone(),
            tcp_port: self.tcp_port,
            score: verdict.health_score,
            state: state.to_owned(),
            reason: verdict.reason,
            breached: verdict.thresholds_breached,
            latency_ms: metrics.latency_ms,
            tcp_latency_ms,
            loss_pct: metrics.packet_loss_pct,
            jitter_ms: metrics.jitter_ms,
            bandwidth_pct: metrics.bandwidth_utilization_pct,
            link_known,
            interfaces,
            gradient,
            latency_trend,
            streak: self.streak,
            level,
            action,
            action_reason,
            governor_approved: gov_ok,
            supervisor_approved: sup_ok,
            approval_reason,
            armed,
            dry_run: true,
            proof_path: self.proof_path.display().to_string(),
            proof_entries: self.logger.counter,
            history: self.health_history.iter().copied().collect(),
            latency_history: self.latency_history.iter().copied().collect(),
            sensors: ParadoxSensors {
                ping: metrics.sensor_health.ping_ok,
                tcp: metrics.sensor_health.tcp_ok,
                interfaces: metrics.sensor_health.interfaces_ok,
                routes: metrics.sensor_health.routes_ok,
            },
        };

        self.latest.clone()
    }
}

/// O(1) tail seek so startup stays instant even with multi-megabyte proof logs.
pub fn load_chain_tip(path: &Path) -> (String, u64, String) {
    let default_seed = "0".repeat(64);
    let Ok(mut file) = File::open(path) else {
        return (default_seed, 0, String::new());
    };
    let Ok(meta) = file.metadata() else {
        return (default_seed, 0, String::new());
    };
    let size = meta.len();
    if size == 0 {
        return (default_seed, 0, String::new());
    }

    let mut window: u64 = 8192;
    loop {
        let offset = size.saturating_sub(window);
        if file.seek(SeekFrom::Start(offset)).is_err() {
            return (default_seed, 0, String::new());
        }
        let mut buf = Vec::with_capacity((size - offset) as usize);
        if file.read_to_end(&mut buf).is_err() {
            return (default_seed, 0, String::new());
        }
        let text = String::from_utf8_lossy(&buf);
        let lines: Vec<&str> = text.lines().collect();
        let start = if offset > 0 { 1 } else { 0 };
        for line in lines[start..].iter().rev() {
            let trimmed = line.trim();
            if trimmed.is_empty() {
                continue;
            }
            if let Ok(val) = serde_json::from_str::<serde_json::Value>(trimmed) {
                if let Some(hash) = val.get("entry_hash").and_then(|v| v.as_str()) {
                    let counter = val.get("counter").and_then(|v| v.as_u64()).unwrap_or(0) + 1;
                    let state = val
                        .get("state")
                        .and_then(|v| v.as_str())
                        .unwrap_or("")
                        .to_owned();
                    return (hash.to_owned(), counter, state);
                }
            }
        }
        if offset == 0 {
            return (default_seed, 0, String::new());
        }
        window = window.saturating_mul(2);
    }
}

/// Cryptographically verify the entire SHA-256 hash chain (compatible with `jfp-paradox verify-chain`).
pub fn verify_chain(path: &Path) -> ChainVerification {
    let path_str = path.display().to_string();
    let content = match fs::read_to_string(path) {
        Ok(c) => c,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            return ChainVerification {
                valid: true,
                entries: 0,
                proof_path: path_str,
                error: None,
            };
        }
        Err(e) => {
            return ChainVerification {
                valid: false,
                entries: 0,
                proof_path: path_str,
                error: Some(format!("cannot read proof chain: {e}")),
            };
        }
    };

    let mut expected_prev = "0".repeat(64);
    let mut count = 0u64;

    for (idx, line) in content.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let mut obj: serde_json::Value = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                return ChainVerification {
                    valid: false,
                    entries: count,
                    proof_path: path_str,
                    error: Some(format!("line {}: invalid JSON ({e})", idx + 1)),
                };
            }
        };

        let recorded_hash = obj
            .get("entry_hash")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_owned();
        let recorded_prev = obj
            .get("prev_hash")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_owned();

        if recorded_prev != expected_prev {
            return ChainVerification {
                valid: false,
                entries: count,
                proof_path: path_str,
                error: Some(format!(
                    "line {}: prev_hash mismatch (expected {expected_prev}, found {recorded_prev})",
                    idx + 1
                )),
            };
        }

        if let Some(map) = obj.as_object_mut() {
            map.remove("entry_hash");
            map.remove("signature");
            map.remove("pubkey_id");
        }
        let Ok(canonical) = serde_json::to_string(&obj) else {
            return ChainVerification {
                valid: false,
                entries: count,
                proof_path: path_str,
                error: Some(format!("line {}: failed to serialize canonical JSON", idx + 1)),
            };
        };

        let mut hasher = Sha256::new();
        hasher.update(recorded_prev.as_bytes());
        hasher.update(canonical.as_bytes());
        let computed = format!("{:x}", hasher.finalize());

        if computed != recorded_hash {
            return ChainVerification {
                valid: false,
                entries: count,
                proof_path: path_str,
                error: Some(format!(
                    "line {}: entry_hash mismatch (expected {computed}, found {recorded_hash})",
                    idx + 1
                )),
            };
        }

        expected_prev = recorded_hash;
        count += 1;
    }

    ChainVerification {
        valid: true,
        entries: count,
        proof_path: path_str,
        error: None,
    }
}

pub fn parse_ping_output(out: &str) -> (bool, f64, f64, f64) {
    let mut loss = 100.0;
    for line in out.lines() {
        if let Some(idx) = line.find("% packet loss") {
            let prefix = &line[..idx];
            if let Some(tok) = prefix.split_whitespace().last() {
                if let Ok(v) = tok.parse::<f64>() {
                    loss = v;
                }
            }
        }
        if let Some((_, rhs)) = line.split_once("= ") {
            if let Some(nums) = rhs.strip_suffix(" ms") {
                let parts: Vec<&str> = nums.split('/').collect();
                if parts.len() == 4 {
                    if let (Ok(avg), Ok(mdev)) = (parts[1].parse::<f64>(), parts[3].parse::<f64>())
                    {
                        return (loss < 100.0, avg, mdev, loss);
                    }
                }
            }
        }
    }
    (false, 0.0, 0.0, loss)
}

fn run_ping(target: &str) -> (bool, f64, f64, f64) {
    // `-w 4` bounds total ping runtime to 4 seconds even if DNS/network stalls.
    let output = Command::new("ping")
        .args(["-n", "-q", "-c", "5", "-i", "0.2", "-W", "1", "-w", "4", "--", target])
        .output();
    match output {
        Ok(out) => parse_ping_output(&String::from_utf8_lossy(&out.stdout)),
        Err(_) => (false, 0.0, 0.0, 100.0),
    }
}

fn run_tcp_probe(target: &str, port: u16, timeout: Duration) -> Option<f64> {
    let addr = format!("{target}:{port}").to_socket_addrs().ok()?.next()?;
    let start = Instant::now();
    TcpStream::connect_timeout(&addr, timeout).ok()?;
    let ms = start.elapsed().as_secs_f64() * 1000.0;
    Some((ms * 100.0).round() / 100.0)
}

fn read_interface_stats() -> (bool, Vec<String>, u64, f64) {
    let Ok(raw) = fs::read_to_string("/proc/net/dev") else {
        return (false, Vec::new(), 0, 0.0);
    };
    let mut up = Vec::new();
    let mut bytes = 0u64;
    let mut link_mbps = 0.0;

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
        up.push(name.to_owned());
        let parts: Vec<&str> = rest.split_whitespace().collect();
        if parts.len() > 8 {
            bytes = bytes
                .saturating_add(parts[0].parse::<u64>().unwrap_or(0))
                .saturating_add(parts[8].parse::<u64>().unwrap_or(0));
        }
        if let Ok(sp_raw) = fs::read_to_string(format!("/sys/class/net/{name}/speed")) {
            if let Ok(sp) = sp_raw.trim().parse::<f64>() {
                if sp > 0.0 {
                    link_mbps += sp;
                }
            }
        }
    }
    (!up.is_empty(), up, bytes, link_mbps)
}

fn has_default_route() -> bool {
    let Ok(raw) = fs::read_to_string("/proc/net/route") else {
        return false;
    };
    raw.lines().any(|line| {
        let mut fields = line.split_whitespace();
        let _iface = fields.next();
        fields.next() == Some("00000000")
    })
}
