| Id | Date | Decision |
|---|---|---|
| rr-arb98-acme-blocking-3 | 2026-11-24 | Spent. Operator: owed t8/16 (a relay first runs tokio-rustls-acme 0.10.0's certificate renewal live) is not a release gate and gates no relay's redeploy; the item states how to be ready to repair at a relay's renewal point, and its Blocking line carries the decision. |
| rr-iroh-bump-acme-track-1 | 2026-11-24 | Spent. Operator: asked that the residual from moving tokio-rustls-acme to 0.10.0 (no test reaches the certificate authority, so a relay first runs the new renewal code live) be tracked; the arbiter set the form, owed t8/16 filed in the iroh 1.5.0 PR. |
| rr-arb97-lock-cycle-blocking-1 | 2026-11-24 | Spent. Operator: owed t9/84 (two measured `cargo update` forms re-pick unmoved packages' dependencies in the root lock) is not a release gate; its Blocking line is None. |
| rr-iroh-bump-relay-pages-2 | 2026-11-24 | Arbiter, told to the operator for their veto: the iroh 1.5.0 bump PR gains a test of the relay's public pages, with a TLS arm, in agora's existing coord test binary; no dependency, feature or lock change beyond the bump's own, no product code exposed for it, its commit before the version move, and one test-side discrimination run. [§](#rr-iroh-bump-relay-pages-2--the-bump-pr-gains-a-test-of-the-relays-public-pages) |
| rr-iroh-bump-relay-pages-3 | 2026-11-24 | Arbiter: the relay-pages test's claim is narrowed, because asking for the listed pages and one unlisted path cannot show that no other page exists (a page a release adds is found by re-reading iroh-relay's route table at each move), and the test keeps an arm showing that the relay's access control refuses a non-member. [§](#rr-iroh-bump-relay-pages-3--the-relay-pages-tests-claim-and-its-access-arm) |
| rr-iroh-bump-lock-2 | 2026-11-24 | Arbiter, told to the operator for their veto: the iroh 1.5.0 lock move lands as two lock commits made with the `cargo update -p iroh --precise` form, one carrying the single dependency pick that form adds to main's lock and stays, one carrying the move with the 19 lists that form cycles kept exactly as main has them; texts say only what each measured form did, and the behaviour is filed as an owed item. [§](#rr-iroh-bump-lock-2--the-lock-move-lands-in-mains-phase-of-a-cargo-update-cycle) |
| rr-iroh-bump-first-1 | 2026-11-23 | Spent. Operator: iroh moves to 1.5.0 first, in its own PR, and the fix for owed t8/11 comes after it (how t8/11 is fixed was later replaced by rr-t811-prehandshake-2). |
| rr-iroh-bump-reads-1 | 2026-11-24 | Spent. Arbiter: after the build-start reads, no objection to the iroh 1.5.0 lock commit: the relay's public surface at iroh-relay 1.5.0 shows no changed fact, and tokio-rustls-acme 0.9.1 to 0.10.0 shows nothing that widens what a remote party can do; on the conditions that the lock commit shows no aws-lc crate entering and names tokio-rustls-acme's own edge changes, and that the PR body states the residual. |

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

### rr-iroh-bump-lock-2 — the lock move lands in main's phase of a cargo update cycle

- **Date:** 2026-11-24
- **Decided by:** arbiter, told to the operator for their veto
- **Status:** in force
- **Question:** The iroh 1.5.0 lock move also changed which already-locked versions 20 unmoved packages depend on, and the same 20 changes appear when main's lock is re-resolved with no version move. A lock that a repeated no-op update leaves unchanged was asked for first, and none was found. Measured with cargo 1.98.0: the form `cargo update -p iroh --precise <version>` flips 19 of the lists on each run, with period 2, on main's lock and on the bumped lock alike, and changes one more (tauri-utils' toml pick) once; the form `cargo update -p sqlx --precise 0.8.6` re-picked a different 15 lists, and two runs did not restore the start; no version was added or removed in any state; other forms were not measured, and no cause is known. How does the move land?
- **Decision:** In two lock commits, both written by the iroh form, which is the form the move uses. The first carries only tauri-utils' one pick (the iroh form run twice from main's lock), with the command, the cargo version, a mechanical check that no version is added or removed, and the measured behaviour, stating no cause. The second is the move in main's phase: its diff against the first is the planned versions, the five lists the move itself changes and the moved crates' own edges, with a mechanical comparison showing the 19 cycling lists byte-equal to main's. Anything else in either diff is a stop. The full gate and the Windows gate run at each lock commit's bytes. Every text says what each measured form did and claims nothing about `cargo update` in general. For a later lock change, every unmoved package's dependency list is compared with the base lock and each change is declared in the commit message; running the iroh form once more puts its 19 back, and how to put a moved pick back with another form is not established. The behaviour is filed as an owed item.
- **Why:** committing main's phase keeps the 19 lists out of the transport move's diff; the iroh form, which the move uses, leaves no lock at a fixed point.
- **Supersedes:** none
