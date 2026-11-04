# owed/release-readiness/t9/31 — the artifact actions still target Node 20
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Filed:** 2026-11-04 — rr-advisories-lane builder (the advisories drill), by the operator ruling of 2026-11-04 (the advisories-lane plan, its question 9)

## The gap

Every `actions/upload-artifact` and `actions/download-artifact` use in the repo is pinned to a v4
release that declares `using: node20`:

- `upload-artifact@ea165f8d65b6e75b540449e92b4886f43607fa02` (v4.6.2);
- `download-artifact@d3f86a106a0bac45b974a628896c90dbdf5c8093` (v4.3.0).

That is 26 upload and 19 download uses across `ci.yml`, `release.yml`, `branch-bundles.yml`,
`fuzz-explore.yml` and `advisories.yml` (2026-11-04, `grep -rnoE` over `.github/workflows/`).

The advisories drill, run 41914402338 on 2026-11-04, logged on both artifact jobs: "Node.js 20 is
deprecated. The following actions target Node.js 20 but are being forced to run on Node.js 24".
Both artifact steps succeeded.

## Dates (GitHub's changelog, read 2026-11-04)

The deprecation post (github.blog/changelog/2025-09-19-deprecation-of-node-20-on-github-actions-runners)
carries these dates:
- "Beginning on June 16th, 2026, runners will begin using Node24 by default". The 2026-11-04 runs
  above show that forcing in effect.
- Node 20 itself is to be removed "on September 23rd, 2026" (editor's note of 2026-08-25). That
  date has passed.
- The v4 actions still ran on 2026-11-04, forced onto Node 24.

What was not found:
- No later post confirming the removal.
- No date after which a `node20`-declared action is refused outright.

So there is no hard deadline today. The trigger is either of two, whichever comes first:
- a GitHub notice that `node20`-declared actions will be refused, or one failing in a lane;
- the go-public gate.

## Bounds

- **There is no node24 release on the v4 line of either action**, so the fix is a major-version
  move. Upstream releases that declare `using: node24`, as read from each tag's `action.yml`:
  - upload-artifact v6.0.0 and later, up to **v7.0.2** (2026-10-07);
  - download-artifact v7.0.0 and later, up to **v8.0.2** (2026-10-07).
- **Self-hosted runners must be new enough.** The v6/v7 release notes say each "requires a
  minimum Actions Runner version of 2.327.1".
  - Five self-hosted runners are registered: frigg-1, fulla, hlin-1, saga, syn-1.
  - Their runner versions were not read; the repo runners API returns none.
- **The lane is on, with two facts still ASSUMED.**
  - The advisories lane was re-enabled on 2026-11-04, by the operator's ruling of that day. That
    followed a drill that passed the happy path: run 41914402338, whose verify job logged one
    `VERIFIED-SHA256` line, and `scripts/advisories/fetch-verified-lock.sh` returned rc 0 against
    it.
  - That drill does not test the two platform facts the script marks ASSUMED: "a job cannot write
    another job's log", and "a v4 artifact name is unique in a run". A happy path tests neither.
  - Both stay ASSUMED while the lane runs.
- **The test that measures those two facts is an adversarial drill.** It is a never-merged branch
  whose workflow forges a `VERIFIED-SHA256` line in the fix job and uploads a second
  `bun-autofix-verified`.
  - The operator's ruling of 2026-11-04 (the advisories-lane plan, its question 8) orders it
    AFTER this item's bump, so it measures the artifact version that ships.

## Candidate fix

One repo-wide pin-bump PR, with its own kickoff:

1. Pin both actions to their newest node24 releases that are at least 3 days old. Nothing in CI
   checks an action SHA's age (`owed/release-readiness/t9/12`), so the PR confirms each release's
   publish date by hand and states it.
2. Confirm every self-hosted runner reports Actions Runner 2.327.1 or later.
3. Read each skipped major's release notes for by-name download and `path` behaviour.
4. Update `scripts/advisories/fetch-verified-lock.sh`'s header, which names
   `actions/upload-artifact@v4` and "a v4 artifact name" as its trusted platform fact, to the
   pinned version.
5. Run every artifact-using lane once (`release.yml` by a dry run or a reasoned skip).

Then run the adversarial drill against the bumped version.
