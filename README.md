# ASTRA 2.0

![ASTRA 2.0 connected to astrad](docs/screenshot.png)

Unified desktop governance console for Omarchy combining:

1. **SEED-SAC (`daemon/crates/sentinel`, `memory`, `dlp`, `router`, `l0`)** — Rust hardware sentinel, `pidfd` identity-bound process guard (`SIGSTOP` / `SIGCONT` / `SIGTERM`), SQLite WAL event log, DLP redaction, and local L1 client.
2. **JFP Paradox (`daemon/crates/paradox-core`)** — Rust network Governor + Supervisor (`evaluate`, `recommend`, both `approve_action` gates, `latency_trend`, TCP latency, and SHA-256 tamper-evident proof chain).
3. **`astrad` (`daemon/crates/astrad`)** — Single background daemon streaming 1 Hz NDJSON snapshots and accepting two-step confirmed actions over `$XDG_RUNTIME_DIR/astra.sock` (`0600`).
4. **`astra2` (`ui/`)** — Thin Qt Quick glass frontend connected to `astra.sock` over `QLocalSocket` with live SEED-SAC Guard controls, JFP Paradox panel with one-click SHA-256 chain verification, live Omarchy theme watcher, and EN/PL i18n.

## Safety defaults

- `guard.auto_freeze = false` by default (observe-only / manual Freeze).
- Manual `freeze`, `thaw`, and `kill` require two-step confirmation (`request_action` → `confirm_action`, 30 s TTL, kernel identity binding).
- `Thaw-on-Exit` resumes all processes frozen by `astrad` on clean exit (`SIGINT`/`SIGTERM`).
- Network governance runs strictly in `dry_run = true`.

## Build & Test

### 1. Rust daemon (`astrad`)
```bash
cd daemon
cargo test -p astrad -p jfp-paradox-core -p sentinel -p memory -p dlp -p router
cargo build --release -p astrad
```

### 2. Qt Quick UI (`astra2`)
```bash
cd ui
sh bin/build
sh bin/test
```

## Run

```bash
# Terminal 1: start daemon (safe observe mode: auto_freeze=false)
./daemon/target/release/astrad

# Terminal 2: launch ASTRA 2.0 console
./ui/build/astra2
```

CLI diagnostics:
```bash
./daemon/target/release/astrad --status
./daemon/target/release/astrad --verify-chain
```
