| Id | Date | Decision |
|---|---|---|
| rr-operator-3737 | 2026-12-31 | Spent. Operator: approved three texts beside rr-operator-3729: a dated line in owed t13/48 and one in byzantion/phase-2's plan, each saying that up to about 75 seconds come on top after a relay has refused a member list for minutes, and a narrower changelog sentence on repeated warnings. |
| rr-operator-3729 | 2026-12-31 | Operator: a member list that a relay refused waits longer after each refusal, up to about 75 seconds, before the machine sends it again; a newer list goes at the next poll. [§](#rr-operator-3729--a-refused-member-list-waits) |

### rr-operator-3729 — a refused member list waits

- **Date:** 2026-12-31
- **Decided by:** operator
- **Status:** in force
- **Question:** How soon does a machine send its member list again to a relay that refused it?
- **Decision:** After each refusal of the same list the machine waits longer, up to about 75 seconds, whatever the reason of the refusal, "busy" included. A newer list goes at the next poll, and a new connection starts with short waits again.
- **Why:** The operator accepted the recommendation. The reasons shown with it: a list that a relay refuses for good no longer crosses the network every 5 seconds, and a wait that does not depend on the reason leaves its words free to change. Shown as its price: a removal can reach a relay that was busy for some minutes up to about 75 seconds later than before.
- **Supersedes:** none
