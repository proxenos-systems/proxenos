# owed/release-readiness/t9/159 — Every review since the action moved to v1.0.298 shows no findings and stays green

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Filed:** 2026-12-22 — review-findings, on the operator's request to have inline findings back

## The gap

#944 (merged 2026-12-16) moved the review action to v1.0.298. The skill's review agent still ends in its findings as a JSON array, but the CLI that pin bundles (2.1.345) rewrites the array as a numbered list in the final message. `report.py` read only the final message and took a missing list for "no findings". So each `/review` showed 0 inline findings and was certified, no finding had a thread, and `threads.sh close-round` closed the rounds without checking an answer.

The pull request that files this item fixes it: `report.py` reads the review agent's own last message, and a run whose list it cannot read is red. What is still owed is the proof on the live path.

## Bounds

- A `/review` runs main's workflow and main's `report.py`, so no run can show the whole path before the merge.
- Shown before the merge: the reader on made-up records (`tools/review/test_report.py`), and on the records of real sessions of the pinned CLI, run through the action's own code. At effort max, on three models, the review agent started helper agents, and the reader took its own last message. A review that stops early was seen in made-up records only.
- If the live path differs from what was measured, the run is red and says why.

## Candidate fix

No more code is expected. The item closes when one `/review` after the merge has posted its findings on threads with markers, and `threads.sh close-round` has refused that round while one of them was unanswered. The close line names that run, and the panoptest runs, made before the merge, that prove the tests of `tools/review/report.py`; the one that `docs/future/0243` rests on is among them.
