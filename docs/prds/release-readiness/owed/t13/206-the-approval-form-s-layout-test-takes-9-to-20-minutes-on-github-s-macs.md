# owed/release-readiness/t13/206 — the approval form's layout test takes 9 to 20 minutes on GitHub's Macs

> **Status:** Fixed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** fix-optimization
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-22 — release-licences, from merge queue run 51146992671 on #1013
> **Fixed:** PR #1018 (2026-12-22) — shipped ios/ProxenosRoot/ProxenosRootTests/ApprovalScreenGlyphs.swift::LayoutCounting; deviation none; pin none the change is to how long a test takes, not to what it judges, so a test of it would have to time that test; run none; applies when the iOS test suite runs on a GitHub-hosted Mac

## The gap

`ApprovalFormLayout/noFormRowCutsItsText()`
(`ios/ProxenosRoot/ProxenosRootTests/ApprovalScreenGlyphs.swift`) draws 41 screens at four text sizes,
each in five windows at once. It came with #958.

In run 51146992671, ios job 157957406829, it passed after 1208 s, and the simulator step was cut a few
seconds later at its 25-minute limit. No test failed. The queue dropped #1013. Three other hosted runs took
606 s (51153531748), 538 s (51028694970) and 527 s (51033348346); fulla took 177 s (50997852161).

One screen, the review with revoked, reissued, added and changed grants, took 696 s of the 1208, 115 to
122 s in the other hosted runs, and 47 s on fulla. On a local Mac most of the work during that screen was
in the simulator's drawing processes, not in the app.

## Bounds

- Nothing shipped depends on it. It can throw a PR out of the merge queue.
- The step's limit stays at 25 minutes. A higher limit or a retry would hide the cost.
- **2026-12-31:** the operator raised the step's limit from 25 to 30 minutes. The job's limit stays at 45. No retry
  and no skip was added. A run on #1217 had taken 21 minutes 6 seconds; why is not known.
- Why the red run was slower than the other three hosted runs is not known. Its result bundle holds no
  memory or CPU record. On a local Mac the simulator's drawing process peaked at 2.4 GB on that screen,
  but only at the largest text size, and the red run stalled at smaller sizes too.

## Candidate fix

Put less on screen at once. The test keeps judging every screen, width and text size.

The change that ships with this item draws a review that lists grants one width at a time, and counts glyphs
without painting them. On a local Mac the test then takes 90 s in place of 187. The item closes when two hosted
runs each show the whole test in 350 s or less and the screen named above in 40 s or less.

**Shipped as described (#1018).** The 41 screens, five widths, four text sizes and all checks are as they were.
The goal above is met by two hosted runs of #1018:

| Run | ios job | Whole test (350 s or less) | The review with revoked, reissued, added and changed grants (40 s or less) |
|---|---|---|---|
| 51182433890 | 158080299578 | 300.6 s | 31.9 s |
| 51194079362 | 158120423853 | 321.1 s | 25.4 s |

Three planted faults (a row cut to one line, a window too short, a language that hyphenates) failed at the same screens,
widths and sizes before and after the change: 24, 25 and 299 failures, on a local Mac, by hand.
