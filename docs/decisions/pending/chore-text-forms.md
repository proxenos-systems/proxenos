| Id | Date | Decision |
|---|---|---|
| rr-text-forms-record-field-1 | 2026-12-06 | Arbiter: an owed item's close line may name a record after its run, and the lint then finds the run in that record's verdicts; a pin names a crate or a file path, so that a tooling test can be named. [§](#rr-text-forms-record-field-1--a-close-line-may-name-its-record) |
| rr-text-forms-close-tree-1 | 2026-12-06 | Operator: a close line's names resolve in the tree of the last commit that changed its item, or in the working tree while the item is modified or untracked; never in today's tree. [§](#rr-text-forms-close-tree-1--a-close-line-resolves-at-its-items-commit) |
| rr-text-forms-picks-1 | 2026-12-02 | Operator: the text-forms tooling is built after the checks command's slice 1 merges; a class of NOT FOUND reference in the quote check becomes a FAIL only once a count over the stored reports finds no false hit in it; a commit body over 20 free lines is flagged, not refused; and the CLAUDE.md commit-body wording is the one approved by name. [§](#rr-text-forms-picks-1--four-picks-on-the-text-forms-tooling) |

### rr-text-forms-picks-1 — four picks on the text-forms tooling

- **Date:** 2026-12-02
- **Decided by:** operator
- **Status:** in force
- **Question:** The text-forms plan turns the facts in owed items, close lines, ledger rows and commit bodies into fields that a command fills and a lint checks. Four choices were open: whether it waits for the checks command's slice 1, whether a NOT FOUND reference fails at once, whether a long commit body is refused, and which CLAUDE.md wording it lands.
- **Decision:** It is built after slice 1 merges. A class of NOT FOUND reference becomes a FAIL only after the fixed check is re-run over the stored reports and the class shows no false hit; a class with one stays JUDGE, and a quoted string always does. A body over 20 free lines is a flag, not a refusal; a hard limit waits for two weeks of numbers. The CLAUDE.md wording is the text approved by name, with new dependencies kept in its list; any other wording is a new approval.
- **Why:** A FAIL on a class that still has false hits would refuse correct texts. The body-length limit has no measured median for the free part yet.
- **Supersedes:** none

### rr-text-forms-record-field-1 — a close line may name its record

- **Date:** 2026-12-06
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The plan has the close line's lint check that the run id is in the item's registered record when it has one, but an owed item names no record. How does an item name its record, and how does a pin name a test that is not in a crate?
- **Decision:** The close line takes an optional `record <name>` after its run. When present, the name is registered in a results directory and the run is in that record's verdicts file. A pin names a crate, whose `.rs` files define the test, or a file path that holds the test's name.
- **Why:** It makes the plan's "when it has one" explicit and adds no stored field; a node test lives in a file, not a crate.
- **Supersedes:** none

### rr-text-forms-close-tree-1 — a close line resolves at its item's commit

- **Date:** 2026-12-06
- **Decided by:** operator
- **Status:** in force
- **Question:** The close line's lint first resolved its file, symbol and test names in today's tree, so a later rename would have forced an edit to a closed item. Where do the names resolve?
- **Decision:** In the tree of the last commit that changed the item file; while the item is modified or not yet committed, in the working tree. No new stored field. A shallow clone is a finding, as for the Filed date.
- **Why:** A close line is record text. The citation lint already leaves dated records out of its current-tree check, and the evidence records read a pinned revision.
- **Supersedes:** none
