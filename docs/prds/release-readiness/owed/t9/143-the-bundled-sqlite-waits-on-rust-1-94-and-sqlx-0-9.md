# owed/release-readiness/t9/143 — The bundled SQLite waits on Rust 1.94 and sqlx 0.9

> **Status:** Fixed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** **Gate RELEASE**: before the first public release (operator, 2026-12-27): the SQLite
> that we bundle, 3.46.0, is older than its makers recommend. The advisory below stays an accepted
> risk until the upgrade.
> **Filed:** 2026-12-16 — the dependency-advisories lane, on the operator's ruling
> (rr-advisories-dispositions-1)
> **Fixed:** PR #1147 (2026-12-28) — shipped deny.toml::libsqlite3-sys; deviation no test reads the
> version of the bundled SQLite, cargo-deny refuses an older one instead, and the pin covers the
> port, that the checksums of existing migrations still match; pin
> proxenos-store::the_checksum_does_not_depend_on_line_endings; run
> 20261228-190336Z-66122-000000 MET 0/1; applies when always

## The gap

RUSTSEC-2026-0459: SQLite before 3.54.0 can return uninitialized memory when a process opens a
database beside a `-wal` file whose page size differs. `libsqlite3-sys` 0.30.1 bundles an affected
SQLite, and 0.39.0 bundles a fixed one. `sqlx` 0.8.6 requires `libsqlite3-sys ^0.30.1`. `sqlx` 0.9.0
stops below 0.38; 0.9.1 is the first to admit 0.39, and it declares Rust 1.94, above our MSRV of
1.92. So the fix needs an MSRV raise and a sqlx port, in the root workspace and in `ee/`.

## Bounds

- proxd opens one database, `state.db` in its state dir: mode 0700 on Unix, owner and ACL judged on
  Windows. entitlementd opens only its own store.
- An owner who binds the state dir writable into a sandbox lets that sandbox write such a pair.
  Create warns about every state-dir bind and does not refuse it.

## Candidate fix

**Shipped in PR #1147.** `sqlx` 0.9.1 in both workspaces, with `libsqlite3-sys` 0.40.0, which bundles
SQLite 3.54.1. The oldest supported Rust is 1.98 (operator, 2026-12-27). `sqlx` 0.9.1 still admits
`libsqlite3-sys` from 0.30.1 up, so an entry in each `deny.toml` refuses one below 0.39.0. Both
ignores and the row in `docs/security-posture.md` are gone.

Five databases written by older builds open in the new one, with no row lost, and the older builds
read the result. The pool check of `owed/release-readiness/t13/181` stays: `sqlx` 0.9 rolls back a
dropped `begin_with` by itself, but not a transaction that a caller leaves open.

`remove_recipe` now reads its `DELETE` to the end, so a commit that fails is an error.
