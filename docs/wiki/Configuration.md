# Configuration

`astrad` loads its TOML configuration from:

1. `--config PATH` (CLI flag)
2. `$XDG_CONFIG_HOME/astra2/astrad.toml`
3. `~/.config/astra2/astrad.toml` (default)

If no config file exists, compiled safe defaults are used (`auto_freeze = false`).

## Complete `astrad.toml` Reference

```toml
# Optional overrides (defaults: $XDG_RUNTIME_DIR/astra.sock and ~/.local/state/astra2)
# socket_path = "/run/user/1000/astra.sock"
# state_dir = "/home/user/.local/state/astra2"

poll_interval_ms = 1000

[guard]
# Safe default: observe-only / manual Freeze via two-step confirmation.
auto_freeze = false
confirm_ttl_secs = 30
ram_yellow_pct = 75.0
ram_red_pct = 88.0
vram_yellow_pct = 80.0
vram_red_pct = 92.0
cpu_yellow_pct = 70.0
ram_spike_mb_per_sec = 150.0
immune_processes = ["astrad", "astramon", "astra2", "superwhisper", "llama-server", "quickshell"]

[paradox]
enabled = true
target = "8.8.8.8"
tcp_port = 443
probe_interval_secs = 5

[l1]
enabled = true
endpoint = "http://127.0.0.1:18434/v1"
model = "gemma-4-E4B_q4_0-it"
timeout_ms = 30000
max_tokens = 512
temperature = 0.2
# Supply auth either via environment variable or a local key file (never logged):
api_key_env = "ASTRA_L1_API_KEY"
# api_key_file = "/home/user/.hermes/runtimes/llamacpp/.api_key"
```

## CLI Flags

### `astrad`
- `--config PATH` — load a specific TOML file.
- `--socket PATH` — bind or query a specific Unix socket.
- `--no-paradox` — disable periodic ICMP/TCP network probes.
- `--status` — connect to a running `astrad` and pretty-print the live JSON snapshot.
- `--verify-chain [--proof PATH]` — verify the SHA-256 integrity of `paradox_proof.jsonl` (exit `0` if valid, `1` if tampered/corrupt).

### `astra2` (Qt Quick UI)
- `--socket PATH` — connect to a custom `astrad` socket (also respects `ASTRA_SOCKET` env var).
- `--screenshot PATH` — render the live UI offscreen and save a PNG image.

## Running as a `systemd --user` Service

```bash
mkdir -p ~/.config/systemd/user
cp systemd/astrad.service ~/.config/systemd/user/
systemctl --user daemon-reload
systemctl --user enable --now astrad.service
systemctl --user status astrad.service
```

UI preferences (tile order, visibility, palette, glass density, language) are stored separately by Qt in `~/.config/astra2/astra2.conf`.
