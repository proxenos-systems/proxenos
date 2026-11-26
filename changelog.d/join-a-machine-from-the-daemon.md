section: Added

- **`proxd identity`, `proxd join` and `proxd leave` add a machine to a mesh
  without hand-copied files.** `identity` makes the machine's keys and shows
  what the phone needs; `join` checks the phone's files, asks you to type the
  root key's 16 characters, installs them and shows a join code; `leave`
  removes what `join` installed. Stop the daemon first. The phone app does
  not yet have the add screen, the pasted block or the join code's entry.
