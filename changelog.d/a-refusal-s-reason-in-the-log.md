section: Fixed

- **A coordinator's reason for a refusal can no longer start a line of its own in
  proxd's log.** It is escaped and cut to 128 characters, for a refused fetch and a
  refused member list too.
