# Socket Protocol (`astra.sock`)

`astrad` listens on a Unix-domain stream socket at:

1. `--socket PATH` (CLI override)
2. `socket_path` in `astrad.toml`
3. `$XDG_RUNTIME_DIR/astra.sock` (default, mode `0600`)
4. `/tmp/astra-<uid>.sock` (fallback when `XDG_RUNTIME_DIR` is unset)

Messages are **newline-delimited JSON (NDJSON)**, one UTF-8 JSON object per line.

## Client → Daemon Commands

Every command may include an optional `"id"` echoed back in the response.

| Command | Payload | Description |
| --- | --- | --- |
| `subscribe` | `{"id":1,"cmd":"subscribe"}` | Subscribes the socket to 1 Hz `snapshot` push frames (sends one snapshot immediately). |
| `snapshot` | `{"id":2,"cmd":"snapshot"}` | Returns a single current snapshot in `result`. |
| `set_auto_freeze` | `{"id":3,"cmd":"set_auto_freeze","enabled":false}` | Toggles automatic `SIGSTOP` on RED state at runtime. |
| `request_action` | `{"id":4,"cmd":"request_action","kind":"freeze","pid":1234}` | Step 1 of two-step confirmation (`freeze` \| `thaw` \| `kill`). Binds to live kernel identity and returns `confirm_id` (30 s TTL). |
| `confirm_action` | `{"id":5,"cmd":"confirm_action","confirm_id":"act-1-1234"}` | Step 2: verifies expiry + live kernel identity, executes via `pidfd`, logs to SQLite WAL. |
| `cancel_action` | `{"id":6,"cmd":"cancel_action","confirm_id":"act-1-1234"}` | Cancels a pending confirmation token. |
| `thaw_all` | `{"id":7,"cmd":"thaw_all"}` | Sends `SIGCONT` to every process currently frozen by `astrad`. |
| `set_paradox_target` | `{"id":8,"cmd":"set_paradox_target","target":"1.1.1.1"}` | Validates and updates the Paradox probe target. |
| `verify_chain` | `{"id":9,"cmd":"verify_chain"}` | Cryptographically verifies every entry in `paradox_proof.jsonl`. |
| `ask_l1` | `{"id":10,"cmd":"ask_l1","prompt":"Why is Guard yellow?"}` | Attaches live telemetry + thresholds + top processes + recent events, applies DLP redaction, queries local L1, returns `{answer, model, dlp_redactions, dlp_rules}`. |
| `recent_events` | `{"id":11,"cmd":"recent_events","limit":30}` | Returns recent rows from `events.db` (SQLite WAL). |

## Daemon → Client Frames

### Response Envelope
```json
{"type":"response","id":9,"ok":true,"result":{"valid":true,"entries":12,"proof_path":"...","error":null}}
```
On error:
```json
{"type":"response","id":4,"ok":false,"error":"refusing to freeze immune process 'quickshell'"}
```

### Snapshot Frame (`version: 2`)
```json
{
  "type": "snapshot",
  "version": 2,
  "ts": "2026-12-01T09:00:00Z",
  "system": {
    "cpu_pct": 6.1,
    "cpu_cores": 12,
    "ram_used_bytes": 14698692608,
    "ram_total_bytes": 33527980032,
    "ram_avail_bytes": 18829287424,
    "gpu_available": true,
    "gpu_card": "card1",
    "gpu_busy_pct": 12.0,
    "vram_used_bytes": 4458938368,
    "vram_total_bytes": 8539602944,
    "temp_c": 42.4,
    "temp_sensor": "k10temp",
    "disk_total_bytes": 998037782528,
    "disk_used_bytes": 204655669248,
    "disk_avail_bytes": 791899312128,
    "disk_io_mibs": 0.3,
    "disk_io_ready": true,
    "net_down_mibs": 0.09,
    "net_up_mibs": 0.03,
    "net_ready": true,
    "net_interfaces": ["wlp48s0f3u1i2"]
  },
  "guard": {
    "state": "green",
    "auto_freeze": false,
    "frozen": [],
    "pending": [],
    "suggested": null,
    "top_processes": []
  },
  "paradox": {
    "ready": true,
    "target": "8.8.8.8",
    "tcp_port": 443,
    "score": 100.0,
    "state": "healthy",
    "latency_ms": 10.8,
    "tcp_latency_ms": 11.2,
    "loss_pct": 0.0,
    "jitter_ms": 0.2,
    "governor_approved": false,
    "supervisor_approved": false,
    "armed": false,
    "dry_run": true,
    "proof_entries": 1
  },
  "l1": {
    "enabled": true,
    "endpoint": "http://127.0.0.1:18434/v1",
    "model": "gemma-4-E4B_q4_0-it"
  }
}
```
