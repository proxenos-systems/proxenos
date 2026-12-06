| Id | Date | Decision |
|---|---|---|
| rr-classa-keep-pinned-1 | 2026-12-04 | Operator: the closed records whose bytes another record pins keep their public infrastructure addresses, listed in a tracked exception file; every other file has them replaced in the scrub. [§](#rr-classa-keep-pinned-1--pinned-records-keep-their-public-infrastructure-addresses-under-a-tracked-exception) |

### rr-classa-keep-pinned-1 — pinned records keep their public infrastructure addresses under a tracked exception

- **Date:** 2026-12-04
- **Decided by:** operator
- **Status:** in force
- **Question:** Eleven closed transcripts hold a public infrastructure address (class A of owed t13/86), and a validator or a held digest pins each one's bytes. Are they edited in the scrub, or kept?
- **Decision:** The eleven stay unedited. They are listed in one tracked exception file, `scripts/private-value-exceptions.tsv`, beside the class-B files kept under rr-classb-plain-text-1: path, exact count and reason, never a value. Every file not pinned has its addresses replaced in the scrub, with documentation-range addresses, or the host's public name in prose.
- **Why:** The addresses are already public to anyone who resolves the product's relay names, and an edit to any of the eleven fails the validator or the digest that pins it.
- **Supersedes:** none
