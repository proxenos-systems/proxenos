# ADR 0020 — The embedded coordinator: the coord serving half in proxd, under the ZDR guard

> **Status:** Accepted
> **Date:** 2026-07-07
> **Ratified:** 2026-07-07 — with the byzantion/phase-5 PRD
> ([`phase-5-fleet-discovery-and-embedded-coordinator.md`](../prds/byzantion/phase-5-fleet-discovery-and-embedded-coordinator.md)
> — ledger entries 7–9); executes the `future/0043` §7 operator-ratified
> plan of record (2026-07-06) — this is the ADR + deliberate routing
> growth + tripwire retirement that plan required, with its one reopening
> gate (the ZDR-inside-a-persistent-daemon guard) designed FIRST and
> examined below.
> **References:**
> [`future/0043`](../future/0043-authorized-relay-set-and-relay-entitlement.md)
> §6/§7 (the plan of record; the LAN-only posture this answers with zero
> extra deployables), [ADR 0010](0010-coordinator-open-closed.md) (the
> zero-knowledge licensing line — everything here stays AGPL),
> [ADR 0012](0012-zero-knowledge-boundary.md) (the data inventory; the
> conceded metadata envelope the audit posture protects), the
> byzantion/phase-2 PRD (the agora data inventory + retention rule; the
> `register()` tripwire text this retires), `invariants.md` "Mesh
> coordinator & device identity" (the base-coordinator rules, all
> preserved verbatim), `crates/proxenos-agora` (the two halves),
> `crates/proxenos-mesh` (`supervisor.rs`, `coord.rs`, `coordinator.rs`).

## Context

