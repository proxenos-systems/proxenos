# owed/release-readiness/t7/25 — Bun 1.4.2 still bundles `emSign ECC Root CA - G3`
> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** Gate RELEASE (T7; REL-9): Every guest image ships Bun 1.4.2, whose bundled roots
> still trust `emSign ECC Root CA - G3`, which Debian, Node and `webpki-roots` distrust: a Bun
> program in a public user's sandbox would accept a certificate newly chained to it. No trust path
> to the compromised keys is known. It closes only on an upstream Bun release; if none exists at
> the cut, the fate is an accepted-risk line, not a build. Still pinned: `.bun-version` is
> `1.4.2`, the exception at `assets/guest-trust-check.sh:47` (rr-owed-gates-1117-1).
> **Filed:** 2026-10-21 — release-readiness emudhra-guest-image (the guest-image eMudhra distrust plan)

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
