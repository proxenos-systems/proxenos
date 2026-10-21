# PRD: release-readiness T11 — the decision re-check

> **Status:** PLANNED (2026-10-21). Nothing ruled. Written by an Opus 5.5
> session from a read-only audit of the 31 Accepted ADRs: four Opus 5.5
> slices, run while `main` moved from `3ccd586d` to `9338d8f7`. The
> coordinating session spot-checked each slice's headline citations
> against the tree; the audit record itself is kept outside the repo
> until the operator rules on what to bring in. Every verdict below is
> a HYPOTHESIS until the operator rules on it.
> **Scope:** Ruling 0 (what `1.0.0` freezes); a ruling on every Accepted
> ADR the audit marked REVISIT or STALE-TEXT; the statuses of ADR 0022 and
> ADR 0038; a proposed fate for every Open `future/` item that Appendix B
> does not hoist.
> **Not in scope:**
> - carrying out a re-opened decision: each becomes its own item, with its
>   own Warrant line;
> - a `Revisit-when:` header field and a challenge log: both change the
>   tracker's normative grammar ([`tools/tracker/README.md`](../../../tools/tracker/README.md))
>   and take their own plan after the release;
> - the commercial and organization-tier Drafts (ADRs 0031, 0032, 0033,
>   0035, 0036), which stay Draft ([README.md](README.md) §T11).
> **Read with:** [README.md](README.md) §T11 and §Gate RELEASE ·
> [`docs/versioning.md`](../../versioning.md) §Roadmap generations ↔ SemVer ·
> [`v1.0/pre-1.0-release-readiness.md`](../v1.0/pre-1.0-release-readiness.md) §1 ·
> [ADR 0005](../../decisions/0005-defer-mesh-to-v2.md) ·
> [`docs/plan-template.md`](../../plan-template.md).

## Thesis

At `3ccd586d`, no Accepted ADR had ever been Superseded (0 of 31), and no
tracked `future/` item had ever been Declined (0 of 245). Decisions only
accumulate. The audit marked 13 ADRs REVISIT, meaning an assumption the
decision rests on is weakened or falsified, with a cited path, ADR or sha.
It marked another 13 STALE-TEXT: the decision holds, but the text no longer
describes what shipped. The first public release is the last point at which
reversing a frozen surface costs a point bump rather than a major. T11
gives each of those ADRs an operator ruling before the release.

## Decision

### Ruling 0 — what `1.0.0` freezes

The repo contradicts itself:

- [`pre-1.0-release-readiness.md`](../v1.0/pre-1.0-release-readiness.md)
  §1 cuts `1.0.0` at the first public release and freezes "exactly the
  surface that exists then". That release ships the mesh, Proxenos Root,
  the relays and the vouchers.
- The same section's list of frozen surfaces is single-machine only, and
  says the mesh "is **2.0** and **adds rather than breaks**".
- [`docs/versioning.md`](../../versioning.md) and CLAUDE.md's versioning
  bullet map byzantion (the mesh) to `2.0.0`.
- ADR 0005's sequencing (single-machine 1.0, mesh in 2.0) never
  happened. byzantion and gortyn shipped in `0.x`, and no ADR records
  what replaced that sequencing.

So it is undecided whether the mesh-cert format, the grant records, the
voucher format and `proxenos/inference/1` freeze at `1.0.0`. Ruling 0 settles
that question in a new ADR that supersedes ADR 0005's sequencing. The same
PR corrects `versioning.md`, the pre-1.0 doc's §1 list, and CLAUDE.md's
versioning bullet. Until Ruling 0 lands, the reversibility marks below are
provisional: they assume the mesh formats freeze at `1.0.0`.

### The per-ADR rulings

Each ADR below gets one of three fates. **Keep** carries a recorded reason.
**Re-open** opens a Draft superseding ADR, or hoists an item into Appendix B
for T13. **Amend text** changes no decision: it adds an amendment, a forward
pointer, or a corrected status line. HOLDS needs no ruling. The rulings run
in the order below. The `Ruling:` slots fill in as the operator rules.

**REVISIT, one-way at `1.0.0` (provisional on Ruling 0):**

- ADR 0002 — the loopback inference listener's client contract. Ruling: —
- ADR 0011 — cert lifetime and renewal. Ruling: —
- ADR 0018 — model id rewriting and the exact-string fleet merge. Ruling: —
- ADR 0019 — the single-version cert verifier. Ruling: —
- ADR 0023 — the store discriminator. The rest of the ADR is two-way.
  Ruling: —
- ADR 0026 — the mount record audit fields. Ruling: —
- ADR 0028 — the voucher format, the tier enum, and the issuer key's
  custody. Ruling: —
