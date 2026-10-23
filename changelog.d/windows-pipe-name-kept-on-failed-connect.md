section: Fixed

- **On Windows, another local account can no longer stand in for proxd's
  pipe.** Its clients (`proxenos-ssh`'s `.mesh` hooks included) refuse a pipe
  that any account but LocalSystem or their own serves, naming that account
  (so proxd refuses an HCS helper service installed under an `--account`
  other than LocalSystem; a helper run in an elevated console by proxd's own
  user owns its pipe as that user and is still reached); and the pipe no
  longer frees its name for a moment after a failed client connect or a
  cancelled accept, nor drops a client that connected as an accept was
  cancelled. A pipe that cannot stand up its next instance retries every
  100 ms with one warning, instead of spinning a core and logging a warning
  per attempt. If the host agent door's accept loop ever ends while proxd
  is running, proxd logs an error and shuts down (exiting non-zero) rather
  than keep serving with the door's pipe name free for another process.
  ([#619](https://github.com/proxenos-systems/proxenos/pull/619))
