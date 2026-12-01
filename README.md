# ASTRA 2.0

![ASTRA 2.0 connected to astrad](docs/screenshot.png)

**ASTRA 2.0 is a native Linux system dashboard and governance console.** It brings the ASTRA glass UI together with a Rust daemon that combines SEED-SAC system protection and JFP Paradox network governance.

> ASTRA 2.0 is the daemon-backed successor to [ASTRA](https://github.com/jarohull-ai/ASTRA). It keeps the earlier project's Qt Quick glass dashboard, live Omarchy accent, configurable tiles, EN/PL interface, and Arch packaging while adding a single Rust service for telemetry, process guard, event history, and network governance.

## At a glance

- **System dashboard:** CPU, RAM, GPU utilization and VRAM when exposed by the driver, CPU temperature, root-disk capacity and I/O, and network throughput.
- **Customizable glass UI:** reorder and show/hide metric tiles, pause the display, choose Omarchy/Ice/Amber accents, and adjust glass density. Preferences persist between runs.
- **Omarchy integration:** follows the desktop accent and language in Automatic mode; English and Polish can also be selected directly.
- **SEED-SAC Guard:** reports resource pressure and suggested process mitigations. Manual Freeze, Thaw, and Kill actions use a request-and-confirm flow bound to the process identity.
- **JFP Paradox:** probes network health, latency, packet loss, jitter and available link utilization; displays Governor/Supervisor recommendations and a verifiable SHA-256 proof chain.
- **Local event history:** records guard events in a SQLite WAL database.
- **Native Linux components:** Rust daemon, Qt Quick frontend, Unix-domain socket with owner-only permissions, and an Arch `PKGBUILD`.

![ASTRA 2.0 connected to astrad](docs/screenshot.png)

## Architecture

```text
┌──────────────────────┐       local NDJSON socket       ┌────────────────────────┐
│ Qt Quick glass UI    │ ◄──────────────────────────────► │ astrad (Rust daemon)   │
│ telemetry + controls │      $XDG_RUNTIME_DIR/astra.sock │                        │
└──────────────────────┘                                  ├─ SEED-SAC guard        │
                                                          ├─ system telemetry      │
                                                          ├─ JFP Paradox           │
                                                          └─ SQLite event log      │
                                                          └────────────────────────┘
```

The UI is in `ui/`. The daemon workspace is in `daemon/`; its `astrad` binary composes the Sentinel, Memory, DLP, Router, and JFP Paradox crates. The socket defaults to `$XDG_RUNTIME_DIR/astra.sock` (or `/tmp/astra-<uid>.sock` when `XDG_RUNTIME_DIR` is unset) and is created with mode `0600`.

## Safety defaults

- `guard.auto_freeze` defaults to **false**: the guard observes and suggests, but does not automatically freeze processes.
- Manual Freeze, Thaw, and Kill require two-step confirmation. The confirmation is short-lived and tied to the process identity; immune processes and `astrad` itself are protected.
- Processes frozen by the daemon are thawed during a clean daemon shutdown.
- JFP Paradox is **dry-run only**: network recommendations are recorded and shown, not applied to network configuration.
- The optional L1 provider is disabled unless enabled in the daemon configuration. It is intended for a local OpenAI-compatible endpoint; prompts are passed through the DLP sanitizer before being sent.

> Enabling Auto-Freeze or confirming a process action can affect running applications. Review the target and your configuration before using those controls.

## Requirements

- Linux (the daemon reads Linux `/proc` and `/sys` telemetry and uses Unix-domain sockets).
- Rust toolchain with Cargo.
- Qt 6 development packages: Core, Gui, QML, Quick, Quick Controls 2, and Network; plus `qmake6`, a C++17 compiler, and `make`.
- `ping` for ICMP measurements. TCP and interface measurements use the standard library and Linux system files.

On Arch/Omarchy, the UI dependencies can be installed with:

```sh
sudo pacman -S rust qt6-base qt6-declarative qt6-quickcontrols2 qt6-wayland qt6-svg base-devel
```

## Build and test

Build and test the Rust workspace:

```sh
cd daemon
cargo test --workspace
cargo build --release -p astrad
```

Build and test the Qt Quick UI in another shell:

```sh
cd ui
sh bin/build
sh bin/test
```

The UI test runner uses Qt's offscreen/software rendering mode. The Rust test suite covers daemon configuration, guard behavior, socket commands, and Paradox policy/proof-chain behavior; the UI tests exercise snapshot handling, persistence, translation, local-socket communication, and window loading.

## Run from a checkout

Start the daemon first, then launch the UI:

```sh
# Terminal 1 — from the repository root
./daemon/target/release/astrad

# Terminal 2 — from the repository root
./ui/build/astramon
```

The daemon reads `~/.config/astra2/astrad.toml` by default (or `$XDG_CONFIG_HOME/astra2/astrad.toml`). See [`daemon/config.example.toml`](daemon/config.example.toml) for the supported settings. Override the config or socket with `--config PATH` and `--socket PATH`; `--no-paradox` disables network probes.

Useful daemon diagnostics:

```sh
./daemon/target/release/astrad --status
./daemon/target/release/astrad --verify-chain
./daemon/target/release/astrad --verify-chain --proof /path/to/paradox_proof.jsonl
```

State is stored under `~/.local/state/astra2/` by default (or `$XDG_STATE_HOME/astra2/`): `events.db` contains the SQLite event log and `paradox_proof.jsonl` contains the Paradox proof chain. The UI stores its layout and appearance preferences with Qt `QSettings`.

### Optional user service

After building, install the daemon at `~/.local/bin/astrad`, then install and enable the provided user unit:

```sh
install -Dm755 daemon/target/release/astrad ~/.local/bin/astrad
install -Dm644 systemd/astrad.service ~/.config/systemd/user/astrad.service
systemctl --user daemon-reload
systemctl --user enable --now astrad.service
```

The UI can then be started separately. If you install the daemon elsewhere, update `ExecStart` in the copied unit to that path.

## Arch package

Build the frontend package from the UI directory:

```sh
cd ui/pkgbuild
makepkg -f
```

This produces the `astramon` UI package. It does not install or start the `astrad` daemon; build/install the daemon separately and run it as your user.

## UI controls

| Key or control | Action |
| --- | --- |
| `E` | Enter/leave tile layout editing; use arrows to reorder or remove a tile |
| `Space` | Pause/resume UI updates (the daemon keeps running) |
| `?` | Open help |
| `Esc` | Close a panel or leave layout editing |
| `Q` | Quit the UI |
| `⚙` | Configure visible tiles, language, accent, glass density, and Paradox target |

## Limitations

- GPU utilization depends on a driver exposing `gpu_busy_percent` under `/sys/class/drm`; some GPUs/drivers will show it as unavailable. Temperature sensors also vary by hardware.
- Omarchy accent and automatic-language following require the corresponding Omarchy files. Without them, the UI falls back to its built-in accent and system locale.
- Network probing requires the `ping` utility for ICMP data. Link utilization is only available when the interface reports a link speed.
- JFP Paradox intentionally does not execute network changes. Its `armed` state means policy gates passed; it does not switch off dry-run mode.

## License

MIT. See [LICENSE](LICENSE).
