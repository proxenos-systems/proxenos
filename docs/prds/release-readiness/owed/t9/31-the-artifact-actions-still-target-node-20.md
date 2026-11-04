# owed/release-readiness/t9/31 — the artifact actions still target Node 20
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Filed:** 2026-11-04 — rr-advisories-lane builder (the advisories drill), by the operator ruling advlane-3 Q9

## The gap

Every `actions/upload-artifact` and `actions/download-artifact` use in the repo is pinned to a v4
release that declares `using: node20`:

- `upload-artifact@ea165f8d65b6e75b540449e92b4886f43607fa02` (v4.6.2);
- `download-artifact@d3f86a106a0bac45b974a628896c90dbdf5c8093` (v4.3.0).

That is 26 upload and 19 download uses across `ci.yml`, `release.yml`, `branch-bundles.yml`,
`fuzz-explore.yml` and `advisories.yml` (2026-11-04, `grep -rnoE` over `.github/workflows/`).

The advisories drill, run 41914402338 on 2026-11-04, logged on both artifact jobs: "Node.js 20 is
deprecated. The following actions target Node.js 20 but are being forced to run on Node.js 24".
Both artifact steps succeeded, so nothing is broken today. The date GitHub stops forcing Node 24
or removes Node 20 was not read, and this item states none.

## Bounds

- **There is no node24 release on the v4 line of either action**, so the fix is a major-version
  move. Upstream releases that declare `using: node24`, as read from each tag's `action.yml`:
  - upload-artifact v6.0.0 and later, up to **v7.0.2** (2026-10-07);
  - download-artifact v7.0.0 and later, up to **v8.0.2** (2026-10-07).
- **`scripts/advisories/fetch-verified-lock.sh` rests on a v4 behaviour.** It assumes "a v4
  artifact name is unique in a run". The bump changes the version that assumption is about.
- **The adversarial drill must run after the bump.** That drill is the test that measures this
  assumption (plan B7, ruled advlane-3 Q8). Run before the bump, it measures a version about to
  leave.

## Candidate fix

One repo-wide pin-bump PR, with its own kickoff:
- bump both actions to their newest node24 releases that clear the 3-day package-age rule;
- read each skipped major's release notes for by-name download and `path` behaviour;
- run every artifact-using lane once (`release.yml` by a dry run or a reasoned skip).

Then run the adversarial drill against the bumped version.
