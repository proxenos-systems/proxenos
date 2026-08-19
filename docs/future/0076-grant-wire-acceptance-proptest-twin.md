# future/0076 — a broad grant-wire acceptance proptest twin

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** Nothing. The canonical wire language is enforced and
> evidenced today; this is about property-shaped breadth on top of the
> existing table + frozen-stem coverage, per the house both-kinds rule.
> **First flagged:** gortyn/1.1 Chunk E (2026-08-18), the phone-increment
> plan's deferred list.
> **Owner:** founder

## What exists today

The grant plane's canonical wire language (the manifest's eight scan
rules, `crates/proxenos-mesh-cert/tests/vectors/README.md` §"The
canonical wire language") is pinned three ways: the production scanner's
own unit arms, the independent reference derivation's synthetic per-rule
arms (`every_scan_rule_and_exemption_fires_on_synthetic_messages` —
each rule in isolation, each rule-7 exemption boundary), and the frozen
canonical-encoding stems executing rules 1/4/5 from committed bytes at
their exact failure granularities. Acceptance breadth comes from the
committed acceptance stems plus the external-seam round-trip proptest in
`proxenos-grants` (arbitrary valid record/set → signing bytes →
assemble → verify — the value plane, not the wire grammar).

## The deferred twin

A proptest over the WIRE grammar itself, two directions:

1. **Acceptance:** arbitrary valid grant records/sets (arbitrary field
   values, arbitrary unknown fields within rule 7's latitude — unknown
   tags, any legal wire type, repeats, interleaved positions) encode,
   re-sign, and must scan clean and verify with unchanged known-field
   semantics — the generalization of the two committed unknown-field
   stems.
2. **Refusal:** a mutation operator drawn from the rule set (non-minimal
   varint at an arbitrary position, an out-of-range known-tag varint, a
   group wire type, a decreasing tag pair, a repeated known tag, a
   wrong wire type, a truncated/overrun frame) applied at an arbitrary
   site must refuse or drop at exactly the granularity the manifest
   assigns (set-payload fault = hard refusal; wrapper-body fault = that
   record drops, the set installs).

Deterministic table twins for any counterexample the proptest ever
finds, per the standing convention (`proptest-regressions/` committed).

## Why deferred

The scan rules are frozen and the per-rule synthetic arms already
discriminate each rule in isolation (splice-proved at the A3 cut); the
twin adds breadth against INTERACTIONS (a mutation near an unknown
field, a fault after a valid repeat), which no current defect class is
known to occupy. It rides whenever the wire language next gains a rule
or a profile — the moment interaction coverage stops being speculative.
