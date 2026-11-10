| Id | Date | Decision |
|---|---|---|
| rr-process-12-11 | 2026-11-10 | Spent. Operator: with no fold on an integration branch (rr-process-12-10), a ruling made on one records that branch's closing PR as its Lands in, not the PR that carried it; accepted, with no second number and no fold at the phase close. Arbiter: the fragments README gains a line saying so and how to find the carrying PR from the commit's Ruling trailer. |
| rr-process-12-10 | 2026-11-10 | Spent. Operator: on #839's review, which found the fragments README letting a phase-close bump skip a fold that versioning.md required of every bump, versioning.md's bump obligation gains a clause: a bump made on an integration branch leaves the ledger fold to the next bump made on main. Arbiter: the fragments README's sentence follows it. |
| rr-process-12-9 | 2026-11-10 | Spent. Arbiter, within the operator's match-the-changelog pick: a phase-close fold run against an integration branch gets no extra refusal; the fragments README says to fold from a bump made on main, run `preview` first, and never fold one fragment on two branches. |
| rr-process-12-8 | 2026-11-10 | Spent. Operator: approved the rule text for ledger fragments: the ledger's opening, rules 1, 3, 6, 7 and 8, its section template and Lands-in field meaning, the CLAUDE.md ledger bullet, the citation-lint scope in the docs-tracker rules and the invariants, the bump obligations in versioning.md, the review-process privacy line, and a written pattern for files many PRs add to, one sentence of which was narrowed the same night. |
| rr-process-12-7 | 2026-11-10 | Operator: the fold matches the changelog tool exactly: the same PR lookup and `--main` flag, Lands in one number (the PR that brought the fragment onto the ref), plus a self-check that every old ledger line survives in order and the reuse check of rr-process-12-6. The two-number history walk is dropped, and with it a main-only guard the arbiter had asked for. [§](#rr-process-12-7--the-fold-matches-the-changelog-tool-exactly) |
| rr-process-12-6 | 2026-11-10 | Operator: CI's ruling-trailer check refuses a PR that adds an id to a fragment already present at its base, since the fold names a fragment's PR from the commit that created it; an in-place edit of an entry passes. [§](#rr-process-12-6--cis-trailer-check-refuses-new-ids-in-a-fragment-already-merged) |
| rr-process-12-5 | 2026-11-09 | Superseded by rr-process-12-7. Operator: an entry first merged on a release branch would get both numbers, derived by the fold. |
| rr-process-12-2 | 2026-11-09 | Spent. Arbiter: the fold's and the fragment lint's tests join the registered `rulings-table` panoptest suite as a second file; no new suite and no throwaway registry. |
| rr-process-12-1 | 2026-11-09 | Spent. Arbiter: a rule-3 edit to an older entry (a Status change or a Correction) is made in place, in rulings.md or in the fragment that still holds the entry; only new entries go to a fragment. |
| rr-process-12 | 2026-11-09 | Operator: ledger entries land as per-PR fragments under docs/decisions/pending/, folded into rulings.md by the coordinator in the version-bump commit beside the changelog's assemble, with Lands in read from git; lint and lookups read both places. [§](#rr-process-12--ledger-entries-land-as-per-pr-fragments-folded-at-the-version-bump) |

### rr-process-12-7 — the fold matches the changelog tool exactly

- **Date:** 2026-11-10
- **Decided by:** operator
- **Status:** in force
- **Question:** The fold had grown past the size the plan stated (about 400 lines, with a re-ask at 800), mostly from a two-number Lands in for release-branch entries and a main-only guard. Keep it as built, trim it, cut scope, or make it behave exactly as the changelog tool does?
- **Decision:** Match the changelog tool exactly. The fold uses `changelog.mjs`'s own PR lookup and `--main <ref>`, refuses what `assemble` refuses, and writes one number in Lands in: the PR that brought the fragment onto the ref it ran against. The two-number walk and the main-only guard are removed. Two checks are added: the fold refuses a result that would change or drop any line of the old ledger, and the reuse check of rr-process-12-6. The arbiter's reading, told to the operator: the size trigger is spent; review fixes past about 80 lines, or a second review extension, come back to the operator.
- **Why:** The operator picked the recommended option and gave no reasons of their own. The reasons on record are the arbiter's: a fold at a phase close writes one number anyway, and a tool that behaves as `assemble` does works the same at a phase close with no guard of its own.
- **Supersedes:** rr-process-12-5

### rr-process-12-6 — CI's trailer check refuses new ids in a fragment already merged

- **Date:** 2026-11-10
- **Decided by:** operator
- **Status:** in force
- **Question:** The fold names a fragment's PR from the commit that created the file, so entries a later PR appended to an already-merged fragment would silently take the earlier PR's number. Guard it before merge in CI, at the fold, both, or by documentation only?
- **Decision:** CI's ruling-trailer check refuses a PR that adds an id to a fragment already present at its base, whether or not the range carries trailers; an in-place edit of an entry adds no id and passes.
- **Why:** The operator approved the session's recommended option and gave no reasons of their own. The reason on record is the session's: the fold names a fragment's PR from the commit that created the file.
- **Supersedes:** none

### rr-process-12 — ledger entries land as per-PR fragments, folded at the version bump

- **Date:** 2026-11-09
- **Decided by:** operator
- **Status:** in force
- **Question:** Every PR that adds rulings inserts rows and sections at the top of rulings.md, so two such PRs always conflict, and each carried a Lands-in placeholder needing a follow-up commit. How should parallel PRs add ledger entries?
- **Decision:** Each PR writes its new entries to one file of its own under docs/decisions/pending/ and does not add them to rulings.md. The coordinator folds the fragments in the version-bump commit, beside the changelog's `assemble`, in rule-1 order (a bump made on an integration branch does not fold, so a ruling made on one names that branch's closing PR; rr-process-12-10, -11), filling each Lands in from the PR that merged the fragment, and deletes them. The trailer check, the lint and any id lookup read rulings.md and pending/ as one ledger, and rule 3 applies to a fragment's entries from its merge. The build reuses the changelog tool's shape and comes back to the operator if it passes twice its stated size. PRs already open finish under the old rules. A fold after every merge, a fold by hand, a file per ruling, a union merge driver and converting an open PR were not chosen.
- **Why:** The operator picked the recommended options and gave no reasons of their own, beyond preferring this to a file per ruling, which would grow the directory far faster. The reasons on record are the coordinator's and the arbiter's: three PRs conflicted pairwise in one night, each costing a merge of main and a re-read; the changelog already solves the same problem with fragments; and folding at the bump adds no extra PR.
- **Supersedes:** none
