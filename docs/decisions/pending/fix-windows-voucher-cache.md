| Id | Date | Decision |
|---|---|---|
| rr-0306-way-1 | 2026-12-23 | Operator: on Windows, `proxd` goes on using a cached relay voucher that another account can read, replaces the file at once and warns. [§](#rr-0306-way-1--a-readable-voucher-cache-is-replaced-not-refused) |

### rr-0306-way-1 — a readable voucher cache is replaced, not refused

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** On Windows, `proxd` keeps its relay voucher in a file, and nothing noticed when another account on the machine could read it
  (`future/0306`). When `proxd` finds that at its start, does it refuse to start, delete the file and fetch a new voucher, only warn, or go on
  using the voucher and replace the file? And may the warning and the invariants say so, in the words shown?
- **Decision:** It goes on using the voucher, replaces the file by one that only its own account and SYSTEM can open, and warns. Yes to both texts,
  word for word. Asked next, by name: a file that cannot be replaced is deleted, the warning says that instead, and `proxd` goes on using the
  voucher it has read; yes to that sentence for the invariants too. Asked again after the pull request's review, by
  name, with new words for the warnings: yes, word for word. They say that the file was not closed to other accounts, and each says how long a
  copy works. And at its start `proxd` removes a temporary copy that an earlier write left behind, and warns if it cannot.
  Yes also to half a sentence on this file in `CLAUDE.md`, word for word.
- **Why:** The reasons shown: the voucher opens no mesh, no machine and no content, and it runs out within 7 days, so refusing to start would stop
  a whole seat over it; deleting it would take the paid relays away until a fetch works; a warning alone would leave the file readable; and none
  of the four takes a voucher back from somebody who has copied it.
- **Supersedes:** none
