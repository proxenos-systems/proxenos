section: Security

- **A machine you removed from the mesh stays removed after a restart.** proxd now
  keeps the newest member list it installed and never starts on an older one.
  `proxd leave` deletes that copy.
