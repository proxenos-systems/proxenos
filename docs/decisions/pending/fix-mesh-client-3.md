| Id | Date | Decision |
|---|---|---|
| rr-snapshot-words-2 | 2026-12-23 | Operator: a seat keeps the newest member list it installed and never starts behind it; the rule texts, the guides' texts and the new audit source value `kept` are approved by name. [§](#rr-snapshot-words-2--a-seat-keeps-its-newest-member-list) |

### rr-snapshot-words-2 — a seat keeps its newest member list

- **Date:** 2026-12-23
- **Decided by:** operator (the texts named below, the audit source value with them); arbiter (the plan behind them, and the WARN for two different lists with one number)
- **Status:** in force
- **Question:** ADR 0020 decision 1 says that the embedded coordinator's boot state is the seat's existing `snapshot_path`, never written by the daemon, and "No second boot file". So a member list that came over the mesh was gone at a restart, and a machine it had removed was a member again until the next fetch (owed/release-readiness/t13/215). May proxd keep that list in a file of its own?
- **Decision:** Yes, in `<state_dir>/mesh/snapshot.kept.bin`; `snapshot_path` stays the operator's and is never written. At start the newest list the root signed is the only one offered. If the gate refuses it, the seat starts with no members, and no older list gets in for the whole run. A kept file that is there but cannot be read refuses the start; one the root did not sign is ignored with a WARN. Leave removes the file, a join refuses beside it, and the standalone `proxenos-agora` keeps nothing. The texts approved by name are the two dated amendments of ADR 0020, the changed and new bullets of `invariants.md`, the lines of `CLAUDE.md` and `.claude/rules/mesh.md`, the sentences in the user guide and the re-root runbook, what proxd says but for that WARN, and `kept` in the append-only source set. The operator approved two changes from the review of PR #1052 the same day: the WARN for a kept file that the root did not sign names the file and, where a damaged one stays, how to replace it; and the runbook says that the copy by hand is not rehearsed.
- **Why:** The operator gave no reason. The reasons shown: today a restart can let a removed machine back in until the seat fetches the list again; and calling the audit value `file` would tell a reader that a person's file held the list.
- **Supersedes:** none
