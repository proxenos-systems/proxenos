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

Requirements for the patch PR, from the door review's follow-up
(2026-09-08): capture the metadata from the EXACT installed-set `Arc`
the single verification used (`grant_plane.rs` `verify_against`), never
a second snapshot around the old API, and never a lock guard held
across the ledger await; report the metadata of the actual WINNING
grant — verification prefers uncounted grants before counted candidates,
so neither the first matching grant nor "any counted sibling" is right;
verify and spend once, leave denials without authorizing metadata, keep
the covered/retention reads non-spending, and keep off/audit/on,
denial types, membership and stale-denial behaviour unchanged; in the
signing producer the verification and the append stay together inside
the detached task. Pins, all three producers: a real-ledger barrier
after one durable spend, a strictly-newer empty set installed, resume →
the original grant id, `counted = true`, exactly one spent use; a
no-replacement control; an uncounted winner beside a counted sibling; a
counted winner after an exhausted sibling; the caller's membership
snapshot preserved; cancellation after the spend while the replacement
installs. `egress.rs`'s source-text tripwire recognises only the
current `.verify(`/`.verify_against(` spellings and would miss a wrapper
name — update it with the wrapper. See also `future/0114`.

## State on main, 2026-11-28 (the text above predates it)

The text above, the `Blocking:` line included, describes the producers before
two later fixes. The `counted` flag is now taken from the verdict's own spend,
judged against the set the verification captured, never re-read from the
installed set: at signing by 355161e6 (2026-09-18), and at egress and ssh
admission by dd9de77e (2026-09-22), each through `verify_with_spend` /
`verify_against_with_spend`. dd9de77e also widened
`no_daemon_call_site_wraps_a_verdict_in_a_cancelling_combinator` to the
`_with_spend(` spelling, the tripwire update asked for above. The pins that
exist: the kernel's
`counted_verdict_keeps_spend_metadata_across_replacement_during_ledger_await`,
and `a_counted_egress_stays_counted_when_a_newer_set_lands_mid_spend` and
`a_counted_admission_stays_counted_when_a_newer_set_lands_mid_spend`, each with
a parked fake ledger and a newer set that re-uses the grant id uncounted.

Not yet audited against the requirements above, on any producer: the spend on
the real SQLite ledger with a strictly-newer EMPTY set; a no-replacement
control; an uncounted winner beside a counted sibling; a counted winner after
an exhausted sibling; the caller's membership snapshot preserved; and
cancellation after the spend while the replacement installs. The item stays
Open until they are.
