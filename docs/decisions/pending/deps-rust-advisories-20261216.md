| Id | Date | Decision |
|---|---|---|
| rr-advisories-dispositions-1 | 2026-12-15 | Operator: three dependency advisories with no fix we can take now are accepted risks: RUSTSEC-2026-0620 and RUSTSEC-2026-0459 tracked as owed items, RUSTSEC-2026-0543 with a revisit trigger. [§](#rr-advisories-dispositions-1--three-advisories-accepted) |

### rr-advisories-dispositions-1 — three advisories accepted

- **Date:** 2026-12-15
- **Decided by:** operator
- **Status:** in force
- **Question:** Three open advisories have no fix inside our version requirements: `curve25519-dalek` 4.1.3 (RUSTSEC-2026-0620, wrong AVX-512 results), the SQLite that `libsqlite3-sys` 0.30.1 bundles (RUSTSEC-2026-0459, uninitialized memory from a crafted file pair) and `chrono` (RUSTSEC-2026-0543, unmaintained). Accept each, leave the Advisories workflow red, or do the larger port now?
- **Decision:** Accept all three, each with a `deny.toml` ignore and a row in the advisory table. For RUSTSEC-2026-0620, a `[bans]` entry also refuses every 5.x release below 5.1.0, and an owed item carries the move to ed25519-dalek 3 (t9/142). RUSTSEC-2026-0459 was accepted for proxd on 2026-12-15 and for entitlementd, which bundles the same SQLite, on 2026-12-16; an owed item carries the minimum Rust version and sqlx 0.9.1 or later, the first sqlx that admits the fixed SQLite (t9/143). For RUSTSEC-2026-0543, the entry names what to wait for.
- **Why:** The first needs a nightly compiler, and no shipped binary is built with one. The second needs a database file pair written by a less trusted party; proxd and entitlementd open only their own, with one exception the owner grants: a sandbox given the state dir as a writable mount can write that pair, and create only warns. The third is not a vulnerability.
- **Supersedes:** none
