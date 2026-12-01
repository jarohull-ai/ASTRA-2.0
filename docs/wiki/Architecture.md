# Architecture

ASTRA 2.0 separates **24/7 background governance** from **on-demand desktop visualization**.

## Why Two Layers?

1. **Zero duplicated logic:** Both SEED-SAC and JFP Paradox already have well-tested Rust cores. Composing them inside one Rust Cargo workspace (`daemon/`) preserves all safety invariants (`pidfd`, hysteresis, `approve_action()` gates, DLP, SQLite WAL) without porting them to C++.
2. **Continuous protection:** Resource protection and SHA-256 network proof logging keep running in `astrad` even when the `astra2` window is closed.
3. **Thin, responsive UI:** `astra2` connects via Qt's built-in `QLocalSocket` (`QtNetwork`) and renders live snapshots without polling `/proc`, `/sys`, or spawning `ping` from the GUI process.

## Workspace Layout

```text
ASTRA-2.0/
├── config/astrad.example.toml     # Canonical daemon config template
├── systemd/astrad.service         # systemd --user service unit
├── daemon/
│   ├── Cargo.toml                 # Unified Rust workspace
│   └── crates/
│       ├── astrad/                # Unified daemon binary, NDJSON socket server, CLI
│       ├── sentinel/              # SEED-SAC sampler, policy hysteresis, pidfd guard
│       ├── memory/                # Dedicated SQLite WAL event writer thread
│       ├── dlp/                   # Two-phase secret redaction before L1 calls
│       ├── router/                # Local OpenAI-compatible L1 client & command grammar
│       ├── l0/                    # Local intent triage backend
│       └── paradox-core/          # JFP Paradox Governor, Supervisor & SHA-256 ProofLogger
└── ui/
    ├── astramon.pro               # qmake6 project (TARGET = astra2)
    ├── src/
    │   ├── main.cpp               # App bootstrap, QML engine, offscreen screenshot mode
    │   ├── daemonclient.{h,cpp}   # QLocalSocket client, theme watcher, i18n formatting
    │   ├── translator.{h,cpp}     # Live Omarchy language watcher + CLDR plural rules
    │   ├── Main.qml               # Glass dashboard shell & keyboard shortcuts
    │   ├── TelemetryTile.qml      # Per-metric glass card & 90 s sparkline
    │   ├── GuardPanel.qml         # SEED-SAC Guard state, Auto-Freeze toggle & 2-step actions
    │   ├── ParadoxPanel.qml       # JFP Paradox metrics, approval status & SHA-256 verify badge
    │   └── CopilotDrawer.qml      # Slide-over L1 Copilot (DLP) & SQLite WAL event viewer
    └── tests/tests.cpp            # Qt Test offscreen suite (layout, i18n, QLocalServer, QML)
```

## Threading Model in `astrad`

- **Main telemetry thread (1 Hz):** Samples CPU/RAM/VRAM (`sentinel::Sampler`), filters threads so only real Linux processes appear (`thread_kind().is_none()`), reads GPU busy %, CPU thermals, physical disk I/O, and network throughput, evaluates SEED-SAC policy & guard, and broadcasts NDJSON snapshots to subscribed clients.
- **Paradox probe thread (5 s):** Runs bounded ICMP `ping` (`-w 4`) and TCP connect timing (`1.5 s` timeout), checks local interfaces & `/proc/net/route`, runs `GovernorConstitution` + `Supervisor` + both `approve_action()` gates, and appends state changes / armed actions to `paradox_proof.jsonl` using O(1) tail loading on startup.
- **Socket accept & per-client threads:** Listens on `$XDG_RUNTIME_DIR/astra.sock` (`0600`). Long-running commands such as `ask_l1` run on the client's worker thread without blocking 1 Hz snapshot delivery or Paradox probes.
- **SQLite writer thread (`memory-writer`):** Dedicated WAL writer queue from `crates/memory`; never blocks telemetry or socket I/O.
