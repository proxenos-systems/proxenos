# owed/release-readiness/t4/08 — Telemetry file growth in a persisted harness home
> **Status:** Owed
> **Kind:** deferred-refinement
> **Owed-because:** later-phase
> **Blocking:** after 1.0: Nothing for years of launches (one KB-sized file each); in the end
> ENOSPC in an image, or slow host-disk growth in a container-tier folder (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-19 — the harness-image design session (unattended builder; operator rulings relayed by the coordinator)

## The gap

Claude Code adds one `telemetry/1p_failed_events.*` file per launch when egress refuses its
telemetry host (measured on Firecracker, W7, 2026-10-18: +1 file per launch, unbounded). In a
persisted home (a harness image, or the container tier's folder) these accumulate forever.

## Bounds

- KBs per file: years of launches to matter in an 8 GiB image; in an image it ends as ENOSPC
  (bounded), in a folder as host disk growth (unbounded).

## Candidate fixes (unverified)

- The seeded Claude Code recipe's setup prunes old files (harness-specific, so it belongs in the
  recipe, not the daemon — Principle 17).
- Trigger: a home's telemetry directory exceeding a few MB, or an ENOSPC traced to it.

Source: the harness-image design session (release-readiness, 2026-10-19), Q3.5.
