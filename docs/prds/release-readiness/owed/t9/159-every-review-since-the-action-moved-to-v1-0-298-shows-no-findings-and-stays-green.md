# owed/release-readiness/t9/159 — Every review since the action moved to v1.0.298 shows no findings and stays green

> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Filed:** 2026-12-22 — review-findings, on the operator's request to have inline findings back
> **Fixed:** PR #1021 (2026-12-22) — shipped tools/review/report.py::agent_message; deviation two additions, `/review low` is refused because no list came back at that effort, and the default model is claude-opus-5-6; pin tools/review/test_report.py::test_a_list_that_cannot_be_read_is_red_and_shows_the_final_message; run 20261223-010028Z-57996-000000 MET 115/5; applies when always

## The gap

#944 (merged 2026-12-16) moved the review action to v1.0.298. The skill's review agent still ends in its findings as a JSON array, but the CLI that pin bundles (2.1.345) rewrites the array as a numbered list in the final message. `report.py` read only the final message and took a missing list for "no findings". So each `/review` showed 0 inline findings and was certified, no finding had a thread, and `threads.sh close-round` closed the rounds without checking an answer.

#1021 fixes it: `report.py` reads the review agent's own last message, and a run whose list it cannot read is red. The proof on the live path came after the merge and is below.

## Bounds

- A `/review` runs main's workflow and main's `report.py`, so no run can show the whole path before the merge.
- Shown before the merge: the reader on made-up records (`tools/review/test_report.py`), and on the records of real sessions of the pinned CLI, run through the action's own code. At effort max, on three models, the review agent started helper agents, and the reader took its own last message. A review that stops early was seen in made-up records only.
- If the live path differs from what was measured, the run is red and says why.

## Candidate fix

Done in #1021. The item was to close when one `/review` after the merge had posted its findings on threads with markers, and `threads.sh close-round` had refused that round while one of them was unanswered.

- **The live run:** 51237834680, `/review delta medium` on #1024, on main with #1021 in it, by claude-opus-5-6. It is green and certified. All five findings were read: three are on threads with the markers 51237834680/1 to /3, and two, on lines outside the diff, are named in the status comment. Its first line counts them so.
- **The refusal:** before any reply, `threads.sh close-round 1024 51237834680` named the three threads as not answered, exited 2 and collapsed nothing.
- **What it does not check:** the two findings named only in the status comment have no thread. `close-round` neither names nor counts them, so it closes the round once the three threads are answered; they are answered by hand in a summary comment. That is t9/160.
- **The tests:** the run in the header is the one that `docs/future/0243` rests on: a reader that takes a missing list for "no findings" fails five of the 120 tests. It is one of a batch at a81601370, before the merge: 52 splices, each red as predicted, and three controls, runs 20261223-005815Z-43252-000000 to 20261223-010221Z-43327-000000.
