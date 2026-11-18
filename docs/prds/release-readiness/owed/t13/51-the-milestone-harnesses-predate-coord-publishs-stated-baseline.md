# owed/release-readiness/t13/51 — the milestone harnesses predate coord-publish's stated baseline

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** None: Nothing for a user or tester: only a developer re-running one of seven
> historical spike harnesses hits `coord-publish`'s usage exit. No tool, runbook or suite calls
> it, and the recorded evidence is unaffected (rr-owed-bulk-1117-1).
> **Filed:** 2026-11-04 — release-readiness grant-plane S1, the local pre-check on `2e78862d` (minor 2), filed owed by the arbiter's ruling grant-plane-16 (a); number assigned by proxenos-cf

## The gap

`coord-publish publish` now requires a stated baseline: exactly one of `--previous
<snapshot.bin>` (the snapshot agora's boot file holds; for a hosted tenant, the last one
published) or `--no-previous` (a first publish to a coordinator that holds nothing). A publish
that takes a member key away from `--previous` also needs `--target hosted|self-hosted`, and
it exits 4 until `--durable-confirmed` (future/0056 item 5; grant-plane-3, -10, -14, -15).

The seven milestone evidence harnesses in `spikes/iroh-mesh/src/bin/` drive the binary
without any of these. Re-running one now stops at usage, exit 2, before its `publish_sent` or
`RESULT` line, and the harness reports "coord-publish printed no publish_sent line". The calls
(at `2e78862d`), each publishing `artifacts.snapshot_path(<epoch>)`:

| Harness | Call | Epoch(s) published | Needs |
|---|---|---|---|
| m22 | `m22.rs:460` | 2 | `--previous` (snapshot 1) + `--target` + `--durable-confirmed`: epoch 2 revokes a device |
| m24 | `m24.rs:665` | 3 | `--previous` (the prior epoch's snapshot) + `--target` + `--durable-confirmed`: it publishes a member-omitting epoch |
| m34 | `m34.rs:828` | 4, 5 | `--previous` (the prior epoch's snapshot); `--target`/`--durable-confirmed` only if an epoch drops a key (unverified) |
| m44 | `m44.rs:863` | 6, 8 | `--previous`: for 8, the snapshot the boot file holds then (epoch 7 is the future/0044 phantom; unverified which) |
| m55 | `m55.rs:1310` | flag-chosen | `--previous` per run (unverified) |
| m65 | `m65.rs:1248` | its compose / revert epochs | `--previous` per run; the revert may drop a key (unverified) |
| m74 | `m74.rs:854` | its join epoch | `--previous` (the epoch before the join; unverified) |

The m22 and m24 rows come from the pre-check that found the gap. The rest are read from each
call's surrounding code and marked unverified where the epoch sequence was not traced.

## Bounds (measured 2026-11-04 at `2e78862d`)

- **No live consumer.** No tool, runbook, skill, panoptest suite or script calls `coord-publish`:
  a grep over `tools/`, `scripts/`, `docs/beta/`, the re-root runbook, `.claude/skills/` and
  `panoptest.toml` finds none.
- The `m24-selftests` suite runs node and shell self-tests, never the binary.
- The harnesses' recorded evidence is pinned to the heads it ran at, and is unaffected.
- What breaks is only a RE-RUN of a historical harness from a tree at or after the change.

**Dated note (2026-11-04, grant-plane-25):** these seven harnesses, plus `m13`, `m14`, `m15`,
`m74-flagship`, `coord-cache` and `proxd-mesh-probe` (thirteen bins in all), now build only with `--features harness`
(`spikes/iroh-mesh/Cargo.toml`, `required-features`). So re-running one now also needs that
flag, as well as the baseline flags above.

## Candidate fixes

1. Pass the flags in each harness's publish call, with the prior epoch's snapshot as
   `--previous`, plus `--target self-hosted --durable-confirmed` where the epoch revokes. Trace
   each harness's epoch sequence first.
2. Record the seven harnesses as retired, not valid to re-run past this change, in
   `spikes/iroh-mesh/README.md`, and leave the code as it ran.
