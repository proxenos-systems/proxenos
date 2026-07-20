# ADR 0021 — The fleet UI's daemon contract: the mesh-status read + file-mediated relay selection

> **Status:** Accepted
> **Date:** 2026-07-10
> **Ratified:** 2026-07-10 — with the byzantion/phase-6 PRD
> ([`phase-6-fleet-ui-and-relay-selection.md`](../prds/byzantion/phase-6-fleet-ui-and-relay-selection.md)
> — ledger entries 1–2 and 5–6); discharges the `future/0043` §2
> "nested UX in the app" landing the phase-5 PRD deferred here, and
> records the live-reload upgrade path as `future/0045` with its
> triggers, per the operator's sign-off rider.
> **References:**
> [`future/0043`](../future/0043-authorized-relay-set-and-relay-entitlement.md)
> §1–§2 (the ceiling + the selection-policy layer),
> [`future/0045`](../future/0045-live-relay-selection-reload.md) (the
> recorded upgrade), [ADR 0019](0019-mesh-cert-format-v2-relay-set-and-domain-separation.md)
> (the ceiling this UI sits beneath),
> [ADR 0020](0020-embedded-coordinator-serving-in-proxd.md) (the ZDR
> posture the read must not breach; its org-era observability trigger),
> `invariants.md` "Control-plane app + distribution" (Principle 17; the
> `config.toml` flag ▸ env ▸ file ▸ default precedence invariant) and
> "Mesh coordinator & device identity" (the seat-side ceiling rules),
> `crates/proxenos-mesh` (`supervisor.rs` — the `Event`-reply idiom;
> `relays.rs`; `presence.rs`), `crates/proxenos-kernel/src/dispatch/mesh.rs`
> (tag 97, the structural twin), `app/src-tauri/src/endpoint.rs` (the
> existing config-file write precedent).

## Context

byzantion/phase-5 shipped the relay machinery whole — the phone-signed
authorized-relay ceiling, seat-side enforcement, and `relay_selection`
as mutable policy beneath it — but deliberately config-only, naming the
phase-6 fleet UI as the selection UX's landing. Two questions determine
the UI's entire daemon contract:

1. **The read.** A fleet surface needs per-peer presence with health
   and reasons, connection paths, the installed epoch and membership,
   the ceiling/selection/effective relay state, and the embedded
   coordinator's serving state. None of it is reachable today: the
   existing fleet read (`query_fleet_view`, tag 97) returns pools plus
   a puller-staleness-folded presence bit only, and every richer fact
   lives inside the consumed supervisor loop (`MeshSupervisor` moves
   into `run()`; the only structured escape is `PeerStatusClient`,
   handed solely to the fleet-inference puller).
2. **The write.** `relay_selection` is read ONCE at daemon startup and
   never mutated at runtime — no live path exists to reuse. A UI that
   edits selection therefore either writes the config file (taking a
   restart to apply), grows a new daemon write surface (which must
   answer where the change PERSISTS), or stays read-only (leaving the
   `future/0043` §2 trigger undischarged).

