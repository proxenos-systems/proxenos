| Id | Date | Decision |
|---|---|---|
| rr-859-reviewcap-2 | 2026-11-17 | Operator, completing rr-859-reviewcap-1: after #859's certified delta, a fix that touches only docs or test files needs no further `/review`; a fix that touches product code or a guarded file needs one more delta that reads certified. [§](#rr-859-reviewcap-2--what-a-fix-after-859s-certified-delta-needs) |
| rr-859-reviewcap-1 | 2026-11-17 | Operator: #859's merge also needs one certified `/review` delta, run after the review tool's coverage fix (owed t9/52) is on main; the arbiter and the coordinator had recommended accepting the review cap instead. [§](#rr-859-reviewcap-1--859-waits-on-a-certified-review-delta-after-the-review-tool-is-fixed) |
| rr-review-fix-gate-1 | 2026-11-17 | Operator: the review tool's fix does not apply to its own review, since the workflow runs the default branch's checker, so that review can read uncertified for the very fault the fix addresses; its gate is one `/review` plus one delta with every finding answered, the fix's proofs, the review-probe lane and an outside review. [§](#rr-review-fix-gate-1--the-review-tools-fix-is-gated-without-a-certified-review) |

### rr-859-reviewcap-2 — what a fix after #859's certified delta needs

- **Date:** 2026-11-17
- **Decided by:** operator, first-hand in the arbiter's tab
- **Status:** in force
- **Question:** rr-859-reviewcap-1 requires one certified `/review` delta on #859 after the review tool is fixed. If that delta's findings lead to fixes, does each fix need another certified delta?
- **Decision:** A fix that touches only docs or test files needs no further `/review`. A fix that touches product code or a guarded file needs one more delta, and it must read certified.
- **Why:** As the arbiter put it to the operator: the rule stays bounded, with no review loop over wording, and no uncertified product change merges. The operator gave no reason of their own.
- **Supersedes:** none

### rr-859-reviewcap-1 — #859 waits on a certified review delta after the review tool is fixed

- **Date:** 2026-11-17
- **Decided by:** operator, first-hand in the arbiter's tab
- **Status:** in force
- **Question:** #859's first review was certified. Two later `/review delta` runs read incomplete, with every changed file uncredited (24 of 24, 26 of 26) and the cause not yet known, so no certified review covered the commits since the first. Should #859 merge under the review cap, as the arbiter and the coordinator recommended, or wait for the tool to be fixed and a certified delta to run?
- **Decision:** #859's merge also needs one certified `/review` delta, run after the review tool's fix (owed t9/52) is on main. The review tool is fixed before #859 merges.
- **Why:** The operator chose this over the recommendation and gave no reason. The fixing PR's warrant rests on this decision.
- **Supersedes:** none

### rr-review-fix-gate-1 — the review tool's fix is gated without a certified review

- **Date:** 2026-11-17
- **Decided by:** operator, in the coordinator's tab (relayed to the arbiter)
- **Status:** in force
- **Question:** The PR that fixes the review tool's coverage check does not get the fix on its own review: the workflow runs the default branch's checker, so that review can read uncertified for the very fault the PR fixes. Should the PR be held to the certified-review rule, and if not, what gates it?
- **Decision:** The PR is not held to the certified-review rule. Its gate is one `/review` and then one delta, with every finding replied to; the fix's proofs as the arbiter set them (a splice proof that parts written at one hash width and recomputed at another are credited only with the fix, that a file never Read or Read only in part stays uncredited, that the diagnostic carries numbers only, and a replay of the two runs' logs, raw and synthesized); the review-probe CI lane; and an outside review. The first live proof is #859's certified delta after the fix merges.
- **Why:** As the coordinator put it to the operator: holding this PR to the certified-review rule could stall the fix, and #859 behind it. The operator gave none of their own.
- **Supersedes:** none
