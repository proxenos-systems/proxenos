| Id | Date | Decision |
|---|---|---|
| rr-saga-build-pin-2 | 2026-11-20 | Operator: the Windows runner saga keeps the build it reports, 26300, and the bootstrap assertion's build pin is bumped from 26200 to 26300 in a small pull request. [§](#rr-saga-build-pin-2--keep-the-reported-build-and-bump-the-pin) |

### rr-saga-build-pin-2 — keep the reported build and bump the pin

- **Date:** 2026-11-20
- **Decided by:** operator
- **Status:** in force
- **Question:** The `windows` check fails at the runner bootstrap assertions because saga reports Windows build 26300 while the script pins 26200. Does the pin move to the reported build, or does the box go back to the pinned one?
- **Decision:** Keep the reported build and bump the pin to 26300, in the same change as the comment above it, which says only that saga reported 26300 in run 44722053583 on 2026-11-20 and the operator accepted it (the operator's pick, paraphrased).
- **Why:** the operator gave no further reason.
- **Supersedes:** none
