# owed/release-readiness/t13/10 — a shutdown abort skips the session teardown

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** after 1.0: After a shutdown that aborts a request still running past the 30 s
> drain, or a connection whose client does not read, the audit log shows a session that never
> closed and grants never revoked. A session-bound grant left this way cannot be used after the
> restart, except through a credential handle that has not expired (owed/release-readiness/t13/183). A user-bound
> grant whose mint the abort interrupted can be, by the owner who asked for it, until it expires or
> is revoked, and the audit log never shows it being issued (rr-t13-10-gate-1).
> **Filed:** 2026-10-20 — release-readiness exec-lifecycle builder (the adversarial plan read for t13/03, finding 3; the coordinator routed it here as its own item the same day)

## The gap

When proxd shuts down, it cancels the shutdown token, then gives connection
tasks 30 s to drain and aborts whatever is left
(`crates/proxenos-daemon/src/main.rs` ~1990-2001, `tasks.abort_all()`). A
connection task is `handle_connection` (spawned at ~2093). Aborting it drops
the future mid-request, so its teardown never runs: no
`revoke_session_capabilities` (`crates/proxenos-kernel/src/dispatch/mod.rs`
~376, its only caller) and no `close_session` (~390). The session's
`capability.revoked` rows and its `session.closed` are never written, and the
`sessions` row keeps `closed_at` NULL.

The dispatch loop sees the shutdown token only between frames
(`run_dispatch`, mod.rs ~480-492), so any request still in flight 30 s after
shutdown begins hits this. The two sync exec doors (a sync `SandboxExec`, a
sync `LaunchRecipe`'s setup command) are covered since PR #699
(`owed/release-readiness/t13/03`): they watch the shutdown token while the
exec runs, stop it, and let the teardown run inside the drain. Every other
request is not, and neither is a sync launch whose sandbox create alone
outlasts the drain (the create is not interrupted). A connection with no
request in flight hits it too when its client does not read: on every door but
ssh the last send to it has no time limit (Bounds).

No startup path repairs it: nothing closes sessions left open by a previous
run, and nothing revokes their session-bound grants.

## A grant the abort interrupts (found 2026-12-21, t9/71's local review)

The same abort can drop a capability mint (`issue`, `issue_from_template` or `attenuate` in
`crates/proxenos-capabilities/src/engine.rs`) while its insert runs. The insert can still finish:
sqlx runs the statement on the connection's own thread, and steps it before it notices that the
caller is gone (sqlx-sqlite 0.8.6, `src/connection/worker.rs`). The mint's next step, its
`capability.issued` or `capability.attenuated` row, never runs. The store then holds a live grant
that the audit log never mentions.

Whether that grant can be used after the restart depends on its binding:

- Session-bound: no. `check_binding` wants the calling session to be the bound one, and that
  session's connection is gone. (A credential handle is checked under the session that made it, so
  it is the exception for a grant left by an earlier request: `owed/release-readiness/t13/183`. A
  mint cut short here never got as far as a handle.)
- User-bound: yes. Nothing revokes it, `check_binding` passes a row with no session and no task,
  and `list_live_user_bound` returns it. It works for its owner until it expires or is revoked.
  Each use still writes `capability.checked` with the grant's id, so the log would show uses of a
  grant it never shows being issued.
- Task-bound: no path traced.

It gives nobody new authority: the owner asked for that grant, through a session that held
`CapabilityIssue`, and only never got the reply. What is missing is the audit row.

