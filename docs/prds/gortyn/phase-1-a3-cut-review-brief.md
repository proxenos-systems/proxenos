# A3 cut — independent pre-freeze review brief

> **Status:** operational. A self-contained brief for an independent reviewer
> (a Codex session, a second agent, or a human) to run **immediately before the
> A3 golden-vector cut**. It assumes no prior context from the sessions that
> produced the grant plane, and it deliberately names what has *already* been
> found so the reviewer spends its effort on what has not.
>
> **Read with:**
> [`phase-1-code-security-review.md`](phase-1-code-security-review.md) (the
> code-complete pass and the A3 gate pass, both 2026-08-12) ·
> [`threat-model-review.md`](threat-model-review.md) (design-level, 2026-08-09)
> · [ADR 0029](../../decisions/0029-factor-signed-grant-records.md).

## What A3 is, and why the review is timed here

A3 cuts the **golden vectors for grant records and grant sets** into
`crates/proxenos-mesh-cert/tests/vectors/`. Those bytes become the
cross-language conformance contract: a second implementation — the phone's
grant block, any future auditor — conforms to the committed files, not to this
crate's source.

The consequence that sets the review's whole agenda: **a defect in the signed
format becomes permanent at the cut**, and fixing it afterwards costs a
format-version bump plus a migration across a fleet, a phone app and a
cross-language contract. Verifier *policy* is not frozen (the repo's rule is
strictness-only — a verifier may always be tightened later), so policy gaps are
explicitly **not** what this review is for.

Sort every observation into one of three buckets and label it:

- **(A) FROZEN AT A3** — field presence, semantics, tag numbers, canonical
  encoding, domain labels, the bytes the signature covers. Highest value.
- **(B) FAILS OPEN IF DEFERRED** — a field absent from the frozen format
  which, if appended *later*, an already-shipped verifier would silently ignore
  **in the permissive direction**. These must land before the cut. This is the
  bucket that has already produced a real finding; see below.
- **(C) REVISABLE AFTER** — verifier policy, verdict logic, strictness. Do not
  report as an A3 blocker.

## Non-goals — do not spend effort here

1. **Runtime exploitability of the grant plane.** `crates/proxenos-grants` has
   **zero production consumers**: the only Cargo edges are the workspace-root
   path registration and the crate's own dev-dependency self-edge, and no
   function in `proxenos-mesh-cert/src/grant.rs` is called from any non-test,
   non-spike path. A 25-agent code-complete review already covered this surface
   and found nothing. Unreachability is *not* a reason to discount a format
   defect — that is the whole point of the timing — but it does mean "an
   attacker could call X" findings are out of scope.
2. Denial of service, resource exhaustion, rate limiting, memory safety in
   Rust/Swift, outdated dependencies, log spoofing, missing audit logs,
   theoretical races, regex issues, anything requiring control of an
   environment variable or CLI flag.
3. Re-reporting the four items already fixed (next section).

## Already found and fixed — do not re-report

| Item | Commit |
|---|---|
| `use_count` (record tag 9) had no wire-byte pin and no place in the required-vector list | `cc294c4` |
| The grant family's 5 domain labels, 2 version constants, 4 class discriminants and 5 ceilings had no literal-value pin | `1e04290` |
| Three passages stated the binding-append rule backwards (record-plane rule applied to the binding plane) | `def1c53` |
| Binding vectors carried no true-valued wildcard bit, no SSHSIG arm, no requester set | `688331c` |

## The primary task

**Audit the polarity of every field in `GrantRecordPayload` and
`GrantSetPayload`, exhaustively, and independently of the prior sweep.**

This is the load-bearing check, and it is asked for specifically because it has
**already been demonstrated incomplete once**. ADR 0029 decision 1 states the
governing rule correctly and generally:

> prost drops an unknown tag silently, so appending a tag is safe only for a
> fact a v1 verifier may correctly *ignore*. Anything a verifier must not
> ignore fails **open** when appended — old verifiers drop the new restriction
> and allow exactly what it was added to forbid.

That rule was applied to `refresh_interval_secs` (set tag 7) and
`human_in_loop` (record tag 10), each of which got a literal wire-byte pin and
a place in the required-vector list. It was **not** applied to `use_count`
(record tag 9), which has the identical property and fails open harder than
either: `None` does not mean "no opinion", it means *unbounded uses within the
window*. The rule was right; its application was two-thirds complete. Assume
the same may be true again.

For **each** field of both payloads, state in a table: its tag number, its
type, what an absent/default value means semantically, whether a verifier that
does not know the field behaves **more permissively** (fails open) or **less
permissively / identically** (fails closed or inert), and — for every
fail-open field — whether it has (i) a literal wire-byte pin and (ii) a place
in the A3 required-vector list. Any fail-open field missing either is a
bucket-B finding.

Some fields are self-protecting through a mechanism rather than through a pin;
where you conclude that, name the exact line that protects them, do not assert
it. (Examples the prior sweep claimed, which you should verify rather than
inherit: `not_before_unix` is protected because dropping it makes the validity
window enormous and trips the class ceiling; `expires_at_unix` via a
`checked_sub`; `scope_device_uuid` fails closed.)

