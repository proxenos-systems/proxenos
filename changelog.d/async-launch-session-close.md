section: Security

- **A recipe launch submitted as a job now stops granting authority when its
  client goes.** Once the session that submitted it closes, the launch can
  issue no new grants: a launch still before its first grant stops there, one
  mid-create leaves its sandbox running without network, SSH-agent or
  credential authority, and a running setup command is stopped. Before, the
  launch issued live grants after the session had closed.
