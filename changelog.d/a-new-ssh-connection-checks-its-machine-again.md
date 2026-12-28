section: Fixed

- **A new SSH or SSH-agent connection checks again which machine it is for.** If a new member list
  gave the machine another mesh identity while the connection was being made, the attempt ends as
  unreachable. Connect again to reach the machine.
