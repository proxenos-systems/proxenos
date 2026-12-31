# future/0077 — R27's emission bound must be re-implemented at the grant plane's own gate

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** Nothing. The grant plane cannot reach the defect today: its one
> production caller offers only `GrantSetSource::File`, deduped on a
> `last_bytes` memo, and the seat's own kept set, once in a run, and the two
> remote-driven variants are `#[allow(dead_code)]` placeholders. This becomes
> live the moment either distribution path is wired.
> **First flagged:** repo-correctness hardening (2026-08-19), the Group E close
> — R27's relay to the gortyn track, corrected in the integration pass.
> **Owner:** founder

*Since 2026-12-27 (future/0102):* `GrantSetSource::Peer` is wired and has a budget of its
own at that gate: three rows in ten minutes for each member. The obligation below stays
for `Coordinator` and `Publish`.

## The claim that was wrong

M8/R27 bounded `mesh.snapshot_rejected` emission at the mesh install gate: a
per-source fingerprint memo of the last emitted `(candidate bytes, reason)`
plus a tick-refilled budget, so remote-driven garbage cannot append unbounded
rows to an audit chain that has no retention, prune or vacuum path.

Both surfaces that carry R27 originally said the bound was placed on the shared
gate *so that* the grant plane's `GrantSetSource::{Coordinator, Publish}` would
**inherit** it. They do not, and cannot:

- The mesh bound is `RejectionThrottle`, a field on the supervisor's loop state
  in `crates/proxenos-mesh/src/supervisor.rs`. Its own doc says the `Mutex` "is
  the shape `InstallGate` wants — every install runs on the supervisor task".
- The grant plane's gate is `install_grant_set`, a free function in a **different
  crate**, `crates/proxenos-daemon/src/grants/install.rs`. It holds **zero**
  references to `RejectionThrottle` or to anything else in the mesh supervisor.

The separation is deliberate, not accidental, so "just share the gate" is not the
fix: a mesh-off daemon has no supervisor at all, and `proxenos-mesh` shares
machinery with `proxenos-agora`, which must never write a seat's chain. The two
gates are parallel by *shape*, kept in step by a human copying one to the other —
which is exactly the kind of parity that rots silently.

## What must actually happen

When `Coordinator` or `Publish` is wired as a grant-set delivery source, the
same two mechanisms have to be built again at `install_grant_set`:

1. a per-source fingerprint memo, so identical garbage re-sent costs ONE row;
2. a budget that refills on a tick, so distinct garbage cannot outrun the memo;
3. the rolled-up suppressed count riding the next emitted row, so the chain never
   under-reports silently.

The three `grant.*` kinds are append-only and the audit chain still has no
retention path, so the consequence is identical to the mesh case: a permanent
disk fill plus a growing `verify_chain` cost. The `tracing::warn` at each refusal
stays unconditional either way — log volume is cheap, the hash chain is not.

You cannot wire either variant without editing the `GrantSetSource` enum, so the
obligation is recorded at that site in code as well as here.
