| Id | Date | Decision |
|---|---|---|
| rr-ssh-port-owner-1 | 2026-12-23 | Operator: on Windows the SSH bridge trusts only the service named `sshd` to hold its port; macOS and high ports are an item of their own. [§](#rr-ssh-port-owner-1--who-may-hold-the-ssh-bridges-port-on-windows) |

### rr-ssh-port-owner-1 — who may hold the SSH bridge's port on Windows

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** proxd connects an admitted SSH stream to a port on the seat's own loopback address and does not ask who listens there. On Windows another local account can take that port and receive the connection (future/0284). Whom does proxd trust to hold it, and does the same change cover macOS and ports of 1024 and up?
- **Decision:** Only the process of the running Windows service named `sshd`, under whatever account that service runs. A seat that runs a different SSH server is refused, with a reason, and no setting names another service. macOS and high ports are not part of this change; they get an item of their own.
- **Why:** The operator gave no reason. What was shown for the first part: the check stops another local account from receiving the connection, a different SSH server is refused with the reason, and the facts were measured on one Windows build with OpenSSH 9.5p2 only. The risk was shown too: if a later version hands connections to another process, those seats refuse all SSH until proxd is updated. No reason was shown for the second part.
- **Supersedes:** none
