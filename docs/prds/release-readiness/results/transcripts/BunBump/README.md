# BunBump transcripts

Raw logs, scripts and root lists behind `owed/release-readiness/t7/25`'s close and
`owed/release-readiness/t7/26`'s facts (Bun 1.4.2 to 1.4.4, 2026-11-17 to 2026-11-19). Nothing here is
edited; `SHA256SUMS` lists every file. The scripts name the session's scratch paths as they ran.

## The trust check on both donors (docker rig, mac-dev, linux/arm64)

- `trust-check-rig.Containerfile`: the shipped stage's inputs (the pinned debian, ca-certificates from
  trixie, the pinned node, the Bun donor under test) and the check.
- `guest-trust-check.before.sh` (sha256 `9a3a6ab5…`, the script at `5722a34e`) and
  `guest-trust-check.after.sh` (sha256 `15af34dc…`, the shipped script).
- `measure.sh` and `A-C-D-E-measure.log`: the first run, in which the rig's four rows were an
  instrument error (docker looked for a file named `Dockerfile`); kept.
- `measure-b.sh`, `B-trust-check-rows.log` and `B-row-{42,44}-{cur,prop}.log`: the four rows re-run
  with `-f`. `cur` is the check before, `prop` the check after; 42 and 44 are the donors.
- `measure-c.sh`, `C-root-sets.log`, `bun144.roots` and `node24221.roots`: the bundled roots of
  each donor (`require("tls").rootCertificates`), as SHA-256 of the DER; the 118 of Bun 1.4.4 and of
  Node 24.22.1 are the same sorted list.
- `macos-guest-build-evidence.txt`: the macOS guest image's own build output from the full gate
  (`guest-trust-check: ok (node 24.22.1, bun 1.4.4)`) and the archive's SHA-256.

These are docker-rig runs, not panoptest runs: no panoptest suite runs
`assets/guest-trust-check.sh` today.

## The eight intermediates against Bun's root lists (offline)

`verify-chains.sh` and `verify-chains.log`: `openssl verify` of the incident site's 16 test chains
against each Bun binary's bundled roots. 8 verify under 1.4.2's roots, 0 under 1.4.4's. The inputs
are a third party's and are not copied here; each was fetched on 2026-11-19 and is named by URL and
SHA-256:

| URL | sha256 |
|---|---|
| https://emudhra.we-have-a-problem.com/impacted-intermediates.json | f67b3abe9b4879f4e91874ed041beccd71257f1db41c588c724ccf12aa90c59e |
| https://emudhra.we-have-a-problem.com/roots.json | 119f32cd81a6b5a4e3c4c2df5fe07daa90dc43cafa123a62f0394f1895d92380 |
| https://emudhra.we-have-a-problem.com/chains.zip | afb9d69e8e5fc9eb0c08d5fe4baafc67edbcced2d63af2f9deb62edb6431d4a9 |
| https://emudhra.com/en/post/certificate-security-incident | 0f9a9ebf925ac99a81ed848354a5ffa73363945fe475d3349e14773ee03ef0e1 |
| https://kudelskisecurity.com/research/emudhra-intermediate-ca-private-key-compromise | ca34471201fd9751d6b6127fffcd69a0b241f3097d603305c517d1e806674070 |
| https://bun.com/blog/bun-v1.4.4 | 771ef882dc22589fb7a336e888fffbc05f4a14af7233a0e2e2843122a648b408 |
