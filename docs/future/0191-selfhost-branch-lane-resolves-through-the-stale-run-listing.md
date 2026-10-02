# future/0191 — selfhost's `branch:` lane resolves through the stale run listing

> **Status:** Open
> **Kind:** defect
> **Severity:** low
> **Blocking:** Nothing. The lane is unattested and ack-gated per run.
> **Date:** 2026-10-02.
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
