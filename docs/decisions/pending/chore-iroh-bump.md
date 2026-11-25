| Id | Date | Decision |
|---|---|---|
| rr-iroh-bump-relay-pages-2 | 2026-11-24 | Arbiter, told to the operator for their veto: the iroh 1.5.0 bump PR gains a test of the relay's public pages, with a TLS arm, in agora's existing coord test binary; no dependency, feature or lock change beyond the bump's own, no product code exposed for it, its commit before the version move, and one test-side discrimination run. [§](#rr-iroh-bump-relay-pages-2--the-bump-pr-gains-a-test-of-the-relays-public-pages) |
| rr-iroh-bump-relay-pages-3 | 2026-11-24 | Arbiter: the relay-pages test's claim is narrowed, because asking for the listed pages and one unlisted path cannot show that no other page exists (a page a release adds is found by re-reading iroh-relay's route table at each move), and the test keeps an arm showing that the relay's access control refuses a non-member. [§](#rr-iroh-bump-relay-pages-3--the-relay-pages-tests-claim-and-its-access-arm) |

### rr-iroh-bump-relay-pages-2 — the bump PR gains a test of the relay's public pages

- **Date:** 2026-11-24
- **Decided by:** arbiter, told to the operator for their veto
- **Status:** in force
- **Question:** invariants.md's mesh transport bullet lists the pages a relay's HTTP(S) listener serves to anyone, as a reading of iroh-relay 1.4.1, and the iroh 1.5.0 move makes that reading stale. Should the move's PR also carry a test that requests those pages, so that a later iroh move that changes them fails a test?
- **Decision:** Yes, with a TLS arm, because the sentence makes its claims about the TLS mode. The test is one module of proxenos-agora's existing coord test binary; it adds no dependency, feature or lock change beyond the move's own; agora's relay config builder stays private, and the test's doc says it pins iroh-relay's route table under a config the test builds; its commit comes before the version move, so the move is what it judges; and one panoptest discrimination run with a test-side splice proves it, since no product line controls the behaviour.
- **Why:** the normative list should fail a test when an iroh move changes it, not wait for a re-read alone.
- **Supersedes:** none

### rr-iroh-bump-relay-pages-3 — the relay-pages test's claim and its access arm

- **Date:** 2026-11-24
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The plan addendum said the relay-pages test shows the listener serves exactly the listed pages, and its test no longer checked the access control on the relay protocol. Do those stand?
- **Decision:** No. The claim is that the test catches a listed page dropped or changed, and the unlisted path no longer answering 404; it does not catch a page a release adds, which the re-read of iroh-relay's route table at each move finds, and the plan, the test's doc and its limits say so. The test keeps an arm in which the relay's access control refuses a non-member, because the sentence's first claim is that the access control gates the relay protocol.
- **Why:** a test that asks for a fixed list and one other path cannot show that nothing else answers; and the access claim needs its own pin.
- **Supersedes:** none
