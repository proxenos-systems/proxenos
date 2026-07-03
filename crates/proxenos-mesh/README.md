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

Scoped hard: M1.3 mesh connections carry the presence protocol and NOTHING
else — no IPC dispatch, no session mint, no attribution over the mesh
(`future/0022`); unexpected streams on the presence ALPN are closed unread.

**Empty by default.** All code is behind the crate's `mesh` feature
(`mesh = ["proxenos-ipc/mesh", …]`), so the default `--workspace` gate builds
an empty crate and grows no iroh dependency. The daemon wires it via its own
`mesh` feature; enablement at runtime is the `[mesh]` table in
`<state_dir>/config.toml` (table presence = mesh on).

The supervisor binds exactly ONE ALPN — `proxenos/presence/1` — and mints the
production ALPN namespace `proxenos/<service>/<version>` (registry
append-only; `proxenos/a2a/1` and `proxenos/inference/1` are reserved names,
no code). The transport secret is file-custodied at
`<state_dir>/mesh/transport.key` (0600 at creation, refused if
group/world-accessible, `Zeroizing` in memory, never logged; the at-rest wrap
rides `future/0036`). Observability is log-only structured tracing on target
`mesh` (audit kinds stay 43) — the event list in the crate docs is the
contract the m13 live-run harness parses.

Tests: the hermetic endpoint-pair matrix + the deterministic sweep-race test
live in-lib (`cargo nextest run -p proxenos-mesh --features mesh`); the
presence machine's table/proptest pair is in `tests/`, gated
`required-features = ["mesh"]`.
