| Id | Date | Decision |
|---|---|---|
| rr-posture-rows-17 | 2026-12-23 | Operator: the security posture page gets three rows for six open items that it did not name, and seven of its rows are brought up to date. [§](#rr-posture-rows-17--three-new-rows-and-seven-brought-up-to-date) |
| rr-posture-batch-1 | 2026-12-23 | Operator: the security posture page is brought up to date in batches, by one docs PR for each, and its headings carry no counts. [§](#rr-posture-batch-1--the-security-posture-page-is-updated-in-batches) |
| rr-posture-rows-16 | 2026-12-23 | Operator: t6/03's row on the security posture page says what was measured: a guest on Windows can read and change files inside a shared folder that its user's own account may not open. [§](#rr-posture-rows-16--the-row-for-t603-says-what-was-measured) |
| rr-windows-gate-1 | 2026-12-23 | Operator: seven Windows items on the security posture page are fixed before the first published Windows build, signed or not, and no longer only before the first signed one. [§](#rr-windows-gate-1--the-windows-items-block-any-published-build) |

### rr-posture-rows-17 — three new rows, and seven brought up to date

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-posture0147-1; rr-operator-3286; rr-operator-3628
- **Question:** The security posture page says that it names every known open item of its kind. Six had no row: owed `release-readiness/t7/28`,
  `t7/30`, `t7/31` and `t7/32` (the opt-in Linux container tier), `t9/173` and `t13/216`. And seven rows no longer agreed with their item: owed
  `t6/06`, `t13/40`, `t9/05`, `t13/61`, `t9/142`, and `future/0172` and `future/0147`. May the six be named and the seven corrected, in the words
  shown?
- **Decision:** Yes to all, in those words. The six get three rows: one for the four of the container tier, one for `t9/173`, one for `t13/216`.
  A check of the page then found the new words for `t6/06`, `t9/142` and `future/0172` not exact, and two of the new items missing in the text
  above the table of faults. The operator said yes to the corrected words as well.
- **Why:** The operator gave no reason. The reason shown: without the changes the page claims to be complete and right, and is not.
- **Supersedes:** rr-posture-t6-06-1 (in part: the words of the "Why" cell)

### rr-posture-batch-1 — the security posture page is updated in batches

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** Several open pull requests each took a row out of `docs/security-posture.md` and changed the count in the same heading, so each
  had to wait for the one before. May the page be brought up to date in one docs pull request per batch of work instead? And may the counts
  leave the headings?
- **Decision:** Yes to both. The arbiter's bounds: only a row that leaves or gets narrower waits for the batch; a new item, or a change that
  makes a risk wider, brings its row in its own pull request; each pull request names its row change in its text; the docs pull request merges
  before any version tag, release or published binary, and its author reads every row against its item.
- **Why:** So that the work does not stand in line behind one page. A fixed item that is still named for some hours harms nobody; one that is
  missing would.
- **Supersedes:** none

### rr-posture-rows-16 — the row for t6/03 says what was measured

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** The security posture page's row for t6/03 said that a guest may write host folders its user cannot, unmeasured. It is measured
  now. May the row say what was found, in the words shown, before the fix is made?
- **Decision:** Yes, in those words.
- **Why:** The operator gave no reason. The reason shown: "unmeasured" is no longer true.
- **Supersedes:** none

### rr-windows-gate-1 — the Windows items block any published build

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** `future/0262`, `future/0284`, `future/0301`, `future/0306`, and owed `t6/03`, `t9/156` and `t9/168` were to be fixed before the
  first signed Windows binary. Owed `t9/05` lets earlier testing ship unsigned Windows builds, so a build could be published with all seven
  open. Do they block the first published Windows build instead, signed or not? And may the security posture page and each item's Blocking line
  say so, in the words shown?
- **Decision:** Yes to all seven, in those words. `t6/03` keeps its Gate RELEASE part. That the items do not block the source gate stands. Four
  of the seven were fixed on the same day: `t9/156`, `future/0306`, `future/0262` and `future/0301`.
- **Why:** The operator gave no reason. The reason shown: whoever installs an unsigned build is exposed to the same faults.
- **Supersedes:** rr-sweep-picks-1 (in part: the gate of its Windows items); rr-posture-rows-4 (in part: the gate); rr-posture-rows-6 (in part:
  the gate); rr-posture-rows-12 (in part: the gate);
  rr-src2-list2-picks-1 (in part: the words of the Windows items' Blocking line)
