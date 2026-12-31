section: Fixed

- **On Linux, Proxenos started at a login waits up to 10 seconds for the password
  store.** Before, the first start could fail because the store was not there yet,
  and the service had to start it again. If the store never comes, Proxenos stops with
  an error as before, which now says how long it waited, and the service goes on
  trying.
