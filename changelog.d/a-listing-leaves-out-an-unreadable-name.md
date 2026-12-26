section: Fixed

- **On Linux, one file with an unreadable name no longer makes a shared folder's whole listing
  fail in the sandbox.** A file whose name is not valid UTF-8 is left out, and proxd's log says so.
  Rename it to see it in the sandbox.
