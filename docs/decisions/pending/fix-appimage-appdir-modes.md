| Id | Date | Decision |
|---|---|---|
| rr-907-review1-answer-1 | 2026-12-07 | Operator: after the first PR review of the AppImage AppDir-modes fix, the finding that the repack should reuse the original AppImage's own type-2 runtime is declined in that PR and stays in owed t13/121; t13/121 blocks the next release.yml run; invariants.md's repack step chain does not gain the readable-by-all step. [§](#rr-907-review1-answer-1--the-reused-runtime-finding-stays-in-t13121-which-blocks-the-next-releaseyml-run) |
| rr-907-review1-triage-1 | 2026-12-07 | Spent. Arbiter: after the first PR review of the AppImage AppDir-modes fix, the AppRun chmod line is deleted (the recursive chmod already covers AppRun, a regular executable file), linux-packaging.md's repack list gains the readable-by-all step, and the script's header and step-4 comments say the repack asserts a type-2 runtime, downloaded afresh; the reused-runtime finding, t13/121's Blocking and invariants.md's step chain went to the operator (rr-907-review1-answer-1). |

### rr-907-review1-answer-1 — the reused-runtime finding stays in t13/121, which blocks the next release.yml run

- **Date:** 2026-12-07
- **Decided by:** operator
- **Status:** in force
- **Question:** After the first PR review of the AppImage AppDir-modes fix, three points. (a) A finding says the repack should pass appimagetool the original AppImage's own type-2 runtime instead of letting it download one: fix that in the PR, or decline it there and keep it in owed t13/121 (the AppImage tooling comes from unpinned upstream downloads)? (b) Does t13/121 block a release? (c) Does invariants.md's repack step chain gain the new readable-by-all step?
- **Decision:** (a) Declined in the PR; it stays in owed t13/121. (b) t13/121 blocks the next release.yml run. (c) invariants.md's step chain stays as it is.
- **Why:** The operator accepted the arbiter's recommendations and gave no reasons of their own. The reasons on record are the ones the recommendations were posed with. Reusing the original's runtime checks nothing, because tauri fetched that runtime unpinned minutes before the repack, and t13/121's fix checks a committed digest instead. Without that fix, a release would ship users an unreviewed runtime. The chain in invariants.md is a headline that already leaves out other steps, and a missing mode step fails loudly, since appimagetool refuses the AppDir.
- **Supersedes:** none
