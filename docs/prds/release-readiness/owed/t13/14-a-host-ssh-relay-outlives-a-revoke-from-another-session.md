# owed/release-readiness/t13/14 — a host ssh relay outlives a revoke from another session

> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE (T13: the item names T13's lane as owner; its fate under REL-9): An
> owner who revokes an `SshDial` from another session leaves a live host-side SSH session into the
> seat running until its client or the daemon stops, so "a revoke cuts every live SSH session into
> a seat" holds only for sessions opened from a sandbox (rr-owed-gates-1117-1).
> **Filed:** 2026-10-25 — the adversarial read of owed/release-readiness/t13/04's fix (lens "a revoked capability still carries bytes"), outside that item's scope; verified in code by the rr-t13-04 builder
> **Fixed:** 4d818649, 8797106e (2026-11-28) — a host ssh session opened through the tag-102 dial door now holds its `SshDial` for the session's whole life, by owed/release-readiness/t13/04's revocation generation: the door subscribes to `CapabilityEngine::revocations()` before its capability check and keeps the pass's id and expiry; a revocation or the pass's expiry that lands during the dial is judged before the switch, with the existing `revoked` code and the dialed stream dropped pre-splice; after the switch the relay re-runs the same check on every generation move and at the expiry (wall-clock slices of at most 1 s, as the egress proxy waits across a host suspend), and closes `capability_revoked` or `capability_expired` on a refusal of that kind (two new `SshClosed.reason` strings, the operator's pick) and `error` on any other, beside the engine's own `capability.checked` or `capability.denied` row and the guard's `clean = false` `ssh.stream_closed` row, with no new audit kind, field, tag or error code; deviations: the expiry arm is folded in (the operator's pick); a dial that the pre-switch re-check refuses keeps a first-seen host-key pin, because the pin rung comes first so that a revoke landing during it is still judged (the pin is a trust record about the target, not authority); the revoke-elsewhere pin was strengthened after the first splice batch (8797106e), because as first committed it passed without any re-check; the normative texts that list the reasons and the ladder (`docs/architecture/invariants.md`, the comment in `proto/ipc.proto`) are edited in the same change, in wording the operator approved; pinned by four tests in `crates/proxenos-kernel/tests/integration/ssh.rs` (`a_live_ssh_relay_is_cut_when_its_dial_capability_is_revoked_from_another_session`, `a_revoke_during_the_dial_refuses_before_the_switch`, `a_revoke_elsewhere_leaves_a_live_ssh_relay_up`, `a_live_ssh_relay_is_cut_when_its_dial_capability_expires`), each proved to discriminate: splice S1 (`c4868724f945992d`, the relay's refusal arm made `pending()`) at 4d818649: discriminate `20261129-054619Z-63108-000000` MET, 2 selected / 2 failed; splice S2 (`70402e7a2533d964`, the pre-switch re-check off) at 4d818649: discriminate `20261129-054700Z-64780-000000` MET, 1 selected / 1 failed; splice S3 (`6ac5e86721690ddf`, the re-check's refusal ignored before and after the switch) at 4d818649: discriminate `20261129-054726Z-65917-000000` MET, 3 selected / 3 failed; splice S4 (`6924fe1f0392865e`, the pass's expiry dropped) at 4d818649: discriminate `20261129-054741Z-66375-000000` MET, 1 selected / 1 failed; control `20261129-054814Z-67927-000000` VIOLATED, 5 selected / 0 failed; splice S7 (`1f2a829a46737f0a`, a passing re-check cuts) at 8797106e: discriminate `20261129-055709Z-6464-000000` MET, 1 selected / 1 failed; control `20261129-055716Z-6869-000000` VIOLATED, 1 selected / 0 failed; residuals: the subscribe-before-check order, and a re-check dropped mid-append when a relay direction ends at the same instant, are argued, not tested; each passing re-check writes one `capability.checked` row per live relay per revocation anywhere on the daemon, and a session close is itself a revocation (the session-close cascade moves the generation once per root), so routine session closes add `capability.checked` rows for every live host ssh relay (read from the code, not measured; owed/release-readiness/t13/113).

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
