| Id | Date | Decision |
|---|---|---|
| rr-core-plan-1 | 2026-12-21 | Arbiter: a mint's store insert requires a permit from its seal check; one `compile_fail` doctest pins each mistake, not each mint path, and the seal's constructor is public with its limit written down. [§](#rr-core-plan-1--what-a-mint-permit-proves) |

### rr-core-plan-1 — what a mint permit proves

- **Date:** 2026-12-21
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Owed `t9/71` asks that a mint's seal check and its store insert share one lock hold by construction, with a `compile_fail` doctest per mint path. How are the paths pinned, given that a doctest compiles as an outside crate and cannot see their bodies? And may the seal's constructor be public, which the crate's own store tests need?
- **Decision:** One doctest per mistake (an insert after the permit is dropped, an insert with no permit, a permit built by hand), each beside a version that compiles, instead of one per path. The three mint paths are covered because the store's only insert takes a permit. `SessionSeal::new` is public. Two limits are written on the types and in the item's close line: another crate can build its own empty seal, and the insert does not compare the row with the permit.
- **Why:** Doctests per path would be copies of one another and would say nothing about the engine's code. A public constructor is no wider than before, when any crate could call the insert with nothing.
- **Supersedes:** none
