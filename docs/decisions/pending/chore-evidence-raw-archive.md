| Id | Date | Decision |
|---|---|---|
| rr-two-0350-1 | 2026-12-08 | Spent. Arbiter: the cited-batch pre-run found the self-test row named for a user's `log.follow` met with `touched`'s `--no-follow` dropped, so the flag is unpinned; the PR leaves the row as it is, the row's fix is owed as t9/130, and the PR body names `--no-follow` and `--no-show-signature` as not covered by the cited batch. |
| rr-905-delta-triage-1 | 2026-12-08 | Spent. Arbiter: the PR's second delta review listed 10 findings, all on code merged from main (#900, #904, #907), so none is changed in the PR. Six are routed: P7-25's close text to owed t13/124; the change-text check's NOT FOUND parse, branch-name fallback and range forms, and a guard for t13/121's release block, to owed t9/127; the always-loaded Status's deadline warning to the operator. Four code-quality findings are declined. |
| rr-905-capture-ids-picked-1 | 2026-12-07 | Operator: `touched` keeps refusing both policy rulings (rr-evidence-tiers-1 and rr-evidence-tiers-review1-picks-1) as a `Capture-kept` id, and rr-evidence-tiers-review1-picks-1's text is corrected in place, by the deciding seat, to name both. [§](#rr-905-capture-ids-picked-1--both-policy-rulings-stay-refused-as-a-captures-ruling) |
| rr-evidence-tiers-review1-picks-1 | 2026-12-07 | Operator: on the PR's first review, a screenshot or recording is kept in the repository only by a `Capture-kept: <path> — <ruling id>` line under that ruling's `Ruling:` trailer, never by a bare `Ruling:` line nor by either ruling that sets this policy (rr-evidence-tiers-1 or this one); the closed gortyn/phase-6 and gortyn/phase-7 data inventories are left as they are. [§](#rr-evidence-tiers-review1-picks-1--a-capture-is-kept-only-by-name-the-closed-prds-stay-as-they-are) |
| rr-evidence-tiers-1 | 2026-12-07 | Partly superseded by rr-evidence-tiers-review1-picks-1. Operator: only an evidence record and the proofs it cites enter the repository; new screenshots, recordings and sensitive captures are archived privately and pinned by a manifest digest in `derivation.raw_archive`; CI refuses an added or changed screenshot or recording under a results transcripts folder without a `Ruling:` trailer; after go-public, sanitized captures go out as bundles and the rest stays private. [§](#rr-evidence-tiers-1--records-and-cited-proofs-stay-raw-captures-go-to-an-archive-pinned-by-digest) |

### rr-evidence-tiers-1 — records and cited proofs stay; raw captures go to an archive, pinned by digest

- **Date:** 2026-12-07
- **Decided by:** operator, choosing the options recommended to them
- **Status:** partly superseded by rr-evidence-tiers-review1-picks-1
- **Question:** Raw captures (screenshots, recordings, raw dumps) are most of the bytes under `docs/prds/*/results/transcripts/` and the largest surface to scrub before go-public. Which evidence stays in the repository, how does a record point at a capture kept elsewhere, is the rule enforced, and where do public captures go after go-public?
- **Decision:** Records, registries, cited runs' `verdicts.jsonl` and splice patches stay in the repository. From 2026-12-07, a new capture of a sensitive operational surface, and any new screenshot or screen recording, is archived privately and named in its record under `derivation.raw_archive` by the SHA-256 of its manifest, never of a tarball. `evidence.mjs validate` checks the pointer's shape, and `archive-hash` and `archive-verify` compute and check the digest. `evidence.mjs touched` fails CI on a screenshot or recording added or changed under a results transcripts folder unless the newest commit that adds or changes it carries a `Ruling:` trailer. After go-public, sanitized captures go out as content-addressed bundles and unscrubbed ones stay in a private archive, not in a sibling evidence repository. Clearing historical captures from the working tree is decided separately then. Committed captures and history are not touched.
- **Why:** The operator picked the recommended options and gave no reason of their own. The reasons shown with them were these. A manifest digest gives the same value on any host and from any packaging. A written rule alone holds only while each session remembers it. Bundles keep binaries out of every git repository.
- **Supersedes:** none

### rr-evidence-tiers-review1-picks-1 — a capture is kept only by name; the closed PRDs stay as they are

- **Date:** 2026-12-07
- **Decided by:** operator, choosing the option recommended to them on the first question and the other option on the second
- **Status:** in force
- **Question:** The PR's first review found that any `Ruling:` line let a screenshot through, an unrelated ruling or rr-evidence-tiers-1 itself included, and that the closed gortyn/phase-6 and gortyn/phase-7 PRDs' data inventories keep ceremony phone screenshots in git. How is a capture kept, and do those inventories get a dated note?
- **Decision:** A screenshot or recording that `touched` flags is kept only by a `Capture-kept: <path> — <ruling id>` line in the newest commit that writes it, naming the path exactly, with the same id in that commit's `Ruling:` trailer and never a ruling that sets this policy: rr-evidence-tiers-1 or this ruling itself. The two closed data inventories are not changed; a ceremony that keeps its screenshots in git does so under a ruling of its own, named that way.
- **Why:** The operator gave no reason of their own. The reasons shown with the first option: an unrelated or accidental ruling cannot keep a file, and the decision is visible per file.
- **Supersedes:** rr-evidence-tiers-1 (in part: the bare `Ruling:` trailer as the way a capture is kept)

### rr-905-capture-ids-picked-1 — both policy rulings stay refused as a capture's ruling

- **Date:** 2026-12-07
- **Decided by:** operator, choosing the option recommended to them
- **Status:** in force
- **Question:** The capture check refuses both rr-evidence-tiers-1 and rr-evidence-tiers-review1-picks-1 as the id on a `Capture-kept` line, but the second's Decision text named only the first. Does the check keep refusing both, and how does the text come into line?
- **Decision:** `touched` keeps refusing both policy rulings as a `Capture-kept` id. rr-evidence-tiers-review1-picks-1, unmerged and decided the same day, is corrected in place by the deciding seat to name both.
- **Why:** The operator gave no reason of their own. The reason the code gives: the rulings that set this policy keep captures out, so they keep none.
- **Supersedes:** none
