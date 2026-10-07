# future/0210 — A seat cannot show how many asks wait in a sandbox's line

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking. Each sandbox that may ask for a touch has ONE line (`SandboxLine`,
> H1): its head waits out the backoff (H2) or the seat's one sheet, and the rest queue behind
> it. Nothing reads how many asks are queued, whether a sheet is up, or whether a backoff is in
> force, except through the rows those asks write when they END. So the gortyn/6.5 live drain
> (2026-10-06) could not show that its 31 queued asks were still queued when SIGTERM landed: a
> withdrawal can sit behind audit I/O, and a client can be alive without having enqueued. The
> record says `live_saturated_occupancy = unproved`; the operator accepted it as limited (the 6.5
> design's ruling R-H, 2026-10-06), with the in-process pin (`ask_tests.rs`) as the occupancy
> evidence and this ticket for the gap.
> **Trigger:** the next live drain measurement, or the next change to the status read (with
> [`0206`](0206-a-seat-shows-no-audit-growth-or-who-writes-it.md)).
> **Related:** `docs/prds/gortyn/results/M6.5-real-fleet.md` (the drain), `docs/prds/gortyn/phase-6-touch-approval.md`
> (P6-21, H1, H2), [`0206`](0206-a-seat-shows-no-audit-growth-or-who-writes-it.md) (counts on
> the same read), [`0169`](0169-a-sandbox-controls-the-rate-of-its-own-audit-rows.md).

## The shape

Per sandbox, on an owner-session status read: the asks queued, whether the head holds the sheet,
and the backoff in force with when it reopens. Counts only: no key, destination or user, so
nothing new about the ask leaves the line. The numbers are this seat's own data, read on the seat;
no relay carries them.

A live drain would then read the counts just before the signal and assert "32 outstanding" from
the daemon itself, rather than inferring it from the guests' timestamps. The read is a snapshot
(an ask can leave between it and the signal), so the record still states the gap between the
read and the signal, as it states the signal bracket today.

A new field on the read is an append-only proto tag; no audit kind.
