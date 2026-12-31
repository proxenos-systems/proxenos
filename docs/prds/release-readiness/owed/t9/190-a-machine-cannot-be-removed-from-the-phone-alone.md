# owed/release-readiness/t9/190 — A machine cannot be removed from the phone alone
> **Status:** Owed
> **Kind:** deferred-feature
> **Owed-because:** later-phase
> **Filed:** 2026-12-31 — operator, on `t9/99` (2026-12-30); blocks no
> release; wanted before the public store release

## The gap

To remove a machine that is in use, a person needs a computer twice. A computer
makes the request file that the phone signs, and the signed member list goes back
to one machine by hand. A person who has only the phone cannot remove a machine
that was lost or stolen.

## Bounds

- A machine that still waits for its join code can be left out on the phone
  alone, but the new list still has to be carried.
- One machine that has the new list is enough: it hands it to the others that
  can reach it, and to a relay that keeps a list (`t9/99`).
- The certificate of a machine that nobody removed ends at most 90 days after the
  phone last signed for it.

## Candidate fix

1. **The phone makes the request.** Its own renewal request can leave a machine
   out already; the app allows that only for one that waits for its join code.
   This step needs no network and helps on every mesh: what is left is to carry
   one file. Which requests the phone composes is a rule in `invariants.md`.
2. **The phone hands the list to a relay that keeps one.** Each machine in session
   with that relay's coordinator takes it from there today. It needs an amendment
   of ADR 0028's snapshot door, whose sender must be a member, a change of the
   phone app's bounded egress, and a security review. The relay keeps the list in
   memory, so a restart before a machine took it loses it (`t13/48`).
3. **On a free relay, or without one,** the file is still carried.
