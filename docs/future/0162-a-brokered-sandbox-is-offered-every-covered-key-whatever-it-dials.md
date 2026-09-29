# future/0162 — A brokered sandbox is offered every covered key, whatever it dials

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Not blocking; authority is unchanged. At posture `on`, the
> brokered agent's identities answer lists every key the seat's
> `ssh-signing` records cover, to every brokered sandbox, whatever it is
> dialing. The guest's ssh can offer keys bound to OTHER destinations
> before authentication succeeds or the server's attempt limit is reached.
> That exposes those public keys and can exhaust `MaxAuthTries` (default
> 6) before the right key is tried. Five covered keys alone do not imply
> refusal: key order, acceptance and other attempts matter. The sign itself stays bound: it is
> judged against the record's user and destination, over a verified
> session-bind. In the observed SSH authentication exchanges the door held
> a verified destination before identities, so a destination-aware answer
> is possible for those bound requests. It would amend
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
- **Leg-A streams that reached SSH authentication.** Their `agent.request` rows read
  session-bind (27) first, then the identities request (11) with
  `identities_answered: 2`. A sign (13) follows only when sshd accepts a
  key: `root@` has no sign. The allowed login offers just the first key
  before succeeding; `root@` offers both. The observed destination was
  bound before the list was answered; this is not a requirement on every
  agent client. The preflight's `ssh-add -l`, for example, requests an
  unbound list.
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

OpenSSH 10.0p2's [identity-list path](https://github.com/openssh/openssh-portable/blob/V_10_0_P2/sshconnect2.c#L1530)
attempts session-bind before listing, but still lists if binding fails.
The broker must inspect its verified connection state rather than assume
this ordering establishes a destination. The server's
[MaxAuthTries](https://man.openbsd.org/sshd_config#MaxAuthTries) bounds
authentication attempts, not the number of covered keys in the agent.

After a verified session-bind, answer identities with only the keys some
record binds to that destination, for any user. The door keeps the standing
union for an unbound request, so hosts that send no session-bind are
unchanged. This narrows the local door's identities answer (the standing
union of covered keys, invariants §Factor-signed grant plane), so it needs its
own normative text and a pin that a second destination's key is withheld.

The PRD's custody row said "declaring sandboxes … through the brokered
socket", which is narrower than the fact: every brokered sandbox on the seat
can ASK. It is corrected at the gortyn/phase-5 close.
