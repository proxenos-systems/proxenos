| Id | Date | Decision |
|---|---|---|
| rr-posture-install-source-1 | 2026-12-21 | Operator: the security posture page lists t9/156, the folder that the Windows helper is installed from, in the place of t9/20. [§](#rr-posture-install-source-1--the-posture-row-for-the-folder-the-helper-is-installed-from) |
| rr-posture-rows-4 | 2026-12-22 | Operator: t9/168, Windows' own programs started by their bare names, is fixed before the first signed Windows binary, and the security posture page lists it. [§](#rr-posture-rows-4--the-gate-and-the-posture-row-for-programs-started-by-their-bare-names) |
| rr-posture-rows-6 | 2026-12-22 | Operator: the security posture page names all four programs in t9/168's row, and in t9/156's row the `proxd.exe` that `install-daemon-task` registers where it lies and why that way in is accepted for now; it is fixed before the first signed Windows binary. [§](#rr-posture-rows-6--the-words-of-two-posture-rows) |
| rr-helper-system-files-1 | 2026-12-22 | Operator: the Windows helper takes Windows' own programs and DLLs from the Windows system folder only, and that is now a written rule. [§](#rr-helper-system-files-1--the-helper-takes-windows-own-files-from-the-system-folder) |

### rr-posture-install-source-1 — the posture row for the folder the helper is installed from

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** partly superseded by rr-posture-rows-6; rr-t9-156-plan-2
- **Question:** t9/20 closes: the Windows helper service now runs from Program Files. What is left of it is t9/156: nobody checks the folder
  that the install and uninstall commands are run from. May the public security posture page name that, in the words shown, in the place of
  t9/20's row?
- **Decision:** Yes, in those words. The row stands under the items accepted until the first signed Windows binary.
- **Why:** The operator gave no reason.
- **Supersedes:** none

### rr-posture-rows-4 — the gate and the posture row for programs started by their bare names

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** partly superseded by rr-posture-rows-6; rr-windows-gate-1
- **Question:** t9/168: on Windows, `proxd` and `proxenos-doctor` start some of Windows' own programs by their bare names, and look in
  their own folder first for most DLLs. Is that fixed before the first signed Windows binary, or does it block nothing? And may the public
  security posture page name it, in the words shown?
- **Decision:** It is fixed before the first signed Windows binary. The page names it in those words, under the items accepted until then.
- **Why:** The operator gave no reason.
- **Supersedes:** none

### rr-posture-rows-6 — the words of two posture rows

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** partly superseded by rr-posture-rows-12; rr-t9-156-plan-2; rr-windows-gate-1
- **Question:** The security posture page's row for t9/168 named two programs, and four are affected. Its row for t9/156 did not name one way
  in: `install-daemon-task` registers `proxd.exe` where it lies to start at logon, so a user who can change that file decides what runs then.
  May both rows say so, in the words shown, and is that way in fixed before the first signed Windows binary, like the rest of t9/156?
  Asked later the same day, after the second review of #1027: may t9/156's row also count a folder above that `proxd.exe`'s folder and say why
  the logon task's way in is accepted for now, and may the README tell people to keep that `proxd.exe` where no other user can change it?
- **Decision:** Yes to both rows, in those words, and yes to the gate. How it is fixed is decided when it is built; named as likely were a copy
  that standard users cannot change, as the service has, or a refusal of a `proxd.exe` that they can change. Both rows name this entry too.
  Yes also to the three later texts, in the words shown.
- **Why:** The operator gave no reason, either time. The reasons shown: without the changes the page is too narrow, and it gave no reason for
  accepting the logon task's way in.
- **Supersedes:** rr-posture-rows-4 (in part: the words of the row's "What" cell); rr-posture-install-source-1 (in part: the words of the row's
  "What" cell and of its reason cell)

### rr-helper-system-files-1 — the helper takes Windows' own files from the system folder

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** `docs/architecture/invariants.md` still said that the Windows helper runs `sc` by its bare name. May it name the full path, and
  does it gain the rule that the helper takes Windows' own programs and DLLs from the Windows system folder only, with the two limits of that
  rule? And may the same bullet say exactly what `proxenos-doctor virtualization` checks?
- **Decision:** Yes to all three. The two clauses, the new rule and its line in `.claude/rules/vm-backends.md` were approved word for word.
- **Why:** The operator gave no reason. The reason shown with it: the old text describes the unsafe form, and unwritten, the rule stands only in the
  code and its tests.
- **Supersedes:** none
