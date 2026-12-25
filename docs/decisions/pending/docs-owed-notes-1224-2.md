| Id | Date | Decision |
|---|---|---|
| rr-operator-guest-rebuild-gate-1 | 2026-12-24 | Operator: the first release waits until its guest images can be rebuilt to the same bytes by someone else, and the checks for it run (owed t9/163). [§](#rr-operator-guest-rebuild-gate-1--the-first-release-waits-for-guest-images-that-others-can-rebuild) |

### rr-operator-guest-rebuild-gate-1 — the first release waits for guest images that others can rebuild

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** Owed `release-readiness/t9/02` closes, since two cold CI builds of the macOS guest were equal. A build on a Mac still differs
  from CI's, and the approved work that ends this had no open item that a release waits for. Does its new item,
  `owed/release-readiness/t9/163`, block the first release?
- **Decision:** Yes. It is a condition of Gate RELEASE (REL-5).
- **Why:** The reasons shown: a release's hash cannot be made repeatable after it is out, and without the block the release text would have to
  say that a macOS guest built on a Mac does not match.
- **Supersedes:** rr-owed-t9-03-1 (in part: that the two causes do not hold the public release)
