# proxenos-mesh

The proxd **mesh-connection supervisor** (byzantion/1.3) — the two halves the
transport seam deliberately does not own:

- **Revoked-live-connection teardown** (H9's daemon half): the `AdmissionHook`
  gates NEW connections; this supervisor kills EXISTING ones. On
  snapshot-epoch advance, every registered connection whose peer left the
  `AuthorizedSet` is closed `(2, "revoked")` — BOTH directions flow through
  one registration point, and the revocation sweep runs on EVERY poll tick
  (the admit-vs-register race; exposure bounded to one poll interval). The
  install honors the caller-owned install-iff-greater epoch contract
  (equal/lower refused; a hard verification `Err` keeps the installed set).
- **Presence/keepalive** (H8): iroh does no liveness detection. A symmetric
  9-byte ping/pong protocol over two long-lived bi-streams per connection
  feeds a pure Up|Degraded|Gone presence machine with observation-based
  reasons (the `TerminationReason` idiom). `PathMetrics` (direct vs relay,
  RTT) surface as ADVISORY liveness only — never a state input, never a
  routing input until byzantion/phase-4.

Scoped hard: a PRESENCE connection carries the presence protocol and NOTHING
else — no IPC dispatch, no session mint, no attribution over the mesh
(`future/0022`); unexpected streams on the presence ALPN are closed unread.
(Service ALPNs joined later — a2a at byzantion/3.2, inference at 4.3, coord
at 5.4 — each on its own connection kind, carrying no presence machinery.)

All code is behind the crate's `mesh` feature
(`mesh = ["proxenos-ipc/mesh", …]`). The daemon wires it via its own `mesh`
feature — ON by default since 2026-08-07 (the ADR 0015 addendum) — so any
`--workspace` invocation builds this crate fully via feature unification.
Caveat: a bare `cargo test -p proxenos-mesh` (outside the workspace build)
still compiles the empty crate — pass `--features mesh` there. At runtime the
mesh is on when `<state_dir>/config.toml` has a `[mesh]` table or
`<state_dir>/join.toml`, which `proxd join` writes, is there.

The supervisor mints the production ALPN namespace
`proxenos/<service>/<version>` (registry append-only — the crate docs carry
the table). It always binds `proxenos/presence/1`, and offers
`proxenos/stoa/1`, `proxenos/inference/1` and `proxenos/coord/1` each IFF its
handler (respectively `serve_coordinator`) is configured — fail-closed, so an
unconfigured service is not merely refused but unreachable.
`proxenos/ssh/1` follows the same rule: offered IFF an `SshHandler` is
configured — the daemon's `serve_ssh` opt-in (bound at gortyn/2.1;
reserved-only from gortyn/1.1 until then). `proxenos/keryx/1` is offered IFF a
handler is configured and the seat has a capability key. The transport secret is
file-custodied at `<state_dir>/mesh/transport.key` (0600 at creation, refused if
group/world-accessible or, on Unix, owned by a user other than the process's
effective user, `Zeroizing` in memory, never logged; the at-rest wrap rides
`future/0036`). Observability is structured tracing on target `mesh`
plus, since byzantion/2.1, the OPTIONAL `MeshEvent` feed (`MeshConfig::events`)
— this crate stays audit-free and appends no audit kinds of its own; the
daemon's pump is what turns feed events into `mesh.*` audit rows. The event
list in the crate docs is the contract the m13 live-run harness parses.

Tests: the hermetic endpoint-pair matrix + the deterministic sweep-race test
live in-lib; the presence machine's table/proptest pair is in `tests/`, gated
`required-features = ["mesh"]`. All of them run in the default `--workspace`
gate (the 2026-08-07 flip); a bare per-crate run needs
`cargo nextest run -p proxenos-mesh --features mesh`.
