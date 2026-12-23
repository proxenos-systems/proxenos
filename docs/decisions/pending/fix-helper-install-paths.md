| Id | Date | Decision |
|---|---|---|
| rr-posture-install-source-1 | 2026-12-21 | Operator: the security posture page lists t9/156, the folder that the Windows helper is installed from, in the place of t9/20. [§](#rr-posture-install-source-1--the-posture-row-for-the-folder-the-helper-is-installed-from) |
| rr-posture-rows-4 | 2026-12-22 | Operator: t9/168, Windows' own programs started by their bare names, is fixed before the first signed Windows binary, and the security posture page lists it. [§](#rr-posture-rows-4--the-gate-and-the-posture-row-for-programs-started-by-their-bare-names) |

### rr-posture-install-source-1 — the posture row for the folder the helper is installed from

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** in force
- **Question:** t9/20 closes: the Windows helper service now runs from Program Files. What is left of it is t9/156: nobody checks the folder
  that the install and uninstall commands are run from. May the public security posture page name that, in the words shown, in the place of
  t9/20's row?
- **Decision:** Yes, in those words. The row stands under the items accepted until the first signed Windows binary.
- **Why:** The operator gave no reason.
- **Supersedes:** none

### rr-posture-rows-4 — the gate and the posture row for programs started by their bare names

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** t9/168: on Windows, `proxd` and `proxenos-doctor` start some of Windows' own programs by their bare names, and look in
  their own folder first for most DLLs. Is that fixed before the first signed Windows binary, or does it block nothing? And may the public
  security posture page name it, in the words shown?
- **Decision:** It is fixed before the first signed Windows binary. The page names it in those words, under the items accepted until then.
- **Why:** The operator gave no reason.
- **Supersedes:** none
