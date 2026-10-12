section: Fixed

- **The app now notices when proxd restarts under it.** A command that finds
  the daemon connection gone drops the session and the sidebar reads
  "disconnected", instead of "connected" over panes failing with a broken
  pipe; Connect starts a new session.
