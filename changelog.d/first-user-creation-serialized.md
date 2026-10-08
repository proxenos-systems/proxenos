section: Fixed

- **Two first connections to an empty store can no longer both become its
  owner.** On Windows LocalSystem and the daemon's account could race; the
  same account connecting twice at once no longer drops a connection.
