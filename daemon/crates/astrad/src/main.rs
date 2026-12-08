//! `astrad` — ASTRA 2.0 unified background daemon.
//!
//! Combines SEED-SAC's Rust hardware sentinel, pidfd-bound process guard,
//! SQLite WAL event log, and DLP-protected L1 client with JFP Paradox's
//! Rust Governor/Supervisor network engine and SHA-256 proof chain.

mod config;
mod guard_engine;
mod paradox_runner;
mod runtime_guard;
mod server;
mod telemetry;

use std::env;
use std::fs;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use memory::EventWriter;
use nix::sys::signal::{self, SigHandler, Signal};
use sentinel::sampler::Sampler;
use sentinel::ProcessTracker;

use crate::config::AstraConfig;
use crate::guard_engine::GuardEngine;
use crate::paradox_runner::{verify_chain, ParadoxEngine};
use crate::server::{bind_socket, serve_socket, SharedState};
use crate::telemetry::{SystemTelemetry, TelemetryCollector};

static SIGNAL_STOP: AtomicBool = AtomicBool::new(false);

extern "C" fn handle_stop_signal(_sig: std::os::raw::c_int) {
    SIGNAL_STOP.store(true, Ordering::SeqCst);
}

fn install_signal_handlers() {
    unsafe {
        let handler = SigHandler::Handler(handle_stop_signal);
        let _ = signal::signal(Signal::SIGINT, handler);
        let _ = signal::signal(Signal::SIGTERM, handler);
    }
}

fn usage() {
    eprintln!("astrad {} — ASTRA 2.0 unified daemon", env!("CARGO_PKG_VERSION"));
    eprintln!();
    eprintln!("Usage:");
    eprintln!("  astrad [--config PATH] [--socket PATH] [--no-paradox]");
    eprintln!("  astrad --status [--socket PATH]");
    eprintln!("  astrad --verify-chain [--config PATH | --proof PATH]");
    eprintln!("  astrad --help");
}

fn query_socket(socket: &Path, command_json: &str) -> Result<String, String> {
    let mut stream = UnixStream::connect(socket)
        .map_err(|e| format!("cannot connect to {}: {e}", socket.display()))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    stream
        .write_all(format!("{command_json}\n").as_bytes())
        .map_err(|e| format!("write error: {e}"))?;
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    reader
        .read_line(&mut line)
        .map_err(|e| format!("read error: {e}"))?;
    Ok(line)
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    let mut config_path: Option<PathBuf> = None;
    let mut socket_override: Option<PathBuf> = None;
    let mut proof_override: Option<PathBuf> = None;
    let mut status_mode = false;
    let mut verify_mode = false;
    let mut no_paradox = false;

    let mut i = 1;
    while i < args.len() {
        match args[i].as_str() {
            "--help" | "-h" => {
                usage();
                return ExitCode::SUCCESS;
            }
            "--config" if i + 1 < args.len() => {
                config_path = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--socket" if i + 1 < args.len() => {
                socket_override = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--proof" if i + 1 < args.len() => {
                proof_override = Some(PathBuf::from(&args[i + 1]));
                i += 2;
            }
            "--status" => {
                status_mode = true;
                i += 1;
            }
            "--verify-chain" => {
                verify_mode = true;
                i += 1;
            }
            "--no-paradox" => {
                no_paradox = true;
                i += 1;
            }
            other => {
                eprintln!("Unknown argument: {other}");
                usage();
                return ExitCode::from(2);
            }
        }
    }

    let mut cfg = AstraConfig::load(config_path.as_deref());
    if let Some(sock) = socket_override {
        cfg.socket_path = sock;
    }
    if no_paradox {
        cfg.paradox.enabled = false;
    }

    if status_mode {
        match query_socket(&cfg.socket_path, r#"{"id":1,"cmd":"snapshot"}"#) {
            Ok(line) => {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&line) {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&val).unwrap_or(line.trim().to_owned())
                    );
                } else {
                    print!("{line}");
                }
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("astrad --status failed: {e}");
                return ExitCode::from(1);
            }
        }
    }

    if verify_mode {
        let path = proof_override.unwrap_or_else(|| cfg.proof_log_path());
        let result = verify_chain(&path);
        println!(
            "{}",
            serde_json::to_string_pretty(&result).unwrap_or_default()
        );
        return if result.valid {
            ExitCode::SUCCESS
        } else {
            ExitCode::from(1)
        };
    }

    run_daemon(cfg)
}

