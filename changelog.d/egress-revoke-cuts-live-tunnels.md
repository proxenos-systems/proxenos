section: Security

- **Revoking a sandbox's egress authority now ends its open tunnels.** A
  `RevokeCapability`, the session close that revokes a launch's grants, or the
  capability's expiry now cuts every live egress connection admitted under it,
  `.mesh` SSH sessions to other fleet seats included. Before, only new
  connections were refused.
