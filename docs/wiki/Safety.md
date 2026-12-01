# Safety Model

ASTRA 2.0 is designed around **fail-closed, observe-first safety**.

## 1. Observe-First Workload Guard (`SEED-SAC`)
- **`auto_freeze = false` by default:** When RAM or VRAM crosses RED thresholds, `astrad` computes the highest-growth non-immune process and displays it as a suggestion, without sending `SIGSTOP` automatically unless you explicitly turn `Auto-Freeze` on.
- **Hysteresis prevents flickering:** Releasing YELLOW or RED requires pressure to drop below the threshold minus a release margin (2% RAM/VRAM, 5% CPU).
- **Thread filtering:** Only real Linux processes (`thread_kind().is_none()`) are tracked and surfaced, preventing worker threads from being targeted instead of processes.

## 2. Two-Step Confirmation & `pidfd` Identity Binding
- Manual `Freeze`, `Thaw`, and `Kill` actions use a two-step workflow (`request_action` → `confirm_action`) with a **30-second expiry**.
- Every action is bound to the process's live kernel identity **`(pid, name, start_time)`** at request time and re-validated right before signal delivery via Linux **`pidfd`** (`pidfd_open` + `pidfd_send_signal`). If the PID exits or is recycled before confirmation, the action fails closed.

## 3. Immune Process List & Thaw-on-Exit
- Core desktop and system processes (`systemd`, `pipewire`, `dbus-daemon`, `hyprland`, `Xwayland`, `quickshell`, `astrad`, etc.) are permanently protected from Freeze/Kill.
- **Thaw-on-Exit:** On `SIGINT` or `SIGTERM`, `astrad` sends `SIGCONT` to every process it froze and records `SIGCONT_SENT` in SQLite WAL before removing the socket.

## 4. Network Governance (`JFP Paradox`)
- **Strict dry-run:** `astrad` never runs `tc`, `iptables`, or `ip route`. Recommendations are evaluated, gated, displayed, and proof-logged only.
- **Dual approval gates:** Even when `Supervisor::recommend()` proposes `set_qdisc` or `set_tcp_window`, both `GovernorConstitution::approve_action()` (denies tuning when `health_score > 70`) and `Supervisor::approve_action()` (denies premature `set_qdisc`) must approve, AND the **3-sample consecutive critical streak guard** must pass before the UI marks an action as armed.
- **Tamper-evident SHA-256 chain:** Every state change and armed recommendation is chained in `~/.local/state/astra2/paradox_proof.jsonl` using sorted compact JSON and `SHA256(prev_hash + canonical_json)`. Click **`PROOF #N`** in the UI or run `astrad --verify-chain` to verify integrity at any time.

## 5. Control Socket & DLP Protection
- `$XDG_RUNTIME_DIR/astra.sock` is created with permissions **`0600`** (owner-only).
- Every prompt sent to the local L1 model is scrubbed by `crates/dlp` (SSH keys, GitHub/GitLab PATs, AWS keys, CLI passwords, sensitive system paths) before leaving `astrad`, and `L1Client` enforces loopback-only endpoints (`127.0.0.1` / `localhost`).
