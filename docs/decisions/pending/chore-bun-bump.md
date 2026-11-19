| Id | Date | Decision |
|---|---|---|
| rr-bun-bump-1117-1 | 2026-11-17 | Operator: bun moves in one full bump, the app toolchain and the four guest images' bun donor together, to the latest release if 1.4.4 is not the latest; the invariant's lockstep between `.bun-version` and the guest donors stays true and is not reworded. [§](#rr-bun-bump-1117-1--one-full-bun-bump-in-lockstep) |

### rr-bun-bump-1117-1 — one full bun bump, in lockstep

- **Date:** 2026-11-17
- **Decided by:** operator
- **Status:** in force
- **Question:** What does the bun bump cover: the app toolchain, or the app toolchain and the four guest images' bun donor together?
- **Decision:** A full bump: the app toolchain and the four guest images' bun donor move together, to the latest bun release if 1.4.4 is not the latest. The invariant's lockstep between `.bun-version` and the guest donors stays true and is not reworded (the operator, first-hand, paraphrased).
- **Why:** the operator gave no further reason.
- **Supersedes:** none
