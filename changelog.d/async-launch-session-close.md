section: Security

- **A recipe launch submitted as a job now stops granting authority when its
  client goes, and a revoke now also revokes a child attenuated during it.**
  Once the session that submitted a launch closes, the launch can issue no new
  grants: a launch still before its first grant stops there, one mid-create
  leaves its sandbox running without network, SSH-agent or credential
  authority, and a running setup command is stopped. Before, the launch issued
  live grants after the session had closed, and an attenuation that read its
  parent just before a revoke could save a live child just after it.
