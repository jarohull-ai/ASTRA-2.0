//! SEED-SAC Guard controller for `astrad`.
//!
//! Safety posture:
//! - `auto_freeze` defaults to `false` (observe-only / manual Freeze).
//! - Manual Freeze / Thaw / Kill requires two-step confirmation bound to
//!   kernel process identity `(pid, name, start_time)` with 30 s expiry.
//! - Immune processes are never frozen or terminated.
//! - `thaw_all()` runs automatically on clean shutdown (Thaw-on-Exit).

use std::collections::HashMap;
use std::time::{Duration, Instant};

use chrono::Utc;
use memory::{EventRecorder, EventType, SystemEvent};
use sentinel::guard::{self, GuardAction};
use sentinel::policy;
use sentinel::{ProcessDelta, ProcessIdentity, SystemSnapshot, SystemState};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ActionKind {
    Freeze,
    Thaw,
    Kill,
}

impl ActionKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Freeze => "freeze",
            Self::Thaw => "thaw",
            Self::Kill => "kill",
        }
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct TopProcess {
    pub pid: u32,
    pub name: String,
    pub start_time: u64,
    pub rss_mb: f64,
    pub delta_mb_s: f64,
    pub cpu_pct: f32,
    pub immune: bool,
    pub frozen: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct FrozenEntry {
    pub pid: u32,
    pub name: String,
    pub start_time: u64,
    pub frozen_at: String,
}

#[derive(Debug, Clone, Serialize)]
pub struct PendingConfirmationView {
    pub confirm_id: String,
    pub kind: ActionKind,
    pub pid: u32,
    pub name: String,
    pub expires_in_secs: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct SuggestedAction {
    pub kind: ActionKind,
    pub pid: u32,
    pub name: String,
    pub rss_mb: f64,
    pub delta_mb_s: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct GuardSnapshot {
    pub state: String,
    pub auto_freeze: bool,
    pub frozen: Vec<FrozenEntry>,
    pub pending: Vec<PendingConfirmationView>,
    pub suggested: Option<SuggestedAction>,
    pub top_processes: Vec<TopProcess>,
}

struct PendingConfirmation {
    confirm_id: String,
    kind: ActionKind,
    identity: ProcessIdentity,
    expires_at: Instant,
}

struct FrozenRecord {
    identity: ProcessIdentity,
    frozen_at: String,
}

pub struct GuardEngine {
    sentinel_cfg: sentinel::Config,
    auto_freeze: bool,
    confirm_ttl: Duration,
    state: SystemState,
    frozen: HashMap<u32, FrozenRecord>,
    pending: HashMap<String, PendingConfirmation>,
    next_confirm_seq: u64,
    recorder: Option<EventRecorder>,
    last_suggested: Option<SuggestedAction>,
    last_top: Vec<TopProcess>,
}

impl GuardEngine {
    pub fn new(
        sentinel_cfg: sentinel::Config,
        auto_freeze: bool,
        confirm_ttl_secs: u64,
        recorder: Option<EventRecorder>,
    ) -> Self {
        Self {
            sentinel_cfg,
            auto_freeze,
            confirm_ttl: Duration::from_secs(confirm_ttl_secs.clamp(5, 120)),
            state: SystemState::Green,
            frozen: HashMap::new(),
            pending: HashMap::new(),
            next_confirm_seq: 1,
            recorder,
            last_suggested: None,
            last_top: Vec::new(),
        }
    }

    pub fn set_auto_freeze(&mut self, enabled: bool) {
        self.auto_freeze = enabled;
    }

    /// Evaluate the latest snapshot + process deltas with SEED-SAC policy & guard.
    pub fn evaluate(&mut self, snap: &SystemSnapshot, deltas: &[ProcessDelta]) -> GuardSnapshot {
        self.prune_expired();

        let prev_state = self.state;
        let next_state = policy::evaluate_with_previous(snap, &self.sentinel_cfg, prev_state);
        self.state = next_state;

        // Drop frozen entries whose PID disappeared or was recycled.
        self.frozen.retain(|pid, rec| {
            snap.processes
                .iter()
                .any(|p| p.pid == *pid && p.start_time == rec.identity.start_time)
        });

        if next_state != prev_state {
            match next_state {
                SystemState::Yellow => self.record_event(EventType::YellowEnter, None, None, snap, None),
                SystemState::Red => self.record_event(EventType::RedEnter, None, None, snap, None),
                SystemState::Green => {}
            }
        }

        // Compute suggested mitigation using SEED-SAC's exact guard logic.
        let actions = guard::mitigate(next_state, deltas, &self.sentinel_cfg);
        self.last_suggested = None;

        for action in actions {
            if let GuardAction::Freeze { pid } = action {
                if self.frozen.contains_key(&pid) {
                    continue;
                }
                if let Some(delta) = deltas.iter().find(|d| d.pid == pid) {
                    self.last_suggested = Some(SuggestedAction {
                        kind: ActionKind::Freeze,
                        pid: delta.pid,
                        name: delta.name.clone(),
                        rss_mb: round1(delta.rss_bytes as f64 / 1_048_576.0),
                        delta_mb_s: round1(delta.delta_bytes_per_sec as f64 / 1_048_576.0),
                    });

                    // Only freeze automatically when the operator explicitly enables auto_freeze.
                    if self.auto_freeze {
                        let identity = ProcessIdentity {
                            pid: delta.pid,
                            name: delta.name.clone(),
                            start_time: delta.start_time,
                        };
                        if guard::execute_for(&action, &identity, &self.sentinel_cfg).is_ok() {
                            self.frozen.insert(
                                pid,
                                FrozenRecord {
                                    identity: identity.clone(),
                                    frozen_at: Utc::now().to_rfc3339(),
                                },
                            );
                            self.record_event(
                                EventType::SigstopSent,
                                Some(pid),
                                Some(identity.name),
                                snap,
                                Some("auto_freeze on RED state".to_owned()),
                            );
                        }
                    }
                }
            }
        }

        // Build top-8 process summary sorted by RSS (or positive spike).
        let cpu_by_pid: HashMap<u32, f32> = snap
            .processes
            .iter()
            .map(|p| (p.pid, p.cpu_pct))
            .collect();

        let mut ranked: Vec<TopProcess> = deltas
            .iter()
            .map(|d| TopProcess {
                pid: d.pid,
                name: d.name.clone(),
                start_time: d.start_time,
                rss_mb: round1(d.rss_bytes as f64 / 1_048_576.0),
                delta_mb_s: round1(d.delta_bytes_per_sec as f64 / 1_048_576.0),
                cpu_pct: round1_f32(*cpu_by_pid.get(&d.pid).unwrap_or(&0.0)),
                immune: policy::is_immune(&d.name, &self.sentinel_cfg),
                frozen: self.frozen.contains_key(&d.pid),
            })
            .collect();

        ranked.sort_by(|a, b| {
            b.rss_mb
                .partial_cmp(&a.rss_mb)
                .unwrap_or(std::cmp::Ordering::Equal)
                .then_with(|| a.pid.cmp(&b.pid))
        });
        ranked.truncate(8);
        self.last_top = ranked;

        self.snapshot()
    }

    pub fn snapshot(&self) -> GuardSnapshot {
        let now = Instant::now();
        let mut frozen: Vec<FrozenEntry> = self
            .frozen
            .values()
            .map(|r| FrozenEntry {
                pid: r.identity.pid,
                name: r.identity.name.clone(),
                start_time: r.identity.start_time,
                frozen_at: r.frozen_at.clone(),
            })
            .collect();
        frozen.sort_by_key(|f| f.pid);

        let mut pending: Vec<PendingConfirmationView> = self
            .pending
            .values()
            .filter(|p| p.expires_at > now)
            .map(|p| PendingConfirmationView {
                confirm_id: p.confirm_id.clone(),
                kind: p.kind,
                pid: p.identity.pid,
                name: p.identity.name.clone(),
                expires_in_secs: p.expires_at.saturating_duration_since(now).as_secs(),
            })
            .collect();
        pending.sort_by(|a, b| a.confirm_id.cmp(&b.confirm_id));

        GuardSnapshot {
            state: match self.state {
                SystemState::Green => "green",
                SystemState::Yellow => "yellow",
                SystemState::Red => "red",
            }
            .to_owned(),
            auto_freeze: self.auto_freeze,
            frozen,
            pending,
            suggested: self.last_suggested.clone(),
            top_processes: self.last_top.clone(),
        }
    }

    /// Step 1 of two-step confirmation: bind to live kernel process identity.
    pub fn request_action(
        &mut self,
        kind: ActionKind,
        pid: u32,
    ) -> Result<PendingConfirmationView, String> {
        self.prune_expired();
        let identity = guard::current_identity(pid)?;

        if matches!(kind, ActionKind::Freeze | ActionKind::Kill)
            && policy::is_immune(&identity.name, &self.sentinel_cfg)
        {
            return Err(format!("refusing to {} immune process '{}'", kind.as_str(), identity.name));
        }
        if matches!(kind, ActionKind::Freeze | ActionKind::Kill) && pid == std::process::id() {
            return Err("refusing to target astrad itself".to_owned());
        }

        let seq = self.next_confirm_seq;
        self.next_confirm_seq += 1;
        let confirm_id = format!("act-{seq}-{pid}");
        let expires_at = Instant::now() + self.confirm_ttl;

        let view = PendingConfirmationView {
            confirm_id: confirm_id.clone(),
            kind,
            pid: identity.pid,
            name: identity.name.clone(),
            expires_in_secs: self.confirm_ttl.as_secs(),
        };

        self.pending.insert(
            confirm_id.clone(),
            PendingConfirmation {
                confirm_id,
                kind,
                identity,
                expires_at,
            },
        );
        Ok(view)
    }

    /// Step 2 of two-step confirmation: verify expiry + kernel identity, then execute via pidfd.
    pub fn confirm_action(
        &mut self,
        confirm_id: &str,
        latest_snap: Option<&SystemSnapshot>,
    ) -> Result<String, String> {
        self.prune_expired();
        let Some(pending) = self.pending.remove(confirm_id) else {
            return Err("confirmation token not found or expired".to_owned());
        };
        if Instant::now() > pending.expires_at {
            return Err("confirmation token expired".to_owned());
        }

        let guard_action = match pending.kind {
            ActionKind::Freeze => GuardAction::Freeze {
                pid: pending.identity.pid,
            },
            ActionKind::Thaw => GuardAction::Thaw {
                pid: pending.identity.pid,
            },
            ActionKind::Kill => GuardAction::Kill {
                pid: pending.identity.pid,
            },
        };

        guard::execute_for(&guard_action, &pending.identity, &self.sentinel_cfg)?;

        match pending.kind {
            ActionKind::Freeze => {
                self.frozen.insert(
                    pending.identity.pid,
                    FrozenRecord {
                        identity: pending.identity.clone(),
                        frozen_at: Utc::now().to_rfc3339(),
                    },
                );
                if let Some(s) = latest_snap {
                    self.record_event(
                        EventType::SigstopSent,
                        Some(pending.identity.pid),
                        Some(pending.identity.name.clone()),
                        s,
                        Some("manual freeze confirmed".to_owned()),
                    );
                }
            }
            ActionKind::Thaw => {
                self.frozen.remove(&pending.identity.pid);
                if let Some(s) = latest_snap {
                    self.record_event(
                        EventType::SigcontSent,
                        Some(pending.identity.pid),
                        Some(pending.identity.name.clone()),
                        s,
                        Some("manual thaw confirmed".to_owned()),
                    );
                }
            }
            ActionKind::Kill => {
                self.frozen.remove(&pending.identity.pid);
                if let Some(s) = latest_snap {
                    self.record_event(
                        EventType::Terminated,
                        Some(pending.identity.pid),
                        Some(pending.identity.name.clone()),
                        s,
                        Some("manual kill confirmed".to_owned()),
                    );
                }
            }
        }

        Ok(format!(
            "{} executed on {} (pid {})",
            pending.kind.as_str(),
            pending.identity.name,
            pending.identity.pid
        ))
    }

    pub fn cancel_action(&mut self, confirm_id: &str) -> bool {
        self.pending.remove(confirm_id).is_some()
    }

    /// Resume every process frozen by `astrad` (Thaw-on-Exit safety guarantee).
    pub fn thaw_all(&mut self, reason: &str) -> usize {
        let entries: Vec<FrozenRecord> = self.frozen.drain().map(|(_, v)| v).collect();
        let mut thawed = 0usize;
        for rec in entries {
            let action = GuardAction::Thaw {
                pid: rec.identity.pid,
            };
            if guard::execute_for(&action, &rec.identity, &self.sentinel_cfg).is_ok() {
                thawed += 1;
                if let Some(recorder) = &self.recorder {
                    let _ = recorder.record(SystemEvent {
                        timestamp: Utc::now().timestamp_millis(),
                        event_type: EventType::SigcontSent,
                        target_pid: Some(rec.identity.pid),
                        process_name: Some(rec.identity.name),
                        ram_usage_mb: None,
                        cpu_usage_pct: None,
                        vram_usage_mb: None,
                        details: Some(reason.to_owned()),
                    });
                }
            }
        }
        thawed
    }

    fn prune_expired(&mut self) {
        let now = Instant::now();
        self.pending.retain(|_, p| p.expires_at > now);
    }

    fn record_event(
        &self,
        event_type: EventType,
        pid: Option<u32>,
        name: Option<String>,
        snap: &SystemSnapshot,
        details: Option<String>,
    ) {
        let Some(recorder) = &self.recorder else {
            return;
        };
        let _ = recorder.record(SystemEvent {
            timestamp: Utc::now().timestamp_millis(),
            event_type,
            target_pid: pid,
            process_name: name,
            ram_usage_mb: Some(snap.ram_used_bytes as f64 / 1_048_576.0),
            cpu_usage_pct: Some(f64::from(snap.cpu_usage_pct)),
            vram_usage_mb: snap.vram_used_bytes.map(|b| b as f64 / 1_048_576.0),
            details,
        });
    }
}

fn round1(v: f64) -> f64 {
    (v * 10.0).round() / 10.0
}

fn round1_f32(v: f32) -> f32 {
    (v * 10.0).round() / 10.0
}
