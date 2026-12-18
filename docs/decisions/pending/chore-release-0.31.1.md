| Id | Date | Decision |
|---|---|---|
| rr-bump-0311-1 | 2026-12-17 | Operator: cut the patch 0.31.1 before the source release, after the README refresh merges and before the re-number scrub. [§](#rr-bump-0311-1--the-0311-patch-before-the-source-release) |

### rr-bump-0311-1 — the 0.31.1 patch before the source release

- **Date:** 2026-12-17
- **Decided by:** operator
- **Status:** in force
- **Question:** Since the work moved to release readiness, no version had been cut. Should one be cut before the source release, as phase closes did, at what number, and in what order against the README refresh and the re-number scrub (#901)?
- **Decision:** Cut the patch 0.31.1, since no phase closes. It carries what landed on `main` since 0.31.0, with the CHANGELOG assembled, the rulings ledger folded (its first fold on `main`), the bundle producers dispatched and `verify-close.sh 0.31.1` green. The README refresh merges first, then this bump, then #901 last.
- **Why:** Phase closes cut a version; the release-readiness work had cut none, and the operator wanted one before the source release. docs/versioning.md makes a cut between closes a patch. #901 merges last so that its scrub covers everything that lands before it.
- **Supersedes:** none
