<div align="center">

<img src="ui/pkgbuild/astramon.svg" width="84" alt="ASTRA 2.0 logo" />

# ASTRA 2.0

**Native Linux telemetry dashboard, workload guard & network governance console.**

[![CI](https://github.com/jarohull-ai/ASTRA-2.0/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/jarohull-ai/ASTRA-2.0/actions/workflows/ci.yml)
[![Release](https://img.shields.io/github/v/release/jarohull-ai/ASTRA-2.0?color=4fc3ff)](https://github.com/jarohull-ai/ASTRA-2.0/releases/latest)
[![License: MIT](https://img.shields.io/badge/license-MIT-31f7a5.svg)](LICENSE)
[![Rust](https://img.shields.io/badge/daemon-Rust%202021-orange.svg?logo=rust&logoColor=white)](daemon/Cargo.toml)
[![Qt 6](https://img.shields.io/badge/UI-Qt%206%20Quick-41CD52.svg?logo=qt&logoColor=white)](ui/astramon.pro)
[![Platform: Linux](https://img.shields.io/badge/platform-Linux%20%2F%20Omarchy-333333.svg?logo=linux&logoColor=white)](https://github.com/jarohull-ai/ASTRA-2.0/wiki)
[![Wiki](https://img.shields.io/badge/docs-GitHub%20Wiki-4fc3ff.svg)](https://github.com/jarohull-ai/ASTRA-2.0/wiki)

[Live Demo](#live-demo) · [Features](#features) · [Quick Install](#quick-install-prebuilt-release) · [Build from Source](#build-from-source) · [Roadmap](#roadmap) · [Contributing](#contributing--community) · [Wiki](https://github.com/jarohull-ai/ASTRA-2.0/wiki)

</div>

---

![ASTRA 2.0 live glass console](docs/screenshot.png)

**ASTRA 2.0** unifies three projects into one clean two-layer desktop governance system for Linux & Omarchy:

1. **[ASTRA](https://github.com/jarohull-ai/ASTRA)** — native Qt Quick glass dashboard with live Omarchy accent, customizable tiles, and EN/PL localization.
2. **[SEED-SAC](https://github.com/jarohull-ai/SEED-SAC)** — Rust hardware sentinel, `pidfd` identity-bound process guard (`SIGSTOP`/`SIGCONT`/`SIGTERM`), SQLite WAL event log, DLP sanitizer, and local L1 LLM integration.
3. **[JFP Paradox](https://github.com/jarohull-ai/jfp-paradox)** — Rust network governance engine (`GovernorConstitution` + `Supervisor` + both `approve_action()` gates) with a tamper-evident SHA-256 proof chain.

Instead of rewriting Rust safety engines into C++ or running three separate GUIs, ASTRA 2.0 runs **one background Rust daemon (`astrad`)** 24/7 and connects the **Qt Quick console (`astra2`)** over a user-only Unix socket (`$XDG_RUNTIME_DIR/astra.sock`, `0600`).

---

## Live Demo

Real Qt Quick dashboard tour: live 1 Hz telemetry, SEED-SAC Guard transitioning `GREEN → YELLOW` under VRAM pressure, inline tile Edit Mode (`E`), and the slide-over **L1 Copilot** drawer (`C`) querying a local model through the DLP sanitizer.

![ASTRA 2.0 interactive demo](docs/demo.gif)

---

## Features

| Subsystem | Capabilities |
| --- | --- |
| **System Telemetry** | CPU %, RAM, AMD GPU busy % + live **VRAM** (`sysfs`), CPU thermals (`k10temp` / `coretemp` / `zenpower`), root volume + physical **Disk I/O** (`/proc/diskstats`), and network throughput at 1 Hz. |
| **SEED-SAC Guard** | Hysteresis-backed **Green / Yellow / Red** pressure states, live top-process RAM & Δ MiB/s table, immutable immune list, **`Auto-Freeze` toggle** (off by default), two-step 30 s confirmation (`pidfd`), and **Thaw-on-Exit**. |
| **JFP Paradox** | ICMP latency, **TCP connect latency**, packet loss, jitter, link utilization, latency trend, dual Governor/Supervisor `approve_action()` gates, dry-run recommendations, and **one-click SHA-256 proof-chain verification**. |
| **L1 Copilot & Log** | Slide-over drawer (`C` / `L1`) with quick diagnostic chips, local OpenAI-compatible LLM support (e.g. `llama-server` / Gemma 4 / Ollama via `api_key_file` or `api_key_env`), mandatory **DLP redaction**, and live **SQLite WAL** event viewer. |
| **Omarchy Glass UI** | Live `~/.local/state/omarchy/current/theme/colors.toml` watcher, Ice/Amber palettes, adjustable glass density, tile reordering, and instant EN/PL switching (even while paused). |

---

## Architecture

```mermaid
flowchart LR
  subgraph Daemon["astrad (Rust · systemd --user · 24/7)"]
    S["SEED-SAC Sentinel & Guard\n(pidfd · SIGSTOP · Thaw-on-Exit)"]
    P["JFP Paradox Core\n(Governor · Supervisor · SHA-256)"]
    M["Memory (SQLite WAL)\n& DLP Filter → Local L1"]
  end

  Sock["$XDG_RUNTIME_DIR/astra.sock\n(NDJSON · mode 0600)"]

  subgraph UI["astra2 (Qt 6 Quick · QLocalSocket)"]
    T["6 Glass Telemetry Tiles"]
    G["SEED-SAC Guard Panel"]
    N["JFP Paradox Strip"]
    C["Slide-over L1 Copilot & Events"]
  end

  Daemon <--> Sock <--> UI
```

See the [Architecture](https://github.com/jarohull-ai/ASTRA-2.0/wiki/Architecture) and [Socket Protocol](https://github.com/jarohull-ai/ASTRA-2.0/wiki/Socket-Protocol) wiki pages for the full crate layout and JSON wire contract.

---

## Safety Model

- **Observe-first default:** `guard.auto_freeze = false` out of the box — RED pressure highlights the suggested target without sending `SIGSTOP` automatically until you flip the switch.
- **Two-step identity-bound confirmation:** Manual `Freeze`, `Thaw`, and `Kill` require `request_action` → `confirm_action` within 30 s, verified against live kernel `(pid, name, start_time)` and delivered via `pidfd`.
- **Immune protection & Thaw-on-Exit:** System-critical processes (`systemd`, `hyprland`, `pipewire`, `quickshell`, `astrad`, etc.) cannot be frozen or killed. All processes frozen by `astrad` receive `SIGCONT` on daemon exit.
- **Dry-run network governance:** JFP Paradox evaluates, gates, and proof-logs recommendations without mutating routing or `tc` rules.
- **DLP before L1:** Every Copilot prompt passes through `crates/dlp` to redact SSH private keys, tokens, passwords, and sensitive paths before reaching the local model, logging redactions to SQLite WAL.

Read more on the [Safety](https://github.com/jarohull-ai/ASTRA-2.0/wiki/Safety) wiki page.

---

## Quick Install (Prebuilt Release)

Prebuilt `x86_64` Linux binaries (`astrad` + `astra2`) are published on the [GitHub Releases](https://github.com/jarohull-ai/ASTRA-2.0/releases/latest) page.

### Supported Systems

| Distribution | Status | Runtime packages |
| --- | --- | --- |
| **Arch Linux / Omarchy** (`x86_64`) | Tested & prebuilt release target | `qt6-base qt6-declarative qt6-wayland qt6-svg iputils` |
| **Ubuntu 24.04 LTS** (`x86_64`) | CI-verified build & tests | `qt6-base-dev qt6-declarative-dev qml6-module-qtquick*` |
| **Other Linux (kernel 5.4+)** | Build from source | Rust toolchain + Qt 6 Quick + `pidfd` kernel support |

### Install from Release Tarball (Arch / Omarchy)

```bash
# 1. Install Qt 6 runtime dependencies
sudo pacman -S --needed qt6-base qt6-declarative qt6-wayland qt6-svg iputils

# 2. Download the latest release tarball and verify checksum
curl -LO https://github.com/jarohull-ai/ASTRA-2.0/releases/download/v2.0.0/astra-2.0.0-linux-x86_64.tar.gz
curl -LO https://github.com/jarohull-ai/ASTRA-2.0/releases/download/v2.0.0/SHA256SUMS
sha256sum -c SHA256SUMS

# 3. Extract and install to ~/.local/bin
tar -xzf astra-2.0.0-linux-x86_64.tar.gz
cd astra-2.0.0-linux-x86_64
install -Dm755 bin/astrad ~/.local/bin/astrad
install -Dm755 bin/astra2 ~/.local/bin/astra2
install -Dm644 config/astrad.example.toml ~/.config/astra2/astrad.toml

# Optional: enable background daemon via systemd --user
install -Dm644 systemd/astrad.service ~/.config/systemd/user/astrad.service
systemctl --user daemon-reload && systemctl --user enable --now astrad.service

# Launch the glass console
~/.local/bin/astra2
```

Prefer an Arch package? A ready-to-build `PKGBUILD` is provided in [`ui/pkgbuild/PKGBUILD`](ui/pkgbuild/PKGBUILD) (`cd ui/pkgbuild && makepkg -si`).

---

## Build from Source

### Dependencies (Arch / Omarchy)
```bash
sudo pacman -S rust base-devel qt6-base qt6-declarative qt6-wayland qt6-svg iputils
```

### 1. Build & test the Rust daemon (`astrad`)
```bash
cd daemon
cargo test -p astrad -p jfp-paradox-core -p sentinel -p memory -p dlp -p router
cargo build --release -p astrad
```

**NVIDIA VRAM:** the default build reads VRAM from DRM sysfs, which on hybrid laptops (AMD iGPU + NVIDIA dGPU) can select the iGPU. To read the NVIDIA card via NVML, build with the `nvidia` feature:
```bash
cargo build --release -p astrad --features nvidia
```

### 2. Build & test the Qt Quick console (`astra2`)
```bash
cd ui
sh bin/build
sh bin/test
```

### 3. Configure & run
```bash
# Optional: customize settings (L1 endpoint/model, thresholds, Paradox target)
mkdir -p ~/.config/astra2
cp config/astrad.example.toml ~/.config/astra2/astrad.toml

# Terminal 1: start daemon (safe observe mode)
./daemon/target/release/astrad

# Terminal 2: launch glass console
./ui/build/astra2
```

### CLI diagnostics
```bash
./daemon/target/release/astrad --status
./daemon/target/release/astrad --verify-chain
```

A ready-to-use `systemd --user` unit is included in [`systemd/astrad.service`](systemd/astrad.service). See [Configuration](https://github.com/jarohull-ai/ASTRA-2.0/wiki/Configuration) and [L1 Copilot](https://github.com/jarohull-ai/ASTRA-2.0/wiki/L1-Copilot) in the Wiki for `llama-server` / Ollama setup.

---

## Keyboard Shortcuts

| Key | Action |
| --- | --- |
| `E` | Toggle layout edit mode (reorder / remove tiles) |
| `C` | Open / close slide-over **L1 Copilot & SQLite Events** drawer |
| `Space` | Pause / resume UI updates (`astrad` continues running in background) |
| `Esc` | Close open drawers / help popup or exit edit mode |
| `?` | Show keyboard shortcuts |
| `Q` | Quit UI (disabled while typing or inside drawers) |

---

## Roadmap

- **v2.0 (Current):** Unified `astrad` + `astra2`, live 1 Hz telemetry (CPU/RAM/AMD GPU+VRAM/Thermals/Disk/Net), observe-first SEED-SAC Guard (`pidfd`), JFP Paradox dry-run governance + SHA-256 proof chain, slide-over L1 Copilot + DLP + SQLite WAL log.
- **v2.1:** NVIDIA (`NVML`) and Intel Xe GPU/VRAM telemetry backends, configurable Guard per-process policy rules, and AUR package publication.
- **v2.2:** Historical telemetry sparklines from SQLite WAL, exportable Paradox audit bundles, and optional desktop notifications on `RED` pressure events.

---

## Contributing & Community

Contributions, bug reports, and ideas are welcome!

- Read [CONTRIBUTING.md](CONTRIBUTING.md) for local build/test commands, code guidelines, and safety invariants.
- Pick up a starter task under [`good first issue`](https://github.com/jarohull-ai/ASTRA-2.0/labels/good%20first%20issue) or open an [Issue](https://github.com/jarohull-ai/ASTRA-2.0/issues).
- Ask questions, share screenshots, or propose features in [GitHub Discussions](https://github.com/jarohull-ai/ASTRA-2.0/discussions).

---

## Documentation & Rollback Tags

- **GitHub Wiki:** [Home](https://github.com/jarohull-ai/ASTRA-2.0/wiki) · [Architecture](https://github.com/jarohull-ai/ASTRA-2.0/wiki/Architecture) · [Socket Protocol](https://github.com/jarohull-ai/ASTRA-2.0/wiki/Socket-Protocol) · [Configuration](https://github.com/jarohull-ai/ASTRA-2.0/wiki/Configuration) · [Safety](https://github.com/jarohull-ai/ASTRA-2.0/wiki/Safety) · [L1 Copilot](https://github.com/jarohull-ai/ASTRA-2.0/wiki/L1-Copilot)
- **Clean Stage 2 rollback tag:** `v2.0.0-stage2` (core dashboard + Guard + Paradox without the L1 Copilot drawer)

## License

Released under the [MIT License](LICENSE).
