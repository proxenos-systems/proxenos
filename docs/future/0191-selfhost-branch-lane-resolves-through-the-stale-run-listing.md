# future/0191 — selfhost's `branch:` lane resolves through the stale run listing

> **Status:** Resolved
> **Kind:** defect
> **Severity:** low
> **Blocking:** Nothing. The lane is unattested and ack-gated per run.
> **Date:** 2026-10-02.
> **Resolved:** 2026-10-02 — PR #493 (the `branch:` lane resolves through the
> shared commit walker).
> **Related:** `tools/selfhost/selfhost` (`fetch_artifact`, the `branch:` arm);
> the `--from latest` fix that moved that lane to commit-anchored resolution
> (`resolve_latest_run`).

`selfhost update --from branch:<name>` picks the newest `branch-bundles.yml` run
on that branch from `gh run list --workflow branch-bundles.yml --branch <name>
--status completed --limit 20`. That is the same `gh run list` endpoint that served
09-28 `ci.yml` runs on 2026-10-02 (the same query flipped between a stale and a
current answer within half an hour). Staleness of the `branch-bundles.yml` query
itself was not measured, so the lane may resolve to an older bundle than the
newest one.

What bounds it today: the lane is unattested by design, so the operator must pass
`--accept-unattested` for the concrete run id it resolved, and the install prints
that run's id, branch and commit. A stale pick is visible there, and the install
is a deliberate pre-merge test, not a routine update.

Why it was not fixed alongside `latest`: `branch-bundles.yml` runs on
`workflow_dispatch`, so a branch's HEAD need not have a run at all. Anchoring to
"the run for the branch's HEAD" changes what the lane means (a missing run
becomes an error telling the operator to dispatch one). That wants its own
decision, not a copy of the `latest` walk.

Direction: resolve the branch's HEAD from `branches/<name>`, then ask
`actions/workflows/branch-bundles.yml/runs?head_sha=<HEAD>`; if the HEAD has no
run, say so and name the newest earlier one rather than installing it silently.

## Resolution

PR #493 moved the lane onto the walker `latest` uses (`resolve_anchored_run`):
the branch's head from `branches/<name>`, its commits, and per commit the
`workflow_dispatch` run on that branch. Where this file's direction named only
HEAD, the lane walks back to the newest bundled commit and warns, naming both.
Expired artifacts (branch bundles live 7 days) count as no bundle. A rebased or
deleted branch dies with the `--from run:<id>` way out; there is no fallback to
the listing.

**Measurement (read-only, one snapshot, 2026-10-02).** The branches with a
`branch-bundles.yml` run in the last 7 days (`ci/firecracker-guest-in-bundles`,
`gortyn/6.1-bundle-macos15`, `gortyn/6.1-factor`, `gortyn/phase-5`,
`iroh-1.2-spin-fix`) were all deleted, so the old and new picks could not be
compared: the old listing still offered a bundle for four of them, the new
lane refuses a deleted branch. The five live branches had no
`branch-bundles.yml` runs. One snapshot found no disagreement because it found
nothing to compare, which does not rule out staleness of the listing. The
walker is pinned by the hermetic table (`tools/selfhost/test-selfhost-latest.sh`).
