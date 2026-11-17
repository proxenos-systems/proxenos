# owed/release-readiness/t13/34 — the backend-down 503's per-entry fleet-use scope filter is unpinned: `fleet_use_patterns` has no production writer

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None: Nothing: the filter cannot drop an entry while `fleet_use_patterns` has no
> production writer; the pin is owed with the first writer, which the item names as its trigger
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-30 — rr-endpoint-503 (future/0194), the splice re-proof of #786 at the `Any`-alias head; filed per the arbiter's ruling of 2026-10-30; number reserved by proxenos-cf

## The gap

future/0194's mesh half (`peer_down_error` in `crates/proxenos-endpoint/src/dispatch.rs`) keeps a
peer's down entry only if its model is in the operator's fleet-use scope
(`RegistrySnapshot::fleet_use_patterns`, byzantion/4.1). This is the twin of the engine's stage-6
filter (`crates/proxenos-routing/src/engine.rs:296`). It keeps the 503 from naming a model the
engine would never route to while the backend is up.

No test pins it. The discrimination splice that deletes the filter (S18,
`20261030-073055Z-88909-000000`) came out VIOLATED: 12 selected, 0 failed. No endpoint test sets
`fleet_use_patterns`.

## Bounds

- Unreachable in a running daemon today. The field has no production writer:
  `RegistrySnapshot::new` (`crates/proxenos-routing/src/snapshot.rs:167`) sets `None`. The
  endpoint's `build_snapshot` never changes it, and the only other writers are the routing
  crate's tests. `None` admits every model, so the filter cannot drop an entry.
- The filter was just as unpinned before #786 applied it per entry; the check moved, nothing
  more.

## What a pin needs

- The trigger is the first production writer of `fleet_use_patterns`: an operator setting for
  the fleet-use scope, carried into the snapshot that `build_snapshot` returns.
- The pin then sets the scope through the endpoint harness, the same way the other
  `backend_down.rs` rigs seed their state. With a present peer's down backend whose model is
  outside the scope, the answer is the 404 (as the engine would give with the backend up).
  Alongside it, an in-scope twin answers the 503.
- Re-run S18 against the pin. It must come out MET.
