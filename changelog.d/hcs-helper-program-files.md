section: Security

- **`install-service` now copies the Windows helper to `C:\Program Files\Proxenos` and runs
  it from there.** An existing install keeps its old path until you run `uninstall-service`, then
  `install-service` from the new build. The command makes the folder new and deletes nothing that
  was there before: if `C:\Program Files\Proxenos` is already there, it refuses. So before each
  later install, an administrator deletes that folder by hand, after `uninstall-service`. It also
  refuses if anybody, your own account included, could change the new folder without administrator
  rights, and then removes that empty folder again. This can happen from Git Bash, MSYS2 or Cygwin:
  use the Command Prompt or PowerShell.
