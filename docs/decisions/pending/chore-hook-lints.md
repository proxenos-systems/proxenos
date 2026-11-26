| Id | Date | Decision |
|---|---|---|
| rr-877-r3-triage-1 | 2026-11-25 | Spent. Arbiter: triaged the third review of #877: rule 6 runs only when a message holds a `Ruling:` line, one stale test comment and the code comments' cites are fixed, and the `-v` flag is named beside `commit.verbose`; the history walk's two known limits are stated, not changed in code (the parallel-adds one as the operator settled), and filed as one owed item. |
| rr-877-r2-triage-1 | 2026-11-25 | Spent. Arbiter: triaged the delta review of #877: seven findings fixed in one commit (history read in date order, a second rename keeping its target's filing, two stale comments, rule 3's line numbers, no rule 6 on an empty message, one residual stated, one test simplified); two, on this fragment's entry forms, settled by the operator. |
| rr-877-r1-triage-1 | 2026-11-25 | Spent. Arbiter: triaged the first review of #877: six findings fixed in one commit (the agreement test's classes, staged renames, the history's order, a rename dropping its source, rule 3 and rule 6's scan reaching below the scissors line, the no-node fixture), with the trailing-CR read one of them exposed; three not changed. |
| rr-hook-lints-filed-fix-1 | 2026-11-25 | Arbiter: the 17 owed items whose Filed date differed from their filing commit's author date are corrected in the PR that adds the lint, with no grandfather list and nothing after the dash changed. [§](#rr-hook-lints-filed-fix-1--the-17-owed-items-whose-filed-date-differs-from-their-filing-commit-are-corrected) |
| rr-hook-lints-plan-1 | 2026-11-25 | Arbiter, as revised by the PR's three review rounds (rr-877-r1-triage-1, rr-877-r2-triage-1, rr-877-r3-triage-1): the commit-msg hook refuses a `Ruling:` line git does not read as a trailer and a value that is not one ruling id, through the matcher CI's trailer check uses; rules 1, 2 and 4 read above git's scissors line; the tracker lint checks each owed item's Filed date against its filing commit. [§](#rr-hook-lints-plan-1--the-commit-msg-hook-refuses-a-ruling-line-git-does-not-read-and-a-value-that-is-not-one-id-and-the-lint-checks-filed-dates) |

### rr-hook-lints-plan-1 — the commit-msg hook refuses a Ruling line git does not read and a value that is not one id, and the lint checks Filed dates

- **Date:** 2026-11-25
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The commit-msg hook accepted a `Ruling:` line in the body, or in a last paragraph mixed with prose, which CI's trailer check refuses (rr-rulings-ledger-28). The tracker lint checked an owed item's Filed line for its shape only, while rr-filed-date-1 says which date it holds. What does the hook-lints plan build?
- **Decision:** The plan as proposed, as revised by the PR's three review rounds (rr-877-r1-triage-1, rr-877-r2-triage-1 and rr-877-r3-triage-1), with these answers, which read as built:
  1. The hook's new rule 6 refuses a `Ruling:` line git does not read as a trailer, and a value that is not one ruling id. It judges git's own parse (`git interpret-trailers --parse --no-divider`) with the matcher CI's reader uses, through `tracker.mjs ruling-message`. Its scan for column-0 `Ruling:` lines reads the whole message file, as CI's scan of the stored text does, while git's parse reads above the scissors line. Whether the id has a ledger row stays CI's. Without `node` the rule is skipped with a line saying so, and the commit proceeds; it runs only when the file holds a column-0 `Ruling:` line, since without one it can find nothing.
  2. Rules 1, 2 and 4 read the message above git's scissors line, so `git commit -v` with a Draft-Provenance trailer passes. Rules 3 and 5 read the whole file, and the order rules do not change. Each line's trailing CR is dropped before rules 1 to 4 read it; rules 5 and 6 read the file themselves.
  3. `tracker.mjs lint` checks each owed item's Filed date against the author date, in the author's own offset, of the oldest commit that added the item's file, renames followed. History is read oldest first in git's date order, so no commit is read before its parents; a path added on two lines of history takes the add the walk reads first, after git's history simplification, which may not be the oldest by author date, and such an item is flagged, and until owed/release-readiness/t9/85 is fixed the finding clears only by writing the date of the add the walk read, which is not the item's oldest add; a rename drops its source path's filing, and a second rename of a source already renamed away keeps its target's. An item not yet committed is checked against today's local date, and the finding says so; a staged rename is judged against its filing commit. A shallow clone, or a tree without git, is a finding.
- **Why:** The hook runs at the commit, on the message as written, so it refuses there two shapes CI's trailer check also refuses: a `Ruling:` line git does not read as a trailer, and a value that is not one ruling id. Neither needs the ledger. rr-filed-date-1 was in force with no check.
- **Supersedes:** none

### rr-hook-lints-filed-fix-1 — the 17 owed items whose Filed date differs from their filing commit are corrected

- **Date:** 2026-11-25
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Measured on `main` at e3ba77bd, before the lint: of 224 owed items with a Filed line, 207 matched the author date, in the author's own offset, of the oldest commit that added the file (renames followed), 17 did not, and none had no such commit. Read in UTC, 108 matched. Are the 17 corrected, kept on a frozen list, or does the lint only warn?
- **Decision:** Corrected, in the PR that adds the lint, with no list. Each Filed date becomes its filing commit's author date, and nothing after the dash changes. Two of them, t13/95 and t7/02, are Status Fixed and are corrected like the others. Old to new:
  - t11/03: 2026-10-25 to 2026-10-26
  - t13/40 and t13/41: 2026-10-31 to 2026-11-01
  - t13/85, t13/86, t13/87, t13/88 and t13/89: 2026-11-12 to 2026-11-15
  - t13/90: 2026-11-13 to 2026-11-15
  - t13/92, t13/93, t13/94 and t13/95: 2026-11-14 to 2026-11-15
  - t7/01 and t7/02: 2026-10-17 to 2026-10-18
  - t8/09: 2026-11-19 to 2026-11-20
  - t9/28: 2026-10-31 to 2026-10-30

  The sweep, over the whole tree at e3ba77bd, item by item: every line within two lines of the item's id or file name that holds its old date (`git grep -n -E -C2 '<id>|<file name>' -- . | grep -F '<old date>'`), and every line of the item's own file that holds its old date, its Filed line aside. 47 lines, counted per item. Updated: 1, owed t13/89's own Filed line, reached from t13/85's lines and corrected with t13/89. Left: 46, each a date that is not the day an item was filed: 39 the date of a ruling (28 ledger rows, 11 cites of a ruling in an item), 6 the date of a measurement or another event, and 1 text after a Filed line's dash (owed t13/87). A second search, each id's lines that say "filed" or "filing" (`git grep -n -i -E '<id>' -- . | grep -i 'filed\|filing'`, the items' own Filed lines aside), found 6 lines, none of which states a date an item was filed.
- **Why:** rr-filed-date-1 is in force; three items were corrected to their filing commits' dates on 2026-11-23, before that rule was decided; nothing in the tracker README makes an owed item's Filed line immutable; and a list would be a permanent exception for the lint to carry.
- **Supersedes:** none
