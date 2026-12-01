# ASTRA 2.0

Unified desktop governance architecture for Omarchy combining:

1. **SEED-SAC (`daemon/crates/sentinel`, `memory`, `dlp`, `router`, `l0`)** — Rust hardware sentinel, `pidfd` identity-bound process guard (`SIGSTOP` / `SIGCONT` / `SIGTERM`), SQLite WAL event log, DLP redaction, and local L1 client.
2. **JFP Paradox (`daemon/crates/paradox-core`)** — Rust network Governor + Supervisor (`evaluate`, `recommend`, both `approve_action` gates, `latency_trend`, and SHA-256 tamper-evident proof chain).
3. **`astrad` (`daemon/crates/astrad`)** — Single background daemon streaming 1 Hz NDJSON snapshots and accepting two-step confirmed actions over `$XDG_RUNTIME_DIR/astra.sock` (`0600`).
4. **`ui/`** — ASTRA Qt Quick glass frontend (connected to `astra.sock` in Stage 2).

## Safety defaults

- `guard.auto_freeze = false` by default (observe-only / manual Freeze).
- Manual `freeze`, `thaw`, and `kill` require two-step confirmation (`request_action` → `confirm_action`, 30 s TTL, kernel identity binding).
- `Thaw-on-Exit` resumes all processes frozen by `astrad` on clean exit (`SIGINT`/`SIGTERM`).
- Network governance runs strictly in `dry_run = true`.

## Build & Test (Stage 1 — `astrad`)

```bash
cd daemon
cargo test -p astrad -p jfp-paradox-core -p sentinel -p memory -p dlp
cargo build --release -p astrad
```

## Run & Inspect

```bash
# Start daemon in foreground (safe observe mode)
./daemon/target/release/astrad

# Query live snapshot from another terminal
./daemon/target/release/astrad --status

# Verify SHA-256 proof chain integrity
./daemon/target/release/astrad --verify-chain
```
