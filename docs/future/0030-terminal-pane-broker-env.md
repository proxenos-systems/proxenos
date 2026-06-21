# 0030 — Terminal-pane `claude` doesn't inherit the inference-wired broker env

**Severity:** Functional limitation (an interactive `claude` launched from the
app's terminal pane can't reach the local broker — it falls back to
`api.anthropic.com`). Fix targeted at **`0.10.5`**.

**Status:** diagnosed at v1.0/phase-10 (the app e2e capstone). Pre-existing —
phase-7 broker + phase-8 terminal-pane integration; **phase-10 changed nothing on
this path** (audit kinds 43, no daemon change). To fix in a dedicated `0.10.5`
session.

## Observation

Launching the `claude-code` (broker) recipe from the app's **Terminal pane** runs
Claude Code in a rootless youki sandbox — the PTY attach works (Claude Code
v2.1.185 launches inside it) — but `claude` connects to **`api.anthropic.com`**
(`ERR_BAD_REQUEST`, egress-denied, exit 1) instead of the local LM Studio broker.
The audit shows the sandbox's `network.connection_*` to Anthropic and **no
sandbox-consumer `route.decided`**: the in-sandbox inference channel is never used.
(`claude-code-local` fails the same way, by design — it targets real Anthropic.)

## Diagnosis

The broker base URL (`BROKER_BASE_URL` / the `ANTHROPIC_BASE_URL` Claude Code
reads) is injected into the **sandbox's main-process OCI spec env**, gated on
`inference_wired` + `SbMount::InferenceSocket`
(`crates/proxenos-sandbox/src/backend/oci_spec.rs`, ~L163). The terminal pane runs
`claude` as a **separate PTY exec** (tag-91 attach → `sandbox.exec_started`), and
that exec's env does **not** carry the broker base URL — so `claude` uses its
default `api.anthropic.com`. The brokered `claude -p` path is proven (the M10.1
flagship, via the recipe-launch/`exec_in` path); only the interactive/PTY-exec
path is affected.

## Direction (0.10.5)

Make interactive/PTY execs in an **inference-wired** sandbox inherit the broker
env that `oci_spec.rs` already applies to the main-process spec. Surfaces to
check: the exec/attach env composition in `proxenos-sandbox` (`backend/*` exec
path), the kernel's attach dispatch (tag 91), and the app's `attach_open`
(`app/src-tauri/src/attach.rs`) — compare against the `exec_in`/recipe-launch
path that M10.1 proved working, and keep it gated on `inference_wired` so a
non-brokered sandbox is unaffected. **Acceptance:** a `claude` launched from the
terminal pane against the `claude-code` recipe brokers to a local pool (a
sandbox-consumer `route.decided`, no `api.anthropic.com` egress).
