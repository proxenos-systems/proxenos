# future/0162 — A brokered sandbox is offered every covered key, whatever it dials

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Not blocking; authority is unchanged. At posture `on`, the
> brokered agent's identities answer lists every key the seat's
> `ssh-signing` records cover, to every brokered sandbox, whatever it is
> dialing. The guest's ssh then offers each listed public key to every
> server it reaches. Two costs follow: (a) each declared destination
> learns the public half of keys bound to OTHER destinations, and (b) at
> five or more covered keys a stock `MaxAuthTries 6` refuses a guest
> that does not set `IdentitiesOnly`. The sign itself stays bound: it is
> judged against the record's user and destination, over a verified
> session-bind. The door already holds the destination when ssh asks for
> identities, so a destination-aware answer is possible. It would amend
> the normative coverage filter, so it was filed at the gortyn/phase-5
> close, not built.
> **Trigger:** a seat whose records cover five or more keys, or a
> destination that must not learn another destination's key.
> **Related:** `docs/prds/gortyn/results/M5-fleet-ops.md` (finding 2),
> `docs/prds/gortyn/results/M5.4-real-fleet.md` (leg A's `root@` case),
> [future/0153](0153-a-harness-spends-the-brokered-ssh-agent-unprompted.md).

## What was seen

- **The fleet-ops window's control.** At the gortyn/5 fleet-ops window
  (2026-09-28), the GitHub control sandbox's `ssh-add -l` listed the new
  dedicated key (`17bkgg4G…`, bound to odin-dev for `dustin`) beside the
  GitHub key.
- **Leg A's `root@` case.** At gortyn/5.4, in a sandbox that declared only
  odin-dev, the guest offered BOTH keys to odin-dev in turn (17bk, then
  d0AF), and sshd refused `root`.
- **Every leg-A stream.** Each one's `agent.request` rows read
  session-bind (27) first, then the identities request (11) with
  `identities_answered: 2`, then the sign (13). So the destination IS
  bound before the list is answered.
- **Leg B, for contrast.** odin-dev's one covered key made its list a
  single line. There was nothing to leak.

## Why it is not a hole

The broker serves a sign only for a record whose destination host key
matches the session-bind and whose user matches the request. `p54probe@odin`
(a covered key, the right destination, the wrong user) was refused
`no_matching_grant` although sshd accepted the key. A sandbox that did not
declare a seat cannot reach it at all (row 5). The exposure is the PUBLIC
keys and the auth-attempt count, not a signature.

## The fix it wants

After a verified session-bind, answer identities with only the keys some
record binds to that destination, for any user. The door keeps the standing
union for an unbound request, so hosts that send no session-bind are
unchanged. This narrows the local door's identities answer (the standing
union of covered keys, invariants §Factor-signed grant plane), so it needs its
own normative text and a pin that a second destination's key is withheld.

The PRD's custody row said "declaring sandboxes … through the brokered
socket", which is narrower than the fact: every brokered sandbox on the seat
can ASK. It is corrected at the gortyn/phase-5 close.
