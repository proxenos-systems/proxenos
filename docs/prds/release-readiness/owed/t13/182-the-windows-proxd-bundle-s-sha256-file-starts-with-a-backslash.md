# owed/release-readiness/t13/182 — The Windows proxd bundle's .sha256 file starts with a backslash

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Blocking:** Before a Windows proxd bundle is first published (operator, 2026-12-21).
> **Filed:** 2026-12-22 — packaging, from the log of branch-bundles.yml run 50972591194
> **Fixed:** PR #1053 (2026-12-23) — shipped scripts/package-proxd-bundle.sh::BUNDLE; deviation none; pin scripts/test-package-bundle-helpers.sh::sha256_file_row; run 20261224-013951Z-34922-000000 VIOLATED; applies when the bundle's path holds a backslash, as on a Windows runner

## The gap

`scripts/package-proxd-bundle.sh` writes `<bundle>.sha256` as the first word that `sha256sum` prints for the bundle. In run 50972591194 the Windows job printed that word as `\e5f52d15901dfd9d75219875332eccb7f742c30a9685f61cb84e9645f9c40a80`: a backslash, then the hash. The Linux and macOS jobs of the same run printed a bare hash.

The cause: GNU `sha256sum` puts a backslash before the hash when the file's path holds a backslash, and the job passes a path under `D:\a\_temp`. Checked with coreutils 9.7 in a Linux container: a path holding `D:\a` gave the extra backslash, a plain one did not. Not checked in Git Bash itself.

## Bounds

- The hash after the backslash is the right one. A person or script that compares the whole file with a computed hash gets a mismatch on a good bundle.
- Nothing in the repository reads the file to verify a bundle (`git grep`, 2026-12-21). It is printed in the job's log and summary, and uploaded with the bundle for whoever downloads it. The attestation in `ci.yml` is made from the bundle, not from this file.
- `ci.yml`'s Windows bundle job packages the same way, so it should have the same fault; its log was not read.
- While `.github/release-windows.txt` says `leave-out`, `release.yml` publishes no Windows bundle, so a release made so does not carry the fault.
- The `SHA256SUMS` inside the bundle is made from relative paths, so this cause does not reach it.

## Candidate fix

Hash the bundle from standard input (`<"$BUNDLE"`), so that no path is printed. It closes when a Windows bundle job uploads a `.sha256` file that holds 64 hex digits and nothing before them.

**Shipped in PR #1053 (2026-12-23).** `scripts/package-proxd-bundle.sh` hashes from standard input. `scripts/test-package-bundle-helpers.sh`, which CI runs, has a row that packages a made-up file into a folder with a backslash in its name and compares the `.sha256` file with the bundle's hash. It is red with the old line (`20261224-013951Z-34922-000000`; its suite expects a pass, so its verdict is VIOLATED).

**Seen in a Windows job:** run 52407998588 (`main`, 2026-12-28) packaged under `D:\a\_temp` and uploaded a `.sha256` file of 64 hex digits and a newline, nothing before them. It is the hash of the bundle in the same upload.
