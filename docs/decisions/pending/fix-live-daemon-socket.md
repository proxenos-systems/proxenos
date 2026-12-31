| Id | Date | Decision |
|---|---|---|
| rr-operator-3652 | 2026-12-30 | Operator: a starting proxd refuses while something answers on the daemon's Unix socket, and never deletes what is not a socket there. The three refusals' words, the rule in the invariants and the line in CLAUDE.md are approved. [§](#rr-operator-3652--a-starting-proxd-never-takes-a-socket-that-answers) |

### rr-operator-3652 — a starting proxd never takes a socket that answers

- **Date:** 2026-12-30
- **Decided by:** operator
- **Status:** in force
- **Question:** Two daemons of one user with different state directories share the path of the Unix socket and no lock, and the second one took it from the first. May a starting daemon refuse in three cases: something answers on the socket, the socket changed during the look, or something that is not a socket is at the path? Are the words of the refusals, the rule for the invariants and the line for CLAUDE.md approved as they stand?
- **Decision:** Yes, all of it. Not covered, and said in the rule: two daemons that start in the same instant over a leftover, a listener on macOS whose queue stays full for the whole look, and a proxd older than the rule, which still takes the socket.
- **Why:** The operator gave no reason. Shown with the question: the texts in full.
- **Supersedes:** none
