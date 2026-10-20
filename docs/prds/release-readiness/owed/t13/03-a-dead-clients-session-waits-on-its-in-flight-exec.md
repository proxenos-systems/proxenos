# owed/release-readiness/t13/03 — a dead client's session waits on its in-flight exec

> **Status:** Owed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** cost
> **Filed:** 2026-10-19 — release-readiness sandbox-lifecycle builder (future/0073's T13 batch; the operator ruled it owed in session the same day, paraphrased: file it, with the stop-the-exec fix built together with t7/05)

## The gap

A client that dies while a `SandboxExec` is in flight leaves its session open
until the exec ends. Its session-bound grants stay live for that window with
no client holding them.

Measured on mac-dev, AVF (`docs/prds/gortyn/results/hermes-daily.md` §S1b,
2026-10-02/04). The CLI was SIGKILLed during `recipe launch --exec 'sleep 900'`
at 18:47:06Z. The session's `sandbox.exec_failed`, its 10 `capability.revoked`
rows and its `session.closed` all landed at 18:49:21.77Z, when an app-side
Destroy ended the `sleep`: 2 min 15 s with the egress and SSH grants live and
no client.

The cause is the dispatch loop's shape. Each connection is handled one request
at a time (`run_dispatch`, `crates/proxenos-kernel/src/dispatch/mod.rs` ~471),
and `handle_sandbox_exec` awaits `registry.exec_in` to completion
(`dispatch/sandbox.rs` ~597). Nothing reads the connection meanwhile, so the
peer's EOF is seen only after the exec returns. The launch door's
`setup_command` is awaited the same way.

future/0073's accepted-risk line (2026-10-18) does not cover this: it accepts
that a sandbox outlives its launcher's grants, not that grants outlive their
client.

## Bounds

- The window ends when the exec ends: its own exit, a destroy, or the
  sandbox's `wall_time`. The per-exec `wall_time_ms` is not enforced today
  (`owed/release-readiness/t7/05`), so a hung exec holds it up to the
  sandbox's lifetime.
- No authority is gained: the grants are the session's own, and nothing new
  can reach them once the client is gone (the connection is dead, and a
  sandbox cannot open a session, ADR 0007 D1). What the in-sandbox process
  keeps is the egress and SSH dial the launch granted.
- Every backend: all four delegate exec to `ControlHost::exec_in`. Measured on
  AVF only.

## Candidate fixes (unverified)

- **(b) Stop the exec when its client dies, like ssh (preferred).** While
  awaiting the exec, also watch the connection for EOF; on EOF, signal the
  exec, await its exit frame for a bounded grace, and let the session close.
  The stop needs a host-side way to end one in-flight exec in
  `ControlHost::exec_in` (the existing `SignalRequest` frame carries an
  `exec_id`), which is exactly what t7/05's host-side deadline needs: build
  them together, one mechanism at one site for every backend, with a live leg
  per tier.
- **(a) Close the session and let the exec run on, detached.** A
  dispatch-only change at the two awaited doors (exec, the launch's setup
  command): revocation lands at the kill, the command keeps running inside
  the sandbox without its grants, and its `exec_completed` lands after
  `session.closed`. Smaller, but it leaves a running command with no
  authority, the state 0073 accepts, rather than ending it.
- Either way: a frame that arrives mid-exec must be held for after the exec or
  refused (no current client sends one; the app and the CLI both wait for each
  reply), and the change touches every client's connection loop, so it wants
  an adversarial read ("authority outlives its holder"). It tightens, never
  loosens.
