# owed/release-readiness/t9/181 — The release workflow does not check the locks for advisories

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE: the first release waits for it (operator, 2026-12-27).
> **Filed:** 2026-12-27 — the lane that fixed `t9/175`
> **Fixed:** 7b39afab14c5c89b4d3570572b68b7500580d551 (2026-12-30) — shipped
> .github/workflows/release.yml::advisories; deviation the job does not install the app's packages, since bun
> audit needs only the lock. The row holds that every build waits, not what the job checks. The job itself has
> not run yet: release.yml runs on a tag only; pin scripts/ci-gate-table.py::tag_policy_rows; run
> 20261231-063546Z-88026-000000 VIOLATED; applies when a release tag starts release.yml

## The gap

`release.yml` runs no advisory check. The daily check (`advisories.yml`) looks at `main` once a day and stops nothing.
So a tag can be built and published while one of its locks names a crate or a package with a known advisory:
- the advisory came after the last daily run, or that run was red and the tag was made all the same;
- the tag stands on another commit than the one that the daily run checked;
- the advisory has no number yet, and `cargo-deny` leaves it out (`t9/180`).

## Bounds

- In the locks that the daily lane reads, nothing is known to be open on the day of filing, apart from the advisories that
  `deny.toml` accepts in writing. With advisory-db a2b2d223 the four `cargo-deny` checks pass on the locks of the change
  that files this item, and that day's daily run of `bun audit` found nothing in the same `app/bun.lock`. The advisory for
  `zbus` names a crate in the root lock that is not built (`t9/180`).
- The lane does not read the lock of `spikes/iroh-mesh`, which has open findings: `t9/176`.
- `docs/build/release.md` has a step by hand for `p9`, our vendored copy, which no scan of a lock can see
  (`future/0172`).

## Candidate fix

Chosen by the operator (rr-operator-advisory-release-1, rr-279-answer-1), as a PR of its own after the one that files this
item and after the second PR of `t9/163`, which changes the same workflow:

1. **A job of `release.yml`, right behind the tag policy,** runs the checks of the daily lane, `bun audit` on the app's
   lockfile among them, and every build waits for it. No new tool. A red is fixed or accepted in writing, then a new tag.
2. **A step by hand in `docs/build/release.md`,** beside the one for `p9`, for advisories without a number: `cargo-deny`
   runs once more, offline, on a copy of the database in which each such entry has a made-up number of its own.
   - Each entry needs its own: with one number for all of them, `cargo-deny` keeps the first and drops the others with
     only a warning (shown with 0.20.2).
   - The step says how many entries it changed, so that a changed placeholder does not pass as "none".
   - The manual OSV cross-check at each release, ruled earlier (advlane-3, point 3), still stands. `docs/build/release.md`
     lacks it, so it goes in there too.

The daily check stays as it is. The words of the job and of the step come to the operator by name.
