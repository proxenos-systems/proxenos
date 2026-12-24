section: Security

- **On the VM tiers, a guest's console can no longer make `proxd` use more and more memory, or
  end its own log early.** A console line over 16 KiB, or one that is not valid text, is left out,
  and the log says so; the lines after it are logged. Carriage returns are dropped from a line on
  Linux and macOS too, as on Windows before.
