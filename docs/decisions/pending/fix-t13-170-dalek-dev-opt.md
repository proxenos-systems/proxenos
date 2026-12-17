| Id | Date | Decision |
|---|---|---|
| rr-t13-170-plan-1 | 2026-12-17 | Partly superseded by rr-963-plan-2. Arbiter: owed t13/170 is fixed in a PR of its own by building curve25519-dalek optimized in dev and test builds, in the block that already does so for the P-256 crates. The prime-order check on capability keys does not change, and neither does any release build. The item is filed as Fixed in the same PR. No test can pin a build setting, so the proof is a timing comparison on the Mac plus the two tests' times in the PR's own CI. |
