| Id | Date | Decision |
|---|---|---|
| rr-relay-clock-start-1 | 2026-12-22 | Operator: a relay whose box clock is not synchronised at its start waits up to 5 minutes for it, then starts anyway with a loud warning; there is no new setting. [§](#rr-relay-clock-start-1--a-relay-waits-for-its-clock-then-starts-anyway) |

### rr-relay-clock-start-1 — a relay waits for its clock, then starts anyway

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** A relay that starts while its clock is far ahead drops every member as expired, and they stay out until it is restarted. Only the README guarded against that. What does a relay do at its start when the box says that its clock is not synchronised: refuse to start after a wait, with a setting that turns this off; only warn; or wait up to 5 minutes and then start anyway? The cost of the third was named: with no working time service, every start takes the 5 minutes, and the relay serves nobody meanwhile.
- **Decision:** The third. The relay waits up to 5 minutes, with a warning in its log, and starts as soon as the clock is synchronised. If it never is, the relay starts anyway with a loud warning. There is no new setting.
- **Why:** The operator took the recommended choice. Its reason: a box whose clock is right but which has no working time service is likelier than one whose clock is far ahead and never synchronises, and a refusal would keep that box's relay down.
- **Supersedes:** none
