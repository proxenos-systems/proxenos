| Id | Date | Decision |
|---|---|---|
| rr-hcs-install-root-1 | 2026-12-21 | Operator: install-service copies the Windows VM helper into Program Files and registers that copy. [§](#rr-hcs-install-root-1--where-the-windows-helper-service-runs-from) |

### rr-hcs-install-root-1 — where the Windows helper service runs from

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** in force
- **Question:** The helper service runs as LocalSystem from wherever its file was when it was installed. Should the installer copy it to
  a fixed folder, or refuse a folder that ordinary users can change?
- **Decision:** install-service copies the helper into C:\Program Files\Proxenos and registers that copy.
- **Why:** By default only administrators can write there, so no permission check is needed. ProgramData was not used because ordinary users
  may create folders in it.
- **Supersedes:** none