Then do the same for the **binding** messages — but note the planes are
**opposite**, and conflating them is the error that produced `def1c53`:

- **Record/set payloads accept unknown fields.** Verifiers check the signature
  over received bytes, so only the legitimate signer can append; an unknown tag
  is accepted, dropped, and inert. Hence the fail-open hazard.
- **Bindings refuse unknown fields.** `decode_binding` decodes, re-encodes and
  requires byte-equality, so a non-default append hits `NonCanonicalBinding`.
  An appended binding field fails **closed**; an all-default append is
  byte-identical to v1 and simply invisible. Hence binding evolution is
  unconditionally a new per-class label.

## Secondary tasks

1. **The required-vector list.** `crates/proxenos-grants/tests/vectors/README.md`
   §"Required of the A3 cut" now has four items. Confirm each is unambiguous
   enough that two implementers would build the same thing, and that the cut
   can actually satisfy it. Note specifically that **both in-tree fixtures mint
   `use_count: None` and `human_in_loop: false`** — a record vector generated
   from the fixtures as they stand would pin neither. Flag any *other* field
   whose default would leave the vector pinning nothing.
2. **Vector provenance.** A vector generated by the encoder it pins cannot
   detect a bug in that encoder. Establish how the A3 bytes will be produced,
   whether the signing is deterministic, and whether any independent or
   cross-language derivation exists or is possible (the confirmation-words
   fixture is a python derivation from the spec; the `swift-v3-*` files are
   simulator-produced — is there an analogue for grant records?).
3. **Refusal fixtures.** The binding plane has three committed refusal vectors
   precisely because acceptance vectors cannot pin a strict decode regime.
   Argue, with evidence, whether the record/set plane needs any — and in
   particular whether the `format_version = 2` refusal deserves one, since
   every ratified post-A3 deferral rests on old verifiers refusing v2 records
   by name at `UnsupportedVersion` before any signature check.
4. **Domain-label space.** The labels are keyed on `(class, format_version)`.
   Confirm the distinctness guard would actually fail on a deliberate collision
   or prefix, and that the space accommodates the growth already planned (a v2
   per class; new classes in phases 2/3; the pre-declared `proxenos/agent/1`
   slot).

## Method requirements

These are not stylistic; findings that skip them have been wrong before.

1. **Read full files at HEAD**, not diff hunks. A hunk read in isolation is the
   single largest source of false findings on this codebase.
2. **Prove the instrument fires.** A named test is not evidence. For every
   claim of the form "rule R is pinned by test T", splice the defect back in —
   renumber the tag, mutate the label byte, transpose the pair — and confirm T
   **fails**. For every claim that a rule is *unpinned*, run the same splice and
   confirm the suite stays **green**. Both directions matter: the first
   distinguishes a real pin from a green-but-wrong-shape one, and the second
   distinguishes "this field is unpinned" from "the pinning mechanism is
   broken", which would be a far larger finding. Restore the tree afterwards
   and confirm `git status` is clean.
3. **Cite `file:line` for every claim**, and name the line that decides a rule
   rather than the file that contains it.
4. **Distinguish a defect from a ratified descope.** Several gaps are
   deliberate and recorded (notably: the seat-side
   `min(signer_declared, locally_configured)` staleness enforcement is NOT
   implemented, named as a descope in commit `9291402` and in the PRD's G6).
   Check commit bodies and the PRD's open-decisions entries before reporting a
   gap as an oversight.

## Output

For each finding: title · `file:line` · bucket (A/B/C) · severity · what
specifically goes wrong *after* the freeze if it is not fixed now · the fix,
with an honest estimate of its cost before the cut versus after · the splice
you ran and what it showed · confidence 1–10. Report only confidence ≥ 7.

Finding nothing is a good outcome; if so, deliver the field-by-field polarity
table anyway — that table is the deliverable that makes the cut defensible,
findings or not.

## Ready-to-paste prompt

```text
You are reviewing the Proxenos repository at <REPO> on branch
gortyn/1.1-grant-plane, immediately before the A3 golden-vector cut freezes
the grant record/set format into a cross-language conformance contract.

Read docs/prds/gortyn/phase-1-a3-cut-review-brief.md IN FULL and follow it
exactly: its bucket discipline (A frozen / B fails-open-if-deferred / C
revisable), its non-goals, its list of already-fixed items you must not
re-report, its primary task (the exhaustive field-by-field polarity audit of
GrantRecordPayload and GrantSetPayload, plus the binding messages under the
OPPOSITE plane rule), its four secondary tasks, and its method requirements.

The method requirements are mandatory. In particular: read full files at HEAD
rather than diff hunks, and prove every pin claim by splicing the defect back
in and observing the failure — and every "unpinned" claim by splicing and
observing the suite stay green. Restore the tree and confirm git status is
clean when done.

Deliver the polarity table even if you find nothing.
```
