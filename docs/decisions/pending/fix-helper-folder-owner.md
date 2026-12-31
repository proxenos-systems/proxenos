| Id | Date | Decision |
|---|---|---|
| rr-operator-3732 | 2026-12-31 | Operator: install-service refuses when anybody but Windows' own accounts could change the folder that it has just made, and deletes that empty folder again; rr-hcs-install-root-1 and -3 are partly superseded. [§](#rr-operator-3732--who-may-change-the-helpers-new-folder) |

### rr-operator-3732 — who may change the helper's new folder

- **Date:** 2026-12-31
- **Decided by:** operator
- **Status:** in force
- **Question:** The folder that install-service makes belongs to whoever the shell's token names, which from Git Bash, MSYS2 or Cygwin can be the
  person's own account. Should install-service look at the new folder before it copies the helper, and what does it do if somebody else can change it?
- **Decision:** It looks right after it has made the folder. If anybody but SYSTEM, Administrators and TrustedInstaller can change it, or the look fails,
  it deletes that folder while it is empty, installs nothing, and says who can change it and which prompt to use, or why the look failed. The operator
  also approved the sentence in `docs/architecture/invariants.md` and the README's step for Windows, which names the Command Prompt and PowerShell.
  The first published Windows build waits for this change.
- **Why:** The operator accepted the recommendation. The reason shown with it: the bad case cannot arise any more, and the message says what to do. The
  cost was accepted: somebody who uses Git Bash has to open another prompt once. The first published Windows build waits because a later version cannot
  repair a folder that is already there.
- **Supersedes:** rr-hcs-install-root-3 (in part: the empty folder that the same command has just made is deleted again); rr-hcs-install-root-1 (in
  part: the reason that no permission check is needed there)
