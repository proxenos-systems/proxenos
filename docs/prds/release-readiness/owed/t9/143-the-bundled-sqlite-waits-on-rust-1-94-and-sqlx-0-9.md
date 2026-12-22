# owed/release-readiness/t9/143 — The bundled SQLite waits on Rust 1.94 and sqlx 0.9

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** None: the flaw needs a database file that a less trusted party wrote, and proxd and
> entitlementd open only their own. The advisory is an accepted risk.
> **Filed:** 2026-12-16 — the dependency-advisories lane, on the operator's ruling
> (rr-advisories-dispositions-1)

## The gap

RUSTSEC-2026-0459: SQLite before 3.54.0 can return uninitialized memory when a process opens a
database beside a `-wal` file whose page size differs. `libsqlite3-sys` 0.30.1 bundles an affected
SQLite, and 0.39.0 bundles a fixed one. `sqlx` 0.8.6 requires `libsqlite3-sys ^0.30.1`. `sqlx` 0.9.0
stops below 0.38; 0.9.1 is the first to admit 0.39, and it declares Rust 1.94, above our MSRV of
1.91. So the fix needs an MSRV raise and a sqlx port, in the root workspace and in `ee/`.

## Bounds

- proxd opens one database, `state.db` in its state dir: mode 0700 on Unix, owner and ACL judged on
  Windows. entitlementd opens only its own store.
- An owner who binds the state dir writable into a sandbox lets that sandbox write such a pair.
  Create warns about every state-dir bind and does not refuse it.

## Candidate fix

Not tried yet. It waits on a decision to raise the MSRV to 1.94 or later. Raise `rust-version` in
both workspaces, move `sqlx` to 0.9.1 or later and port `proxenos-store`, the crates over it and
entitlementd's store. `sqlx` 0.9.1 still admits `libsqlite3-sys` from 0.30.1 up, so check that the
locks hold 0.39.0 or later. The port re-proves that existing migration checksums still match. Then
remove both ignores and the table row.

`sqlx` 0.9 also makes a cancelled `begin_with` roll back by itself (read in 0.9.0, not run). After the port,
check whether the pool check of `owed/release-readiness/t13/181` is still needed.
