# future/0102 — coordinator carriage of grant sets

> **Status:** Open
> **Kind:** deferred-feature
> **Blocking:** **Gate RELEASE** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). The coordinator
> carries membership SNAPSHOTS, not grant SETS: at the gortyn/2.4 seq-3 ceremony
> the other three live seats logged `mesh.snapshot_installed source=coordinator`
> about three seconds after the compose host installed, BEFORE their own
> grant-set file drops — sets still reach each grant-consuming seat by
> hand-carried file (M2.4 finding 16). That is exactly G4's delivery phase: the
> target's install and served-close audit appends were 0.527 ms apart (install
> after the wake, close after the teardown — G4(a) RATIFIED ≤ 250 ms,
> instrument-qualified), while the pre-delivery drop stamp to the close append
> is 3,420.101 ms, one poll tick. Carriage takes the courier out of that phase;
> the shared poll interval is the other lever. Revocation today means a file on
> every grant-consuming seat. The threat-model review settled the posture: a
> deployment config, default OFF, file-only at launch, sanctioned ON for a
> SELF-HOSTED coordinator (self-hosted, you run it, so the cost is near zero;
> hosted, the cost is the joined access graph). Its correction stands: per-seat
> scoping does not protect against an aggregating coordinator, which necessarily
> holds every per-seat set — only not-publishing does. Carriage is distribution
> only: the coordinator would publish signed sets it cannot mint,
> verify-on-ingest and install-iff-greater exactly as the file path does today,
> never an enforcement or signing role (the agora rule).
> **Trigger:** the first operator who needs a revocation to land faster than
> a hand-carried file across the fleet, or the arming of enforcement `on` on
> a fleet whose seats are not all reachable by the compose host.
