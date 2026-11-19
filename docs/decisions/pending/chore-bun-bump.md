| Id | Date | Decision |
|---|---|---|
| rr-bun-bump-t725-t726-1 | 2026-11-19 | Arbiter: owed t7/26's text is cleared; owed t7/25 needs a v2, whose dated line names the Blocking line's first and its last sentences as the state before this PR, correcting rr-bun-bump-q8-q9-1, which named only the last, and whose deviation (c) reads that no panoptest suite runs `assets/guest-trust-check.sh` today. |
| rr-bun-bump-t726-note-1 | 2026-11-19 | Arbiter, from an operator side note: t7/25's Fixed line and the docs record claim only what was proved (Bun 1.4.4's root list no longer holds emSign ECC Root CA - G3, it matches Node 24.22.1's, the trust check passes); Bun refusing the eight compromised intermediate keys is upstream's statement, untested here, and points to t7/26; the t7/25 and t7/26 text goes to the arbiter by hash before the commit; and t7/26's Blocking question gets the fact whether any of the eight chains to a root Bun 1.4.4 still trusts, answered from the CA records with each source named, or stopped. |
| rr-bun-bump-q8-q9-1 | 2026-11-18 | Arbiter: t7/25's Blocking line stays word for word with one dated line beneath it, and odin's shared ci-app image is not retagged by this PR: odin runs use only what the plan lists, with the CI-container switch unset, and odin's copy is rebuilt by its next gate run with the switch. |
| rr-bun-bump-plan-1 | 2026-11-17 | Arbiter: the plan proceeds; emSign Root CA - G1 being bundled again in Bun 1.4.4 is not a stop, since the trust check's distrusted set is AAA Certificate Services and emSign ECC Root CA - G3, and Debian, Node and NSS keep G1; the docker rig's four rows with raw logs, kept in the tree with their hashes and the first run's instrument error, are acceptable proof for owed t7/25, whose close text says it is not a panoptest run and why; and the key blocklist, unverified in the binary, becomes its own owed item (t7/26). |
| rr-bun-bump-1117-1 | 2026-11-17 | Operator: bun moves in one full bump, the app toolchain and the four guest images' bun donor together, to the latest release if 1.4.4 is not the latest; the invariant's lockstep between `.bun-version` and the guest donors stays true and is not reworded. [§](#rr-bun-bump-1117-1--one-full-bun-bump-in-lockstep) |

### rr-bun-bump-1117-1 — one full bun bump, in lockstep

- **Date:** 2026-11-17
- **Decided by:** operator
- **Status:** in force
- **Question:** What does the bun bump cover: the app toolchain, or the app toolchain and the four guest images' bun donor together?
- **Decision:** A full bump: the app toolchain and the four guest images' bun donor move together, to the latest bun release if 1.4.4 is not the latest. The invariant's lockstep between `.bun-version` and the guest donors stays true and is not reworded (the operator, first-hand, paraphrased).
- **Why:** the operator gave no further reason.
- **Supersedes:** none