The operator additionally set a demo requirement during ratification:
a mesh peer going dark must show in the pane within seconds ("fairly
live offline"), which constrains freshness but — examined — not the
write path.

## Decision

1. **The read is ONE `PoolManage`-gated RPC — `query_mesh_status`, IPC
   tag 98 — answered from the supervisor loop via the established
   `Event`-reply idiom, RAM-only and advisory.** The supervisor gains
   two small RAM-only retentions (a last-transition timestamp per
   connection state change; the last path kind/relay, sampled where
   `path_report` already samples) and a `MeshStatusClient` handle
   (the `PeerStatusClient` twin) stored on the kernel. The response
   carries: per-peer presence (`up|degraded|gone` + the `GoneReason`
   string + last-transition + RTT + path), the installed epoch +
   membership entries, the ceiling + selection + effective set +
   bootstrap/staged posture, and the coordinator serving flag + the
   seat's own client-side coordinator connections. A mesh-off daemon
   answers `enabled = false` — a state, not an error. Gating matches
   tag 97 (`PoolManage`; the `PoolObserve` org-tier split stays a
   recorded trigger, undecided here).
2. **The read exposes NOTHING about served coordinator traffic.** No
   fetcher roster, no fetch counts, no publish origins beyond the
   seat's own already-audited install transitions. A roster would be
   RAM-only and unaudited — honoring ADR 0020's letter — but it IS the
   observe-served-traffic posture that ADR deliberately avoided; the
   org-era durable-evidence trigger recorded there governs any
   revisit. This keeps the ZDR claim simple: embedding a coordinator
   in proxd changed *where serving runs*, never *what anyone learns
   about who is served*.
3. **The write is the operator's config file, key-scoped; the daemon
   gains no write surface.** The app edits `[mesh].relay_selection` in
   `<state_dir>/config.toml` — format-preserving (`toml_edit`, app
   core only), refusing malformed files, touching no other key — and
   offers the restart that applies it, stated plainly in the UI with
   the configured-vs-effective staged state rendered until restart.
   This is the existing `endpoint.rs` `http_listen` pattern applied to
   one more key. The `config.toml` invariant survives verbatim:
   launch-defaults only, precedence flag ▸ env ▸ file ▸ default, no
   daemon write-back, no config re-read.
4. **The live-reload upgrade (A′) is recorded, not built** —
   `future/0045`: the app still writes the file (the file stays the
   single source of truth), and a new capability-gated RPC tells the
   daemon to re-read `relay_selection` and reconcile live
   (within-posture; the 0→n rebind floor stands). Its triggers: the
   multi-seat/org era (seats that cannot be hand-restarted), or
   demonstrated restart pain — plus the operator's recorded rider,
   "unless something more elegant emerges." Building A′ requires its
   own ADR: an invariant recast (the one live-reloadable key), a grant
   decision (deliberately NOT defaulted here), and probably an audit
   kind for an applied live policy change.
5. **Freshness is client-side: the pane polls the read fast (2.5 s);
   no daemon push channel.** The offline-demo latency decomposes as
   keepalive detection (the existing config knobs — the floor) + a
   poll interval; a local-UDS RAM read at 2.5 s makes the UI term
   negligible. A subscription wire pattern is rejected for this
   generation of the surface (trigger: a real-time topology view).

## Consequences

- The phase's daemon diff is one read RPC + two RAM-only retention
  fields: audit kinds stay 51, no new grants, no migration, no new
  ALPN/op/frame — and the app remains an ordinary IPC client
  (Principle 17) whose fleet surface rides the owner session's
  existing `pool_manage`.
- Selection changes take a daemon restart. This is honest to the
  semantics that exist (selection is launch-default policy by phase-5
  design) and cheap where it matters: the FREQUENT operation — ceiling
  changes by ceremony — already applies live with zero restarts (m55,
  recorded); selection-beneath-ceiling changes are the rare knob. The
  cost is real on a busy seat (sandboxes die with the daemon) and is
  exactly what the `future/0045` triggers watch.
- The file-as-single-source shape makes the runtime-vs-config
  divergence bug class unrepresentable, at the price of the restart.
  The rejected alternatives put that class back: a daemon-persisted
  selection gives the value two homes and a precedence rule operators
  would trip on forever.
- **Reversibility (the deciding lens):** the config-write path
  consumes no append-only resources — upgrading to A′ later is purely
  additive (a new tag, its grant, its kind). A live write RPC chosen
  first would burn tag + grant + kind permanently against an unsolved
  persistence fork. The recorded trigger makes the future change a
  decision point, not a drift.
- The kernel gains a second supervisor handle (the `fleet_view`
  idiom); if a third consumer of loop state appears, consolidating the
  handles is ordinary refactoring, not a contract change.

## Alternatives considered

- **B — a live capability-gated write RPC** (rejected): applies
  selection without restart, but the persistence question has no clean
  answer — (i) the daemon writing its own `config.toml` collides with
  the flag ▸ env ▸ file ▸ default precedence invariant (what is
  written when an env override is in force?) and creates a two-writer
  file; (ii) a second persisted store (DB) gives selection two homes
  with a permanent precedence rule; (iii) ephemeral-until-restart
  surprises. Plus the append-only costs (tag, a grant decision, an
  audit kind) against the smallest value in the fork.
- **C — read-only with CLI guidance** (rejected): leaves the
  `future/0043` §2 trigger — the phase's naming deferral — undischarged;
  the pane would render a thing it cannot touch.
- **A′ now** (rejected as premature, recorded as preferred-later): the
  clean middle (file stays the source; a reload RPC applies it live),
  but it still costs a tag + grant + audit decision + an invariant
  recast today, for a restart the single-operator era tolerates. Built
  at its trigger, with its own ADR.
- **A fetcher roster in the read** (rejected): see Decision 2 — the
  ADR 0020 posture governs, and the offline-demo requirement that
  motivated richer observability does not need it.
- **`PoolObserve` now** (rejected): the read-only grant split is an
  org-tier concern recorded at byzantion/4.2; gating tag 98 like tag
  97 keeps one rule until that trigger fires.
