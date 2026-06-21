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

## Deepened diagnosis (0.10.5 session — the direction above is WRONG)

Five live devbox experiments (the saved `recipes_live_e2e::diag_pty_*` drivers,
patch at `~/proxenos-item1-diagnostics.patch`) overturned the original diagnosis:

1. **The PTY exec already inherits `ANTHROPIC_BASE_URL`.** A PTY-attached
   `echo $ANTHROPIC_BASE_URL` prints `http://127.0.0.1:52002`, identical to the
   pipe exec — `derive_env` puts the recipe spec env on PID 1 and BOTH
   `handle_exec_request` and `handle_tty_exec_request` inherit it (no
   `env_clear`). The "thread broker env into the attach" fix is a **no-op**.

2. **Real cause #1 — startup preflight.** Interactive `claude` v2.1.185 makes a
   hardcoded startup connectivity/region preflight to `api.anthropic.com` +
   `platform.claude.com` that IGNORES `ANTHROPIC_BASE_URL`. The broker recipe
   denies Anthropic egress → "Unable to connect to Anthropic services /
   ERR_BAD_REQUEST" → exit 1, before any inference. `claude -p` (M10.1) skips it.
   NOT suppressed by `CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC=1`. The `claude`
   binary is a Bun-compiled single-file exe (no greppable gate).

3. **Real cause #2 — interactive auth gate.** Allowing the two preflight hosts in
   the recipe egress policy makes the preflight pass and the TUI START — but on a
   prompt, interactive claude replies **"Not logged in · Run /login"** and never
   brokers (`route.decided = 0`). It does NOT accept `ANTHROPIC_API_KEY` (even a
   valid `sk-ant-` format) for interactive inference the way `claude -p` does; it
   wants a `/login` session.

**Status: BLOCKED on a product decision** (`0.10.5` Item 1). Allowing preflight
egress is necessary but insufficient; the keyless-broker design fundamentally
conflicts with interactive claude's auth model. Candidate resolutions: (a) the
documented `claude-code-subscription` mount (interactive auth via OAuth) + verify
it still brokers to local; (b) document interactive-terminal-pane-claude-vs-local
as a v2.1.185 limitation (only `claude -p` brokers); (c) reverse-engineer claude's
undocumented key-approval config (brittle, version-specific — not recommended).
Do NOT mark resolved until the decision lands.
