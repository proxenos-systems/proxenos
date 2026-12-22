# owed/release-readiness/t9/31 — the artifact actions still target Node 20
> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE (REL-5): the pins are node24 since PR #945, and the adversarial drill
> ran on 2026-12-15; what still holds it is step 5's one `ci.yml` dispatch on main, which runs the
> artifact producers. The item's own trigger names the next release cut and the go-public gate
> (rr-owed-gates-1117-1).
> **Filed:** 2026-11-04 — rr-advisories-lane builder (the advisories drill), by the operator ruling of 2026-11-04 (advlane-3 Q9: the advisories-lane plan, its question 9)
> **Fixed:** PR #945 (2026-12-15) — shipped .github/workflows/ci.yml::upload-artifact; deviation `release.yml` has not run with these pins, and the first release tag will be its first run of them, and `fuzz-explore.yml`'s upload step has run with them but has had nothing to upload; pin none a version pin in a workflow file, which no test in the repository can run; run none; applies when always

## Shipped (2026-12-15; the last step 2026-12-21)

All five steps of the candidate fix; step 4's re-check, the drill, ran on 2026-12-15 (below):

- Every upload step is pinned at upload-artifact v7.0.2 and every download step at
  download-artifact v8.0.2 (33 and 29 uses), both released on 2026-10-07 and both
  declaring `using: node24`. No v4 pin is left, so a refusal of `node20` actions no longer
  breaks these steps. The sections below describe the repo as it was when this was filed.
- The repo runners API (the same call as in Bounds, read 2026-12-15) lists seven self-hosted
  runners, all online at 2.338.2: the five of 2026-11-04, plus eir-1 and gna-1, which that list
  did not have.
- Step 3's reading of the skipped majors: download v5 changed the output path of a single
  download by artifact id; download v8 makes a digest mismatch an error by default, so a
  corrupted download now fails its job; and download v8 unzips only an artifact served as a zip.
  Every download step passes only `name` and `path`, and no upload sets `archive: false`, so
  every download is still by name from its own run, into the same path, extracted as before.
