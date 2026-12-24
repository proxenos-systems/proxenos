| Id | Date | Decision |
|---|---|---|
| rr-posture-rows-12 | 2026-12-23 | Operator: the security posture page's row for t9/168 names the DLLs alone, since our programs now start Windows' own programs by their full path. [§](#rr-posture-rows-12--the-row-for-t9168-names-the-dlls-alone) |

### rr-posture-rows-12 — the row for t9/168 names the DLLs alone

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** partly superseded by rr-windows-gate-1
- **Question:** The security posture page's row for t9/168 names two things that can run in place of one of Windows' own: a DLL and a program
  that lie beside ours. `proxd` and `proxenos-doctor` now start Windows' own programs by their full path, so the second is fixed. May the
  row name the DLLs alone, in the words shown?
- **Decision:** Yes, in those words. The row's other cells stay, and so does the gate: the DLLs are fixed before the first signed Windows binary.
- **Why:** The operator gave no reason.
- **Supersedes:** rr-posture-rows-6 (in part: the words of the "What" cell of t9/168's row)
