| Id | Date | Decision |
|---|---|---|
| rr-classa-keep-pinned-1 | 2026-12-04 | Operator: the closed records whose bytes another record pins keep their public infrastructure addresses, listed in a tracked exception file; every other file has them replaced in the scrub. [§](#rr-classa-keep-pinned-1--pinned-records-keep-their-public-infrastructure-addresses-under-a-tracked-exception) |
| rr-scrub-localtree-count-1 | 2026-12-06 | Arbiter: the class-A check counts every denylisted finding, two on one line included, and merges a file's text and raw-bytes readings as a multiset; the fix is a new commit, not a rebuild of the accepted one. [§](#rr-scrub-localtree-count-1--the-class-a-check-counts-every-finding) |

### rr-classa-keep-pinned-1 — pinned records keep their public infrastructure addresses under a tracked exception

- **Date:** 2026-12-04
- **Decided by:** operator
- **Status:** in force
- **Question:** Eleven closed transcripts hold a public infrastructure address (class A of owed t13/86), and a validator or a held digest pins each one's bytes. Are they edited in the scrub, or kept?
- **Decision:** The eleven stay unedited. They are listed in one tracked exception file, `scripts/private-value-exceptions.tsv`, beside the class-B files kept under rr-classb-plain-text-1: path, exact count and reason, never a value. Every file not pinned has its addresses replaced in the scrub, with documentation-range addresses, or the host's public name in prose.
- **Why:** The addresses are already public to anyone who resolves the product's relay names, and an edit to any of the eleven fails the validator or the digest that pins it.
- **Supersedes:** none

### rr-scrub-localtree-count-1 — the class-A check counts every finding

- **Date:** 2026-12-06
- **Decided by:** arbiter
- **Status:** in force
- **Question:** `--local-tree` merged a file's text and raw-bytes findings by removing repeated refusals, so two hits of one entry on one line counted once, and nine kept files read half the counts the exception file lists. Which count is right, and how is the fix made?
- **Decision:** The exception file's counts stand: every finding `check_denylisted` makes. `--local-tree` keeps every text finding, plus a raw-bytes finding only where raw holds more copies of it. The fix is its own commit after the one that built the check, which was accepted and stays as made.
- **Why:** The file's header defines the count as the check's findings, and collapsing them would let a second copy of an address on a line already holding one go unseen. A commit accepted and made on a go is not rewritten.
- **Supersedes:** none
