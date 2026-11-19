# owed/release-readiness/t7/25 — Bun 1.4.2 still bundles `emSign ECC Root CA - G3`
> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** Gate RELEASE (T7; REL-9): Every guest image ships Bun 1.4.2, whose bundled roots
> still trust `emSign ECC Root CA - G3`, which Debian, Node and `webpki-roots` distrust: a Bun
> program in a public user's sandbox would accept a certificate newly chained to it. No trust path
> to the compromised keys is known. It closes only on an upstream Bun release; if none exists at
> the cut, the fate is an accepted-risk line, not a build. Still pinned: `.bun-version` is
> `1.4.2`, the exception at `assets/guest-trust-check.sh:47` (rr-owed-gates-1117-1).
> 2026-11-19: the first sentence above, "Every guest image ships Bun 1.4.2, whose bundled roots
> still trust `emSign ECC Root CA - G3`", and the last, "Still pinned: `.bun-version` is `1.4.2`,
> the exception at `assets/guest-trust-check.sh:47`", describe the state before this PR. This PR
> moves `.bun-version` to 1.4.4 (`40808cc1`), moves the four guest images' Bun donor to 1.4.4 and
> deletes the exception (`0fa54dbb`); Bun 1.4.4's bundled roots do not include `emSign ECC Root CA -
> G3` (see Fixed). The words of the Blocking line above are the ruling's, unchanged.
> **Filed:** 2026-10-21 — release-readiness emudhra-guest-image (the guest-image eMudhra distrust plan)
> **Fixed:** `40808cc1` and `0fa54dbb` (2026-11-19) — `.bun-version` and the four guest images' Bun
> donor move from 1.4.2 to 1.4.4 (donor index digest
> `sha256:93d5032fe06d163427822dc1598f420363759bb18155c9cc90eb1be05a64a19e`), and `BUN_G3_EXCEPTION`
> and its branch are deleted from `assets/guest-trust-check.sh`, so no Bun is exempt. Proved, and
> nothing more: (1) Bun 1.4.4's bundled root list (118 roots, `require("tls").rootCertificates` in
> the donor) holds neither `emSign ECC Root CA - G3` nor `AAA Certificate Services`; (2) it is the
> same set as Node 24.22.1's bundled roots, compared by SHA-256 of each certificate's DER (both
> sorted lists hash to `077fe6a7…`); (3) the trust check passes on the 1.4.4 donor and, with the
> exception gone, refuses the 1.4.2 donor (exit 1, `FAIL bun 1.4.2 bundled roots: distrusted emSign
> ECC Root CA - G3`), in a docker rig of the shipped stage's inputs (four rows, control included;
> raw logs and hashes in `results/transcripts/BunBump/`), and the macOS guest image built with the
> check on the 1.4.4 donor (`guest-trust-check: ok (node 24.22.1, bun 1.4.4)`). Deviations: (a)
> 1.4.4 STILL bundles `emSign Root CA - G1`: oven-sh/bun#46159 removed G1, G3, C1 and C3, and #46300
> then regenerated the list from NSS 3.131.1 with no exclusion list, which restored G1 (this item's
> body says the upstream fix removes G1; that was true of #46159 only). G1 is not in the check's
> distrusted set, and Node 24.22.1 and Debian's `ca-certificates` 20250419+deb13u1 keep it too. (b)
> That Bun 1.4.4 refuses the eight compromised intermediates by key (#46300 says it ports Node's
> blocked-public-key check) is upstream's statement and is not tested here:
> `owed/release-readiness/t7/26`. (c) The pin is a docker-rig run, not a panoptest run: no panoptest
> suite runs `assets/guest-trust-check.sh` today. Its first run was an instrument error (docker
> looked for a file named `Dockerfile`), kept and re-run with `-f`; the rig ran on mac-dev's Docker
> (linux/arm64). In `results/transcripts/BunBump/`, odin's Firecracker and Windows guest builds of
> `ad9a6a9a` and CI's `guest-image-firecracker` (run 44522949960) each log
> `guest-trust-check: ok (node 24.22.1, bun 1.4.4)`; the Linux base image's own check line was not
> captured. (d) No Bun 1.4.4 Windows guest boot is claimed: `owed/release-readiness/t9/79`.

## The gap

Every guest image copies `/usr/local/bin/bun` from the
`oven/bun:1.4.2-debian` donor (`assets/*/Containerfile`, pinned with
`.bun-version`). Bun 1.4.2's bundled roots still include
`emSign ECC Root CA - G3`, which Debian's `ca-certificates`
20250419+deb13u1, Node 24.22.1 and `webpki-roots` 1.0.10 all distrust after
the October 2026 eMudhra key compromise (CVE-2026-111943). Neither Bun 1.4.2
nor oven-sh/bun#46159 was found to carry a public-key blocklist for the
eight compromised intermediates like the one Node 24.22.1 added
(nodejs/node#66871); not verified in the binary. The upstream fix, oven-sh/bun#46159 (it
removes emSign Root CA - G1, emSign ECC Root CA - G3, emSign Root CA - C1 and
emSign ECC Root CA - C3), merged to Bun's main on 2026-10-20. No Bun release
carries it: the latest release, 1.4.3 (2026-10-10), predates the merge.

`assets/guest-trust-check.sh` fails the image build when a distrusted root is
in Bun's bundled roots, except for G3 while `bun --version` is exactly
`1.4.2` (operator ruling, 2026-10-21). Any Bun bump has to pass the check in
full.

## Measured (2026-10-21)

`require("tls").rootCertificates` in the pinned donor
(`oven/bun:1.4.2-debian@sha256:4f6e31d1…`, linux/arm64): 121 roots, including
emSign Root CA - G1, emSign ECC Root CA - G3, emSign Root CA - C1 and emSign
ECC Root CA - C3. `AAA Certificate Services` is not among them.

## Bounds

- No known trust path to the eight keys. Per eMudhra's incident data
  (`impacted-intermediates.json`), each intermediate is issued by
  `emSign Root TLS CA - G3` or `emSign Root CS CA - G3`, which no Debian,
  Mozilla or Bun store carries, and each is cross-signed by
  `AAA Certificate Services`. Bun does not bundle AAA. The data lists no
  intermediate under `emSign ECC Root CA - G3`.
- The gap is the missing distrust (a certificate that newly chains to G3
  is still trusted by Bun) and, unverified, a missing key blocklist.
- Whether Bun also reads `/etc/ssl/certs` by default on Linux is unverified.
  After deb13u1 that store has neither AAA nor G3, so either answer leaves the
  bounds above unchanged.
- Only Bun programs a harness runs in a sandbox are affected. Node, curl, git
  and the other system-store clients in the guest are not.

## What closes it

A Bun release that carries oven-sh/bun#46159. Then: bump `.bun-version`, the
`oven/bun:<version>-debian` donor digest in all four guest Containerfiles (in
lockstep; CI's `setup-bun` steps follow `.bun-version`); remove
`BUN_G3_EXCEPTION` from `assets/guest-trust-check.sh`; rebuild the four
images.

## Fixed

Measured 2026-11-17 to 2026-11-19 on mac-dev (logs, scripts and `SHA256SUMS` in
`results/transcripts/BunBump/`):

| Donor | Check | Exit | Line |
|---|---|---|---|
| 1.4.2 (`4f6e31d1…`) | with the exception (the control) | 0 | `still bundles emSign ECC Root CA - G3`, then `ok (node 24.22.1, bun 1.4.2)` |
| 1.4.2 | exception removed | 1 | `FAIL bun 1.4.2 bundled roots: distrusted emSign ECC Root CA - G3` |
| 1.4.4 (`93d5032f…`) | with the exception | 0 | `ok (node 24.22.1, bun 1.4.4)` |
| 1.4.4 | exception removed (shipped) | 0 | `ok (node 24.22.1, bun 1.4.4)` |

Bundled roots: 1.4.2 holds 121, including emSign G1, ECC G3, C1 and ECC C3; 1.4.4 holds 118 and only
G1 of the emSign set. AAA is in neither. Sorted by SHA-256 of the DER, 1.4.4's 118 equal Node
24.22.1's 118 (`077fe6a7…`).

Not shown, and not claimed: that Bun 1.4.4 rejects a chain through any of the eight compromised
keys. See `owed/release-readiness/t7/26`.
