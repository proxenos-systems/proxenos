# future/0312 — An unreadable mesh snapshot is silent at a poll until restart

> **Status:** Open
> **Kind:** hardening
> **Blocking:** Not blocking. A mesh snapshot file that is there but cannot
> be read (macOS or Linux permissions, an I/O fault, a Windows lock that
> never lifts) gets no `mesh.snapshot_rejected` row, only one WARN after two
> failed polls in a row (since future/0102). proxd keeps the installed
> membership, so a snapshot that removes a member takes no effect, and while
> the file cannot be read, a restart refuses to start. The grant set's poller
> writes a row for the same case (the gortyn/phase-8 Astra round, operator
> ruling 2026-10-16); the snapshot's does not.
> **Trigger:** work on the mesh supervisor's snapshot tick or on the shared
> `RefusalLatch`, a snapshot found delivered unreadable on a seat, or the
> R27 emission-bound work (`future/0077`).
> **Related:** the gortyn/phase-8 code security review record (§The Astra
> pass: the operator's rulings, item 4, and the rulings round's pre-check);
> `future/0077` (bounding remote-driven refusal rows).

## What is there today

**Note, 2026-12-27 (future/0102).** Since that change the snapshot tick logs one
WARN when the file cannot be read at two polls in a row; the next one comes only
after a poll without that failure. Still open: there is no
`mesh.snapshot_rejected` row, and the read-failure budget is not shared with the
grant set's poller. The text below is as filed.

The supervisor's snapshot tick reads `snapshot.bin` through
`proxenos_ipc::read_trusted_file_and_dir`, then passes the read to
`RefusalLatch::judge`. A custody refusal (Windows) gets one WARN per
refused file. Any other failure gives `(None, None)`, so `core.on_tick(None)`
keeps the installed snapshot and nothing is logged.

The grant-set poller (`grants::install::GrantSetPoller::on_read`) reports
both cases. A custody refusal appends `grant.set_rejected{custody_refused}`.
Any other failed read appends `read_failed`. Both rows are budgeted per
refused file; a Windows sharing or lock violation counts only when the file
is still held at the next poll. Its read-failure budget lives in the poller,
beside the shared latch, and is not shared with the snapshot tick.

At startup both files already refuse: a snapshot or grant set that is there
but unreadable refuses the start on every OS.

## Why it was not done in the Astra round

Ruling 4 covered the grant set. The snapshot path is pre-existing and was
not in the ruling, and reaching it meant changing the shared latch in
`proxenos-ipc` and the supervisor in `proxenos-mesh` at the round's review
cap. The runbooks' copy-check line ("after copying, check that proxd's
account can read them") covers the operator path meanwhile.

## The fix shape

- Move the read-failure budget into `RefusalLatch`, so that `judge` returns
  a read failure as well as a custody refusal. Both pollers then share one
  budget rule; today it is written twice.
- WARN on the snapshot tick, once per refused file, exactly as for the grant
  set: the same held-lock rule and the same re-arm (any read that lands, or
  an absent file). The held-lock rule needs the latch to remember whether
  the last poll was held. The repeat-row noise this inherits is
  `future/0313`.
- Whether the snapshot also gets a `mesh.snapshot_rejected` row is a design
  choice: its reason vocabulary is append-only and `RejectionThrottle`
  bounds it per source.
