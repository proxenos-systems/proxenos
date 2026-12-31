section: Fixed

- **A second `proxd` of the same user no longer cuts the first one off.** While
  the first one answers on the socket, the second refuses to start and says why.
  If you run two with different state directories, stop one or give it its own
  `XDG_RUNTIME_DIR` (`TMPDIR` on macOS).
