# PRD: release-readiness T11 — the decision re-check

> **Status:** PLANNED (2026-10-21). Two rulings taken 2026-10-25 (Q-a and
> Q-b, below); nothing else ruled. Written by an Opus 5.5
> session from a read-only audit of the 31 Accepted ADRs: four Opus 5.5
> slices, run while `main` moved from `3ccd586d` to `9338d8f7`. The
> coordinating session spot-checked each slice's headline citations
> against the tree. The audit record is input, not evidence. It is the
> operator's own record, kept outside the repo in their
> `proxenos-adr-audit` folder on mac-dev (a README and four group files),
> and no retention is set for it. Every ruling written
> here carries its own citation (path, ADR or sha), so that it can be
> checked from the tree without the record. Every verdict below is a
> HYPOTHESIS until the operator rules on it.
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

At `3ccd586d`, no ADR had ever been given Status Superseded (0 of 31
Accepted), and no tracked `future/` item had ever been Declined (0 of 245).
Six ADRs (0004, 0005, 0006, 0015, 0026, 0028) record a partial
supersession of an earlier ADR, but each earlier ADR stayed Accepted.
Decisions only accumulate. The audit marked 13 ADRs REVISIT, meaning an assumption the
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
that question in a new ADR that supersedes ADR 0005 in part (Q-b). The same
PR corrects `versioning.md`, the pre-1.0 doc's §1 list, and CLAUDE.md's
versioning bullet. Until Ruling 0 lands, the reversibility marks below are
provisional: they assume the mesh formats freeze at `1.0.0`.

### Q-b — what ADR 0005's partial supersession leaves standing (ruled 2026-10-25)

**Ruling (operator, 2026-10-25, paraphrased):** a partial supersession,
written the way the tree already writes one. Ruling 0's ADR carries a
"Supersedes (in part): ADR 0005" header naming the sequencing, the
zero-hosted clause and the pricing. ADR 0005 stays `Status: Accepted`, its
still-true commitments keep their original text, and it gets an Amend text
note in its body saying what was superseded and by which ADR. ADR 0006's
clause "the v1.0 / v2.0 split stands" is amended in S1. The tracker grammar
is unchanged: its ADR Status set has no partial form
([`tools/tracker/README.md`](../../../tools/tracker/README.md)).

ADR 0005's commitments, checked against the tree at `9338d8f7`:

1. The sequencing (single-machine `1.0`, mesh in `2.0`): replaced.
   byzantion and gortyn shipped in `0.x`.
2. "No hosted services of any kind": no longer true. The relays and the
   entitlement service run under ADR 0028, and the coordinator under ADRs
   0010 and 0020.
3. No accounts: holds. ADR 0028's voucher binds the mesh root, with no
   account.
4. No telemetry: holds. A grep of `crates/`, `app/` and `ios/` for
   telemetry, analytics, Sentry, PostHog and Mixpanel finds only local
   logging (the app: "no log file, no plugin, no telemetry",
   `app/src-tauri/Cargo.toml`). No Accepted ADR other than 0005 states it.
   ADR 0035, a Draft, repeats it for the organization tier.
5. Distribution: the signed, notarized DMG holds (Gate BETA's BETA-4 and
   Gate RELEASE's REL-5 in [README.md](README.md)). No Mac App Store also
   holds (`.claude/rules/app-distribution.md`). The Homebrew Cask is
   authored but unpublished: `packaging/homebrew/` is pending-public, and
   the root `README.md` says it lands at the public-release gate. (Reading
   note, 2026-12-19: that was the README at `9338d8f7`; since `fb1031c5`,
   2026-12-18, it says only that no Homebrew Cask is published yet.) This
   README has no Cask item. Sparkle was replaced by the app core's own
   updater.
6. Pricing (single-machine free, mesh paid): replaced by ADR 0028's
   amendment (a free platform, paid relays).
7. The backend order and the launch-harness set: stale.
8. The foundation/phase-4 pause: still the fact.
9. The broker's budget enforcement: replaced by ADR 0006 decision 2 (the
   broker is capability-gated, not budget-gated).
10. "v1.0 ships quietly", with public marketing waiting for the mesh:
    overtaken. The first public release ships the mesh; whether that
    release is `1.0.0` is Ruling 0's question.
11. The later hosted layer designed from a clean sheet, self-hostable per
    Amendment 03: not checked here. S1 classifies it.