- ADR 0030 — the frequency of identity resets. Tied to ADR 0014.
  Ruling: —
- ADR 0034 — how narrow an allowance is. Ruling: —

**REVISIT, two-way:**

- ADR 0005 — settled by Ruling 0. Ruling: —
- ADR 0012 — its addendum's revisit trigger fired on 2026-09-30.
  Ruling: —
- ADR 0014 — re-root frequency and signed succession, before W3.
  Ruling: —
- ADR 0020 — `serve_coordinator` against free meshes. Ruling: —

**STALE-TEXT:** 0001 · 0003 · 0004 · 0006 · 0007 · 0008 · 0009 · 0013 ·
0015 · 0016 · 0017 · 0027 · 0029. Ruled as one batch. The expected fate
is Amend text, and any ADR the operator lifts out of the batch joins the
REVISIT order.

**HOLDS (no ruling):** 0010 · 0021 · 0024 · 0025 · 0037.

**Status rulings:**

- ADR 0022 — Draft since 2026-07-14, with the recommendation ADOPT. It
  becomes Accepted, stays Draft with its byzantion reason written into the
  header, or becomes Deprecated.
- ADR 0038 — Proposed, though its decision ships in the code. It becomes
  Accepted, or the code follows the ruling.
- ADR 0034 — its body says "Status stays Draft" under an Accepted
  header. This one is an Amend text fix.

**Found in passing (verify, then fix or file):** CLAUDE.md's "kills are
ALWAYS cgroup-scoped" bullet does not describe Firecracker's startup
reconcile, which `killpg`s matching process groups. It may be a wording
gap or a violation; nobody has checked yet.

### D1 — do the one-way rulings gate RELEASE? (open)

**Recommendation:** yes, as a new **REL-11**: "every one-way REVISIT ADR in
the T11 PRD carries a ruling". The gate is the ruling, not its outcome. A
Re-open that has to land before the release is hoisted into Appendix B,
and REL-9 then carries it. The alternative is that T11 stays wholly
non-gating, which leaves a reversal found after `1.0.0` to cost a major.
REL-11 is added only after the operator rules on D1.

### The open `future/` pass

193 items are Open at `9338d8f7`. Each Open item that Appendix B does not
hoist gets a proposed fate, in batches by subsystem:

- **Open:** its `Blocking:` line is brought up to date.
- **Resolved:** with evidence.
- **Declined:** with a reason. The operator rules each Declined item; a
  batch proposes, it never declines.

## Warrant

- **Ruling 0's ADR:** not a fix. Who needs it: every external consumer
  of the first public release, the party §1's freeze promise is made to.
  What it commits us to: an ADR that states which surfaces `1.0.0` freezes.
  Cheapest alternative: edit `versioning.md` and the pre-1.0 doc without
  an ADR. It loses because the two texts contradict each other, and an
  edit would choose between them with no recorded decision.
- **The per-ADR rulings:** a Keep or an Amend text adds no permanent
  mechanism, only ADR text. A Re-open's mechanism answers its own Warrant
  line in its own plan; this PRD adds none.
- **The `future/` pass:** no permanent mechanism.

**Disclosure:** no user-visible change from this PRD. Ruling 0 changes what
the first public release promises, and its ADR states where that is
disclosed: the release note and `versioning.md`.

**Evidence:** none. No clause applies: every claim is a ruling recorded in
this file or a merged doc change, and the merge commit pins it.

## Session plan

| Session | Commits | Why the cut is there |
|---|---|---|
| S1 | Ruling 0: the ADR, plus the versioning, pre-1.0 and CLAUDE.md corrections | Everything after it depends on what freezes |
| Operator window | Rulings on the one-way REVISIT ADRs, then the two-way ones, then the STALE-TEXT batch, then the status rulings | The rulings are the operator's; sessions only propose |
| S2 | Each Amend text as one commit per ADR; each Re-open as a Draft ADR or a hoisted item; the `Ruling:` slots filled in | Applies rulings that are already made |
| S3 | The `future/` pass: proposals by subsystem, then the ruled fates | Independent of S1 and S2 |

Each session's kickoff is written by the session before it.

## Close text

T11 closes when:

- Ruling 0's ADR is Accepted, and `versioning.md`, the pre-1.0 doc and
  CLAUDE.md agree with it.
- Every REVISIT and STALE-TEXT ADR above carries a ruling, and that ruling
  has landed: the amendment merged, the superseding ADR drafted, or the
  item hoisted.
- ADR 0022's and ADR 0038's statuses are ruled.
- Every Open `future/` item that Appendix B does not hoist has a fate.
- The found-in-passing item is fixed or filed.
