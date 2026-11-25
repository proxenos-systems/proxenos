| Id | Date | Decision |
|---|---|---|
| rr-877-r1-triage-1 | 2026-11-25 | Arbiter: triaged the first review of #877: six findings fixed in one commit, with the CRLF read that one of them exposed; three not changed. [§](#rr-877-r1-triage-1--the-first-review-round-of-pr-877) |
| rr-hook-lints-filed-fix-1 | 2026-11-25 | Arbiter: the 17 owed items whose Filed date differed from their filing commit's author date are corrected in the PR that adds the lint, with no grandfather list and nothing after the dash changed. [§](#rr-hook-lints-filed-fix-1--the-17-owed-items-whose-filed-date-differs-from-their-filing-commit-are-corrected) |
| rr-hook-lints-plan-1 | 2026-11-25 | Arbiter, provisional until the PR's review round: the commit-msg hook refuses a `Ruling:` line git does not read as a trailer and a value that is not one ruling id, through the matcher CI's trailer check uses; rules 1, 2 and 4 read above git's scissors line (rules 1 to 4 until the PR's first review round, rr-877-r1-triage-1); the tracker lint checks each owed item's Filed date against its filing commit. [§](#rr-hook-lints-plan-1--the-commit-msg-hook-refuses-a-ruling-line-git-does-not-read-and-a-value-that-is-not-one-id-and-the-lint-checks-filed-dates) |

### rr-hook-lints-plan-1 — the commit-msg hook refuses a Ruling line git does not read and a value that is not one id, and the lint checks Filed dates

- **Date:** 2026-11-25
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The commit-msg hook accepted a `Ruling:` line in the body, or in a last paragraph mixed with prose, which CI's trailer check refuses (rr-rulings-ledger-28). The tracker lint checked an owed item's Filed line for its shape only, while rr-filed-date-1 says which date it holds. What does the hook-lints plan build?
- **Decision:** The plan as proposed, provisional until the PR's review round, with these answers:
  1. The hook's new rule 6 refuses a `Ruling:` line git does not read as a trailer, and a value that is not one ruling id. It judges git's own parse (`git interpret-trailers --parse --no-divider`) with the matcher CI's reader uses, through `tracker.mjs ruling-message`. Whether the id has a ledger row stays CI's. Without `node` the rule is skipped with a line saying so, and the commit proceeds.
  2. Rules 1, 2 and 4 read the message above git's scissors line, so `git commit -v` with a Draft-Provenance trailer passes. Rules 3 and 5 read the whole file, and the order rules do not change. The PR's first review round revised this from rules 1 to 4 (rr-877-r1-triage-1).
  3. `tracker.mjs lint` checks each owed item's Filed date against the author date, in the author's own offset, of the oldest commit that added the item's file, renames followed. An item not yet committed is checked against today's local date, and the finding says so; a staged rename is judged against its filing commit (rr-877-r1-triage-1). A shallow clone, or a tree without git, is a finding.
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

### rr-877-r1-triage-1 — the first review round of PR #877

- **Date:** 2026-11-25
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The PR's first review returned nine findings on the commit-msg hook's rule 6 and the tracker lint's Filed check. Which are fixed, and how?
- **Decision:** Six findings are fixed in one commit, with one gap that a finding's check exposed; three are not changed.
  1. The hook-CI agreement test counts a hook refusal that holds no Ruling finding as its own class, so a refusal for another reason no longer reads as agreement.
  2. The Filed check also reads the index's renames against HEAD, with the same rename detection as the history read, so a staged `git mv` is judged against its filing commit. A rename made with plain `mv` and not staged still reads as a new file.
  3. The history read takes `--topo-order`, so an add is read before the renames that carry it whatever the committing machines' clocks say.
  4. A rename drops its source path's filing, so a later add at that path is a filing of its own.
  5. Rule 3, and rule 6's scan for column-0 `Ruling:` lines, read the whole message file, since `-F` and `-m` store the text below git's scissors line; git's parse and rules 1, 2 and 4 keep reading above it. This revises rr-hook-lints-plan-1's decision 2 for rule 3.
  6. The hook drops one trailing CR from each line before rules 1 to 4 read it; rules 5 and 6 read the file themselves.
  7. The no-node fixture links the Python interpreter itself, not a shim that needs the full PATH.

  Not changed: the lint's finding in a shallow clone (rr-hook-lints-plan-1's decision 3), the cost of the history read, and the tests' own fixture literals. Two points were settled by a check, with no ruling of their own: git stores a message's CRs only under `--cleanup=verbatim` (measured on `-F` under each cleanup mode and on `-m`), which the hook header states; and git reads a content swap between two paths in one commit as two edits, not two renames, which the tracker README states.
- **Why:** Each fix makes the hook or the lint judge a message or an item the way git and CI do; the three left were the ruled behaviour, a cost not borne out, or a test kept independent of the code on purpose.
- **Supersedes:** none
