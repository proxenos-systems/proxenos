# future/0116 — the grant-set aging warning names only the set's age

> **Status:** Open
> **Kind:** defect
> **Severity:** trivial
> **Blocking:** Not blocking; wording and observability only, no behaviour
> change. The advisory band in
> `crates/proxenos-kernel/src/grant_plane.rs` `aging_check` has TWO
> triggers — the installed set being over half its effective staleness
> ceiling, OR the seat's own certificate expiring within that same half —
> exactly as ADR 0029 decision 4 specifies. The WARN that
> `crates/proxenos-daemon/src/grants/install.rs` `check_aging` emits names
> only the first: "the installed grant set is over halfway to its staleness
> ceiling; re-run the ceremony before it starts denying". With this fleet's
> 30-day seat certificates against a 90-day local staleness ceiling, the
> second trigger is ALWAYS satisfied (with 90-day certificates, from a phone
> build carrying `future/0130`'s 2026-10-11 change, it fires from day 45
> instead), so every seat logs the warning on
> every boot — observed at `age_secs 1` on the G3 rig, where the set was
> seconds old. Remedy: say which trigger fired, and carry a discriminator
> on `grant.set_aging` so a reader of the chain need not compare
> `age_secs`, `effective_ceiling_secs` and `cert_not_after_unix` by hand.
> Recorded at the gortyn/3.4 close (`M3.4-real-fleet.md` §Findings 6).

The row itself is not wrong: `GrantSetAgingPayload` carries `seq`,
`issued_at_unix`, `age_secs`, `effective_ceiling_secs`, `ceiling_source`
and `cert_not_after_unix`, so every input to the predicate is on the
chain. What is missing is which of the two disjuncts was true —
`ceiling_source` answers a different question (whether the signer's
`refresh_interval_secs` or the local maximum set the ceiling), and the
message's prose asserts the age half unconditionally.

The cost is real but small, and it is the cost of a warning that cries
wolf: an operator who reads "the set is over halfway to its ceiling" on a
set installed an hour ago learns to ignore the line, and the day the age
half genuinely fires it reads identically. The latch keeps it to one row
per installed set rather than one per tick, so the chain is not flooded;
the noise is in the log and in the reader's trust.

Remedy shape, when it is taken: extend the message to name the trigger
("the seat certificate expires within half the ceiling" / "the installed
set is over half its ceiling" / both), and add an append-only
discriminator field to `GrantSetAgingPayload` rather than a new audit kind
— `grant.set_aging` stays one of the three `grant.*` kinds. Pin it with a
table over the four (age-in-band × cert-in-band) combinations, each
asserting the emitted trigger, and splice each disjunct out to watch its
row change. No verdict reads this field; the band stays advisory in every
posture, including `off`.
