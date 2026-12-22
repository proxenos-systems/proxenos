# owed/release-readiness/t9/141 — The release jobs take each other's files by artifact name, and a name can be uploaded twice

> **Status:** Fixed
> **Kind:** hardening
> **Severity:** medium
> **Owed-because:** later-phase
> **Fixed:** PR #1002 (2026-12-21) — shipped .github/workflows/release.yml::artifact-ids; deviation step 3's second measuring run was not made, because the one run held both forms, and two downloads that feed no bundle stay by name (ci.yml's linux job and advisories.yml's lockfile); pin none a check would be new rows in the hand-written scripts/ci-gate-table.py, which the operator declined to widen (rr-release-wiring-no-check-1); run none; applies when always
> **Blocking:** Gate RELEASE, the first release tag (the operator's gate, 2026-12-15): measured, and fixed if
> the measurement confirms it. It does not hold the go-public step.
> **Filed:** 2026-12-16 — found while reading t9/31's adversarial drill

## The gap

`.github/workflows/release.yml` keeps third-party build code away from its secrets: `bundle-sbom` and
`licence-texts` run build scripts from crates.io, so they hold no secret and no `id-token`. The jobs
that do, `release` and `appimage-linux`, only download files, and they download by artifact **name**
from the same run.

A name is not reserved. In t9/31's drill (run 49737500030, arm N, `actions/upload-artifact` v7.0.2) one
job uploaded `bun-autofix-verified`, a later job uploaded the same name, and both uploads succeeded.
`gh run download` by that name returned the first job's forged file. So a compromised build dependency
in a job with no secret could upload its own file under another job's name, for example a guest image,
and a signing job might sign it into the app.

## Bounds

By name today: `macos-guest-image`, `firecracker-guest-image`, `licence-texts` and `bundle-sbom`, and in
`updater-manifest`, which writes the draft Release, the DMG, the AppImage, the updater archive and the
proxd bundle. `ci.yml` and `branch-bundles.yml` pass the first four to their bundle jobs by name too,
and `ci.yml`'s bundles are attested. No release tag has run, so nothing has shipped this way.

Not measured: which of two same-name artifacts `actions/download-artifact` v8.0.2 takes by `name` (the
drill measured `gh`, and why `gh` chose that file is not known: it was both the first made and the one
with the higher id); and whether code in an ordinary build step can upload an artifact (the drill used
an upload step).

## Candidate fix

1. Measure the first unmeasured point in a never-merged workflow with two same-name uploads and one
   download.
2. Pass each artifact's id from its producing job as a job output, and download by that id. One job
   cannot set another job's outputs. Use the same form in the three workflows.
3. Run the measuring workflow again in the fixed form: the forged artifact is not taken.

Done in #1002 for every download that feeds a bundle or a release, in the three workflows; an empty id
stops the job. Evidence: run 50927005925 (two files of one name, both upload orders): by name took the
forged file twice, by id refused twice. No test guards the wiring, so a later edit could undo it.
