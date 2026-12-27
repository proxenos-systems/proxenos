section: Fixed

- **With two coordinators in a mesh, one no longer decides at once whether machines
  follow the other.** As long as a coordinator is a member of the mesh, a machine
  that was connected to it keeps it for at least three days after the last
  connection, and after that lets it go only when another one says that it no longer
  serves.
