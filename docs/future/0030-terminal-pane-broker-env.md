# future/0030 — Terminal-pane `claude` doesn't inherit the inference-wired broker env

> **Status:** Resolved
> **Kind:** limitation
> **Resolved:** v1.0/0.10.5, Item 1 (2026-06-21) — the interactive-broker
> recipe variant (`claude_code_interactive_broker_variant` / `recipe register
> --interactive`, `ee4cbce`); root cause was interactive claude's hardcoded
> api.anthropic.com preflight + ANTHROPIC_API_KEY gate.
> **Blocking:** The real cause was interactive `claude`'s hardcoded
> `api.anthropic.com`/`platform.claude.com` preflight + `ANTHROPIC_API_KEY`
> gate (both ignore `ANTHROPIC_BASE_URL`), not env-threading. Fix: a dedicated
> interactive-broker recipe variant (`claude_code_interactive_broker_variant` /
> `recipe register --interactive`, `ee4cbce`) — inference still routes to a
> LOCAL pool, plus egress to those two hosts + an `sk-ant-api` key for claude's
> own auth gate (the one scoped exception to "a brokered recipe takes no
> credential").
> **Note:** Functional limitation (an interactive `claude` launched from the
> app's terminal pane can't reach the local broker — it falls back to
> `api.anthropic.com`). **RESOLVED at v1.0/0.10.5 (Item 1).** The real cause
> (below) is not env-threading but interactive `claude`'s hardcoded
> `api.anthropic.com` / `platform.claude.com` startup preflight + its
> `ANTHROPIC_API_KEY` auth gate (both ignore `ANTHROPIC_BASE_URL`). The fix
> ships as a dedicated **interactive-broker recipe variant**
> (`claude_code_interactive_broker_variant` / `recipe register --interactive`,
> commit `ee4cbce`): a `proxenos://broker` recipe — inference still routes to a
> LOCAL pool — that additionally carries egress to those two hosts and an
> `sk-ant-api` credential for claude's own auth gate. This is the ONE scoped
> exception to "a brokered recipe takes no credential" (the key authenticates
> claude's preflight, not the inference hop, which stays keyless-to-local — see
> `endpoint.md` / `invariants.md`). Runbook + caveats:
> `docs/architecture/harness-recipes.md` ("claude-code-interactive-broker").
> The direction was originally diagnosed at v1.0/phase-10 (the app e2e
> capstone); phase-10 itself changed nothing on this path (audit kinds 43, no
> daemon change).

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

**Resolution (`0.10.5` Item 1, commit `ee4cbce`).** Allowing preflight egress is
necessary but insufficient — the third gate is claude's `ANTHROPIC_API_KEY` auth
validation (against the hardcoded `api.anthropic.com`) plus its one-time
`customApiKeyResponses.approved` key approval. Verified live on the devbox
(2026-06-21): preflight egress + a REAL approved `sk-ant-api` key →
interactive `claude` authenticates AND brokers its main inference to a LOCAL pool
(`route.decided` to a local LM Studio pool). The chosen resolution is a dedicated
**interactive-broker recipe variant** that encodes the two preflight egress hosts
+ the credential on an otherwise-brokered recipe (NOT the subscription-mount path,
which routes to Anthropic, not local; NOT a documented give-up). Caveats: the
sandbox now has `api.anthropic.com`/`platform.claude.com` egress
(auth/telemetry — CONNECT-passthrough, the proxy never sees the key); some
auxiliary haiku calls route "unresolved" (only the main inference brokers); a
$0-balance key still authenticates the gate. Builder unit test + an env-gated
devbox-only live PTY e2e (`live_recipe_launch_claude_code_interactive_broker`)
ship with the fix; the runbook is in `harness-recipes.md`.

*(Note, 2026-12-28: a keyless way was seen since. With the keyless placeholder in
`ANTHROPIC_AUTH_TOKEN` and no real key, interactive Claude Code 2.1.358 started in
the seeded `claude-code` recipe's sandbox on macOS and answered from a local
model, with both preflight hosts closed. One local model was tried. The
launch now sets that variable (`harness-recipes.md`, "Interactive Claude
Code without a key"). The text above stays as it was found.)*
