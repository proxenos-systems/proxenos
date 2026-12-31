| Id | Date | Decision |
|---|---|---|
| rr-hcs-install-root-1 | 2026-12-21 | Operator: install-service copies the Windows VM helper into Program Files and registers that copy. [§](#rr-hcs-install-root-1--where-the-windows-helper-service-runs-from) |
| rr-hcs-install-root-2 | 2026-12-21 | Operator: install-service refuses to run from the installed copy, and refuses an install folder that holds another file. [§](#rr-hcs-install-root-2--when-install-service-refuses) |
| rr-hcs-install-root-3 | 2026-12-21 | Operator: install-service deletes nothing and refuses an install folder that is already there; rr-hcs-install-root-2 is partly superseded. [§](#rr-hcs-install-root-3--an-install-folder-that-is-already-there) |

### rr-hcs-install-root-1 — where the Windows helper service runs from

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-3732
- **Question:** The helper service runs as LocalSystem from wherever its file was when it was installed. Should the installer copy it to
  a fixed folder, or refuse a folder that ordinary users can change?
- **Decision:** install-service copies the helper into C:\Program Files\Proxenos and registers that copy.
- **Why:** By default only administrators can write there, so no permission check is needed there. ProgramData was not used because ordinary users
  may create folders in it.
- **Supersedes:** none

### rr-hcs-install-root-2 — when install-service refuses

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** partly superseded by rr-hcs-install-root-3
- **Question:** A file or folder that was already in C:\Program Files\Proxenos can still be open to the user it came from. Should
  install-service refuse, where it would otherwise have to read permissions?
- **Decision:** Yes, twice, each with its own message. Run from the installed copy itself, it refuses. When the folder holds a file
  besides the helper, it refuses before it deletes anything. Otherwise it makes the folder new at each install.
- **Why:** A new folder and a new file take the permissions of Program Files, so nothing older carries over. The cost was accepted: the
  copy left after uninstall-service cannot reinstall itself, and a proxd.exe put in that folder by hand must be moved out first.
- **Supersedes:** none

### rr-hcs-install-root-3 — an install folder that is already there

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-3732
- **Question:** An install that deletes an older C:\Program Files\Proxenos does so as administrator. A user who can change that folder can put
  other files in it, and they are deleted too. Should install-service check the folder more closely, or delete nothing?
- **Decision:** It deletes nothing. If anything has that name, install-service refuses and says what to do: uninstall the service, move out
  what is to be kept, delete the folder, install again.
- **Why:** The operator picked the recommended option and gave no reasons of their own. The reason on record is the arbiter's: Making the
  folder is one step that fails if anything is there, so nobody can change the folder between a check and a delete. The cost was accepted:
  before each later install, an administrator deletes the folder by hand.
- **Supersedes:** rr-hcs-install-root-2 (in part: a folder that holds only the helper is no longer made new, but refused)
