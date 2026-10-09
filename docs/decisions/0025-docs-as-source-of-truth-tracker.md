# ADR 0025 — Docs as source of truth; GitHub issues as a generated mirror

> **Status:** Accepted
> **Date:** 2026-07-19
> **Note:** 2026-10-09: the README indexes are still generated regions, but
> no longer tables: since the slot-stable layout (`tools/tracker/README.md`
> §Generated index regions) each entry is one line, so concurrent PRs merge
> cleanly. The decision below is unchanged.
> **Related:** [`tools/tracker/README.md`](../../tools/tracker/README.md) (the
> normative header grammar + sync semantics), [decisions/README.md](./README.md)
> (the ADR format this ratifies), `docs/future/README.md` (the second corpus in
> scope), [ADR 0009](0009-agpl-open-core-and-cla.md) (the go-public arc this
> prepares for).

The tracked-work corpora — `docs/decisions/` now, `docs/future/` next — are the
**single source of truth** for their items' state. GitHub issues become a
**generated, one-way mirror**: `tools/tracker` parses the doc headers, and a CI
sync creates/updates one issue per doc (title from the H1, machine-owned body,
`tracker:*`/`status:*` labels, open/closed from the Status enum, identity via a
body marker — never the title). Once the repo is public, issues are where
discussion, 👍-reaction upvoting, and discovery happen; state changes happen
only via PRs that edit the docs. Manual issue-state edits are reverted with one
explanatory comment (deduped). The header schema is enforced by
`tracker.mjs lint` in CI, and the README index tables are generated regions —
the per-file header is authoritative, the indexes can no longer drift.

Prior art was surveyed: the ecosystem syncs the *opposite* direction
(issue-to-markdown, imdone, git-bug bridges) or publishes without tracking
(log4brains), so the reconciler is custom — deliberately small (one zero-dep
script, `gh api`, plain `GITHUB_TOKEN` with `issues: write`).

Deliberately deferred, with triggers: a **GitHub App** (created when Projects
v2 fields or polished public bot attribution enter scope — until then no bot
account, no PAT); **Projects v2 board** (presentation layer, bolt-on later
without touching the reconciler); **GitHub Discussions** for RFC-style ADR
debate (revisit at go-public); **PRD phase-status sync** (only if a public
roadmap view is wanted — its status is four-location prose, canonicalizing it
is real churn). Rolled out in three PRs: lint + ADR normalization; the sync
workflow + ADR backfill; the `docs/future/` normalization (including the
duplicate-0021 renumber) + backfill.
