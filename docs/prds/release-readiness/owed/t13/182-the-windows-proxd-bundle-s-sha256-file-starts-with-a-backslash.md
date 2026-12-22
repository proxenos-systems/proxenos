# owed/release-readiness/t13/182 — The Windows proxd bundle's .sha256 file starts with a backslash

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Blocking:** Before a Windows proxd bundle is first published (operator, 2026-12-21).
> **Filed:** 2026-12-22 — packaging, from the log of branch-bundles.yml run 50972591194

## The gap

`scripts/package-proxd-bundle.sh` writes `<bundle>.sha256` as the first word that `sha256sum` prints for the bundle. In run 50972591194 the Windows job printed that word as `\e5f52d15901dfd9d75219875332eccb7f742c30a9685f61cb84e9645f9c40a80`: a backslash, then the hash. The Linux and macOS jobs of the same run printed a bare hash.

The cause: GNU `sha256sum` puts a backslash before the hash when the file's path holds a backslash, and the job passes a path under `D:\a\_temp`. Checked with coreutils 9.7 in a Linux container: a path holding `D:\a` gave the extra backslash, a plain one did not. Not checked in Git Bash itself.

## Bounds

- The hash after the backslash is the right one. A person or script that compares the whole file with a computed hash gets a mismatch on a good bundle.
- Nothing in the repository reads the file to verify a bundle (`git grep`, 2026-12-21). It is printed in the job's log and summary, and uploaded with the bundle for whoever downloads it. The attestation in `ci.yml` is made from the bundle, not from this file.
- `ci.yml`'s Windows bundle job packages the same way, so it should have the same fault; its log was not read.
- `release.yml` publishes the Linux bundle only, so the first release tag does not carry the fault.
- The `SHA256SUMS` inside the bundle is made from relative paths, so this cause does not reach it.

## Candidate fix

Hash the bundle from standard input (`<"$BUNDLE"`), so that no path is printed. It closes when a Windows bundle job uploads a `.sha256` file that holds 64 hex digits and nothing before them.
