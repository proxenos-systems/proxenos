# owed/release-readiness/t13/14 — a host ssh relay outlives a revoke from another session

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE (T13: the item names T13's lane as owner; its fate under REL-9): An
> owner who revokes an `SshDial` from another session leaves a live host-side SSH session into the
> seat running until its client or the daemon stops, so "a revoke cuts every live SSH session into
> a seat" holds only for sessions opened from a sandbox (rr-owed-gates-1117-1).
> **Filed:** 2026-10-25 — the adversarial read of owed/release-readiness/t13/04's fix (lens "a revoked capability still carries bytes"), outside that item's scope; verified in code by the rr-t13-04 builder

## The gap

The host's ssh dial door (`SshDial`, tag 102) checks the caller-supplied
`SshDial` capability once, at the dial
(`crates/proxenos-kernel/src/dispatch/ssh.rs` ~129). `run_ssh_relay` (~363-440)
then relays until shutdown, the client's EOF or the target's EOF. Nothing
re-checks the capability. A live SSH session into another fleet seat therefore
outlives a revocation of that `SshDial` made anywhere but the session that
holds the relay: an owner's `RevokeCapability` from another session, or a
revoke of a user-bound `SshDial`.

owed/release-readiness/t13/04 closed the same gap for the sandbox egress
`.mesh` branch, the other of the two doors into a seat. So until this item
is fixed, "a revoke cuts every live SSH session into a seat" holds only for
sessions opened from inside a sandbox.

## Bounds

- The relay runs on the caller's own IPC connection, so the revoking
  session's close ends it, and so does that client disconnecting or the
  daemon stopping.
- A new dial after the revoke is refused at ~129.
- Only the host door: the egress `.mesh` branch re-checks on every
  revocation since t13/04.

## Owner

A follow-up PR in T13's lane, built on the revocation generation t13/04
added (arbiter ruling rr-t13-04-7, 2026-10-25).

## Candidate fixes (unverified)

- Subscribe to `CapabilityEngine::revocations()` before the dial's check,
  and select on it in `run_ssh_relay`. On a move, re-run the same `check`
  and close with a refusal reason if it fails. That is t13/04's mechanism.
  Which close reason the `SshClosed` frame carries needs a decision: it is
  possibly a new string, which would be normative.
