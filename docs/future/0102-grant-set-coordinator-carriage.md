# future/0102 — coordinator carriage of grant sets

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** Not blocking. The coordinator carries membership SNAPSHOTS,
> not grant SETS: at the gortyn/2.4 seq-3 ceremony every seat logged
> `mesh.snapshot_installed source=coordinator` about three seconds after the
> compose host installed, BEFORE its own grant-set file drop — the set still
> reaches every seat by hand-carried file (M2.4 finding 16). That is exactly
> G4's delivery phase: install → teardown on the target is sub-millisecond
> once the set arrives (RATIFIED at 0.527 ms), but delivery → teardown is
> poll-bound (one poll tick, 3.4 s on the real fleet, recorded not gated) and
> only carriage moves it — revocation today means a file on every seat. The
> threat-model review settled the posture: a deployment config, default
> OFF, file-only at launch, sanctioned ON for a SELF-HOSTED coordinator
> (self-hosted, you run it, so the cost is near zero; hosted, the cost is the
> joined access graph). Its correction stands: per-seat scoping does not
> protect against an aggregating coordinator, which necessarily holds every
> per-seat set — only not-publishing does. Carriage is distribution only:
> the coordinator would publish signed sets it cannot mint, verify-on-ingest
> and install-iff-greater exactly as the file path does today, never an
> enforcement or signing role (the agora rule).
> **Trigger:** the first operator who needs a revocation to land faster than
> a hand-carried file across the fleet, or the arming of enforcement `on` on
> a fleet whose seats are not all reachable by the compose host.
