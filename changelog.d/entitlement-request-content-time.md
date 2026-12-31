section: Changed

- **The entitlement service waits at most 30 seconds for a request's
  content.** After that it answers `408 request_timeout` and closes the
  connection.
