# owed/release-readiness/t9/188 — The provenance records of the DMG and the AppImage have not been made by a release run

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE (REL-5): the first release waits for it (operator, 2026-12-28).
> **Filed:** 2026-12-28 — the PR that adds the two files to the record (rr-operator-3402)

## The gap

The job `attest` in `release.yml` makes a provenance record of the DMG, the AppImage and the Linux proxd bundle. The
workflow runs for a pushed tag only, so this job has never run. Until a tag has made that record and each of the three
files was checked against it, nothing shows that it holds the DMG and the AppImage.

## Bounds

- The updater's two files get no record: the app checks them with its own key.
- The guard in front of the job was tried on made-up folders only.

## Candidate fix

At the first `vX.Y.Z-rc.N` tag, run check 8 of `docs/build/release.md` §2 on all three files, with its negative. It closes
in a docs PR after that.
