# owed/release-readiness/t13/219 — a live PTY attach outlives a revoke or the expiry of its SandboxExec

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE (operator, 2026-12-23).
> **Filed:** 2026-12-24 — a reading of the attach door beside owed/release-readiness/t13/14's fix; number assigned by the orchestrator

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
