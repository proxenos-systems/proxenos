section: Added

- **Linux: proxd and `proxenos-factor enroll` warn when the hard core-file limit is 0.** The
  YubiKey PIN prompt then runs at a core limit of 0, and a crash handler such as Apport could
  keep PIN digits; proxd warns at startup or its first ask with a YubiKey enrolled
  (enforcement `on`).
  ([#627](https://github.com/proxenos-systems/proxenos/pull/627))
