# future/0317 — A byte-range lock at boot refuses startup at once

> **Status:** Open
> **Kind:** defect
> **Severity:** low
> **Blocking:** Not blocking. Availability only: a byte-range lock on a mesh trust file at boot refuses startup at once (fail-closed); a restart-loop seat recovers.
> **Origin:** owed/gortyn/phase-8/02

## The gap

A Windows boot read of the mesh root, the snapshot or the grant set treats only a sharing violation
(os error 32) as a held file. `proxenos_ipc::dir_custody::is_sharing_violation`
(`crates/proxenos-ipc/src/dir_custody.rs`) is the predicate that `retry_boot_read` retries on,
up to `BOOT_READ_ATTEMPTS` (ten, about a second). A byte-range lock (os error 33,
`ERROR_LOCK_VIOLATION`) on one of those files therefore refuses startup on the first attempt,
while the grant-set POLL treats both 32 and 33 as held (`grants::install`'s
`ERROR_LOCK_VIOLATION` arm, `crates/proxenos-daemon/src/grants/install.rs`).

Recorded as a stated residual in `phase-8-code-security-review.md` §The Astra pass (the residual
list) and §The #676 review round (finding 2). The doc fix `34b57811` corrected the `on_read` doc
and ruling 4. The boot behaviour was left as it was.

Bounds: availability only. The refusal is fail-closed, and nothing is read or trusted. A seat run
by a restart loop (mjolnir's `run-seat.ps1`, every 10 s) recovers once the lock is released.

## The likely fix

Retry 33 at boot exactly as 32 (one predicate shared by the boot retry and the poll), with a table
row for each error in both paths.
