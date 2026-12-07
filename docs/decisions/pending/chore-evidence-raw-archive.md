| Id | Date | Decision |
|---|---|---|
| rr-evidence-tiers-1 | 2026-12-07 | Operator: only an evidence record and the proofs it cites enter the repository; new screenshots, recordings and sensitive captures are archived privately and pinned by a manifest digest in `derivation.raw_archive`; CI refuses an added or changed screenshot or recording under a results transcripts folder without a `Ruling:` trailer; after go-public, sanitized captures go out as bundles and the rest stays private. [§](#rr-evidence-tiers-1--records-and-cited-proofs-stay-raw-captures-go-to-an-archive-pinned-by-digest) |

### rr-evidence-tiers-1 — records and cited proofs stay; raw captures go to an archive, pinned by digest

- **Date:** 2026-12-07
- **Decided by:** operator, choosing the options recommended to them
- **Status:** in force
- **Question:** Raw captures (screenshots, recordings, raw dumps) are most of the bytes under `docs/prds/*/results/transcripts/` and the largest surface to scrub before go-public. Which evidence stays in the repository, how does a record point at a capture kept elsewhere, is the rule enforced, and where do public captures go after go-public?
- **Decision:** Records, registries, cited runs' `verdicts.jsonl` and splice patches stay in the repository. From 2026-12-07, a new capture of a sensitive operational surface, and any new screenshot or screen recording, is archived privately and named in its record under `derivation.raw_archive` by the SHA-256 of its manifest, never of a tarball. `evidence.mjs validate` checks the pointer's shape, and `archive-hash` and `archive-verify` compute and check the digest. `evidence.mjs touched` fails CI on a screenshot or recording added or changed under a results transcripts folder unless the newest commit that adds or changes it carries a `Ruling:` trailer. After go-public, sanitized captures go out as content-addressed bundles and unscrubbed ones stay in a private archive, not in a sibling evidence repository. Clearing historical captures from the working tree is decided separately then. Committed captures and history are not touched.
- **Why:** The operator picked the recommended options and gave no reason of their own. The reasons shown with them were these. A manifest digest gives the same value on any host and from any packaging. A written rule alone holds only while each session remembers it. Bundles keep binaries out of every git repository.
- **Supersedes:** none
