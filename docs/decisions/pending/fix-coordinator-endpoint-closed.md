| Id | Date | Decision |
|---|---|---|
| rr-operator-3716 | 2026-12-31 | Spent. Operator: approved, word for word, the lines in the README of `proxenos-agora` on a coordinator's endpoint that closes by itself, and a dated line in owed `release-readiness/t13/48` that names the end of a single-mesh agora as one more cause of a restart. |
| rr-operator-3712 | 2026-12-31 | Operator: when the endpoint of a relay's coordinator has closed by itself, a hosted relay binds a new one, at most once in 30 seconds, and a relay for one mesh stops with an error; the relay's snapshot door says so in one error line. [§](#rr-operator-3712--a-coordinators-endpoint-that-closed-by-itself) |

### rr-operator-3712 — a coordinator's endpoint that closed by itself

- **Date:** 2026-12-31
- **Decided by:** operator
- **Status:** in force
- **Question:** A relay serves its coordinator, which hands out the member lists, on an endpoint of its own. What does the relay do when that endpoint has closed though nobody asked for it, on a hosted relay with many meshes, on a relay for one mesh, and at the snapshot door? The costs were named: on a hosted relay the machines' connections to the coordinator end and come back by themselves; on a relay for one mesh every relay connection drops, and it starts from its boot file.
- **Decision:** A hosted relay binds a new endpoint by itself, at most once in 30 seconds, and writes one error line; its relay connections stay. If the replacing itself fails by a fault in agora, agora stops with an error. A relay for one mesh stops with an error. The snapshot door writes one error line and takes no list until agora is restarted. The log lines, two sentences in `docs/architecture/invariants.md`, a clause in `.claude/rules/mesh.md` and the changelog entry are approved word for word.
- **Why:** The operator gave no reason of their own. Shown with the question: a restart of a hosted relay cuts every mesh. The 30 seconds are a choice and not measured; they equal the longest pause between two failed binds.
- **Supersedes:** none
