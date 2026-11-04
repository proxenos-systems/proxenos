# T13k splices — the `verdicts --home` pin (head 7207852e)

The splice that proves the self-test's two-host case pins `verdicts --home`
(commit d106def1, whose tree equals 7207852e's: its message was amended with these
run ids before the push). The T13k record does NOT cite these runs; d106def1's
commit message does.

- `S-home-one-only.patch` (sha256 `f561e5606033d73e0784dd4624ba0a399ca811c62f41326e54f2a55371a4bec1`):
  only the first (longest) named home is shortened. Run under panoptest
  `evidence-self-test` (expect pass) with an absolute `--root`:
  `20261104-212342Z-39813-000000` VIOLATED, failing on the predicted refusal
  (`still holds the local path "/home/box" after shortening`).
  Control on the clean tree: `20261104-212323Z-32858-000000` MET.
- `predictions.md` is the non-author verifier's prediction, frozen before the patch
  was made: sha256 `619581e3f17fa02e990c6008a605eb8c25629f1990a42f8be4f807b8b66dbcd3`,
  mtime 2026-11-04 13:23:13 PST. `/home/box` and `/Users/someone` in it are the
  self-test's synthetic homes, not a host's.
