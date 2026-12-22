# owed/release-readiness/t13/193 — A session close leaves its grants live when the store does not answer

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** second-opinion
> **Blocking:** After 1.0 (operator, 2026-12-21).
> **Filed:** 2026-12-22 — what is left of owed/release-readiness/t13/15 after its fix (`fix/revoked-handle-and-close`)

## The gap

A session close revokes the session's capabilities and then closes the session. If the database does not answer, the revokes fail, the kernel logs a WARN, and it closes the session all the same. Nothing tries again later.

There are three ways to it. If the close's own read fails, nothing is revoked. If the database fails during the revokes, each root that fails stays live, with what is below it. If it fails after the roots, everything not tried yet stays live.

`check` compares a capability's stored session with the caller's and never asks whether that session is still open. So a live egress tunnel, a mesh dial, an agent connection or a credential handle that rests on such a capability keeps its authority after the session ended.

## Bounds

- It needs the database to fail, or to stay locked past the busy timeout, at some moment of a close. A damaged row can do it too, but only to its own family of capabilities, those linked to it by derivation; the session's others are revoked (t13/15).
- The session is sealed first, so nothing new is minted under it (t13/11).
- The records are the kernel's WARN and an ERROR for each revoke that failed. If the close's own read fails, the WARN is the only one. A damaged row can leave no record at all.
- Seen on 2026-12-21, on one Mac seat whose database had stopped taking writes: the log names roots of closed sessions that "may still be live". The fix of that lockup removes the cause seen there, not this gap.

## Candidate fix

Unverified:

- Sweep: at startup, and at each pool reconcile, revoke the live capabilities of sessions that are recorded closed. The seal is in memory, so after a restart nothing else holds such a session shut. `owed/release-readiness/t13/10`'s startup sweep takes the sessions still recorded open, this one those recorded closed; one sweep can do both.
- Or let `check` refuse a capability whose session is closed. That costs a read on every check, and it needs the close to be recorded, which the same failing database can refuse.
- Retrying inside the close is not enough by itself: the close holds every mint out while it waits.
