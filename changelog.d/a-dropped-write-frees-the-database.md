section: Fixed

- **A write cancelled as it starts no longer leaves the database locked for the
  writes after it.** proxd now closes a database connection that is given back with a
  transaction still open, and logs a warning.
