section: Fixed

- **A seat's coordinator connection now retries when a dial hangs, instead of
  waiting on it forever.** Each attempt is bounded at 30 s, like the peer
  redials, and a timed-out attempt logs `coordinator dial timed out` at INFO.
