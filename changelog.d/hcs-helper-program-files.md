section: Security

- **`install-service` now copies the Windows helper to `C:\Program Files\Proxenos` and runs
  it from there.** An existing install keeps its old path until you run `uninstall-service`, then
  `install-service` from the new build. The command makes the folder new and deletes nothing: if
  `C:\Program Files\Proxenos` is already there, it refuses. So before each later install, an
  administrator deletes that folder by hand, after `uninstall-service`.
