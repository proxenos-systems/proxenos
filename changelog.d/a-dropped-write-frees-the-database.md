section: Fixed

- **A write cancelled as it starts no longer locks the database until proxd is
  restarted.** proxd now closes a database connection that is given back with a
  transaction still open, and logs a warning.
