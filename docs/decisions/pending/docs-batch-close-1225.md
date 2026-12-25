| Id | Date | Decision |
|---|---|---|
| rr-operator-posture-1078-1 | 2026-12-25 | Operator: on the security posture page, the row of owed t11/02 also names a restart of the machine, after which proxd could signal an unrelated process group. [§](#rr-operator-posture-1078-1--a-restart-of-the-machine-joins-the-row-of-t1102) |
| rr-operator-posture-1078-2 | 2026-12-25 | Operator: the security posture page gets a row for another local account that takes the inference listener's port before proxd starts, and the case is an open item, `future/0333`. [§](#rr-operator-posture-1078-2--a-row-for-the-inference-port-taken-before-proxd-starts) |

### rr-operator-posture-1078-1 — a restart of the machine joins the row of t11/02

- **Date:** 2026-12-25
- **Decided by:** operator
- **Status:** in force
- **Question:** A start of proxd ends leftover micro-VMs by process id and start time. Neither a row nor a record says which boot of the machine it is from, so after a restart of the machine one could match an unrelated process group (`owed/release-readiness/t11/02`, read from the code). The row of that item named only a process id that wraps and an unreadable process entry. May it name this case, in the words shown?
- **Decision:** Yes, in the words shown. The sentence above the table that says what the rows follow names the case too.
- **Why:** The reasons shown: a match needs chance and is very unlikely, it was found by reading the code, and its fix is tracked but not built.
- **Supersedes:** none

### rr-operator-posture-1078-2 — a row for the inference port taken before proxd starts

- **Date:** 2026-12-25
- **Decided by:** operator
- **Status:** in force
- **Question:** The row of `future/0179` left the security posture page when the inference listener got a key. The key does not stop an account that takes the port before proxd starts: it receives the prompts, and the key, of clients that connect. That stood only in a resolved item. Does the case get an open item and a row, in the words shown?
- **Decision:** Yes to both, in the words shown.
- **Why:** The reasons shown: the page promises to name every known open item and lists the similar case on the SSH port, and the change that gave the listener a key took away the page's only row about its port.
- **Supersedes:** none
