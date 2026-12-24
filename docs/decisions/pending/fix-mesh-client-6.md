| Id | Date | Decision |
|---|---|---|
| rr-operator-mesh-unread-1 | 2026-12-24 | Operator: five texts on the limits of a mesh connection: a paragraph in the invariants, the tests that pin it, its line in the mesh rules, what six sandboxes that do not read can hold up, and the 4 KiB of an ssh open frame. [§](#rr-operator-mesh-unread-1--the-limits-of-a-mesh-connection-in-the-normative-texts) |

### rr-operator-mesh-unread-1 — the limits of a mesh connection in the normative texts

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** A mesh endpoint now sets its own QUIC limits for every connection, and an ssh stream's open frame has a limit of 4 KiB. May the normative texts say so, each as shown: a paragraph in the invariants, the two tests that pin it, a line in `.claude/rules/mesh.md`, a clause that six sandboxes that do not read can hold up all other SSH from the seat to the same target, and a sentence on the open frame in the entry of `proxenos/ssh/1`?
- **Decision:** Yes to all five, as shown.
- **Why:** Until now a mesh endpoint set no limit of its own on what a whole connection may hold unread. The limit has a side effect that the texts name: sandboxes that do not read their streams can use up the shared 32 MiB.
- **Supersedes:** none
