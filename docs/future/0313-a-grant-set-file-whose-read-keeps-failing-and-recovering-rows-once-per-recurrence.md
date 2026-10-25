# future/0313 — A grant-set file whose read keeps failing and recovering rows once per recurrence

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Not blocking. A polled grant-set file that is there but
> was never read appends `grant.set_rejected` (`custody_refused` or
> `read_failed`) once per refused file, and any read that lands re-arms the
> budget. So a file whose read keeps failing and recovering (flaky storage,
> a network mount, a tool that holds it past a poll now and then) rows once
> per recurrence, and the audit chain has no prune. A file that is not read
> while its version keeps changing rows every poll, about 17,280 rows a day
> at the 5 s default: an account that can touch or append to a refused
> file, a holder that keeps writing under its hold, or any writer of a file
> proxd's account cannot read (#676's narrowed review). Neither is silence:
> the operator ruled noise over silence (2026-10-16) after each tighter rule
> tried let a new, unread version go unreported, and added no rate bound in
> #676's narrowed review (a candidate below).
> **Trigger:** a seat whose chain shows recurring `read_failed` or
> `custody_refused` rows on an unchanged file, or rows every poll on one
> file, the R27 emission-bound work
> (`future/0077`), or the shared-latch work of `future/0312`.
> **Related:** the gortyn/phase-8 code security review record (§The Astra
> pass: the operator's rulings, item 4; the rulings round's pre-check and
> its delta; §The #676 review round, the narrowed review); `future/0077`;
> `future/0312`.

## What is there today

`grants::install::GrantSetPoller::on_read` keys each budget on the last
reported refusal or failure plus the file's version (modification time and
length). A different failure or a new version rows again. Any read that
lands, or an absent file, re-arms both budgets. A Windows sharing or lock
violation is quiet at its first poll and is a failure like any other from
the next.

The version is part of every key, so the budget bounds no writer that
keeps changing it. On Windows, an account that a refused file's DACL
grants write access can touch it (`SetFileTime`) or append a byte each
poll, and each poll then rows `custody_refused`. Any writer of a file
proxd's account cannot read does the same through `read_failed`. A
holder that keeps writing under its hold rows `read_failed` each poll from
the second held poll: R-B stopped that, and its revert (below) brought it
back.

## The options already rejected

The rulings round built two tighter re-arms and reverted both, because
each opened a silent path for a revocation:

- **Re-arm only on new bytes** (the pre-check's R-A). A failure whose
  metadata was unreadable too had no version, so after a same-bytes read a
  later unreadable delivery of a NEW set was the same failure: silent (the
  delta's D1). On a parked seat, which records no judged bytes, it also
  lost its noise cut (D3).
- **Key a held lock on the version the hold began on** (R-B, as amended).
  A revocation written into the file under a hold that began on the old
  version matched an earlier hold of that version: silent (D2).

## What a fix would need

A bound that suppresses a repeat row only when proxd can prove the unread
version is one it already reported, and never across a version it cannot
see. Candidates are a rate bound on repeat rows of one reason (the R27
`RejectionThrottle` shape), or a row that summarizes recurrences since the
last one. Either needs a design choice about what the chain must still show
when a revocation is held back.
