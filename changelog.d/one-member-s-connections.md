section: Security

- **A machine limits how many mesh connections one member may hold:** 16 for stoa, and 4
  each for SSH, presence and its coordinator. One more is closed. If five or more SSH
  sessions start at once from a machine that is not updated yet, some can fail; try again.
  More than 16 stoa calls at once from one machine to another can fail too, also from an
  updated machine.
