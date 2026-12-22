# owed/release-readiness/t9/71 — a mint's seal check and its insert share one hold by reading only

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** Gate RELEASE (the operator's ruling, rr-owed-verify-seal-rows-1).
> **Filed:** 2026-11-18 — rr-owed-verify, from #865's proof of owed/release-readiness/t13/11's
> "under the same lock" clause, on the operator's ruling (rr-owed-verify-seal-rows-1); number
> assigned by proxenos-cf
> **Fixed:** PR #983 (2026-12-21) — shipped crates/proxenos-capabilities/src/seal.rs::MintPermit; deviation one compile_fail doctest per mistake and not one per mint path, because a doctest compiles as an outside crate and cannot see the paths' bodies, and two limits stand (SessionSeal::new is public, so another crate can build its own empty seal, and the insert does not compare the row's binding and issuer with the permit's); pin crates/proxenos-capabilities/src/seal.rs::MintPermit; run 20261222-004131Z-77788-000000 MET 3/1; applies when always

## The gap

t13/11's close text says each capability mint path refuses a sealed session "under the same lock"
as its store insert and its audit row. #865 proved half of that clause. Splices 11-G, 11-H and 11-I
showed that on all four mint paths the seal's hold lasts through the audit row.

The other half is that the seal check reads the same hold the insert runs under. That is held only
by how the code is written. In `crates/proxenos-capabilities/src/engine.rs`, `issue`,
`issue_from_template` and `attenuate` each take `self.sealed.read()`, pass the guard to
`refuse_sealed`, and then insert and emit while the guard is still in scope (`:323-328`,
`:339-363`, `:376-405` at 68a3636c). Nothing ties the insert to the guard the check read.

A change that checked under one hold, or before taking it, and inserted under another would pass
every test in `session_seal_table.rs`, the four `*_holds_the_seal_off_until_its_row` tests
included. The operator accepted this half as checked by reading, for #865 only.

## Bounds

- Today's code is correct as read. The gap is that a later edit could break it with no test or
  compiler error to say so.
- A mint that slipped past the seal this way would be live under a closed session: t13/11's own
  failure, the one the seal exists to prevent.

## Candidate fix

- By construction, so the compiler enforces it: the seal check yields a token or guard that
  borrows the read side, and the store insert on a mint path requires that token. A check under
  one hold followed by an insert under another, or by an insert with no hold, then does not
  compile.
- A `compile_fail` doctest per path would pin it. The capability crate already uses that pattern
  for `CapabilityCheckPass`.

## Shipped

The seal check returns a `MintPermit` that owns the read side of the seal, and the store's only
insert takes one, so an insert after the permit is dropped, or with none, does not compile. The
engine builds each row from the permit. Nothing changes at run time. The permit cannot stop an insert
that is already running when its caller is dropped. No path in proxd drops a mint without also dropping
the close (owed/release-readiness/t13/10).

The cited batch, at b47311c3 on macOS, predictions frozen first. Controls, each VIOLATED:
`20261222-004121Z-75216-000000` (4 passed), `20261222-004124Z-75902-000000` (1) and
`20261222-004126Z-76253-000000` (5). Splices, each MET at the predicted test and message:

- the permit is `Copy` and holds nothing: `20261222-004131Z-77788-000000`, 3 passed, 1 failed (the
  insert after the drop compiles);
- the insert asks for no permit: `20261222-004135Z-80097-000000`, 0 passed, 1 failed;
- the permit's fields are public: `20261222-004138Z-81440-000000`, 3 passed, 1 failed (the permit
  built by hand compiles);
- the permit holds no lock: `20261222-004140Z-81899-000000`, 0 passed, 4 failed (the four
  `*_holds_the_seal_off_until_its_row` tests);
- `SessionSeal::admit` never refuses: `20261222-004146Z-82951-000000`, 0 passed, 1 failed (12 rows of
  `a_sealed_session_mints_nothing_on_any_path`).

Dropping the permit before the insert on each real path (`issue`, `issue_from_template`,
`attenuate`) fails `cargo check` with E0382. That is a compiler log, not a panoptest run.
