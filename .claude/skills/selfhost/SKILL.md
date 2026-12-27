---
name: selfhost
description: Manage the persistent self-hosted Proxenos dogfood daemon that powers the offload tooling (/draft-commit, /draft-critic, /local-summarize). Use when asked to update/restart/check/rollback/promote the local Proxenos daemon to the latest dev code, or when the offload tools report the endpoint at 127.0.0.1:8645 is unreachable.
argument-hint: [update | rollback | promote | status | start | stop | logs | install | uninstall]
disable-model-invocation: true
---

# selfhost — self-hosted Proxenos dogfood daemon lifecycle

A persistent `proxd` running as a per-user service — a **macOS LaunchAgent** or a
**Linux systemd `--user` unit** (`proxenos-dogfood.service`) — kept **fully
separate** from the dev/test build tree (own binary copy in
`~/.proxenos/selfhost/bin/`, own state in `~/.proxenos/selfhost/state/`), so
`cargo build` and the sandbox test harness never churn it. It serves the host
inference endpoint on `:8645` that the offload tools POST to, routing to the
backends registered on that seat. The lifecycle verbs are identical on both OSes;
only the service manager and the macOS binary-signing step differ.

Run `tools/selfhost/selfhost` with the verb and arguments supplied with this
invocation; if none were supplied, run `tools/selfhost/selfhost status`.
Run the lifecycle tool and show its output verbatim:

```
tools/selfhost/selfhost status      # current/lkg sha, daemon up?, :8645, registered backends, aliases
tools/selfhost/selfhost update       # build dev tree -> sign -> smoke -> swap -> restart -> verify
tools/selfhost/selfhost rollback     # current -> lkg, restart (instant recovery)
tools/selfhost/selfhost promote      # mark the running build as last-known-good
tools/selfhost/selfhost app          # build + launch the Tauri control-plane app (macOS only; on Linux use the proxenos-build distrobox)
tools/selfhost/selfhost install      # first-time setup (update also self-bootstraps)
tools/selfhost/selfhost app-stop|start|stop|logs|uninstall
```

On Linux the service is a systemd `--user` unit, so `logs` tails the journal
(`journalctl --user -u proxenos-dogfood`) rather than a file.

## When to use which verb

- **"is the local daemon up?" / offload says "cannot reach Proxenos"** → `status`
  (it reports `:8645` health and each registered backend's reachability, and warns
  if none is registered, one is unreachable, or the running build is unpromoted).
  If down, `start`.
- **"update the dogfood daemon to the latest code"** (after a pull/commit) →
  `update`. It smoke-tests the new build in isolation first and **auto-rolls back**
  if the live daemon fails its health check, so it's safe to run.
- **a fresh update misbehaves** → `rollback` (returns to the last promoted-good).
- **the new build looks good** → `promote` (so future rollbacks land here).
- **"open / launch the UI" / "the Tauri app can't connect"** → `app`. It builds +
  launches the control-plane app pre-wired to this daemon (via `PROXENOS_STATE_DIR`),
  so it connects with no manual Settings step. Re-run it to resync after changes;
  `app-stop` stops it. (If a hand-launched app can't connect, it's pointed at the
  default state dir — set Settings → State directory to `~/.proxenos/selfhost/state`.)

## Rules

- This is a developer convenience over an ordinary daemon — it adds **no** new
  daemon authority. Don't reach for it for anything but lifecycle management.
- Never run it alongside the **installed app**'s proxd login-item — they share
  the per-user IPC socket + `:8645` (and, on macOS, the keychain); on Linux the
  units are distinct names but still share the socket + port. Run one or the
  other. (cargo-nextest is unaffected — it isolates `XDG_RUNTIME_DIR` + uses the
  memory backend; see the test-isolation table in `tools/selfhost/README.md`.)
- `update`/`install` build with the empty-guest-image hatch by DEFAULT (routing-only;
  no sandboxes), so it's just a Rust compile — but still recompiles the workspace;
  expect a build. On Linux set **`SELFHOST_BASE_IMAGE`** (a real base image, staged
  OUTSIDE `target/`): proxd does not start without it. It gives no sandbox by itself;
  that also takes the Firecracker guest (`tools/selfhost/README.md`, "Sandbox-capable mode").
  **`SELFHOST_BACKENDS`** (newline-separated `backend register` arg-strings, one per
  line, kind-agnostic) names the backends `install` registers — unset registers
  none (no default engine). It does **not** touch `target/`-based dev work beyond
  a normal `cargo build` (the running daemon is a separate signed copy).
- `update --from run:<id>` / `branch:<name>` installs an UNATTESTED branch
  bundle and requires the operator's explicit `--accept-unattested` on every
  invocation. **Never supply that flag on your own** — if the tool refuses,
  show the refusal to the human and let THEM re-run (or instruct) with the
  ack; the acceptance is theirs to type, not yours to infer.
- After `update`, `status` will warn `current != lkg` until you `promote`. That's
  expected, not an error.
- If `status` shows `:8645` down right after `update`, the auto-rollback already
  fired; check `tools/selfhost/selfhost logs`.
- The live daemon's binary is `selfhost/bin/current`, so `pgrep -fl proxd`
  prints nothing for it. Find it with `pgrep -fl 'selfhost/bin/current '`; a
  `selfhost/state` pattern also matches the `proxenos-ssh` dials beside it.

See `tools/selfhost/README.md` for layout, signing, and env overrides.
