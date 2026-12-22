section: Fixed

- **A stopping agora or proxd closes its mesh endpoint,** so that members are
  told of the stop instead of waiting out a timeout. A stop can take up to 3
  seconds longer for agora's coordinator and up to 1 second for proxd.
