section: Changed

- **`proxd join` writes your mesh's settings to `join.toml`.** If the join block
  names your mesh's coordinator, and that is another machine, there are no lines
  to paste on a mesh with a relay. It can run again on the same mesh, and
  `proxd leave` removes the file. An older `proxd` doesn't read it: run
  `proxd leave` before you go back. To leave or join again on a machine that
  joined before this release, clean up by hand first (see the guide).
