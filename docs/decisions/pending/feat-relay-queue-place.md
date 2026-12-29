| Id | Date | Decision |
|---|---|---|
| rr-operator-3484 | 2026-12-29 | Spent. Operator: approved three corrected sentences on the list limits of a hosted relay: in `docs/architecture/invariants.md`, the changelog and the relay's README. |
| rr-operator-3469 | 2026-12-29 | Operator: a hosted relay takes a member list from a machine only if it holds at most 2,048 certificates and 1 MiB. Approved with it: the texts of `invariants.md`, `.claude/rules/mesh.md`, the changelog and the relay's README on this, and the refusal's words. [§](#rr-operator-3469--the-largest-member-list-of-a-hosted-relay) |

### rr-operator-3469 — the largest member list of a hosted relay

- **Date:** 2026-12-29
- **Decided by:** operator
- **Status:** in force
- **Question:** May a hosted relay refuse a member list that a machine sends if it holds more than 2,048 certificates or 1 MiB, known that a mesh above that has no relay there after a restart of the relay, or one that goes on with an older list?
- **Decision:** Yes, both numbers. A list that the relay's operator puts in the boot file is not bound by them.
- **Why:** Checking a list takes time by its number of certificates, and other meshes may wait during it. No mesh that large is known.
- **Supersedes:** none