fn run_daemon(cfg: AstraConfig) -> ExitCode {
    install_signal_handlers();

    if let Err(e) = fs::create_dir_all(&cfg.state_dir) {
        eprintln!("astrad: could not create state dir {}: {e}", cfg.state_dir.display());
        return ExitCode::from(1);
    }

    let listener = match bind_socket(&cfg.socket_path) {
        Ok(l) => l,
        Err(e) => {
            eprintln!("astrad: could not bind socket {}: {e}", cfg.socket_path.display());
            return ExitCode::from(1);
        }
    };

    let events_db = cfg.events_db_path();
    let event_writer = match EventWriter::open(&events_db) {
        Ok(w) => Some(w),
        Err(e) => {
            eprintln!("astrad: warning: SQLite event log unavailable ({e})");
            None
        }
    };
    let recorder = event_writer.as_ref().map(|w| w.recorder());

    let sentinel_cfg = cfg.to_sentinel_config();
    let guard = GuardEngine::new(
        sentinel_cfg,
        cfg.guard.auto_freeze,
        cfg.guard.confirm_ttl_secs,
        recorder.clone(),
    );

    let paradox = ParadoxEngine::new(
        cfg.paradox.target.clone(),
        cfg.paradox.tcp_port,
        cfg.proof_log_path(),
    );

    let state = Arc::new(SharedState {
        cfg: cfg.clone(),
        system: Mutex::new(SystemTelemetry::default()),
        latest_sentinel: Mutex::new(None),
        guard: Mutex::new(guard),
        paradox: Mutex::new(paradox),
        subscribers: Mutex::new(Vec::new()),
        recorder,
        events_db_path: events_db,
        shutdown: AtomicBool::new(false),
    });

    eprintln!(
        "astrad listening on {} (auto_freeze={}, paradox={}:{})",
        cfg.socket_path.display(),
        cfg.guard.auto_freeze,
        cfg.paradox.target,
        cfg.paradox.tcp_port
    );

    // 1. Socket accept thread
    let sock_state = Arc::clone(&state);
    let sock_thread = thread::Builder::new()
        .name("astra-socket".to_owned())
        .spawn(move || serve_socket(listener, sock_state))
        .expect("spawn socket thread");

    // 2. Paradox probe thread (5 s cadence, non-blocking for telemetry)
    let paradox_thread = if cfg.paradox.enabled {
        let p_state = Arc::clone(&state);
        let interval = Duration::from_secs(cfg.paradox.probe_interval_secs);
        Some(
            thread::Builder::new()
                .name("astra-paradox".to_owned())
                .spawn(move || {
                    thread::sleep(Duration::from_millis(300));
                    while !p_state.shutdown.load(Ordering::Relaxed) {
                        {
                            let mut engine = p_state.paradox.lock().unwrap();
                            engine.probe_once();
                        }
                        let steps = (interval.as_millis() / 100).max(1);
                        for _ in 0..steps {
                            if p_state.shutdown.load(Ordering::Relaxed) {
                                break;
                            }
                            thread::sleep(Duration::from_millis(100));
                        }
                    }
                })
                .expect("spawn paradox thread"),
        )
    } else {
        None
    };

    // 3. Main 1 Hz telemetry + SEED-SAC guard loop
    let mut sampler = Sampler::new();
    let mut tracker = ProcessTracker::new();
    let mut collector = TelemetryCollector::new();
    let tick = Duration::from_millis(cfg.poll_interval_ms);

    while !SIGNAL_STOP.load(Ordering::Relaxed) {
        let snap = sampler.poll();
        let deltas = tracker.update(&snap);
        let sys = collector.collect(&snap);

        *state.system.lock().unwrap() = sys;
        *state.latest_sentinel.lock().unwrap() = Some(snap.clone());
        state.guard.lock().unwrap().evaluate(&snap, &deltas);
        state.broadcast_snapshot();

        let steps = (tick.as_millis() / 50).max(1);
        for _ in 0..steps {
            if SIGNAL_STOP.load(Ordering::Relaxed) {
                break;
            }
            thread::sleep(Duration::from_millis(50));
        }
    }

    // Graceful shutdown + Thaw-on-Exit safety guarantee
    state.shutdown.store(true, Ordering::SeqCst);
    let thawed = state.guard.lock().unwrap().thaw_all("thawed on astrad exit");
    if thawed > 0 {
        eprintln!("astrad: thawed {thawed} frozen process(es) on exit");
    }

    let _ = sock_thread.join();
    if let Some(pt) = paradox_thread {
        let _ = pt.join();
    }
    if let Some(writer) = event_writer {
        let _ = writer.shutdown();
    }
    let _ = fs::remove_file(&cfg.socket_path);
    ExitCode::SUCCESS
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guard_engine::ActionKind;
    use jfp_paradox_core::{NetworkMetrics, SensorHealth};
    use sentinel::{ProcessInfo, SystemSnapshot};

    #[test]
    fn default_config_is_observe_only() {
        let cfg = AstraConfig::default();
        assert!(!cfg.guard.auto_freeze, "auto_freeze must default to false");
        assert!(cfg.guard.immune_processes.iter().any(|p| p == "astrad"));
    }

    #[test]
    fn guard_observe_mode_suggests_without_freezing() {
        let cfg = AstraConfig::default();
        let mut engine = GuardEngine::new(cfg.to_sentinel_config(), false, 30, None);

        let snap = SystemSnapshot {
            cpu_usage_pct: 40.0,
            ram_used_bytes: 95 * 1024 * 1024 * 1024,
            ram_total_bytes: 100 * 1024 * 1024 * 1024,
            vram_used_bytes: None,
            vram_total_bytes: None,
            processes: vec![ProcessInfo {
                pid: 999_999,
                name: "runaway_sim".to_owned(),
                start_time: 12345,
                rss_bytes: 4 * 1024 * 1024 * 1024,
                cpu_pct: 90.0,
            }],
        };
        let deltas = vec![sentinel::ProcessDelta {
            pid: 999_999,
            name: "runaway_sim".to_owned(),
            start_time: 12345,
            rss_bytes: 4 * 1024 * 1024 * 1024,
            delta_bytes_per_sec: 300 * 1024 * 1024,
        }];

        let gs = engine.evaluate(&snap, &deltas);
        assert_eq!(gs.state, "red");
        assert!(!gs.auto_freeze);
        assert!(gs.frozen.is_empty(), "observe mode must never freeze automatically");
        let suggested = gs.suggested.expect("should report suggested freeze target");
        assert_eq!(suggested.pid, 999_999);
        assert_eq!(suggested.name, "runaway_sim");
    }

    #[test]
    fn guard_refuses_immune_or_self_action() {
        let cfg = AstraConfig::default();
        let mut engine = GuardEngine::new(cfg.to_sentinel_config(), false, 30, None);

        // PID 1 (systemd) must be refused
        if let Err(err) = engine.request_action(ActionKind::Freeze, 1) {
            assert!(
                err.contains("immune") || err.contains("identity") || err.contains("permission"),
                "unexpected error: {err}"
            );
        }
        // Self PID must always be refused
        let err = engine
            .request_action(ActionKind::Freeze, std::process::id())
            .unwrap_err();
        assert!(err.contains("astrad") || err.contains("immune"));
    }

    #[test]
    fn paradox_enforces_both_approve_gates_and_verifies_chain() {
        let dir = tempfile::tempdir().unwrap();
        let proof = dir.path().join("proof.jsonl");

        let mut engine = ParadoxEngine::new("8.8.8.8".to_owned(), 443, proof.clone());

        // Case 1: High jitter alone (score=85 > 70) -> Supervisor recommends set_qdisc,
        // but BOTH Governor (score>70) and Supervisor (bw<80 && lat<300) must DENY approval!
        let jitter_only = NetworkMetrics {
            ts: "2026-12-01T00:00:00Z".to_owned(),
            latency_ms: 58.0,
            packet_loss_pct: 0.0,
            jitter_ms: 83.0,
            bandwidth_utilization_pct: 10.0,
            sensor_health: SensorHealth::default(),
        };
        let s1 = engine.ingest(jitter_only, Some(12.3), true, vec!["wlan0".to_owned()]);
        assert_eq!(s1.action.as_deref(), Some("set_qdisc"));
        assert!(!s1.governor_approved);
        assert!(!s1.supervisor_approved);
        assert!(!s1.armed);

        // Case 2: 3 consecutive true critical states (lat=600, loss=6, score=0) -> APPROVED & ARMED!
        let critical = NetworkMetrics {
            ts: "2026-12-01T00:00:05Z".to_owned(),
            latency_ms: 600.0,
            packet_loss_pct: 6.0,
            jitter_ms: 120.0,
            bandwidth_utilization_pct: 50.0,
            sensor_health: SensorHealth::default(),
        };
        let _ = engine.ingest(critical.clone(), Some(600.0), true, vec!["wlan0".to_owned()]);
        let _ = engine.ingest(critical.clone(), Some(600.0), true, vec!["wlan0".to_owned()]);
        let s3 = engine.ingest(critical, Some(600.0), true, vec!["wlan0".to_owned()]);
        assert!(s3.governor_approved);
        assert!(s3.supervisor_approved);
        assert!(s3.armed);
        assert_eq!(s3.streak, 3);

        // Restart engine from disk and ensure chain resumes with O(1) tail loader & zero duplicate entries.
        let before = s3.proof_entries;
        let mut reloaded = ParadoxEngine::new("8.8.8.8".to_owned(), 443, proof.clone());
        let healthy = NetworkMetrics {
            ts: "2026-12-01T00:00:20Z".to_owned(),
            latency_ms: 15.0,
            packet_loss_pct: 0.0,
            jitter_ms: 1.0,
            bandwidth_utilization_pct: 5.0,
            sensor_health: SensorHealth::default(),
        };
        let s4 = reloaded.ingest(healthy, Some(10.0), true, vec!["wlan0".to_owned()]);
        assert_eq!(s4.proof_entries, before + 1);

        let check = verify_chain(&proof);
        assert!(check.valid, "chain verification failed: {:?}", check.error);
        assert_eq!(check.entries, s4.proof_entries);
    }

    #[test]
    fn socket_protocol_snapshot_and_toggle_auto_freeze() {
        let dir = tempfile::tempdir().unwrap();
        let sock_path = dir.path().join("astra-test.sock");
        let mut cfg = AstraConfig::default();
        cfg.socket_path = sock_path.clone();
        cfg.state_dir = dir.path().to_path_buf();
        cfg.paradox.enabled = false;

        let state = Arc::new(SharedState {
            cfg: cfg.clone(),
            system: Mutex::new(SystemTelemetry::default()),
            latest_sentinel: Mutex::new(None),
            guard: Mutex::new(GuardEngine::new(cfg.to_sentinel_config(), false, 30, None)),
            paradox: Mutex::new(ParadoxEngine::new(
                "8.8.8.8".to_owned(),
                443,
                cfg.proof_log_path(),
            )),
            subscribers: Mutex::new(Vec::new()),
            recorder: None,
            events_db_path: cfg.events_db_path(),
            shutdown: AtomicBool::new(false),
        });

        let listener = bind_socket(&sock_path).unwrap();
        let srv_state = Arc::clone(&state);
        let handle = thread::spawn(move || serve_socket(listener, srv_state));

        // 1. Snapshot query
        let raw = query_socket(&sock_path, r#"{"id":1,"cmd":"snapshot"}"#).unwrap();
        let val: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(val["ok"], true);
        assert_eq!(val["result"]["version"], 2);
        assert_eq!(val["result"]["guard"]["auto_freeze"], false);

        // 2. Toggle auto_freeze via RPC
        let raw2 =
            query_socket(&sock_path, r#"{"id":2,"cmd":"set_auto_freeze","enabled":true}"#).unwrap();
        let val2: serde_json::Value = serde_json::from_str(&raw2).unwrap();
        assert_eq!(val2["ok"], true);
        assert_eq!(val2["result"]["auto_freeze"], true);

        // 3. Verify chain via RPC
        let raw3 = query_socket(&sock_path, r#"{"id":3,"cmd":"verify_chain"}"#).unwrap();
        let val3: serde_json::Value = serde_json::from_str(&raw3).unwrap();
        assert_eq!(val3["ok"], true);
        assert_eq!(val3["result"]["valid"], true);

        state.shutdown.store(true, Ordering::SeqCst);
        let _ = handle.join();
    }
}
