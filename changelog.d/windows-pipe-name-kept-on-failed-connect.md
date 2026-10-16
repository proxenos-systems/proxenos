section: Fixed

- **On Windows, another local account can no longer stand in for proxd's
  pipe.** Its clients (`proxenos-ssh`'s `.mesh` hooks included) refuse a pipe
  that any account but LocalSystem or their own serves, naming that account;
  and the pipe no longer frees its name for a moment after a failed client
  connect or a cancelled accept, nor drops a client that connected as an
  accept was cancelled.
