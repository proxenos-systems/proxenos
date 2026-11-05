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

*Dated note (2026-11-04, #805's review round, rr-b20-record-11):* the line this splice removed,
`for (const h of homes) text = text.replace(...)`, no longer exists. `4a56fa3c` replaced the
text-level shortening with decoded-value shortening. The runs above stand for d106def1, the
T13k record's rev. The shipped tool's pins were spliced again by a fresh non-author verifier at
`8ce9f684` under `evidence-self-test`, with predictions frozen first (sha256 `fc840875…0a8d`).
Each splice run read VIOLATED:
- two-host, only the first home kept: `20261104-224742Z-89764-000000`;
- the Windows `\` gate forced on: `20261104-224747Z-90110-000000`;
- a verbatim `\\?\` stripped before matching: `20261104-224747Z-90439-000000`;
- the local home dropped when another is named: `20261104-224748Z-90854-000000`.
Control `20261104-224720Z-82567-000000` MET. The patches are not checked in. They are cited by
sha256 in the review round's commit message and kept, with the verifier's report, beside the
session report.
*Dated note (2026-11-04, #805's delta round, rr-b20-record-12):* the `8ce9f684` batch above is
superseded by `delta/` (the patches checked in, full sha256s, each applying to the final head),
which re-splices the same pins and adds "the local home checked" and "keys walked".
