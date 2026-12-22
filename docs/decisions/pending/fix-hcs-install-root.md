| Id | Date | Decision |
|---|---|---|
| rr-hcs-install-root-1 | 2026-12-21 | Operator: install-service copies the Windows VM helper into Program Files and registers that copy. [§](#rr-hcs-install-root-1--where-the-windows-helper-service-runs-from) |
| rr-hcs-install-root-2 | 2026-12-21 | Operator: install-service refuses to run from the installed copy, and refuses an install folder that holds another file. [§](#rr-hcs-install-root-2--when-install-service-refuses) |

### rr-hcs-install-root-1 — where the Windows helper service runs from

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** in force
- **Question:** The helper service runs as LocalSystem from wherever its file was when it was installed. Should the installer copy it to
  a fixed folder, or refuse a folder that ordinary users can change?
- **Decision:** install-service copies the helper into C:\Program Files\Proxenos and registers that copy.
- **Why:** By default only administrators can write there, so no permission check is needed there. ProgramData was not used because ordinary users
  may create folders in it.
- **Supersedes:** none

### rr-hcs-install-root-2 — when install-service refuses

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** in force
- **Question:** A file or folder that was already in C:\Program Files\Proxenos can still be open to the user it came from. Should
  install-service refuse, where it would otherwise have to read permissions?
- **Decision:** Yes, twice, each with its own message. Run from the installed copy itself, it refuses. When the folder holds a file
  besides the helper, it refuses before it deletes anything. Otherwise it makes the folder new at each install.
- **Why:** A new folder and a new file take the permissions of Program Files, so nothing older carries over. The cost was accepted: the
  copy left after uninstall-service cannot reinstall itself, and a proxd.exe put in that folder by hand must be moved out first.
- **Supersedes:** none
