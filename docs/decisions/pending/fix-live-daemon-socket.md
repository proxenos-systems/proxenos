| Id | Date | Decision |
|---|---|---|
| rr-operator-3749-1 | 2026-12-31 | Operator: the refusal beside a live daemon, and the changelog entry, no longer offer a runtime directory of its own as a second way out. [§](#rr-operator-3749-1--the-refusal-beside-a-live-daemon-names-one-way-out) |
| rr-operator-3652 | 2026-12-30 | Operator: a starting proxd refuses while something answers on the daemon's Unix socket, and never deletes what is not a socket there. The three refusals' words, the rule in the invariants and the line in CLAUDE.md are approved. [§](#rr-operator-3652--a-starting-proxd-never-takes-a-socket-that-answers) |

### rr-operator-3749-1 — the refusal beside a live daemon names one way out

- **Date:** 2026-12-31
- **Decided by:** operator
- **Status:** in force
- **Question:** The refusal of a proxd that finds another one on its socket offered two ways out: stop the other one, or give this one a runtime directory of its own. The changelog entry gave the same advice. On Linux the second way is not safe: the lock that guards the micro-VMs' slices lies in the runtime directory, so two daemons with two directories hold two locks. May both texts name only the first way?
- **Decision:** Yes. The refusal ends with the advice to stop the other daemon first, and the changelog entry says to run one at a time. The other two refusals, the rule in the invariants and the line in CLAUDE.md stay as approved.
- **Why:** The operator gave no reason. Shown with the question: with a second runtime directory, the second daemon's start can stop a sandbox that the first one is just creating.
- **Supersedes:** rr-operator-3652 (in part: the last sentence of the refusal beside a live daemon)

### rr-operator-3652 — a starting proxd never takes a socket that answers

- **Date:** 2026-12-30
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-3749-1
- **Question:** Two daemons of one user with different state directories share the path of the Unix socket and no lock, and the second one took it from the first. May a starting daemon refuse in three cases: something answers on the socket, the socket changed during the look, or something that is not a socket is at the path? Are the words of the refusals, the rule for the invariants and the line for CLAUDE.md approved as they stand?
- **Decision:** Yes, all of it. Not covered, and said in the rule: two daemons that start in the same instant over a leftover, a listener on macOS whose queue stays full for the whole look, and a proxd older than the rule, which still takes the socket.
- **Why:** The operator gave no reason. Shown with the question: the texts in full.
- **Supersedes:** none
