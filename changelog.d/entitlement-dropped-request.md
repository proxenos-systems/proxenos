section: Fixed

- **A request dropped as its database write begins no longer blocks the entitlement service's
  later writes.** The service now closes a database connection that is given back with a
  transaction still open, and logs a warning.
