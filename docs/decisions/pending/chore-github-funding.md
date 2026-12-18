| Id | Date | Decision |
|---|---|---|
| rr-funding-yml-1 | 2026-12-18 | Operator: the repository gains `.github/FUNDING.yml`, the file GitHub reads for a repository's Sponsor button, naming the proxenos-systems organization; it lands as a small PR of its own, after the README refresh and before the next patch release's version bump. [§](#rr-funding-yml-1--the-repositorys-sponsor-button) |

### rr-funding-yml-1 — the repository's Sponsor button

- **Date:** 2026-12-18
- **Decided by:** operator
- **Status:** in force
- **Question:** Should the repository show GitHub's Sponsor button for the proxenos-systems organization, and how should that change land?
- **Decision:** `.github/FUNDING.yml` names the `proxenos-systems` organization under its `github` key; it is the file GitHub reads for the repository's Sponsor button. It lands as a small PR of its own, through the merge queue after the README refresh and before the next patch release's version bump.
- **Why:** GitHub reads that file for this repository's Sponsor button; a PR of its own keeps the change out of the README refresh and the version bump.
- **Supersedes:** none
