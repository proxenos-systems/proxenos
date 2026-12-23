| Id | Date | Decision |
|---|---|---|
| rr-relay-clock-start-1 | 2026-12-22 | Operator: a relay whose box clock is not synchronised at its start waits up to 5 minutes for it, then starts anyway with a loud warning; there is no new setting. [§](#rr-relay-clock-start-1--a-relay-waits-for-its-clock-then-starts-anyway) |
| rr-door-watch-port-1 | 2026-12-22 | Operator: no door line names a source address, and no such logging is built; whoever runs the relay watches the door's port on the box instead, on the screen only, never on a free relay. [§](#rr-door-watch-port-1--the-doors-port-is-watched-no-address-is-logged) |

### rr-relay-clock-start-1 — a relay waits for its clock, then starts anyway

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** A relay that starts while its clock is far ahead drops every member as expired, and they stay out until it is restarted. Only the README guarded against that. What does a relay do at its start when the box says that its clock is not synchronised: refuse to start after a wait, with a setting that turns this off; only warn; or wait up to 5 minutes and then start anyway? The cost of the third was named: with no working time service, every start takes the 5 minutes, and the relay serves nobody meanwhile.
- **Decision:** The third. The relay waits up to 5 minutes, with a warning in its log, and starts as soon as the clock is synchronised. If it never is, the relay starts anyway with a loud warning. There is no new setting.
- **Why:** The operator took the recommended choice. Its reason: a box whose clock is right but which has no working time service is likelier than one whose clock is far ahead and never synchronises, and a refusal would keep that box's relay down.
- **Supersedes:** none

### rr-door-watch-port-1 — the door's port is watched, no address is logged

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** The operator had asked, with plan 2 of the join ceremony, that a diagnosis of the relay's door can show the IP address a machine came from; rr-door-debug-defer-1 put off how. Is that built, as a file of its own that is switched on for a diagnosis and deleted after 24 hours, or is it a recipe to watch the door's port, with no code?
- **Decision:** The recipe. The relay's README says how to watch the door's port with tcpdump while the machine tries again: on the screen only, with nothing saved, and never on a free relay. No code is built. This replaces the address logging that the operator had asked for with plan 2, and settles what rr-door-debug-defer-1 deferred to owed t9/53.
- **Why:** The operator took the recommended choice. Its reasons: the recipe also shows a machine that is turned away before the door decides, there is nothing to delete, and what the beta notice says about IP addresses stays as it is. What it does not give was named: the machine's mesh id and the reason for a refusal.
- **Supersedes:** none
