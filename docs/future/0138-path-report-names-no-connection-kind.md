# future/0138 — `path_report` names no connection kind, and only presence connections tick

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking. The periodic `path_report` DEBUG line
> (`emit_path_report`, `crates/proxenos-mesh/src/supervisor.rs`) is fired by
> the keepalive pinger's tick, and the pinger is spawned for PRESENCE
> connections only; the line carries the peer, the direction, the path kind,
> the transport's SMOOTHED RTT (printed to 0.1 ms) and the relay URL, but no
> connection kind. The `conn_registered` / `conn_closed` lines likewise name
> no kind. So no log line reports the path or the RTT of an AGENT (or ssh, or
> inference) connection, and a reader cannot tell a presence connection's
> lines from any other's. gortyn/4.6 had to read the G5 path term from the
> presence connection to the same peer — a per-peer proxy for the agent
> connection's path — and to read "the tenant connection survived" from the
> agent streams' `reused=true` opens rather than from `conn_*` counts
> (`docs/prds/gortyn/results/M4.6-real-fleet.md`). At G5 the proxy cost the
> ruling its resolution: the p95 missed the 5 ms bracket by 482 µs, less than
> the 1.0 ms tolerance the smoothed term was accepted under, and the bracket
> was RETAINED rather than read either way.
> **Trigger:** the next measurement that needs a per-connection path or RTT
> (re-running G5, or any latency gate on a non-presence tenant); or the next
> change to the mesh log contract.
> **Related:** [gortyn/phase-4 PRD](../prds/gortyn/phase-4-mesh-agent-forwarding.md)
> (P4-55a, the G5 gate ruling), [future/0084](0084-two-bounds-e-invited-a-reviewer-to-overturn.md).

## What it would take

- **A `kind` field on `path_report`, `conn_registered` and `conn_closed`**
  (`presence` / `ssh` / `agent` / …) — the supervisor holds the kind on every
  entry it logs; the value is `ConnKind`'s wire name. An additive log field;
  no wire change.
- **A tick for every supervised connection**, or an on-demand read of a
  connection's `PathMetrics`, so a tenant connection's own path and RTT are
  observable. The pinger is presence's liveness mechanism and should stay
  presence-only; the sampling tick is the part to generalize.
- **A per-sample RTT, not only the smoothed one**, for a gate whose bracket is
  near its tolerance: the EWMA cannot subtract a per-request path spike, so a
  tail in `added − path RTT` is ambiguous between the doors and the path.

## What it is not

Not a correctness defect: `path_report` is advisory telemetry, never a state
or routing input, and nothing enforces on it. The G5 method stands — `added`
is a join on (`correlation_id`, `request_index`), never a wall clock — only
its path term is a proxy.
