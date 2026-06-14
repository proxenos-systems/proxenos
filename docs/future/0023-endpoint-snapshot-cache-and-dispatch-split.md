# 0023 — Endpoint snapshot cache + dispatch/main subsystem split

**Severity:** low (maintainability; not a correctness or security defect)

**Status:** deferred. Recorded at v1.0/8r (the Fable-5 review's Finding E,
maintainability half) so a future session does not re-derive these. **Do not
implement either as a drive-by** — each has a real hazard (below) that warrants
its own scoped session, and both touch the `Requestor`-threading seam fenced by
invariants 4.1 / 4.4 (`invariants.md`).

## A. `build_snapshot` hot-path reads → generation-counter cache

**Confirmed at 0.8.0:** `build_snapshot` (`crates/proxenos-endpoint/src/dispatch.rs`,
*not* `state.rs` — the review's pointer was wrong) does **3 + N** uncached SQLite
reads per inference request on the pre-first-byte hot path:
`list_routable_pools` (1) + `list_backends` (1) + `get_class_override` × N unique
models (N) + `list_aliases` (1). No cache anywhere in the endpoint or pools
crates.

**Cadence reality (corrected from the review's "~2s"):** the phase-8 app's
auto-refresh ladder is `Off / 5s / 10s / 30s / 60s`, **default 10s**
(`app/src/lib/settings.svelte.ts`, `DEFAULT_REFRESH_MS = 10_000`). So live panes
re-read at most every 5s, 10s by default — and inference QPS at single-operator
scale is low. The 3+N reads are local SQLite (sub-millisecond). This **reinforces**
the defer: there is no measured pressure. Revisit against that real ladder, not a
"~2s" figure, and only if profiling (or the v2 multi-client / mesh case) shows it.

**The design, when built:** a snapshot cache on `EndpointState` guarded by a
**generation counter** bumped on *every* writer that changes routable pools,
backends, class overrides, or aliases. The invalidation-correctness hazard (a
missed bump = silently-stale routing, an inference correctness bug) is exactly why
this is deferred, not rushed. The complete writer set to bump:

- `PoolRegistry` (`crates/proxenos-pools/src/registry.rs`): `upsert_pool_from_probe`,
  `record_backend_probe`, `register_backend`, `remove_backend`,
  `set_pool_enablement`, `set_class_override` — the probe-path writers run via
  `reconcile_pools` (`crates/proxenos-backends/src/reconcile.rs`); the rest are
  operator RPCs.
- `RouteAliasRegistry` (`crates/proxenos-routing/src/registry.rs`): `set_alias`,
  `remove_alias`, `seed_aliases` / `seed_default_aliases`.

A counter that lives beside the registries (bumped inside the write, not at the
call site) is the least-missable shape.

## B. `dispatch.rs` / `main()` subsystem split

**Confirmed at 0.8.0:** `crates/proxenos-kernel/src/dispatch.rs` is ~4707 lines —
a flat `match client_frame::Body` registry of ~54 RPC arms; phase-8 added the
PTY-attach and async-job arms to it. The daemon `main()`
(`crates/proxenos-daemon/src/main.rs`) is one ~820-line fn. Both are maintainability
trends, not defects.

**The move (pure, behavior-preserving):** the top-level `match client_frame::Body`
already partitions cleanly by subsystem, so extract each arm-group into a
per-subsystem handler module (`dispatch/capabilities.rs`, `dispatch/credentials.rs`,
`dispatch/sandbox.rs`, `dispatch/pools.rs`, `dispatch/recipes.rs`,
`dispatch/routing.rs`, `dispatch/jobs.rs`) behind a thin top-level dispatcher;
pull the startup / listener-bind / accept-loop helpers out of `main()`. The
acceptance gate proves it green by construction.

**Hazards (why its own session):**
- The split must not reorder a refusal-before-mode-switch or drop a capability
  gate during the move — one behavior-preserving commit, full gate green, careful
  diff.
- **Invariants 4.1 + 4.4 apply here.** The split is the *moment to thread
  `Requestor` cleanly* through the extracted inference/dispatch handlers — NOT to
  cement the session-less `SessionId(Uuid::nil())` pattern — and it must not
  introduce caller-type / recipe-id branching into the attribution path.

## Not in scope of this note

Implementation of either. The note exists so the next session inherits the writer
list, the cadence reality, and the invariant constraints without re-deriving them.
