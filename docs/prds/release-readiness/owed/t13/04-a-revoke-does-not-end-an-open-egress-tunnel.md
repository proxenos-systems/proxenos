# owed/release-readiness/t13/04 — a revoke does not end an open egress tunnel

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Filed:** 2026-10-19 — release-readiness sandbox-lifecycle builder (the adversarial plan read for future/0073's T13 batch; the operator confirmed it owed in session the same day, and the coordinator schedules its fix into the next T13 egress-hardening batch)

## The gap

A sandbox's egress capabilities are checked once per CONNECT. Revoking
them, whether by an owner's `RevokeCapability` or by the session close that
cascades a launch's grants (future/0073), refuses every LATER connection
but leaves every open one running:

- A TCP tunnel is spliced with no stop token
  (`crates/proxenos-sandbox/src/egress/proxy.rs` ~357-360, `stop = None`),
  and `copy_bidirectional` has no deadline (~494-500).
- A `.mesh` SSH tunnel's only stop is `mesh_shutdown` (~338-343), which
  `with_mesh_dial` sets once to the daemon's shutdown token
  (`egress/mod.rs` ~225-229). An SSH session into another fleet seat that
  was opened under a live `SshDial` outlives that grant's revocation.

Neither the revocation's audit rows nor option 3's WARN
(`warn_if_revoked`, proxy.rs ~560) says a tunnel is still open; the WARN
fires only on a later refused CONNECT.

Nearby mechanisms that do cover their case, for contrast:

- the CONNECT-time check, pinned by `denied_when_capability_revoked`
  (`crates/proxenos-sandbox/tests/integration/egress_uds.rs:709`): a NEW
  connection after a revoke is refused;
- mesh-peer live-connection teardown on a grant revocation (byzantion/1.3;
  future/0097 §"The gap"): the supervisor's sweep closes revoked live mesh
  connections;
- the ssh-agent door's per-request re-check on a held connection
  (`docs/architecture/invariants.md`, the SSH-agent bullets ~1984: "the
  per-request revocation on a connection HELD from inside the guest").

## Bounds

- The tunnel ends when either side closes it, when the sandbox is destroyed
  or reaches its `wall_time`, or when the daemon stops.
- Only connections admitted while the capability was live: nothing new is
  admitted after the revoke, and the open tunnel keeps its admitted host and
  port.
- Every backend: the egress proxy is shared by all four.

## Candidate fixes (unverified)

- A per-capability (or per-registered-policy) cancellation token that every
  splice admitted under that capability selects on, fired from the revoke
  path (the session-close cascade included), each cut recorded through the
  existing `network.connection_closed` row. The `.mesh` branch already
  selects on a token; the TCP branch gains one.
- Or a sweep that re-checks each live splice's capabilities on a tick, the
  mesh supervisor's pattern; it bounds the window by the tick instead of
  closing it.
- Either needs its own design and adversarial read ("a revoked capability
  still carries bytes"). It tightens, never loosens.
