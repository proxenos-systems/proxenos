section: Security

- **proxd now warns in its log when a sandbox gets a read-only share of `~/.ssh`.** The
  sandbox can read the private keys there. The share still works.