- `scripts/advisories/fetch-verified-lock.sh` names the new pin.
- The adversarial drill ran on 2026-12-15 at upload-artifact v7.0.2, from two never-merged
  branches off main, each adding steps to the fix job (the logs, artifact lists and downloads
  are kept outside the repository; the runs' artifacts expire on 2026-12-30):
  - Arm L, run 49737496123: the fix job printed a forged `VERIFIED-SHA256` line as plain text, in
    the form gh prints, as notice and warning commands and in a log group. The verify job's own log
    held one such line, the genuine hash, and the fetch script copied the genuine lock (rc 0). A
    job's printed lines do not reach another job's log.
  - Arm N, run 49737500030: the fix job uploaded a forged lock as `bun-autofix-verified` first.
    The verify job's upload of the same name still succeeded, so the run listed two artifacts of
    that name, and a download by name returned the forged one. The script refused on the hash
    (rc 1), so nothing forged was copied, but its "the name is unique" statement was false.
  - The drill measures what a step can print or upload, not a direct call to GitHub's log or
    artifact service with the job's own runtime token.
- The fetch script now refuses a run that lists any count but one of `bun-autofix-verified`,
  and its comments say what was measured. Against the two drill runs it refuses run 49737500030
  on the count (rc 1) and copies run 49737496123's lock (rc 0).
- Step 5: the `ci.yml` pull-request lanes that use artifacts ran green on PR #945's run
  49723127373; the advisories lane ran in the drill. Not run, with the reason:
  `branch-bundles.yml` (the producers' steps, run by the `ci.yml` dispatch), `fuzz-explore.yml`
  (its upload step runs on every run but uploads only when libFuzzer wrote a crash or hang file)
  and `release.yml` (a tag push only; the same pins in the same steps as the producers).
- **Step 5's last part ran on 2026-12-21 (Pacific):** the `ci.yml` dispatch on main, run 50997787774 at
  b4fb577cae7114d4e1d6d35cb7806c2d0e316ce8. All eight jobs that build or feed the bundles passed, and the run
  holds eight artifacts. `branch-bundles.yml` had run earlier that day with the same pins, run 50972591194 on a
  test branch, also green.
- **Still never run with these pins:** `release.yml`, whose first run of them is the first release tag
  (`docs/build/release.md` lists what to check then).
- **`fuzz-explore.yml`'s upload step has run with them, with nothing to upload:** it passed in all six jobs of
  the scheduled run 50613086136 (2026-12-20, at 3a3858da26c164e6e2b63a073a2c6681916cadec), which holds no
  artifact. An upload from it waits for a crash or a hang.
- A later edit of a pin could undo this, and no check would say so (`owed/release-readiness/t9/12`).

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

**The risk:** GitHub's own removal date has passed, so a refusal can arrive without further
notice. If it does, all 45 artifact steps fail at once, `release.yml` included, and nothing is
staged for the bump. So the trigger is the first of three:
- the next release cut (`release.yml`);
- the go-public gate;
- a GitHub notice that `node20`-declared actions will be refused.

A failing lane is the outage this item exists to avoid, not its trigger.

## Bounds

- **There is no node24 release on the v4 line of either action**, so the fix is a major-version
  move. Upstream releases that declare `using: node24`, as read from each tag's `action.yml`:
  - upload-artifact v6.0.0 and later, up to **v7.0.2** (2026-10-07);
  - download-artifact v7.0.0 and later, up to **v8.0.2** (2026-10-07).
- **Self-hosted runners must be new enough.** The v6/v7 release notes say each "requires a
  minimum Actions Runner version of 2.327.1".
  - The repo runners API (`gh api repos/proxenos-systems/proxenos/actions/runners`, read
    2026-11-04) lists five self-hosted runners: frigg-1, fulla, hlin-1, saga and syn-1.
  - All five are online and report runner version 2.338.2, so the floor is met today. frigg-1
    and fulla are CI runners; the 2026-09-30 trim moved their hosts' mesh seats, not these runner
    registrations.
- **The lane is on; its two platform facts were ASSUMED until the drill of 2026-12-15.**
  - The advisories lane was re-enabled on 2026-11-04, by the operator's ruling of that day. That
    followed a drill that passed the happy path: run 41914402338, whose verify job logged one
    `VERIFIED-SHA256` line, and `scripts/advisories/fetch-verified-lock.sh` returned rc 0 against
    it.
  - That drill does not test the two platform facts the script then marked ASSUMED: "a job cannot
    write another job's log", and "a v4 artifact name is unique in a run". A happy path tests
    neither.
  - The drill measured both ("Shipped"): a job's printed lines did not reach another job's
    log, and an artifact name is not unique in a run. The script no longer relies on the name: it
    refuses any count but one, and checks the hash.
- **The test that measures those two facts is an adversarial drill.** It is a never-merged branch
  whose workflow forges a `VERIFIED-SHA256` line in the fix job and uploads a second
  `bun-autofix-verified`.
  - The operator's ruling of 2026-11-04 (advlane-3 Q8: the advisories-lane plan, its question
    8, item B7) orders it
    AFTER this item's bump, so it measures the artifact version that ships.

## Candidate fix

One repo-wide pin-bump PR, with its own kickoff:

1. Pin both actions to their newest node24 releases that are at least 3 days old. Nothing in CI
   checks an action SHA's age (`owed/release-readiness/t9/12`), so the PR confirms each release's
   publish date by hand and states it.
2. Re-read the runners API and confirm every registered runner still reports Actions Runner
   2.327.1 or later.
3. Read each skipped major's release notes for by-name download and `path` behaviour.
4. Re-check the two fetch-script properties against the pinned version: the adversarial drill
   below measures them. Then update every v4 statement in
   `scripts/advisories/fetch-verified-lock.sh`, both in the trust list ("A v4 artifact name is
   unique in a run") and in the ASSUMED-facts paragraph (`actions/upload-artifact@v4`). Do not
   rename the version without re-checking it. Done 2026-12-15: the uniqueness statement was false
   and is gone ("Shipped").
5. Run every artifact-using lane once (`release.yml` by a dry run or a reasoned skip).

Then run the adversarial drill against the bumped version.
