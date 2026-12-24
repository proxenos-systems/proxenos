# owed/release-readiness/t13/219 — a live PTY attach outlives a revoke or the expiry of its SandboxExec

> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE (operator, 2026-12-23).
> **Filed:** 2026-12-24 — a reading of the attach door beside owed/release-readiness/t13/14's fix; number assigned by the orchestrator
> **Fixed:** PR #1066 (2026-12-24) — shipped crates/proxenos-kernel/src/dispatch/held.rs::HeldCapability; deviation the host ssh door uses the same judge, on both doors a refusal or a stop also ends the wait to send the OK, the ssh door drops the dialed stream before its last frame, a failed re-check ends the terminal though nothing was revoked (decided by the operator), that both doors subscribe before their check is argued and not tested, the tests start no real sandbox, an attach whose start waits for room is judged only after it (owed t13/155), and one of the 20 runs, all listed in the message of the commit that closed this item, had a failure text that was not predicted: in 20261224-202439Z-88727-000000 the ssh test failed at the far end's read ("early eof") and not at the client's send ("Broken pipe"), which is read as timing and not shown; pin proxenos-kernel::a_live_attach_is_cut_when_its_exec_capability_is_revoked_from_another_session; run 20261224-202045Z-78980-000000 MET 0/6; applies when a client has a terminal open through SandboxAttach

## The gap

`handle_sandbox_attach` (`crates/proxenos-kernel/src/dispatch/sandbox.rs`) checked the `SandboxExec`
once, before the terminal opened. `run_attach_relay` then waited only on the output, the input and
proxd's stop. A revoke from another session of the same owner, or the capability's own expiry, left the
terminal open, and typed input still reached the sandbox. The host ssh relay had the same gap
(owed/release-readiness/t13/14). Two smaller ones stood beside it: a right that ended while the attach
was starting was not judged before the OK, and when the client left during the start, the program that
had been started was never hung up. Tests at the attach door, with a real engine and control channel
and the test as the guest, showed all three. No real sandbox was run.

## Bounds

- Only a session of the sandbox's own user can attach, and only with a `SandboxExec` that covers it.
- The terminal ended when its client left, when that session closed, or when proxd stopped.
- What the fix leaves: a `SandboxExec` command that is already running, a recipe's setup command
  included, is not stopped by a revoke. It ends by itself or with the sandbox.
- The hang-up waits behind input already taken that the program has not read, and a program can ignore
  it (`docs/architecture/invariants.md`, "PTY attach adds no new authority").
- The expiry that ends a terminal is the right's own; an ancestor's expiry ends nothing
  (owed/release-readiness/t13/117).
- Each live terminal adds a `capability.checked` row per revocation (owed/release-readiness/t13/113).

## Candidate fix

- owed/release-readiness/t13/14's: subscribe to `CapabilityEngine::revocations()` before the check, check
  again on every move and at the expiry, and end the relay on a refusal.
- Queue the hang-up before the door answers, so that a client that is gone leaves no terminal behind.