ADR 0028 changed #2 and #6, but its header supersedes part of ADR 0004,
not 0005. ADR 0006 already supersedes part of 0005 (#9 among it), and its
clause "the v1.0 / v2.0 split stands" no longer describes the as-built
sequencing (#1).

**Proposed wording** (the operator words the ADR text when S1 writes it):

- Ruling 0's ADR header: `Supersedes (in part): ADR 0005 — the sequencing,
  the zero-hosted clause and the pricing`. The tree uses three spellings
  of this header: "(in part)" in 0004, 0005 and 0006, "(partially)" in
  0026 and 0028, and "(on acceptance)" in 0015. The proposal takes "(in
  part)", the majority. The proposal would record against 0005 all three
  replacements, including the two that ADR 0028 made.
- ADR 0005's body note names what Ruling 0's ADR supersedes (#1, #2, #6),
  what ADR 0006 already replaced (#9), what stands (#3, #4, #5's DMG and
  no-App-Store parts, #8), what is pending (#5's Cask), and what is stale
  or overtaken (#5's Sparkle, #7, #10), with #11 as S1 classifies it.
- The partial supersessions the Thesis counts have no such note on the
  earlier ADR. Adding them belongs to the STALE-TEXT batch.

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
- ADR 0030 — the frequency of identity resets. Tied to ADR 0014; not a
  W3 gate (Q-a). Ruling: —
- ADR 0034 — how narrow an allowance is. Ruling: —

**REVISIT, two-way:**

- ADR 0005 — settled by Ruling 0, as a partial supersession (Q-b).
  Ruling: —
- ADR 0012 — its addendum's revisit trigger fired on 2026-09-30.
  Ruling: —
- ADR 0014 — re-root frequency and signed succession. Not a W3 gate
  (Q-a). Ruling: —
- ADR 0020 — `serve_coordinator` against free meshes. Ruling: —

### Q-a — do ADRs 0014 and 0030 gate W3? (ruled 2026-10-25)

**Ruling (operator, 2026-10-25, paraphrased):** no. ADRs 0014 and 0030
may be ruled before W3 if a window allows, and W3 never waits for them.

The checked facts behind it:

- No mechanism a ruling could select exists yet. Signed succession,
  where an old root or a second signer hands authority to the new root,
  exists nowhere in the tree (no hit for "succession" in `crates/` or `ios/`), and
  `future/0063`, the YubiKey recovery-signer track, is Open. So W3 is a
  fresh root with new seat UUIDs.
- Not checked, because it needs design work: whether a later succession
  design needs something committed in a root's genesis epoch. If it does,
  a root made at W3 without it takes one more re-root later, at the cost
  the next paragraph gives for when it happens.

Until a public release, a re-root is a routine cost: it moves the house
fleet, and one during the testing ring may still be acceptable. After a
public release, a re-root re-pairs users' meshes and becomes a real cost.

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
  Accepted, or the operator rules another outcome. One such outcome
  reverts the shipped code, so the Linux container tier stops being
  opt-in. That revert would also reverse the text that already asserts the
  decision: CLAUDE.md's checklist bullets (§Sandboxing and §Backends, pools
  & recipes), `invariants.md` (lines 1108, 2484 and 2962 at
  `9338d8f7`), the byzantion/phase-8 as-built lines marked "Superseded in
  part by release-readiness T7f", and `owed/release-readiness/t7/13`.
- ADR 0034 — its body says "Status stays Draft" under an Accepted
  header. This one is an Amend text fix.

**Found in passing (checked 2026-10-25; a wording gap, and a narrow window
in the code):** CLAUDE.md's checklist headline says "kills are ALWAYS
cgroup-scoped AND the cgroup is identity-checked". Its full text in
`invariants.md` writes that rule for the `native_linux` container
reconcile, and writes Firecracker's reconcile separately: identity-checked
`killpg`, then orphan. That is byzantion/phase-8 ledger 8
(`phase-8-firecracker-microvm.md`), which chose a process-group kill over a
per-VM cgroup kill. Every Firecracker kill signals the process group
(`crates/proxenos-sandbox/src/backend/firecracker.rs`, `killpg_sigkill`).
The create-rollback and wall-clock kills hold the child before it is
reaped, so its PID cannot have been recycled. `destroy` and reconcile check
the start time recorded at spawn and then signal, as two separate steps.
For `destroy`, the supervisor's spontaneous-exit arm can reap the child
without the gate between them (`fc_supervisor_task.rs:222-223`, and its
comment at :286). So a PID recycled in that window could be signalled.
That is
[`owed/release-readiness/t11/01`](owed/t11/01-firecracker-destroy-check-then-kill.md),
which also covers reconcile. Two code comments claim more than this:
`firecracker.rs:318-320` ("Every kill in this backend therefore goes
through the same identity check") and `firecracker.rs:1625` ("Identity
held under the gate"). `fc_supervisor_task.rs:273-277` names the wrong
function for `destroy`. The proposal is an Amend text that narrows the
headline to the native-Linux reconcile and names Firecracker's
check-then-`killpg` and its residual window (owed t11/01). The comment
corrections ride the same ruling, or the owed item's fix. CLAUDE.md is
normative, so the operator rules the wording. Ruling (`owed-t11-01-1`,
operator, 2026-10-25): destroy through a spawn-time pidfd only; reconcile
unchanged, its window filed as `owed/release-readiness/t11/02`; the wording
ruled as `rr-t11-01-5`. As built: `destroy`
signals and observes through a spawn-time pidfd
(`owed/release-readiness/t11/01`, PR #762); reconcile's check-then-`killpg`
window is `owed/release-readiness/t11/02`; the CLAUDE.md headline is narrowed
to native Linux, with Firecracker pointed at `.claude/rules/vm-backends.md`;
the three code comments were corrected in the fix commit.

Any deferral T11 itself turns up is an owed item under
`docs/prds/release-readiness/owed/t11/`, never a new `future/`.

### D1 — what does T11 gate? (open)

**Recommendation:** a new **REL-11**: "Ruling 0's ADR is Accepted, and every
one-way REVISIT ADR in the T11 PRD carries a ruling". Ruling 0 belongs in
the gate too: without it, the cut follows two texts this PRD shows
disagree. The gate is the ruling, not its outcome. A Re-open that has to
land before the release is hoisted into Appendix B, and REL-9 then carries
it. The alternative is that T11 stays wholly non-gating. That leaves both
the freeze question and a reversal found after `1.0.0` to cost a major.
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
| S1 | Ruling 0: the ADR, plus the versioning, pre-1.0 and CLAUDE.md corrections, ADR 0005's note and ADR 0006's clause (Q-b) | Everything after it depends on what freezes |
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
- ADR 0022's and ADR 0038's statuses are ruled, and ADR 0034's body
  agrees with its Accepted header.
- Every Open `future/` item that Appendix B does not hoist has a fate.
- The found-in-passing kill headline carries a ruling, and that ruling has
  landed.
- Every T11 owed item under `docs/prds/release-readiness/owed/t11/` has
  its fate.
