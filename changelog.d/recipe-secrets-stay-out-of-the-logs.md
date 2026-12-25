section: Security

- **The logs no longer keep two parts of a recipe that can hold a secret.** The
  audit log records an endpoint address without its query, fragment, user name
  and password, and proxd's log no longer holds what a failed setup command
  printed.
