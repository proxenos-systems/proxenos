| Id | Date | Decision |
|---|---|---|
| rr-operator-mesh-target-bound-1 | 2026-12-24 | Operator: all sandboxes of a seat together hold at most 16 SSH streams to one target seat, refused with the permanent reason `mesh_target_stream_limit`; eight texts say so. [§](#rr-operator-mesh-target-bound-1--sixteen-sandbox-streams-to-one-target) |
| rr-operator-mesh-unread-1 | 2026-12-24 | Operator: five texts on the limits of a mesh connection: a paragraph in the invariants, the tests that pin it, its line in the mesh rules, what six sandboxes that do not read can hold up, and the 4 KiB of an ssh open frame. [§](#rr-operator-mesh-unread-1--the-limits-of-a-mesh-connection-in-the-normative-texts) |

### rr-operator-mesh-target-bound-1 — sixteen sandbox streams to one target

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** With the limits of rr-operator-mesh-unread-1, 24 full SSH streams that nobody reads stop all other SSH from a seat to the same target, a new `ssh` included, and six sandboxes were enough for that. May all sandboxes of a seat together hold at most 16 streams to one target, with a refusal reason of its own, and may eight texts say so, each as shown: two passages of the invariants and the places that follow from them, the sentence that a refused sandbox reads, the comment beside the audit record, the line in CLAUDE.md, a dated note in the gortyn/phase-5 record, and the changelog?
- **Decision:** Yes to the limit of 16, to the reason `mesh_target_stream_limit` and to all eight texts, as shown.
- **Why:** The operator gave no reason. What was shown: the limit of 32 MiB on a connection brought this in, and `main` does not have it; 16 leave the host's own SSH 7 of the 23 full streams that do no harm. What stays was shown too: four sandboxes can take all 16 places; the host's own `ssh` clients have no such limit, so 24 suspended ones still hold up the rest; and the name of the reason is permanent once it is merged.
- **Supersedes:** none; the clause on six sandboxes in rr-operator-mesh-unread-1 is no longer true, and its text is replaced.

### rr-operator-mesh-unread-1 — the limits of a mesh connection in the normative texts

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** A mesh endpoint now sets its own QUIC limits for every connection, and an ssh stream's open frame has a limit of 4 KiB. May the normative texts say so, each as shown: a paragraph in the invariants, the two tests that pin it, a line in `.claude/rules/mesh.md`, a clause that six sandboxes that do not read can hold up all other SSH from the seat to the same target, and a sentence on the open frame in the entry of `proxenos/ssh/1`?
- **Decision:** Yes to all five, as shown.
- **Why:** Until now a mesh endpoint set no limit of its own on what a whole connection may hold unread. The limit has a side effect that the texts name: sandboxes that do not read their streams can use up the shared 32 MiB.
- **Supersedes:** none
