# owed/release-readiness/t9/71 — a mint's seal check and its insert share one hold by reading only

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** Gate RELEASE (the operator's ruling, rr-owed-verify-seal-rows-1).
> **Filed:** 2026-11-18 — rr-owed-verify, from #865's proof of owed/release-readiness/t13/11's
> "under the same lock" clause, on the operator's ruling (rr-owed-verify-seal-rows-1); number
> assigned by proxenos-cf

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
