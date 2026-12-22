section: Security

- **`install-service` now copies the Windows helper to `C:\Program Files\Proxenos` and runs
  it from there.** An existing install keeps its old path until you run `uninstall-service`, then
  `install-service` from the new build. That folder is for the helper alone: the command makes it
  new each time, and refuses if it holds another file.
