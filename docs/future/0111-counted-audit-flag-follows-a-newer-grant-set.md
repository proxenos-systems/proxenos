# future/0111 — the `counted` audit flag can follow a newer grant set

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking. The three grant-plane audit producers —
> `crates/proxenos-daemon/src/grants/signing.rs`, `grants/egress.rs` and
> `ssh.rs` — read whether the authorizing grant declares a `use_count`
> off the CURRENTLY installed set after `verify` returns, while `verify`
> itself captured its set before awaiting the durable ledger spend. A
> strictly-newer set installed in that gap makes the row say
> `counted = false` although a use was durably spent; the grant id, the
> verdict and the ledger are all correct. `egress.rs` documents this as
> the deliberate cost of keeping ADR 0029's verify seam narrow.
> Surfaced by the gortyn/3.2 independent door review (its Q4, 2026-09-08)
> with a paused-ledger probe on the real SQLite ledger; the operator chose
> to record it rather than widen the grant plane inside the door's PR.
> Remedy: an ADDITIVE kernel result wrapper carrying the counted metadata
> from the verifier's own snapshot through all three producers, pinned by
> a paused-ledger + concurrent-install regression; moving a caller's
> lookup earlier is insufficient. Its own patch PR; trigger: the first
> live grant-set replacement under load (the seq-4 ceremony window).

The audit row's `counted` boolean is descriptive metadata for the reader
of the row, not an input to any verdict, so nothing downstream decides on
it; the wrong value is a reading nuisance until fixed.
