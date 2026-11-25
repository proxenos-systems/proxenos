# owed/release-readiness/t13/03 — a dead client's session waits on its in-flight exec

> **Status:** Fixed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** cost
> **Filed:** 2026-10-19 — release-readiness sandbox-lifecycle builder (future/0073's T13 batch; the operator ruled it owed in session the same day, paraphrased: file it, with the stop-the-exec fix built together with t7/05)
> **Fixed:** PR #699, 47ea9c0d and f3f63eb6 (2026-10-20) — merged 13436cb0 (2026-10-21); candidate (b) at both sync doors: `await_watching_client` watches the connection while the exec door's exec or a sync launch's setup command runs and, on EOF, a frame mid-exec or shutdown, stops that exec through the sibling `SandboxRegistry::exec_in_until` (`exec_in` unchanged), after which the session closes and its grants are revoked; the full close text, its deviations and its residuals are T13c's (README); the async door is owed/release-readiness/t13/11's. Pinned by `sandbox::a_client_gone_mid_exec_stops_it_and_closes_the_session` and `recipe_dispatch::a_client_gone_during_the_setup_command_stops_it_and_closes_the_session` (`proxenos-kernel::integration`), proved to discriminate at main 024850cb (record T13s): splice 03-B (`c91332d877578476`, the EOF arm awaits the exec unwatched) discriminate `20261118-001759Z-47947-000000` and `20261118-001807Z-49841-000000` MET, 1 selected / 1 failed each, first at `sandbox.rs:1512` and `recipe_dispatch.rs:716` (each the stop's 5 s wait, so re-run in the quiet class: `20261118-002139Z-72210-000000` and `20261118-002150Z-72568-000000`, the same); control `20261118-001529Z-16753-000000` VIOLATED, 5 selected / 5 passed. Deviation: none beyond T13c's.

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

- The window ends when the exec ends: its own exit, the per-exec
  `wall_time_ms`, a destroy, or the sandbox's `wall_time`, whichever comes
  first. The per-exec wall clock is enforced host-side since #690 (merge
  `437f1f5f`, `owed/release-readiness/t7/05`), so the window is 30 s under
  the test-client's default (`sandbox exec --wall-time-ms`, and
  `recipe launch --exec-wall-ms` for its `--exec` steps) and 600 s for a sync recipe launch's setup
  command (`SETUP_COMMAND_WALL_TIME`). The per-exec value is client-chosen
  and `0` disables it, so a client that sets `0` still leaves the window
  open up to the sandbox's lifetime.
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
  `ControlHost::exec_in`; #690 built it for the per-exec wall clock
  (`stop_timed_out_exec`: `SignalRequest{exec_id}` with SIGTERM, then
  SIGKILL, a bounded grace after each, then the slot removal), so (b) reuses
  that stop at the same site for every backend, with a live leg per tier.
  The 2026-10-19 plan to build it together with t7/05 lapsed when t7/05
  shipped alone (#690); the operator asked 2026-10-19 that this item be
  rescheduled on its own (dated paraphrase).
  Built as (b) in PR #699 (2026-10-20) for both sync doors; the close
  triage records this item's fate.
  Dated (2026-11-17): the operator decided that fate and closed the item Fixed (rr-owed-verify-fates-1).
  Ruled 2026-10-20 (operator, paraphrased): the stop is built as a sibling
  `SandboxRegistry::exec_in_until`, with `exec_in` unchanged (the fix's
  plan, Q1); the frozen-registry sentences carry a dated note saying so.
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
