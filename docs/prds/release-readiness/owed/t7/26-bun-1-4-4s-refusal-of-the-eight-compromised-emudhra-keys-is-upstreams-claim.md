# owed/release-readiness/t7/26 — Bun 1.4.4's refusal of the eight compromised eMudhra keys is upstream's claim, not tested here

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set it): of
> the 16 certificates the incident's published data lists (the eight intermediates, each issued
> twice), none verifies against Bun 1.4.4's bundled roots, so no trust path to the eight keys is
> known in Bun 1.4.4; this item is the unproven second line of defense.
> **Filed:** 2026-11-19 — rr-bun-bump, from owed/release-readiness/t7/25's close, on the arbiter's
> terms; number assigned by proxenos-cf

## The gap

oven-sh/bun#46300 (merged 2026-10-21, in Bun 1.4.4) says in its description: "A certificate chain
that holds a public key on a compiled-in list now fails verification with `CERT_REVOKED`. This is a
port of Node's check and uses Node's list." It also says the list and `certdata.txt` are identical
to Node's, and "Not run against a local build of this branch, so CI is the first run of the new
code and tests." That description is the only evidence read here (`gh api repos/oven-sh/bun/pulls/46300`,
2026-11-19). Nothing in this repository ran the 1.4.4 binary's own verifier against a chain, read the 1.4.4
tag's source or tests, or read a CI result for those tests. The 1.4.4 GitHub release notes and the
bun.com 1.4.4 blog post (read 2026-11-19) mention neither eMudhra nor emSign.

So "Bun 1.4.4 refuses the eight compromised intermediate keys" is upstream's statement. What
`owed/release-readiness/t7/25` proves is only the root list: Bun 1.4.4 bundles neither
`emSign ECC Root CA - G3` nor `AAA Certificate Services`, and its 118 roots are the same set as
Node 24.22.1's.

## What was read about the eight (2026-11-19)

Sources, named as read; the incident site is a third party's, so its files are quoted by URL and
SHA-256, not copied here.

- `https://emudhra.we-have-a-problem.com/impacted-intermediates.json` (sha256 `f67b3abe…`): 16
  certificates. Each of the eight intermediates appears twice with the same key: once issued by
  `emSign Root TLS CA - G3` (six TLS intermediates) or `emSign Root CS CA - G3` (two code-signing
  intermediates), and once as a Sectigo cross-sign issued by `AAA Certificate Services`. I
  recomputed the SHA-256 of each embedded PEM: all 16 equal the listed values.
- `https://emudhra.we-have-a-problem.com/roots.json` (sha256 `119f32cd…`): the roots involved are
  `emSign Root TLS CA - G3` (`7dd78d5f…`), `emSign Root CS CA - G3` (`f2edaaff…`),
  `AAA Certificate Services` (`d7a7a0fb…`) and `emSign ECC Root CA - G3` (`86a1ecba…`, role
  `cross_signer`).
- `https://emudhra.we-have-a-problem.com/chains.zip` (sha256 `afb9d69e…`): 16 test chains, leaf
  first. Per its README, 14 are served by the incident's test hosts: the non-AAA chains run leaf,
  intermediate, then `emSign Root TLS CA - G3` cross-signed by `emSign ECC Root CA - G3`, and the
  AAA chains run leaf, then an intermediate cross-signed by AAA. Two more are "rollover" chains,
  not served.

None of the four root SHA-256 values is among Bun 1.4.4's 118 bundled roots (nor Node 24.22.1's).

Test, offline: `openssl verify` (OpenSSL 4.1.0) of each of the 16 chains, with `-attime` set to
2026-10-28, `-no-CApath`, and `-CAfile` the PEM list `require("tls").rootCertificates` prints from
each Bun binary, run by its full path:

| Root list | Chains that verify | Chains that fail |
|---|---|---|
| Bun 1.4.2 (121 roots, G3 present) | 8 (every non-AAA chain, the non-AAA rollover one included) | 8 (the AAA chains: AAA is in neither list) |
| Bun 1.4.4 (118 roots) | 0 | 16 (`unable to get local issuer certificate`) |

So under Bun 1.4.4's roots, no one of the 16 chains reaches a trusted root, `emSign Root CA - G1`
included, and the 1.4.2 control shows the test accepts them when the root is present. Script, logs
and the source files' hashes: `results/transcripts/BunBump/`.

Limits of that answer:

- It tests the root list with OpenSSL, not Bun's verifier, so it says nothing about how Bun 1.4.4
  treats a chain that does reach a trusted root.
- It covers only the chains and roots in that data. A cross-certificate from one of Bun's 118
  roots to `emSign Root TLS CA - G3`, `emSign Root CS CA - G3` or AAA would give a new path; the
  data shows none, and none was looked for elsewhere: the Mozilla incident bug (`id=2083449`) was
  not read (the site refuses automated fetches), and no CCADB record or crt.sh page was read.
- The data disagrees with itself on a count: its macOS section says "the six Sectigo
  cross-signed intermediates", while its JSON lists eight AAA-issued entries.
- eMudhra's statement (`https://emudhra.com/en/post/certificate-security-incident`, sha256
  `0f9a9ebf…`) says it had given a client ecosystem "an alternate issuance pathway through
  eMudhra's G1 RSA root", and Kudelski's write-up
  (`https://kudelskisecurity.com/research/emudhra-intermediate-ca-private-key-compromise`, sha256
  `ca344712…`) says "emSign Root CA - G1 is not being removed." None of the 16 certificates is
  issued by G1 in the JSON.

## What is owed

A test that Bun 1.4.4's own verifier refuses a chain signed through one of the eight keys, with the
1.4.2 binary as a control: a client run of each binary against the incident's published test
hosts, or against a local server presenting a published chain, reading the verification error;
or a read of the 1.4.4 tag's tests for #46300 and their CI result. Until then the claim stays
upstream's.
