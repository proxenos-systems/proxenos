| Id | Date | Decision |
|---|---|---|
| rr-artifact-by-id-1 | 2026-12-21 | Arbiter: jobs that feed a bundle or a release take each other's files by artifact id, passed as a job output, never by name. [§](#rr-artifact-by-id-1--release-and-bundle-jobs-take-artifacts-by-id) |

### rr-artifact-by-id-1 — release and bundle jobs take artifacts by id

- **Date:** 2026-12-21
- **Decided by:** arbiter
- **Status:** in force
- **Question:** A run may hold two artifacts of one name, and a download by name takes the one with the highest id, whichever job uploaded it (measured in run 50927005925; owed/release-readiness/t9/141). How should a signing or bundling job name the file it wants?
- **Decision:** By artifact id, handed over as an output of the job that uploaded it, one id per download step. A step before the downloads stops the job if an id is empty, because the download action then takes every artifact of the run. This covers every download that feeds a bundle or a release in `release.yml`, `ci.yml` and `branch-bundles.yml`.
- **Why:** In the measured run the by-id download refused when a second artifact of that name existed, where the by-name one took the forged file. Fetching through the API instead would need a new permission in the signing jobs and a download written by hand. Two limits stay: an extra upload of the same name can block a release, and a producer job run again in the same run may leave its new file unreachable by id (`docs/build/release.md`, section 3).
- **Supersedes:** none
