# owed/release-readiness/t13/113 — every revocation adds an audit row per live relay or tunnel

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** fix-optimization
> **Blocking:** After 1.0 (rr-k2-tracker-texts-1).
> **Filed:** 2026-11-29 — the grant-plane-live lane, from the operator's pick on the audit rows its fix of owed/release-readiness/t13/14 adds; number assigned by the orchestrator

## The gap

A live egress tunnel (owed/release-readiness/t13/04) and a live host ssh
relay (owed/release-readiness/t13/14) both re-judge the capability they were
admitted under whenever the capability engine's revocation generation moves.
The generation moves once per revocation anywhere on the daemon, each root of
a cascade included, and a session close is itself a revocation: the
session-close cascade revokes the closing session's capabilities. So every
revocation, a routine session close included (a CLI command finishing, the
short session `proxenos-ssh` opens to read host keys), makes every live relay
and tunnel run `check` once. A check that passes writes one
`capability.checked` row and moves nothing on the wire. A re-check that fails
for a reason other than its capability being revoked or expired, a transient
store error included, cuts every live relay (`SshClosed` reason `error`) and
every live tunnel that re-checked.

This is read from the code, not measured.

## Bounds

- A passing re-check changes no verdict and no byte; the rows are the cost.
- The rows scale with the number of revocations times the number of live
  relays and tunnels at that moment.
- A daemon with no live relay or tunnel writes none.

## Candidate fixes (unverified)

- First, measure: the rows written per session close per live relay or
  tunnel, and a day's growth with a few relays and tunnels held open.
- Measure how often a re-check fails for a reason other than a revoked or expired capability; the candidate fix is a short, bounded retry before the cut, on both doors.
- Then bound it; the shape is this item's to propose. The fix keeps every
  re-check that can refuse: it never lets a revocation that reaches a live
  relay's or tunnel's capability go unjudged.
