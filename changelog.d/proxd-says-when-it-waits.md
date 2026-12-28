section: Changed

- **proxd's log now says when it is stuck waiting.** It says so when a sandbox has
  waited 10 seconds for a credential, for example because the key store is locked,
  and on Linux when a sandbox past its time limit does not end.
