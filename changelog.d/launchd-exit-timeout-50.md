section: Fixed

- **On macOS, launchd now waits 50 s for proxd's shutdown drain, up from its
  5 s default.** The app no longer freezes while a restart waits. Existing
  installs keep 5 s until re-registered: toggle launch at login off and on, or
  run `selfhost stop`, then `selfhost start`.
  ([#436](https://github.com/proxenos-systems/proxenos/pull/436))