The seal is not defeated. A mint dropped while its session's close still ran could land a live row
under a closed session, and the engine's API allows that; the code comments say so since t9/71's
PR (#983). No path in proxd does it (traced by reading, 2026-12-21, by the builder and the arbiter):

- `revoke_session_capabilities` has one production caller, the session's own connection task
  (`crates/proxenos-kernel/src/dispatch/mod.rs`).
- Production mints run in two places: that same task, and a detached launch job.
- A mint in the connection task is awaited in place. The abort is the only thing found that drops
  it, and it drops the close with it.
- Nothing aborts a launch job. While it mints it holds the lock the close waits for, and after the
  close its mints are refused. Only the end of the runtime drops it, after the connection tasks.

So the rule in `docs/architecture/invariants.md` ("A closed session mints no capability") and in
`docs/architecture/capabilities.md` stays true of proxd and needs no exception. A change that adds
a second caller of the close, or anything that aborts a mint alone, would reopen this.

Read in the source, not run. The abort is the only place found that drops a mint, and it needs a
mint still inside its insert 30 s after shutdown began.

Candidate fix (unverified): run the insert and its audit row in a task that owns the seal's
permit, so that dropping the caller cannot stop between them, and have shutdown wait for that task
before it closes the store.

## A destroy that proxd's stop cuts short (found 2026-12-22, `owed/release-readiness/t11/06`'s fix)

Two ways, both by reading:

- The abort drops a destroy that is still waiting after the drain's 30 s. One destroy alone is bounded below that
  on Linux and macOS (5 s and 12 s for the stop, 2 s for a harness image's flush), so it has to wait behind others
  for the same sandbox. On Windows a destroy's own stop request ends
  after 90 s, longer than the drain (`future/0090`).
- On Linux and macOS a destroy that gave up after its stop was sent leaves its capability and reason in memory, for
  the supervisor that sees the exit later. proxd's stop does not wait for the supervisors, so a stop that comes
  first loses them. On Windows such a destroy leaves neither, whether proxd stops or not.

Either way no `sandbox.destroyed` names who asked and why. The next start's reconcile closes a row that is still
active, as its own finding and not as that destroy.

## Bounds

- Almost no authority is reachable through the left-over SESSION-BOUND grants after the restart:
  a session id is only ever held by its live connection, and the sandboxes
  that could present the grants do not outlive the daemon with a way to
  reach it (Linux reconcile orphans every survivor; without the micro-VM tier
  no reconcile of its VMs runs, but one that runs on has lost its channel to
  proxd, `owed/release-readiness/t11/16`; Windows reconcile shuts helper-owned
  UVMs down; an AVF VM dies with proxd, `docs/future/0201`). There are two exceptions: a
  user-bound grant whose mint the abort interrupted, above, and a credential
  handle that has not expired, which its owner can still name in a new
  sandbox (`owed/release-readiness/t13/183`).
- What is wrong is the record: the audit log shows a session that never
  closed and grants that were never revoked, and the store agrees.
- Needs a request in flight past the 30 s drain, or a client that does not read: the last frame a connection is sent,
  "daemon shutting down", waits without a limit for room in its socket. Read, not run (2026-12-24, at `0bb3ffb3`).
  Not on the ssh door: since #1068 its last frame, `closed`, waits 10 s at most. Then the connection closes without
  it, and the teardown runs inside the drain.
- A destroy that gave up needs neither. On Linux and macOS it is enough that proxd stops before the sandbox's supervisor
  has recorded the exit; on Windows it needs no stop of proxd.

## Candidate fixes (unverified)

- Watch the shutdown token while a long request runs, so the request ends and
  the normal teardown runs inside the drain. PR #699 does this for the two
  sync exec doors (t13/03's watcher, `await_watching_client`); other long
  requests would need the same. A client that does not read needs a time limit on the last send instead,
  as the ssh door has.
- Or, at startup, close every session the store still holds open and revoke
  its session-bound grants, with a close reason that names the abort (an
  appended reason string; the repair needs the plan template's Warrant).
- Neither keeps the record of a destroy that was cut short or gave up. For one that gave up on
  Linux or macOS: at shutdown, wait a bounded time for the sandbox supervisors, so that one that
  sees the exit still records it. For one that the abort drops, and on Windows, where the
  supervisor sees no exit of its own (`owed/release-readiness/t7/16`): write down who asked and why
  before the stop goes out. That is a new audit event or a stored field, and needs a ruling first.

The item closes only when all three are fixed: the session's teardown (for a long request, and by a
time limit on the last send for a client that does not read, on every door but ssh, which has one),
the audit row of a grant whose mint the abort interrupts, and the destroy's record.
