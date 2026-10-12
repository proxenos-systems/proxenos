section: Fixed

- **A container sandbox that exits on its own no longer leaves its state
  behind.** proxd now removes `<state_dir>/sandbox-state/<id>` once the exit
  is observed. Directories left by earlier versions for sandboxes that are no
  longer running can be deleted by hand.
