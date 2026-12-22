# owed/release-readiness/t13/183 — A new sandbox can be given another session's credential handle

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Blocking:** After 1.0 (operator, 2026-12-22).
> **Filed:** 2026-12-22 — found by reading, while tracing what could still use the grants that the lockups of 2026-12-21 left live

## The gap

A credential handle is made for one session, or for one task. The broker does not check that the session using it is that one. `use_handle_inner` checks the handle's capability with the session taken from the handle's own row, `granted_by_session` (`crates/proxenos-credentials/src/broker.rs:1040`), so that part of the check always agrees with itself. No other step compares sessions: `granted_to_session` is stored and never read for a use.

The one place a handle is used is a sandbox's start (`crates/proxenos-sandbox/src/backend/control_host.rs:458`). A client that creates a sandbox directly names the handle in the spec (`EnvCredentialProto.handle_id`, `proto/sandbox.proto:143`; decoded at `crates/proxenos-sandbox/src/codec.rs:736-753`). Nothing on that path asks whose handle it is (`crates/proxenos-kernel/src/sandbox_create.rs`).

Two things follow:

- **A live session's handle works for another session.** The credential goes into the other session's sandbox. The `capability.checked` event then names the session that made the handle, not the one that used it. `handle.used` names the sandbox and no session, so the true session can be found only through the sandbox's own row.
- **A handle can outlive its session.** A session's close revokes the capabilities bound to that session, with everything derived from them, and that is what disarms its handles; the handles themselves are not touched. A handle that rests on a user-bound capability of its own is not disarmed by any close: it works until it expires, or until it or the capability is revoked, after a restart too. A client has to ask for such a capability (`IssueCapability` with the binding `user`); proxd makes none by itself. A handle that rests on a session-bound capability keeps working if the revoke fails (`owed/release-readiness/t13/193`) or the close never runs (`owed/release-readiness/t13/10`), after a restart too, until it expires.

By reading at `9fb3c0d5`; no run has shown either.

## Bounds

Only a client that proxd already accepts as the store's owner:

- The host socket admits that one user, and a store has one owner. No path from a second user was found.
- A sandbox cannot open a session, so nothing inside one can name a handle.
- The client must know the handle's id. The one that made the handle was told it, and the audit log's `handle.issued` holds it.

It is no escalation: that owner can mint the same right and a fresh handle directly. What is wrong is that a limit the product states does not hold, and that a record names the wrong session.

- The handle must be unrevoked, unexpired and within its use count, with its capability live, and the operation must be one it allows.
- A handle made by a recipe launch lives one hour (`crates/proxenos-kernel/src/recipe_launch.rs:109`). One a client issues itself can live up to ten years (`crates/proxenos-kernel/src/dispatch/credentials.rs:34`).
- A handle bound to a task is checked against the create's `owning_task`, which the client fills in.
- Checked on the Mac seat's database on 2026-12-22, read only: no live handle at all.

## Candidate fix

Unverified:

- At a raw create, load each handle the spec names and refuse one whose session is not the caller's, before anything is created. A handle bound to a task needs its own rule. A recipe launch passes, since it makes its handles in the caller's session.
- Or give the broker the using session, and check the capability with that. It covers every later door too, and the record is then right. It changes `use_handle`'s signature and touches a check order that is load-bearing.
- Separately, let a session's close revoke its handles too. That also ends the handles that rest on a user-bound capability. It does not help when the close fails or never runs. The startup sweeps would cover that half, and only that half: `owed/release-readiness/t13/10`'s for a session still recorded open, `owed/release-readiness/t13/193`'s for one recorded closed.
