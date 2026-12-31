section: Changed

- **A hosted relay now limits its machines' sessions with the coordinator.** It
  serves 8 of one machine in a mesh, 512 of one mesh and 2,048 in all, and closes
  an older one when a new one comes past a limit. A machine or a mesh that has just
  closed many of them may wait a moment before it gets a new one. A large list or
  directory takes more round trips than before.
