| Id | Date | Decision |
|---|---|---|
| rr-android-s1-float-1 | 2026-12-16 | Operator and arbiter: the S1 crate refuses every float literal, `-0` included, where a ceremony request's integer belongs, though iOS reads `5.0`, `1e3` and `-0`. [§](#rr-android-s1-float-1--a-float-literal-is-never-an-integer-in-a-ceremony-request) |
| rr-android-s1-ios-binding-1 | 2026-12-16 | Arbiter: the iOS root app showing a grant whose binding mint will refuse is filed as an owed hardening item in the S1 crate's first commit, its iOS half stated as read from source. [§](#rr-android-s1-ios-binding-1--the-ios-binding-size-gap-is-filed-as-an-owed-item) |
| rr-android-s1-plan-1 | 2026-12-16 | Operator and arbiter: the S1 plan for the shared root-ceremony crate proceeds; the crate is `proxenos-root-ceremony`, two Unicode crates join the workspace, a repeated JSON key is refused, and seven implementation choices go as recommended. [§](#rr-android-s1-plan-1--the-s1-plan-for-the-shared-root-ceremony-crate) |

### rr-android-s1-float-1 — a float literal is never an integer in a ceremony request

- **Date:** 2026-12-16
- **Decided by:** operator (the fix); arbiter (its form)
- **Status:** in force
- **Question:** The S1 crate read an integral float literal as an integer, as iOS does. serde_json can round a fraction to an integer, so some fractions just under 2^52, which iOS refuses, were read as integers. How does the crate stay a superset of iOS's refusals?
- **Decision:** Every float literal, `-0` included, is refused as malformed where an integer belongs; under an ignored key it stays ignored. The crate README's decode table lists the difference and a test pins it. Reading the number's text by hand, and serde_json's `arbitrary_precision` or `float_roundtrip` features, are not used.
- **Why:** The crate may be stricter than iOS, never looser, and a value the file does not hold must not be read. No vector, fixture or recorded request holds a float there, and Swift's encoder writes these integers plainly. A serde_json feature would apply to the whole workspace.
- **Supersedes:** none

### rr-android-s1-ios-binding-1 — the iOS binding-size gap is filed as an owed item

- **Date:** 2026-12-16
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The S1 crate refuses at import a grant whose encoded binding is over mint's 4096-byte ceiling; the iOS app shows such a grant and fails only at signing. Is that tracked?
- **Decision:** Filed as `owed/release-readiness/t10/03` (hardening, later-phase) in the crate's first commit, beside the duplicate-key item. The item says the iOS sign-time refusal was read from source and not run on iOS, names the decode file with no size check and the shim function that refuses, says nothing wrong is signed while the person approves a grant that never happens, and cites the crate's pin. The divergence stays in the crate README's table and in the S3 handoff.
- **Why:** A person should not approve a grant the phone cannot sign; the Android path already refuses it, so the two apps differ until iOS does too.
- **Supersedes:** none

### rr-android-s1-plan-1 — the S1 plan for the shared root-ceremony crate

- **Date:** 2026-12-16
- **Decided by:** operator (the name, the dependencies, the duplicate-key rule); arbiter (the rest)
- **Status:** in force
- **Question:** The Android root app's S1 plan: a pure crate in the main workspace that decodes a ceremony request, holds the baseline rules, preflight, both diffs and the approval rows exactly as the iOS app computes them. What is it called, what may it depend on, and how does it treat JSON that Swift's decoder reads leniently?
- **Decision:** The plan proceeds. The operator chose the name `proxenos-root-ceremony`, approved `unicode-normalization` and `unicode-segmentation` as workspace dependencies, and ruled that a key named twice in one JSON object is refused rather than taking the first value, with an owed item asking iOS to refuse too. The arbiter ruled the rest as recommended: `is_canonical_grant_id` becomes public and is called; the Swift-only lints are ported and every record also passes the signing crates' builder, so the crate refuses a superset of iOS, never a subset; a trailing comma is refused; a malformed file refuses with Foundation's two sentences; counts print as plain digits; the app composer's property test lives beside it, with the crate's own for grant blocks. Conditions: the lane runs rule 80's order whole, the README's measured table gets one record check at the final head, and each commit message goes to the operator for an OK.
- **Why:** Two renderers must not disagree on what a person approves, so the crate follows the iOS app's refusal order and text; where it differs it is stricter, and each difference is listed.
- **Supersedes:** none
