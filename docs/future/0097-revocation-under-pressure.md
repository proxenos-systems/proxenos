# future/0097 — Revocation ergonomics under pressure

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking. The revocation *mechanism* ships and is recorded
> working; what is missing is an approval path in front of it that a human can
> complete in seconds rather than a minute. Depends on ADR 0034 for the doctrine
> (a screenless factor may decide authority-reducing operations). Fleet-wide
> delivery came with future/0102.
> **Note:** Recorded 2026-08-18 from the Proxenos × nono assessment. The
> comparison scored revocation as a genuine strength and the panel still flagged
> the incident-response path: the security property is excellent and the time to
> exercise it is wrong. This entry proposes the mechanism rather than only
> recording the tension.
> **Trigger:** the first fleet-SSH grant in real use (gortyn/2 onward), or any
> continuous capability per ADR 0032 — both create long-lived streams where
> revocation must interrupt something in flight. Whichever comes first.

## The gap

Revocation works. `install_if_greater` makes revocation-by-omission
irreversible at the seat, the install computes `revoked_grant_ids` across the
swap so the audit says *what* was revoked and not merely that something was,
a strictly-newer install wakes the mesh sweep through `GrantSweepClient`, and
the every-tick sweep is the backstop when it does not. Teardown of live
connections is shipped and recorded — byzantion/1.3 landed the daemon-side
revoked-live-connection teardown with a live run closing both directions
(`we_dialed_closed_on_revoke` and `they_dialed_closed_on_revoke` both green),
and byzantion/4.3 extended it so inference connections register both directions
precisely so a revoked peer's in-flight generation dies from either side.

The gap is entirely in front of that machinery. Today the only thing that can
produce an installed grant set is a phone ceremony: compose, Face ID, sign,
deliver. That is correct for granting and it is the wrong shape for an
emergency. "Something looks wrong, cut my ops agent's SSH to frigg **now**"
becomes find-the-phone, unlock, open the app, compose a diff, approve. A minute,
optimistically, and it is a minute during which the thing you are worried about
is still running.

The asymmetry worth naming: granting authority should be deliberate and
therefore slow. Removing it should be as fast as deciding to. Today both cost
the same, because both go through the same door.

## What the tree actually supports today

Worth stating precisely, because the proposal's cost is mostly a function of
what is already there.

- **Distribution is a file poller, and it is the only source.**
  `GrantSetSource` registers three arms from birth — `File`, `Coordinator`,
  `Publish` — and the doc comment is explicit that only `File` exists, with the
  other two carrying `dead_code` allowances so the distribution paths land as
  values on a frozen vocabulary rather than as a second installer. So there is
  no fleet propagation of grant sets at all right now; each seat reads its own
  artifact at `[grants].set_path`.
  *Since 2026-12-27 (future/0102)* sets also travel from seat to seat
  (`GrantSetSource::Peer`), so a new set reaches the fleet without `Publish`. The
  `Coordinator` and `Publish` arms are still unused.
- **The local install gate is monotone and refuses rollback.** A candidate at
  `seq <= installed` returns `RollbackRefused`, so a replayed older set cannot
  restore a revoked grant.
- **The sweep's grant-coverage clause is scoped to `ConnKind::Ssh`.** Membership
  loss kills any connection of any kind; *grant* coverage loss kills only SSH
  connections, using `any` over the connection's recorded `admitted_services`
  because there is no per-stream teardown primitive. A connection with zero
  recorded admissions survives, which is correct — nothing has been consumed on
  it.
- **A stale set denies everything in a class**, and `effective_staleness_secs`
  is `min(signer-declared, locally-configured)`, narrow-only.

## The proposal

**A suppression assertion: a distinct signed artifact that can only subtract.**

A screenless factor signs a small artifact naming grant ids (or a class, or a
seat) to suppress, plus a monotonic counter and the scope it applies to.
Verifiers compute effective authority as `installed ∩ ¬suppressed`. It is a
different artifact type from a grant set, and the reason is structural rather
than stylistic: **a suppression has no encoding for *add***, so a compromised
composer holding a screenless factor's signature has nothing to swap it into
that widens anything. That is ADR 0034 decision 3 made concrete, and it is what
lets a token participate at all without reopening the hole `future/0063` closed.

Deliberately *not* proposed: having the token sign a **grant set** with the
grant omitted. A set is a full inventory, and a screenless factor signing an
inventory is exactly the ordinary-ceremony-signer role 0063 refuses. The
subtractive artifact exists so that refusal can stand.

### Scope, and what PIN is for

Per ADR 0034 decision 6, the authentication tier scales with blast radius, not
with approval depth:

- **Touch alone** — suppression scoped to the endpoint the human is physically
  at. Local effect, immediate, no distribution needed.
