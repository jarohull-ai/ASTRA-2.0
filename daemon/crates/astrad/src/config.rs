//! Configuration for `astrad` (ASTRA 2.0 unified daemon).
//!
//! Default safety posture: `guard.auto_freeze = false` (observe-only / manual
//! Freeze with two-step confirmation).

use std::env;
use std::fs;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AstraConfig {
    pub socket_path: PathBuf,
    pub state_dir: PathBuf,
    pub poll_interval_ms: u64,
    pub guard: GuardSettings,
    pub paradox: ParadoxSettings,
    pub l1: L1Settings,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct GuardSettings {
    /// When false (default), RED state reports a suggested Freeze target
    /// without sending SIGSTOP automatically. Manual Freeze/Thaw/Kill still
    /// works through two-step confirmation.
    pub auto_freeze: bool,
    pub confirm_ttl_secs: u64,
    pub ram_yellow_pct: f32,
    pub ram_red_pct: f32,
    pub vram_yellow_pct: f32,
    pub vram_red_pct: f32,
    pub cpu_yellow_pct: f32,
    pub ram_spike_mb_per_sec: f32,
    pub immune_processes: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ParadoxSettings {
    pub enabled: bool,
    pub target: String,
    pub tcp_port: u16,
    pub probe_interval_secs: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct L1Settings {
    pub enabled: bool,
    pub endpoint: String,
    pub model: String,
    pub timeout_ms: u64,
    pub max_tokens: u32,
    pub temperature: f32,
    /// Optional environment variable holding a bearer token for the local server.
    pub api_key_env: Option<String>,
    /// Optional path to a file holding a bearer token (e.g. llama-server `--api-key-file`).
    pub api_key_file: Option<PathBuf>,
}

impl Default for GuardSettings {
    fn default() -> Self {
        Self {
            auto_freeze: false,
            confirm_ttl_secs: 30,
            ram_yellow_pct: 75.0,
            ram_red_pct: 88.0,
            vram_yellow_pct: 80.0,
            vram_red_pct: 92.0,
            cpu_yellow_pct: 70.0,
            ram_spike_mb_per_sec: 150.0,
            immune_processes: vec![
                "astrad".to_owned(),
                "astramon".to_owned(),
                "superwhisper".to_owned(),
                "llama-server".to_owned(),
                "quickshell".to_owned(),
            ],
        }
    }
}

impl Default for ParadoxSettings {
    fn default() -> Self {
        Self {
            enabled: true,
            target: "8.8.8.8".to_owned(),
            tcp_port: 443,
            probe_interval_secs: 5,
        }
    }
}

impl Default for L1Settings {
    fn default() -> Self {
        Self {
            enabled: true,
            endpoint: "http://127.0.0.1:18434/v1".to_owned(),
            model: "gemma-4-E4B_q4_0-it".to_owned(),
            timeout_ms: 30_000,
            max_tokens: 512,
            temperature: 0.2,
            api_key_env: Some("ASTRA_L1_API_KEY".to_owned()),
            api_key_file: None,
        }
    }
}

impl Default for AstraConfig {
    fn default() -> Self {
        Self {
            socket_path: default_socket_path(),
            state_dir: default_state_dir(),
            poll_interval_ms: 1000,
            guard: GuardSettings::default(),
            paradox: ParadoxSettings::default(),
            l1: L1Settings::default(),
        }
    }
}

pub fn default_socket_path() -> PathBuf {
    if let Ok(runtime) = env::var("XDG_RUNTIME_DIR") {
        if !runtime.trim().is_empty() {
            return PathBuf::from(runtime).join("astra.sock");
        }
    }
    let uid = nix::unistd::Uid::current().as_raw();
    PathBuf::from(format!("/tmp/astra-{uid}.sock"))
}

pub fn default_state_dir() -> PathBuf {
    if let Ok(state) = env::var("XDG_STATE_HOME") {
        if !state.trim().is_empty() {
            return PathBuf::from(state).join("astra2");
        }
    }
    if let Ok(home) = env::var("HOME") {
        return PathBuf::from(home).join(".local/state/astra2");
    }
    PathBuf::from("/tmp/astra2-state")
}

pub fn default_config_path() -> PathBuf {
    if let Ok(cfg) = env::var("XDG_CONFIG_HOME") {
        if !cfg.trim().is_empty() {
            return PathBuf::from(cfg).join("astra2/astrad.toml");
        }
    }
    if let Ok(home) = env::var("HOME") {
        return PathBuf::from(home).join(".config/astra2/astrad.toml");
    }
    PathBuf::from("astrad.toml")
}

impl AstraConfig {
    pub fn load(path: Option<&Path>) -> Self {
        let target = path.map(PathBuf::from).unwrap_or_else(default_config_path);
        let mut cfg = match fs::read_to_string(&target) {
            Ok(raw) => toml::from_str::<AstraConfig>(&raw).unwrap_or_default(),
            Err(_) => AstraConfig::default(),
        };
        cfg.sanitize();
        cfg
    }

    pub fn sanitize(&mut self) {
        self.poll_interval_ms = self.poll_interval_ms.clamp(250, 10_000);
        self.guard.confirm_ttl_secs = self.guard.confirm_ttl_secs.clamp(5, 120);
        self.paradox.probe_interval_secs = self.paradox.probe_interval_secs.clamp(2, 60);
        if self.paradox.tcp_port == 0 {
            self.paradox.tcp_port = 443;
        }
        if !is_valid_target(&self.paradox.target) {
            self.paradox.target = "8.8.8.8".to_owned();
        }
        // Never allow astrad to freeze or terminate itself.
        if !self
            .guard
            .immune_processes
            .iter()
            .any(|p| p.eq_ignore_ascii_case("astrad"))
        {
            self.guard.immune_processes.push("astrad".to_owned());
        }
    }

    pub fn proof_log_path(&self) -> PathBuf {
        self.state_dir.join("paradox_proof.jsonl")
    }

    pub fn events_db_path(&self) -> PathBuf {
        self.state_dir.join("events.db")
    }

    /// Translate `AstraConfig` into the `sentinel::Config` consumed by SEED-SAC.
    pub fn to_sentinel_config(&self) -> sentinel::Config {
        let mut s = sentinel::Config::default();
        s.sentinel.poll_interval_ms = self.poll_interval_ms;
        s.thresholds.ram.yellow_pct = self.guard.ram_yellow_pct;
        s.thresholds.ram.red_pct = self.guard.ram_red_pct;
        s.thresholds.vram.yellow_pct = self.guard.vram_yellow_pct;
        s.thresholds.vram.red_pct = self.guard.vram_red_pct;
        s.thresholds.cpu.yellow_pct = self.guard.cpu_yellow_pct;
        s.guard.ram_spike_mb_per_sec = self.guard.ram_spike_mb_per_sec;
        s.guard.immune_process_names = self.guard.immune_processes.clone();
        s.l1_provider.enabled = self.l1.enabled;
        s.l1_provider.base_url = self.l1.endpoint.clone();
        s.l1_provider.model = self.l1.model.clone();
        s.l1_provider.timeout_ms = self.l1.timeout_ms;
        s.l1_provider.max_tokens = self.l1.max_tokens;
        s.l1_provider.temperature = self.l1.temperature;
        s
    }

    pub fn to_l1_config(&self) -> router::l1_client::L1Config {
        let api_key = self
            .l1
            .api_key_env
            .as_deref()
            .and_then(|var| env::var(var).ok())
            .filter(|v| !v.trim().is_empty())
            .or_else(|| {
                self.l1
                    .api_key_file
                    .as_deref()
                    .and_then(|p| fs::read_to_string(p).ok())
                    .map(|s| s.trim().to_owned())
                    .filter(|v| !v.is_empty())
            });
        router::l1_client::L1Config {
            endpoint: self.l1.endpoint.clone(),
            model: self.l1.model.clone(),
            max_tokens: self.l1.max_tokens,
            temperature: self.l1.temperature,
            timeout: std::time::Duration::from_millis(self.l1.timeout_ms),
            api_key,
            system_prompt: Some(
                "You are ASTRA 2.0's local Linux telemetry assistant. Answer the user's question directly and concisely (1-3 short sentences) in the same language as the user's question, using ONLY the supplied telemetry, thresholds, top processes, Paradox status, and recent events. When Guard is yellow or red, explicitly state which metric crossed its threshold (VRAM, RAM, or CPU). Never invent PIDs, processes, or metrics, and never claim to have executed any action."
                    .to_owned(),
            ),
        }
    }
}

pub fn is_valid_target(host: &str) -> bool {
    let trimmed = host.trim();
    if trimmed.is_empty() || trimmed.len() > 253 {
        return false;
    }
    let mut chars = trimmed.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_alphanumeric() {
        return false;
    }
    chars.all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | ':' | '-'))
}
