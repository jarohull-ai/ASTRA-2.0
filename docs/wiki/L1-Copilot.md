# L1 Copilot & DLP

The slide-over **L1 Copilot & Log** drawer (`C` or the **`L1`** button) lets you ask a **local OpenAI-compatible LLM** about your system's real-time state without cluttering the main dashboard.

## How a Query Works

1. You click a quick chip (*RAM / VRAM*, *Paradox network*, *CPU / Temp*) or type a custom question.
2. `astrad` assembles a compact live snapshot:
   - CPU, RAM, VRAM (with exact % and configured YELLOW/RED thresholds), CPU temperature, Disk I/O,
   - SEED-SAC Guard state and any **breached thresholds**,
   - JFP Paradox health score, ICMP & TCP latency, jitter, packet loss,
   - Top 5 processes by RAM (with PID, RSS, Δ MiB/s, frozen flag),
   - Last 5 SQLite WAL events.
3. **`crates/dlp`** scans and redacts any matching secrets (SSH keys, tokens, passwords, sensitive paths). If anything is redacted, a `DLP_REDACTION_APPLIED` event is logged to SQLite WAL and the drawer shows a purple `DLP: N redacted` badge.
4. `router::l1_client::L1Client` sends the sanitized prompt to your configured local endpoint (loopback-only) and streams the reply back to the drawer.

## Connecting `llama-server` (e.g. Gemma 4 E4B)

If you run `llama-server` locally with `--api-key-file` (for example via Hermes):

```toml
[l1]
enabled = true
endpoint = "http://127.0.0.1:18434/v1"
model = "gemma-4-E4B_q4_0-it"
timeout_ms = 30000
max_tokens = 512
temperature = 0.2
api_key_file = "/home/user/.hermes/runtimes/llamacpp/.api_key"
```

The key file is read in memory only inside `astrad` and is never logged or exposed over `astra.sock`.

## Connecting Ollama

```toml
[l1]
enabled = true
endpoint = "http://127.0.0.1:11434/v1"
model = "qwen2.5:7b"
timeout_ms = 30000
max_tokens = 512
temperature = 0.2
```

## SQLite WAL Events Tab

Switch to the **SQLite Events** tab inside the drawer to view the live audit log stored in `~/.local/state/astra2/events.db`:

- `YELLOW_ENTER` / `RED_ENTER` — resource pressure transitions
- `SIGSTOP_SENT` / `SIGCONT_SENT` / `TERMINATED` — process guard actions and Thaw-on-Exit records
- `DLP_REDACTION_APPLIED` — secrets scrubbed before L1 requests
