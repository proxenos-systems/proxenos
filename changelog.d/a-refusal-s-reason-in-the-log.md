section: Fixed

- **A coordinator's reason for a refusal, or a relay address from it, can no longer
  start a line of its own in proxd's log.** Both are escaped and cut to 128 characters.
  A reason that stays the same is one warning for each connection at the most, not one at
  every poll.
