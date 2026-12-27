section: Fixed

- **The Linux AppImage no longer takes its own `proxd` for an installed one.**
  It refused every refresh, and the login service named a path that ended with
  the app. If Settings says that the daemon is gone, turn the login switch off
  and on.
