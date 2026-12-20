| Id | Date | Decision |
|---|---|---|
| rr-bump-0311-1 | 2026-12-17 | Operator: cut the patch 0.31.1 before the source release, after the README refresh merges and before the re-number scrub. [§](#rr-bump-0311-1--the-0311-patch-before-the-source-release) |
| rr-bump-0311-2 | 2026-12-18 | Operator: the changelog's sentences on `--raw` stalling in the daemon retire with #929's fix; rr-stall-raw-1 is partly superseded. [§](#rr-bump-0311-2--the-changelogs-daemon-stall-sentences-retire-with-929s-fix) |

### rr-bump-0311-1 — the 0.31.1 patch before the source release

- **Date:** 2026-12-17
- **Decided by:** operator
- **Status:** in force
- **Question:** Since the work moved to release readiness, no version had been cut. Should one be cut before the source release, as phase closes did, at what number, and in what order against the README refresh and the re-number scrub (#901)?
- **Decision:** Cut the patch 0.31.1, since no phase closes. It carries what landed on `main` since 0.31.0, with the CHANGELOG assembled, the rulings ledger folded (its first fold on `main`), the bundle producers dispatched and `verify-close.sh 0.31.1` green. The README refresh merges first, then this bump, then #901 last.
- **Why:** Phase closes cut a version; the release-readiness work had cut none, and the operator wanted one before the source release. docs/versioning.md makes a cut between closes a patch. #901 merges last so that its scrub covers everything that lands before it.
- **Supersedes:** none

### rr-bump-0311-2 — the changelog's daemon-stall sentences retire with #929's fix

- **Date:** 2026-12-18
- **Decided by:** operator
- **Status:** in force
- **Question:** rr-stall-raw-1 had the changelog give `--raw`'s measured counts and say that `--raw` can still stall in the daemon. #929 fixed that stall (owed/release-readiness/t13/151, Fixed), and the 0.31.1 bump's changelog edit dropped those sentences, but no entry recorded the change, so an in-force ruling asked for text the release notes leave out. Is the change recorded, or are the sentences restored?
- **Decision:** The change is recorded. The 0.31.1 changelog keeps the attach entries as the bump wrote them, without the daemon-stall sentences or `--raw`'s counts; #929's entry says 4 MiB echoes now complete. rr-stall-raw-1's clause on the changelog is superseded; its clauses on owed/release-readiness/t13/151 and t13/147 stand as the record of what held at #925.
- **Why:** After #929 the old sentences would be false in the 0.31.1 notes, and the ledger has to say who changed a text that an in-force ruling required.
- **Supersedes:** rr-stall-raw-1 (in part: its clause that the changelog gives `--raw`'s counts and says it can still stall in the daemon)
