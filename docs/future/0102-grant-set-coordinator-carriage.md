# future/0102 — a grant set reaches every seat by itself, from seat to seat

> **Status:** Resolved
> **Kind:** deferred-feature
> **Resolved:** release-readiness/T13 (2026-12-27) — Seats hand each other the member list and
> the grant set over `proxenos/keryx/1`, on by default. No coordinator carries a grant set:
> it is signed but not public, so the posture that the text below calls settled (a
> coordinator's setting, default off) is replaced. Stays: a seat that is off or cannot be
> reached keeps the old set until it meets one that has the newer; a seat on an older build
> takes nothing this way; every member with a capability key can read the whole set (one that
> is signed for one seat only is not handed on).
> **Blocking:** Nothing: resolved. It was a **Gate RELEASE** item of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06).

## What was run

- Each test that the rule "Seats hand each other the member list and the grant set" in
  [invariants.md](../architecture/invariants.md) names was seen to fail with one fault for it
  planted in the code, and to pass without it.
- One run on three machines (macOS, Linux and Windows) on one local network, 2026-12-27,
  with a fourth seat on an older build beside the one on macOS. A set without the grant, put
  on the Windows seat only, ended an open connection through the SSH door of the Linux seat
  after 3.3 s, and a new one was refused. With the Windows seat off, the macOS seat took the
  next set from the Linux seat. The Linux seat started again with the newest set, although
  its own file held the first one. The three showed the fourth seat as older.
- Not in that run: a new member list (all seats had the same one from the start), a real SSH
  server (a small program stood in for it), a relay, two networks, hardware-held keys, a
  `[grants]` posture other than `off`. The time is of one run, by one machine's clock.

## As filed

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
