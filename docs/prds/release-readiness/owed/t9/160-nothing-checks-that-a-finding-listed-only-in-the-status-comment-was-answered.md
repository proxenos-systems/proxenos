# owed/release-readiness/t9/160 — Nothing checks that a finding listed only in the status comment was answered

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Filed:** 2026-12-22 — review-findings, from the plan of the fix for owed t9/159

## The gap

A finding on a line outside the reviewed diff, or one GitHub refused to post, has no thread: `report.py` lists it in the status comment. The process asks for one comment that answers the listed findings (`docs/build/review-process.md`, "The thread lifecycle", step 3). `threads.sh close-round` reads only threads that carry the finding marker. So when a run has some findings inline and some listed, it closes the round once the inline ones are answered, and does not say that listed ones exist.

## Bounds

- A run whose findings are all listed does not close this way: its first line gives no inline count, and `close-round` refuses it without `--legacy`.
- The first line of the status comment gives the number of listed findings, and `yield.sh` prints it.

## Candidate fix

`close-round` takes the listed count from that first line and, when it is not 0, refuses unless it is given the id of the comment that answers them. It would check that the comment is there, not what it says. This widens what the script reads from the status line, so it needs the operator's approval first (`CLAUDE.md`, "Code conventions").
