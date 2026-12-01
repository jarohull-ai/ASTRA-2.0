# Contributing to ASTRA 2.0

Thank you for your interest in **ASTRA 2.0**! Bug reports, pull requests, translations, and architecture feedback are all welcome.

## Development Setup

### Prerequisites (Arch / Omarchy)
```bash
sudo pacman -S rust base-devel qt6-base qt6-declarative qt6-wayland qt6-svg iputils
```

### Prerequisites (Ubuntu 24.04)
```bash
sudo apt-get install -y build-essential qmake6 qt6-base-dev qt6-declarative-dev \
  qml6-module-qtqml-models qml6-module-qtqml-workerscript qml6-module-qtquick \
  qml6-module-qtquick-controls qml6-module-qtquick-layouts qml6-module-qtquick-templates \
  qml6-module-qtquick-window libgl1-mesa-dev
```

## Running Tests

Always run both the Rust and Qt offscreen test suites before opening a PR:

```bash
# Rust daemon & core crates
cd daemon
cargo test -p astrad -p jfp-paradox-core -p sentinel -p memory -p dlp -p router

# Qt 6 Quick UI
cd ../ui
sh bin/build
sh bin/test
```

## Guidelines

- **Keep safety defaults intact:** `guard.auto_freeze` must remain `false` by default, destructive process actions must require two-step `pidfd`-bound confirmation, and JFP Paradox remains dry-run unless explicitly designed otherwise.
- **No duplicated logic across Rust and C++:** System sampling, process signaling, network governance, DLP, and SQLite persistence belong in `daemon/`; `ui/` stays a thin Qt Quick client over `$XDG_RUNTIME_DIR/astra.sock`.
- **Translations:** UI strings live in `ui/src/i18n/<code>.json` (English source text → translation). Adding a language is a single JSON file registered in `ui/src/resources.qrc`.
- **Commits:** Keep commit messages short and imperative (e.g. `"Add NVIDIA NVML VRAM reader"`).

## Reporting Issues

Use GitHub Issues with the appropriate label (`guard`, `paradox`, `ui`, `copilot`) and include:
- Distro & kernel version (`uname -a`)
- Output of `astrad --status` (if relevant; redact any private hostnames/IPs)
- Steps to reproduce
