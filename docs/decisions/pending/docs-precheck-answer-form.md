| Id | Date | Decision |
|---|---|---|
| rr-precheck-line-1 | 2026-12-09 | Arbiter, the operator told with a veto: the line that held in testing ships as the pre-check's closing answer line, over the shorter line first shown, because it also covers an answer with finding blocks, not only a CLEAN one. [§](#rr-precheck-line-1--the-tested-answer-line-ships) |
| rr-precheck-form-1 | 2026-12-08 | Operator: fix the pre-check prompt's answer form, so nothing may follow the answer and its probe lines, in a small one-commit skills PR from its own lane. [§](#rr-precheck-form-1--the-pre-checks-answer-ends-at-its-probe-lines) |

### rr-precheck-line-1 — the tested answer line ships

- **Date:** 2026-12-09
- **Decided by:** arbiter, the operator told in one line with a veto
- **Status:** in force
- **Question:** The operator's pick of the answer-form fix quoted a line that governs only a CLEAN answer; the line that held in testing governs an answer with finding blocks as well. Which ships?
- **Decision:** The tested line ships: the whole answer is the word or the finding blocks, then only probe lines, and any other line voids the round. The no-summary, no-praise, no-style-notes wording stays as its parenthesis.
- **Why:** The shorter line leaves a summary after finding blocks unforbidden; the tested line matches the review-round skill's step 4, which already reads a malformed answer as a void round.
- **Supersedes:** none

### rr-precheck-form-1 — the pre-check's answer ends at its probe lines

- **Date:** 2026-12-08
- **Decided by:** operator
- **Status:** in force
- **Question:** The pre-check prompt asks for the word or finding blocks, then probe lines, but does not say nothing else may follow, and live rounds showed trailing text. Fix it, and how?
- **Decision:** Fix it in a small docs PR from its own lane, one commit changing the skill's prompt file and its ruling fragment; the probe sentence also says the probe's working directory is not the worktree (it sharpens rr-precheck-probes-1).
- **Why:** An answer with trailing lines leaves the builder to judge whether the round is clean; a rule that such an answer voids the round makes the reading mechanical.
- **Supersedes:** none
