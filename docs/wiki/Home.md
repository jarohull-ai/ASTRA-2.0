# ASTRA 2.0 Documentation

Welcome to the **ASTRA 2.0** Wiki.

ASTRA 2.0 is a native Linux desktop telemetry dashboard, workload guard, and network governance console designed for **Omarchy / Hyprland**. It combines:

- **ASTRA Qt 6 Quick Glass UI (`ui/`)** — low-overhead desktop console with live Omarchy theming, customizable tiles, EN/PL localization, and slide-over L1 Copilot drawer.
- **SEED-SAC (`daemon/crates/sentinel`, `memory`, `dlp`, `router`, `l0`)** — Rust OOM/VRAM pressure guard using `pidfd` identity-bound signaling (`SIGSTOP` / `SIGCONT` / `SIGTERM`), SQLite WAL event logging, and DLP redaction.
- **JFP Paradox (`daemon/crates/paradox-core`)** — Rust network Governor + Supervisor (`evaluate`, `recommend`, both `approve_action()` gates, `latency_trend`, TCP latency) with a SHA-256 tamper-evident proof chain.

## Quick Navigation

| Page | Contents |
| --- | --- |
| **[Architecture](Architecture)** | Two-layer daemon + UI design, Rust crate map, threading model, and IPC boundary. |
| **[Socket Protocol](Socket-Protocol)** | Complete NDJSON schema for `$XDG_RUNTIME_DIR/astra.sock` and all supported RPC commands. |
| **[Configuration](Configuration)** | Full `astrad.toml` reference, thresholds, `systemd --user` setup, and CLI flags. |
| **[Safety Model](Safety)** | Observe-first defaults, two-step confirmation, `pidfd` binding, immune list, Thaw-on-Exit, and proof verification. |
| **[L1 Copilot & DLP](L1-Copilot)** | Connecting local `llama-server` / Gemma 4 / Ollama, `api_key_file`, DLP redaction rules, and SQLite WAL events. |

## Release & Rollback Strategy

- **`main`** tracks the current integrated ASTRA 2.0 release.
- **`v2.0.0-stage2`** is preserved as a clean rollback tag for the core dashboard (Telemetry + SEED-SAC Guard + Rust Paradox) without the slide-over L1 Copilot drawer.
