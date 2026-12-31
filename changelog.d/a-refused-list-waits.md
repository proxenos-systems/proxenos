section: Fixed

- **A member list that a relay refuses is no longer sent to it every 5 seconds.** A
  machine sends the same list again after a wait that grows to about a minute, and a
  newer one at the next poll. Once a relay has room again and keeps it, a removal can
  reach it up to about 75 seconds later than before.