`proxenos-agora` deliberately has two halves at different trust depths:
the RELAY half (iroh-relay embed, ACME/web-PKI, public 80/443) and the
COORDINATOR serving half (verify-on-ingest, serve-latest, push-notify,
the advisory directory — mesh-internal, RAM-only). The byzantion/phase-2
PRD pinned that proxd accepts NO inbound `proxenos/coord/1` streams, with
the recorded tripwire: if inbound coord streams are ever needed, routing
must grow deliberately, with re-ratification. At the byzantion/2.4 close
the operator ratified the direction ("should agora fold into proxd as a
mode? — yes, for the coordinator half"), leaving the landing session to
write the ADR and mechanics, and naming ONE gate that could reopen the
call: agora's never-persist-received-state invariant is free in a
database-less process; inside proxd (durable store + hash-chained audit
log by nature) it needs an explicit structural guard, designed FIRST.

## Decision

1. **The ZDR guard (designed first; the gate is examined and PASSED) —
   three structural layers, all normative:**
   - *Dependency-graph:* the serving half lives in `proxenos-mesh`, which
     takes NO `proxenos-store` or `proxenos-audit` edge (already true —
     the supervisor is documented audit-free, shared with agora). The
     serving code cannot NAME the durable types; a violation requires a
     visible `Cargo.toml` diff. A CI `cargo tree` deny-step pins the
     property for `proxenos-mesh` AND `proxenos-agora`.
   - *Wiring:* the serving state is constructed inside
     `MeshSupervisor::start` from Arcs the supervisor already owns; no
     injection parameter exists through which the daemon could hand a
     store or audit handle to the serving path (deliberately unlike
     `a2a_handler`, which is an injection seam because a2a wraps the
     kernel; coord serving wraps the supervisor's own membership
     machinery).
   - *Posture:* served traffic (fetch, dirpublish, dirquery, notify) is
     NEVER audited and emits ZERO MeshEvents — a per-fetch entry in the
     seat's durable hash chain would itself RETAIN the ADR 0012 §2
     conceded metadata envelope (who fetched what, when), the exact thing
     ZDR retention-minimization forbids. Serving observability is
     tracing-level (target `agora`, parsing-stable names, both personas).
     The phase adds ZERO audit kinds. The only durable-adjacent growth:
     the seat's OWN install transitions gain the append-only `source`
     string `"publish"` (already audited for `file`/`coordinator`; an
     inbound publish that installs is the seat's own trust-state
     transition, not served-traffic metadata); a byte-identical
     re-publish (`AlreadyCurrent`) emits nothing.
   - The embedded coordinator's boot state is the seat's existing
     read-only `snapshot_path` — deployment/operator-authored, never
     written by the daemon ("boot state is deployment-injected and
     read-only to the service" holds verbatim; poll-vs-SIGHUP is intake
     cadence, not authorship). No second boot file.
     *Amended (2026-12-23, release-readiness/t13/215):* `snapshot_path`
     stays as stated. A seat also keeps the newest member list it
     installed, in a file of its own
     (`<state_dir>/mesh/snapshot.kept.bin`), and reads it at start beside
     `snapshot_path`; of the lists the root signed, the one with the higher
     number counts. It keeps the list as a member: nothing about a request,
     a requester or a time is written. The standalone `proxenos-agora`
     keeps nothing.
     *Amended (2026-12-27, future/0102):* a seat also keeps the newest grant set
     it installed (`<state_dir>/mesh/grant-set.kept.bin`). Seats hand the member
     list and the grant set to each other over `proxenos/keryx/1`. That is not
     coordination: it asks for a signed envelope, and it leaves records. The
     receiving seat's rows name the seat that gave a list or a set, and the
     giving seat has one row for each member and set. What a coordinator serves
     still leaves none, so the reopening trigger below is not met.
2. **Crate shape: the serving half LIFTS into `proxenos-mesh`
   (`coord_server.rs`).** Forced, not taste: the one-gate design (item 3)
   shares the supervisor's own Arcs, impossible from any crate that
   depends on proxenos-mesh; an agora feature-split fails dependency
   hygiene structurally (workspace feature unification would pull
   iroh-relay/ACME into proxd's build graph invocation-dependently); a
   new core crate is premature when proxenos-mesh already hosts the coord
   frame types, the coord CLIENT, and both sides of two other protocols.
   With the lift, proxd's dependency set is UNCHANGED and
   iroh-relay/ACME/rustls stay confined to the leaf `proxenos-agora`.
3. **ONE state, ONE gate.** `CoordServerState` is a projection over the
   seat's own trust state: the shared `AuthorizedSet` Arc (the same
   object admission and the sweep read), the shared `InstalledSnapshot`
   (bytes + epoch), the full-fidelity serving directory (the supervisor's
   lossy consumer projection stays — a different view for a different
   job), and the epoch watch for push-notify. `fetch`/`directory_*` move
   verbatim from `AgoraState`; `SupervisorCore::try_install` remains THE
   embedded gate (growing the byte-identical `AlreadyCurrent` pre-check,
   an `InstallDisposition` verdict, and the `on_installed` prune/notify
   hook); inbound `Publish` routes through the loop
   (`Event::InboundPublish` → the gate → `SnapshotSource::Publish` →
   IMMEDIATE sweep — coordinator-source parity) via a two-implementation
   `CoordInstallSink` seam (embedded: the loop; standalone:
   `AgoraState`). No second root, no second policy knob, no second
   epoch — divergence between the seat's trust state and what it serves
   is unrepresentable. Recorded simplification: agora's per-authority
   snapshots map (≤1 entry) collapses into the single shared slot; fetch
   still byte-checks the authority claim and refuses unknown
   authorities; the map returns when a second authority is real.
4. **The routing growth + tripwire retirement.** `ConnKind` gains
   `Coord`; `COORD_ALPN` is offered IFF `serve_coordinator = false`
   flips true (the a2a/inference fail-closed idiom); a defensive
   not-served close remains; the per-conn `serve_conn` (request streams
   + epoch-watch → membership recheck → Notify or `CLOSE_REVOKED`)
   honors "the supervisor loop never pumps bytes". The phase-2 tripwire
   is retired DELIBERATELY: the prohibition doc paragraphs (coord.rs,
   the ALPN registry row, coordinator.rs) are replaced with
   served-by-both-personas statements pointing here; the unknown-ALPN
   warn+close arm in `register()` STAYS (the fail-closed arm for
   genuinely unknown ALPNs). Coord serving is
   membership-admission-gated ONLY — deliberately no capability
   envelope: coord frames distribute self-authenticating public
   artifacts and exercise no authority (consumers always re-verify
   against their own pinned root — H9; the a2a five-clause gate is not
   cloned).
   *Amended (2026-12-16, coordinator-roles/part-1):* on a seat,
   admission itself refuses a member with no capability key on every
   protocol, this one included, so the embedded coordinator serves keyed
   members; the standalone `proxenos-agora` serves every member, as
   before. No envelope is added. On a seat, every fresh request it
   serves, and every independent protocol action on a connection it
   serves, requires a current carrier admission ordered against
   installed-set publication; keyless or absent carriers receive no new
   admission, irrespective of SSH enforcement posture. Work admitted
   before publication may still finish or have effects; closing the
   connection does not roll them back. Agora's explicit policy retains
   its existing admission.
5. **The RELAY half NEVER enters proxd.** Internet-facing infrastructure
   stays a separate persona so the public box runs a component with no
   credentials, no sandboxes, no capability engine — the
   minimal-blast-radius posture, kept permanently. The standalone
   `proxenos-agora` binary composes the SAME `coord_server`
   implementation (one protocol implementation; its existing integration
   matrix is the behavior-preservation bar; the coord/1 wire is
   byte-unchanged) plus its relay half; its coordinator-only mode
   (relay section absent) is formalized as the LAN-only
   membership-distribution answer (`future/0043` §6 item 1).
6. **Discovery composes (the §1 second half):** a serving seat
   self-publishes the append-only directory service string `coord` and
   seats CONSUME it — derived coordinator fetch targets = membership ∩
   directory-`coord` (the derived-dialing pattern), with static
   `[[mesh.coordinators]]` demoted to bootstrap + manual override. A
   seat that reaches any one coordinator learns the others with zero
   config.

## Consequences

- The LAN-only customer runs membership distribution with zero extra
  deployables: any proxd seat can serve coordination. Coordination
  becomes a ROLE any member may advertise — resilience via the existing
  consistency-through-members property; fsn1's agora stops being a
  single point of coordination (proven live in the m55
  embedded-coordinator arm with fsn1's agora stopped).
- proxd gains a serving surface with NO new audit kinds, NO new IPC
  tags, NO new grants, and no new ALPN — the registry growth is one
  directory service string, one `ConnKind` arm, one config key, one
  MeshEvent source string.
- The base-coordinator invariants (distribution-never-enforcement,
  verify-on-ingest + caller-owned install-iff-greater, push never the
  only path, the directory advisory-only with no member IPs, RAM-only
  received state) now bind TWO personas from one implementation —
  drift between them is structurally impossible rather than
  test-enforced, and the install-gate parity suite pins the disposition
  equivalence that remains host-owned.
  *Amended (2026-12-23, release-readiness/t13/215):* on a seat, one
  received thing is kept: the member list the seat installed itself. The
  directory and everything else received stay in RAM. `proxenos-agora` is
  unchanged. The kept list reaches neither `proxenos-store` nor
  `proxenos-audit`, so the reopening trigger below is not met.
- **The reopening trigger recorded (as 0043 §7 demanded):** if
  implementation finds the guard broken — any path by which served
  traffic or received state reaches `proxenos-store`/`proxenos-audit`,
  or a need to audit served fetches — STOP: that is the "something
  real" that reopens the embed decision itself, not a detail to absorb.
  Conversely, the org-era desire for durable relay/coord-policy
  evidence is a recorded FUTURE trigger (per-event kinds, `ee/`-
  adjacent), to be weighed against this ADR's posture rationale at that
  boundary, not silently before it.
- Reversibility: `serve_coordinator` defaults false — a fleet that
  never flips it runs exactly the pre-phase-5 topology; the standalone
  persona is unchanged and remains sufficient for every deployment
  shape; disabling the embedded role is a config removal. The one-way
  component is doc-level (the retired prohibition), and the tripwire's
  REPLACEMENT is this ADR's own reopening trigger above.
  *Amended (2026-12-27, future/0102):* a seat with `serve_coordinator = false`
  also hands the member list to other seats, unless `[mesh] serve_signed_state`
  is `false`. "Exactly the pre-phase-5 topology" holds for coordination only.
