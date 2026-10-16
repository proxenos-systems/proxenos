section: Changed

- **Linux: YubiKey approval works on a host whose hard core-file limit is 0.** The PIN
  prompt then runs at a core limit of 0, not 1 byte. `proxenos-factor enroll`, and proxd at
  startup or at its first ask with a YubiKey enrolled (enforcement `on`), warn that a crash
  handler such as Apport could keep PIN digits.
