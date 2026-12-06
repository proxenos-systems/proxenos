| Id | Date | Decision |
|---|---|---|
| rr-text-forms-picks-1 | 2026-12-02 | Operator: the text-forms tooling is built after the checks command's slice 1 merges; a class of NOT FOUND reference in the quote check becomes a FAIL only once a count over the stored reports finds no false hit in it; a commit body over 20 free lines is flagged, not refused; and the CLAUDE.md commit-body wording is the one approved by name. [§](#rr-text-forms-picks-1--four-picks-on-the-text-forms-tooling) |

### rr-text-forms-picks-1 — four picks on the text-forms tooling

- **Date:** 2026-12-02
- **Decided by:** operator
- **Status:** in force
- **Question:** The text-forms plan turns the facts in owed items, close lines, ledger rows and commit bodies into fields that a command fills and a lint checks. Four choices were open: whether it waits for the checks command's slice 1, whether a NOT FOUND reference fails at once, whether a long commit body is refused, and which CLAUDE.md wording it lands.
- **Decision:** It is built after slice 1 merges. A class of NOT FOUND reference becomes a FAIL only after the fixed check is re-run over the stored reports and the class shows no false hit; a class with one stays JUDGE, and a quoted string always does. A body over 20 free lines is a flag, not a refusal; a hard limit waits for two weeks of numbers. The CLAUDE.md wording is the text approved by name, with new dependencies kept in its list; any other wording is a new approval.
- **Why:** A FAIL on a class that still has false hits would refuse correct texts. The body-length limit has no measured median for the free part yet.
- **Supersedes:** none
