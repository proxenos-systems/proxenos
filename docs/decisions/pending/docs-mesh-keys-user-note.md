| Id | Date | Decision |
|---|---|---|
| rr-keys-doc-1 | 2026-12-17 | Operator: a short section on the machine's mesh keys goes into the user guide before the public switch. Arbiter: its content and its recovery steps. [§](#rr-keys-doc-1--the-machines-mesh-keys-in-the-user-guide) |

### rr-keys-doc-1 — the machine's mesh keys in the user guide

- **Date:** 2026-12-17
- **Decided by:** operator for the section and its timing; the arbiter for its content and steps
- **Status:** in force
- **Question:** The user guide says nothing about the two private keys a machine holds, how they are protected, or what to do if a copy leaks. Should it, and what should it say?
- **Decision:** `docs/user/adding-a-machine.md` gains a section saying what the two keys are and where they live; that they are protected by owner-only file permission, as SSH keys are, and not by encryption; that anything running as the account can read them, and that backups carry them; and how to replace them: remove the machine on the phone, leave the mesh, remove the `[mesh]` table, delete the two keys, make new ones with `proxd identity`, add the machine again and join. The guide's steps for moving to another mesh, and its section on leaving, now also say to remove the old `[mesh]` table before joining again, since `proxd join` prints a new one. How the keys are stored is unchanged.
- **Why:** Encrypting the keys at rest, or running the daemon as a separate user, was weighed and not taken: a program running as the person's account can already drive the daemon through its local socket, so either would add little for its cost. The case the posture leaves open, a copy taken off the machine such as a backup, is met by saying so and by the steps to replace the keys.
- **Supersedes:** none