- **PIN + touch** — fleet-wide suppression, distributed to every seat.

Both are the same approval tier and both are reducing-only. The PIN is
proportionate to what a stolen token could cost.

### Stickiness, and the rollback question

The obvious failure mode: emergency-suppress on Tuesday, run a routine phone
ceremony on Wednesday that installs seq+1 still containing the grant, and the
grant silently comes back. That is a real hazard and the answer is asymmetry:

**A screenless factor may set a suppression; only a trusted display may lift
one.** A suppression survives subsequent grant-set installs and is cleared only
by an explicit, phone-rendered act naming the suppression being lifted. Emergency
revocation is cheap; un-revocation is deliberate. Both are hard in the direction
they should be hard in.

This also keeps the two planes honest about what they mean. The installed set
says what the phone last authorized. The suppression set says what a human on
the ground has since taken away. Collapsing them would make the phone's diff
screen render something the phone did not decide.

### Propagation

Fleet-wide suppression needs a delivery path, and the tree already names the one
to use: the `Publish` arm of `GrantSetSource`, or a sibling of it carrying the
suppression artifact. The shape the installer module documents for coordinator
parity applies unchanged — the supervisor emits a mesh event, the daemon's
existing pump calls one installer with a different source value.

Until that lands, the honest reduced increment is **touch-scoped local
suppression only**: no distribution, no new wire artifact beyond a locally-held
signed file, and the operator revokes at the seat that matters. That is a
smaller feature that delivers most of the incident-response value, and it is
buildable before `Publish` exists.

### What actually gets interrupted

The teardown story is inherited and partial, and the partiality should be
stated rather than discovered:

- **SSH connections** — covered. The grant clause re-checks `admitted_services`
  and kills the connection when coverage is lost.
- **Membership-level removal** — covered for every connection kind.
- **Everything else** — a suppression denies *new* operations in the class and
  does not interrupt an in-flight one, because outside `ConnKind::Ssh` there is
  no grant-coverage teardown clause. For inference this is partly mitigated by
  the protocol-level progress heartbeat; for a continuous capability under
  ADR 0032 it would not be, and that ADR owes the teardown primitive.

## The real risk: revocation as denial of service

An attacker holding the token can suppress everything. This is the design's
sharpest edge and it deserves a straight answer rather than a mitigation list.

**The damage is bounded to availability.** A suppression cannot widen authority,
cannot exfiltrate anything, and cannot alter what the phone authorized. The
worst outcome is a fleet that refuses to do work — which is also, precisely, the
outcome the legitimate emergency path is *for*. A control that can stop
everything is doing its job; the question is only who may pull it.

**It is recoverable, and recovery needs the factor the attacker does not have.**
Lifting a suppression requires the trusted display. A stolen token cannot undo
its own damage, and the owner can: phone-revoke the token's provenance from the
authorized signer set, then lift its suppressions. The recovery ordering matters
and should be written into the runbook — revoke the signer first, or the
attacker re-suppresses behind you.

**Three bounds worth building in anyway:** the monotonic counter makes a
captured suppression unreplayable; PIN gates the fleet-wide scope so a
casually-lifted token is limited to one endpoint; and the audit records the
factor provenance on every suppression, so the forensic question "which token
did this" is answerable without inference.

What is explicitly *not* claimed as a mitigation: rate limiting. An emergency
control that refuses the fourth revocation in a minute is broken for its primary
purpose.

## Open questions

- **Does a suppression expire?** Expiry limits a stolen token's blast radius and
  it also silently restores authority, which is the failure mode this entry
  exists to prevent. Current lean: no expiry, and the stolen-token case is
  handled by revoking the signer rather than by outliving it.
- **What is the suppression's granularity?** Grant id is the precise answer and
  requires the human to know an id. Class-and-principal is coarser and is what
  someone under pressure can actually name. Probably both, with the coarse form
  being what the UI offers.
- **Does a suppression need to be legible on the phone?** It should be — the
  phone's view of "what this fleet may do" is wrong if it renders the installed
  set without the suppressions over it. That is a `future/0096` concern as much
  as this one's.

## References

- ADR 0034 — the approval doctrine: the direction-of-authority rule, the two
  tiers, and PIN as a blast-radius gate.
- ADR 0029 — the grant plane, install-iff-greater, revocation by omission.
- ADR 0032 — continuous capabilities, which owe a teardown primitive this entry
  depends on for anything outside SSH.
- `future/0096` — denial legibility; a suppressed authority must be explicable.
- `future/0063` — the trusted-display gate; the subtractive artifact exists so
  its refusal of the ordinary-ceremony-signer role can stand unchanged.
- byzantion/1.3 (revoked-live-connection teardown) and byzantion/4.3 (inference
  connections registered both directions) — the shipped teardown this builds on.
