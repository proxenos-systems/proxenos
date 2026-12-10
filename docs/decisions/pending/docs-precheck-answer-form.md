| Id | Date | Decision |
|---|---|---|
| rr-924-review1-triage-1 | 2026-12-09 | Operator and arbiter: extra lines still void a pre-check answer, but every finding block in it counts, a second void answer in a row stops the loop, and the prompt and the process page say the same. [§](#rr-924-review1-triage-1--a-void-answers-findings-all-count-and-voids-are-capped) |
| rr-precheck-round2-triage-1 | 2026-12-09 | Arbiter, the operator told with a veto: a MAJOR block in a void pre-check answer still stops the loop; a blank separator line does not void an answer; the prompt names the files it reads under the worktree's path. [§](#rr-precheck-round2-triage-1--a-void-answers-major-still-stops-the-loop) |
| rr-precheck-round1-triage-1 | 2026-12-09 | Arbiter, the operator told with a veto: the probe sentence first accepted was wrong for a pre-check spawned from a builder's own worktree, whose shell starts inside it (measured); each probe now begins with a `cd` out of the worktree, the change-reading paragraph excepts probes, and the skill's step 4 voids any answer holding a line beyond the word or blocks and the probe lines. [§](#rr-precheck-round1-triage-1--a-probe-starts-outside-the-worktree-and-step-4-voids-extra-lines) |
| rr-precheck-line-1 | 2026-12-09 | Arbiter, the operator told with a veto: the line that held in testing ships as the pre-check's closing answer line, over the shorter line first shown, because it also covers an answer with finding blocks, not only a CLEAN one. [§](#rr-precheck-line-1--the-tested-answer-line-ships) |
| rr-precheck-form-1 | 2026-12-08 | Operator: fix the pre-check prompt's answer form, so nothing may follow the answer and its probe lines, in a small one-commit skills PR from its own lane. [§](#rr-precheck-form-1--the-pre-checks-answer-ends-at-its-probe-lines) |

### rr-924-review1-triage-1 — a void answer's findings all count, and voids are capped

- **Date:** 2026-12-09
- **Decided by:** operator (keeping the void rule), arbiter (the fixes)
- **Status:** in force
- **Question:** The pull request's review found that step 4 still dropped a void answer's minor findings on a rerun, that nothing bounded void reruns, that the prompt and the skill disagreed on blank lines, and that the process page was not updated; it also proposed reading an answer by its blocks and ignoring stray prose. What changes?
- **Decision:** Extra lines still void an answer. Every finding block in a void answer counts: a MAJOR stops the loop, and a minor at or above the floor is fixed. A second void answer in a row stops the loop. The prompt voids only on a non-blank extra line, and the process page says the same.
- **Why:** Stray prose never passes as a clean round, no finding already seen is lost to a rerun, and the cap ends a loop that a model's formatting habit could otherwise make.
- **Supersedes:** rr-precheck-round2-triage-1 (in part: a void answer's minor findings now count too, and the answer line changes); rr-precheck-line-1 (in part: only a non-blank extra line voids)

### rr-precheck-round2-triage-1 — a void answer's MAJOR still stops the loop

- **Date:** 2026-12-09
- **Decided by:** arbiter, the operator told with a veto
- **Status:** partly superseded by rr-924-review1-triage-1
- **Question:** The second local round found that step 4's new bullet could void an answer holding a MAJOR, so a clean rerun would let the change be pushed; that the bullet, read literally, voided an answer for its blank separator lines; and that the prompt named two files by relative path while saying the shell may start anywhere. What changes?
- **Decision:** A MAJOR block in a void answer still stops the loop. A blank separator line is not an answer line, so the bullet counts non-blank lines, and the prompt's tested answer line stays as it is. The prompt names both files under the worktree's path. The round 1 entry now says the operator was told with a veto and that it supersedes rr-precheck-form-1 in part, and form-1's Decision drops a probe clause that was the arbiter's, not the operator's. No third local round unless the operator asks for one.
- **Why:** A rerun that answers CLEAN would drop a defect already seen. Both pre-check answers of the second round separated their parts with blank lines. A relative path can reach another checkout's copy.
- **Supersedes:** none

### rr-precheck-round1-triage-1 — a probe starts outside the worktree, and step 4 voids extra lines

- **Date:** 2026-12-09
- **Decided by:** arbiter, the operator told with a veto
- **Status:** in force
- **Question:** The first accepted probe sentence said the probe's working directory is not the worktree. The local round's fixer reported, and a fresh subagent confirmed, that a pre-check spawned from a builder's tab inside its own worktree starts its shell there. What does the prompt say, and does step 4 of the skill change?
- **Decision:** Each probe command begins with a `cd` to the filesystem root, since the shell may start inside the worktree; the paragraph that has the reader `cd` into the worktree to read the change excepts probes, and says the shell may start anywhere. Step 4 of the skill gains one bullet: an answer holding any line other than the word or the finding blocks, then probe lines, is void. No owed item: the prompt and its reader change together in this PR.
- **Why:** The sentence held only for a pre-check spawned from outside the worktree; obeying it inside one ran the probe in the worktree, against rr-precheck-probes-1. Widening step 4 keeps the prompt and its reader in agreement.
- **Supersedes:** rr-precheck-form-1 (in part: the PR has two commits and also changes the skill's step 4)

### rr-precheck-line-1 — the tested answer line ships

- **Date:** 2026-12-09
- **Decided by:** arbiter, the operator told in one line with a veto
- **Status:** partly superseded by rr-924-review1-triage-1
- **Question:** The operator's pick of the answer-form fix quoted a line that governs only a CLEAN answer; the line that held in testing governs an answer with finding blocks as well. Which ships?
- **Decision:** The tested line ships: the whole answer is the word or the finding blocks, then only probe lines, and any other line voids the round. The no-summary, no-praise, no-style-notes wording stays as its parenthesis.
- **Why:** The shorter line leaves a summary after finding blocks unforbidden; the tested line matches the review-round skill's step 4, which already reads a malformed answer as a void round.
- **Supersedes:** none

### rr-precheck-form-1 — the pre-check's answer ends at its probe lines

- **Date:** 2026-12-08
- **Decided by:** operator
- **Status:** partly superseded by rr-precheck-round1-triage-1
- **Question:** The pre-check prompt asks for the word or finding blocks, then probe lines, but does not say nothing else may follow, and live rounds showed trailing text. Fix it, and how?
- **Decision:** Fix it in a small skills PR from its own lane, one commit changing the skill's prompt file and its ruling fragment.
- **Why:** An answer with trailing lines leaves the builder to judge whether the round is clean; a rule that such an answer voids the round makes the reading mechanical.
- **Supersedes:** none
