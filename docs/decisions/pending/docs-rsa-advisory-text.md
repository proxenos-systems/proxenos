| Id | Date | Decision |
|---|---|---|
| rr-advisory-text-1 | 2026-12-19 | Operator: the docs that said the `rsa` advisory has no patched release are corrected before the source release, the upgrades that take the patched release wait until after it, and the advisory's acceptance is confirmed with the patched release known. [§](#rr-advisory-text-1--the-rsa-advisorys-text-and-its-acceptance) |

### rr-advisory-text-1 — the rsa advisory's text and its acceptance

- **Date:** 2026-12-19
- **Decided by:** operator
- **Status:** in force
- **Question:** RUSTSEC-2023-0071 (`rsa`, a timing side channel in private-key operations) was accepted on 2026-10-12, when no patched release existed. `rsa` 0.10.0 is now patched, and `ssh-key` 0.7.0, which takes it, is stable. Are the upgrades made before the source release, or is the text corrected and the acceptance confirmed?
- **Decision:** The text is corrected before the source release: the security posture statement, the `deny.toml` reason with its advisory-table row, `future/0244` and owed t9/30. The acceptance stands with the patched release known. The moves to `ssh-key` 0.7 and `sqlx` 0.9 come after the source release, under `future/0244`. The same change adds a dated reading note to the T11 decision re-check, where the README no longer says when the Homebrew Cask lands.
- **Why:** The reasons given with the recommendation the operator accepted: the daemon holds no RSA private key and only verifies signatures, so the advisory's effect does not reach it; the upgrades break APIs in security code and need a review of their own; and the public text must not say that no patched release exists.
- **Supersedes:** none
