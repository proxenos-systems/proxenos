# PRD: byzantion/phase-6 — Fleet UI (the fleet surface in the control-plane app + the relay-selection UX)

> **Status: CLOSED 2026-07-12, `0.18.0`** — all five milestones landed on the
> phase-long `feat/byzantion-phase-6`; the m65 capstone `results/M6.5.jsonl`
> **PASS on all 10 gating criteria, ZERO deferrals** (both platforms ran — no
> descope; the close text in the 6.5 milestone section). Spec was ratified in
> the phase-planning session; operator sign-off on all seven forks,
> 2026-07-10 — the resolved-decisions ledger below; five milestones, the
> executable-spec pattern (each milestone section IS the spec the
> implementation session executes; the phase-3/4/5 precedent). One ADR rides this PRD and was ratified with it:
> [ADR 0021](../../decisions/0021-fleet-ui-daemon-contract.md) (the fleet
> UI's daemon contract — the mesh-status read + file-mediated relay
> selection, with the `future/0045` live-reload upgrade path recorded).
> **Read first (verify against the tree — don't trust this PRD's summaries):**
> `future/0043` §1–§2 (the ceiling + the selection-policy layer this phase
> surfaces; §5 stays phase-7), `future/0045` (the recorded A′ upgrade this
> phase deliberately does NOT build), `future/0041` item 3 (the trigger
> examined at this kickoff — re-deferred, see non-goals),
> [ADR 0019](../../decisions/0019-mesh-cert-format-v2-relay-set-and-domain-separation.md) /
> [ADR 0020](../../decisions/0020-embedded-coordinator-serving-in-proxd.md)
> (the ceiling + the embedded coordinator the pane renders),
> `invariants.md` "Mesh coordinator & device identity" (the
> ceiling/selection/ZDR rules the read must not breach) AND "Control-plane
> app + distribution" (Principle 17 no-authority, the `config.toml`
> flag ▸ env ▸ file ▸ default precedence invariant, runes-only, no-CLS),
> `docs/architecture/app.md` + `linux-packaging.md` (the app's shape;
> what reviewers protect), `crates/proxenos-mesh` (`supervisor.rs` — the
> `Event::PeerStatuses`/`PeerStatusClient` idiom 6.1 extends; `relays.rs` —
> `RelayCeiling`; `presence.rs` — the machine + `GoneReason`;
> `coord_server.rs`), `crates/proxenos-kernel/src/dispatch/mesh.rs` (tag 97
> — the structural twin), `app/src-tauri/src/{daemon,pools,endpoint}.rs`
> (the three patterns 6.2/6.3 copy), `spikes/iroh-mesh/src/ceremony.rs` +
> `src/bin/mesh_root.rs` (the composer 6.4 gains fixture parity with),
> `ios/ProxenosRoot` (the phone side this phase does NOT touch).
> **Sequencing:** 6.1 → 6.2 are the serialized trunk (the pane rides the
> read); 6.3 and 6.4 both ride 6.2 and are mutually independent (either
> order); 6.5 is the capstone (depends on all) and its close IS the phase
> close.
> **Version:** NO bump during the phase (bump-at-close only). Close version:
> **`0.18.0`** — the next `0.x` minor (`docs/versioning.md`; the row is
> pre-written marked PLANNED; the close drops the marker). Audit kinds
> **STAY 51** — this phase adds ZERO kinds, deliberately (ledger entries
> 1–2: the read is RAM-only advisory observability, the write is the
> operator's own config file); the `docs_cite_current_*` citations do not
> move.

## Phase summary

The mesh is fully built and recorded-live — transport (Β1), coordination
(Β2), identity (Β3), routing (Β4), discovery + the embedded coordinator
(Β5) — but it is *invisible*: every fleet fact lives in the daemon's
supervisor loop, tracing output, or the spike CLI, and every fleet action
is a config edit or an m-runner invocation. The control-plane app
(v1.0/8 macOS, v1.0/10 Linux) has **no fleet surface at all**. Meanwhile
phase-5 shipped the relay-selection *mechanism* deliberately config-only
and named this phase as the recorded landing for the UX above it
(`future/0043` §2: "a nested UX in the app"; the phase-5 non-goal:
"Trigger: phase-6 opens").

This phase brings the fleet into the app, in four pieces plus the proof:

1. **The mesh-status read** (byzantion/6.1) — the phase's ONE wire
   addition: `QueryMeshStatus`, IPC tag 98, `PoolManage`-gated (the tag-97
   twin). Everything a fleet surface needs is today locked inside the
   consumed supervisor loop (`MeshSupervisor` is moved into `run()`; the
   only structured escape is `PeerStatusClient`, handed solely to the
   fleet puller). 6.1 opens a read path via the established
   `Event`-reply pattern: per-peer presence with health + reason + a
   last-transition timestamp + the connection's path kind (direct vs
   relay, and which relay), the installed epoch + membership, the relay
   ceiling + selection + effective set + bootstrap/staged posture, and
   the embedded coordinator's serving flag. RAM-only, advisory, never a
   dial — and deliberately NO served-traffic observability (the ADR 0020
   ZDR posture: the serving seat does not observe its fetchers).
2. **The Fleet pane** (byzantion/6.2): one new always-visible app surface
   rendering the read — peers, relays, coordinator, epoch/membership —
   on a fast fixed poll (2.5 s, the route-feed precedent), so the
   operator's stated demo requirement holds: **a mesh peer going dark
   shows in the pane within seconds** (the keepalive detection floor +
   ≤ one poll interval), with the reason and "how long ago" rendered
   plainly.
3. **The relay-selection editor** (byzantion/6.3) — the `future/0043` §2
   UX, discharged the reversible way: the app edits
   `[mesh].relay_selection` in `<state_dir>/config.toml` (a key-scoped,
   format-preserving write — the `endpoint.rs` `http_listen` pattern,
   array-aware) and offers the restart that applies it. The daemon gains
   NO write surface; the file stays the single source of truth; the
   config.toml launch-defaults invariant is untouched. The live-reload
   upgrade (A′) is recorded at `future/0045` with its triggers — built
   then, not now.
4. **Ceremony compose, ceiling-only** (byzantion/6.4): the m55
   authorize/de-authorize-a-region workflow — three by-hand
   compose-and-AirDrop passes in that run — gets a production surface:
   compose a relay-ceiling ceremony over the UNCHANGED membership from
   the seat's own installed snapshot, validate exactly as mint does,
   render the diff-from-current and the root fingerprint (the mandatory
   verify step), and hand off to the phone. The phone (diff, replay
   ledger, signing) is untouched; member add/remove stays CLI with a
   recorded trigger.
5. **The m65 capstone** (byzantion/6.5): an operator drives the real
   fleet from the app — the live-offline demo, path rendering, a
   selection edit applied through restart, and an in-app-composed
   ceiling ceremony signed on the phone as a real epoch advance —
   on **macOS AND Linux as named platforms**.

The phase is a *client* phase almost everywhere (the phase-10 precedent):
the daemon diff is one read RPC + RAM-only supervisor state retention.
Zero audit kinds, zero grants, zero migrations, zero proto changes beyond
tag 98.

## Goals

1. **The mesh-status read** (byzantion/6.1): tag 98 `QueryMeshStatus`,
   `PoolManage`-gated; the supervisor retains last-path + last-transition
   per connection (RAM-only) and answers a new `Event::MeshStatus`
   reply; a `MeshStatusClient` handle lands on the kernel (the
   `fleet_view` idiom); mesh-off is a clean `enabled = false` response,
   never an error. No served-traffic roster — structurally out.
2. **The Fleet pane** (byzantion/6.2): the always-visible surface —
   header (epoch/membership/this-seat), Peers table (presence + reason +
   RTT + path + relative transition time), Relays section (authorized ∩
   selected → effective; bootstrap/staged posture), Coordinator section
   (serving + client connections); fast poll; friendly mesh-off and
   daemon-down empty states; runes-only, no-CLS, codegen'd DTOs.
3. **The relay-selection editor** (byzantion/6.3): read + key-scoped
   format-preserving write of `[mesh].relay_selection`; the
   absent-key = all-authorized default rendered explicitly; "applies at
   daemon restart" stated plainly + the restart affordance on BOTH
   platforms; configured-vs-effective staged display until restart.
4. **Ceremony compose, ceiling-only** (byzantion/6.4): v3 request
   emission with fixture parity against the spike composer; mint-rule
   validation (canonical URLs, unique names, the explicit-LAN-only
   confirmation mirroring the composer's XOR discipline); root
   fingerprint rendered; save/AirDrop hand-off. Membership unchanged by
   construction.
5. **Recorded-live proof (m65)**: the offline/path/selection/compose arms
   driven from the app against the real fleet under `Production` + the
   SE root, macOS AND Linux, every claim naming its enforcing component;
   the close IS the phase close at `0.18.0`.

## Non-goals (each with its recorded trigger)

- **Relay entitlement / billing (`future/0043` §5)** — byzantion/phase-7,
  unchanged: the voucher design is relay-side and never reads the
  snapshot; nothing in this phase's surfaces touches payment or tiers.
  Trigger: the phase-7 kickoff.
- **Member-churn ceremony compose** — 6.4 composes over the UNCHANGED
  membership only. Member add/remove needs a key-exchange UX for a new
  seat's `endpoint_id` + `capability_pubkey` (not resident anywhere the
  app can reach) and stays the spike CLI. Trigger: the next real
  member-churn ceremony's operator pain, or the org tier.
- **The A′ live-reload write path (`future/0045`)** — recorded as the
  preferred upgrade, deliberately not built (ledger entry 1). Triggers:
  the multi-seat/org era (seats that cannot be hand-restarted);
  demonstrated restart pain.
- **A fleet topology graph** — the pane is table-first; a node/edge
  visualization invites CLS and dataviz complexity for five seats.
  Trigger: operator demand, or org-scale fleets.
- **A daemon push/subscription channel for fleet state** — the pane
  polls; the daemon gains no event-stream wire pattern. Trigger: a
  real-time topology view (the same trigger as the graph).
- **Served-traffic observability (the coordinator client roster)** — the
  read exposes "serving: yes + epoch", never who fetches (ledger entry
  2; the ADR 0020 ZDR posture). Trigger: ADR 0020's recorded org-era
  durable-evidence trigger — weighed there, not silently before it.
- **`PoolObserve` (the read-only grant split)** — tags 97 AND 98 stay
  `PoolManage`-gated. Trigger: the org-tier read-only role (recorded at
  byzantion/4.2, unchanged).
- **Third-party model surfacing (`future/0041` item 3)** — its trigger
  list names "phase-6 fleet UI"; EXAMINED at this kickoff and
  re-deferred: the reconciled plan is phone-app product work (phone-core
  crate, NE packet tunnel, loopback adapter), not the operator's desktop
  fleet surface. Remaining triggers: the Android app / the first
  mesh-client phone app (the 0041 cell is retargeted at this open).
- **Phone app changes** — Proxenos Root is untouched (it already
  consumes exactly what 6.4 emits; `future/0041` packaging unchanged).
- **A mesh-enablement wizard** — mesh stays config-file-enabled (`[mesh]`
  table presence); the pane's mesh-off empty state points at the docs,
  it does not write the table. Trigger: onboarding feedback, or the org
  tier.

  **Update (2026-12-29, #1172):** `proxd join` now writes a settings file of its
  own, `join.toml`, which stands under `config.toml` and turns the mesh on as a
  `[mesh]` table does.
- **A Windows app** — standing non-goal (`linux-packaging.md`); the
  Windows seat story is the daemon's (`future/0036`), not the app's.

## The resolved decisions ledger (operator sign-off 2026-07-10)

Seven forks were resolved in the planning session. Recorded with
rationale so the implementation sessions never re-derive them.

**1 — The relay-selection write path is the CONFIG FILE + the restart
offer; the daemon gains no write surface.** The app edits
`[mesh].relay_selection` in `<state_dir>/config.toml` — the same file,
same semantics, and same "applies on the daemon's next restart" honesty
as the existing `endpoint.rs` `http_listen` write — and offers the
restart. Why this direction: selection is launch-default policy BY DESIGN
(the phase-5 ledger made `[mesh]` file-only config, and
`SupervisorCore.relay_selection` is read once at startup — no live
mutation path exists to reuse); the file stays the single source of
truth, so the whole runtime-vs-config divergence bug class is
unrepresentable; the config.toml precedence invariant
(flag ▸ env ▸ file ▸ default, launch-defaults-only) is untouched; and it
is the REVERSIBLE direction — zero wire tags, grants, or audit kinds
consumed, with the upgrade purely additive. **The operator's rider,
recorded verbatim in intent: document the upgrade path prominently — the
preferred future direction is A′ (the app still writes the file; a new
capability-gated RPC tells the daemon to re-read `relay_selection` and
reconcile live), "unless something more elegant emerges."** A′ lands as
`future/0045` + ADR 0021's upgrade section; its triggers: the
multi-seat/org era, demonstrated restart pain. Alternatives recorded: a
live capability-gated WRITE RPC (rejected — the persistence fork has no
clean answer: the daemon writing its own config file collides with the
precedence invariant and creates a two-writer file; a second persisted
store gives selection two homes with a precedence rule operators would
trip on forever; ephemeral-until-restart surprises — and it burns an
append-only tag + a grant decision + almost certainly an audit kind for
the smallest phase value); read-only-with-CLI-guidance (rejected — leaves
the `future/0043` §2 "nested UX in the app" trigger undischarged, which
is the phase's naming deferral).

**2 — The read is ONE new RPC: `QueryMeshStatus`, tag 98,
`PoolManage`-gated, via the supervisor `Event`-reply idiom; scope =
health + path kind, NO coordinator client roster.** Tag 97
(`query_fleet_view`) cannot power the pane: it returns pools + a
puller-staleness-folded `present` only, and it is empty when the fleet
puller is off. Everything else a UI needs — the presence machine
(`Up|Degraded|Gone` + `GoneReason`), the `RelayCeiling`, the installed
epoch/membership, the coordinator serving state — lives inside the
consumed supervisor loop, reachable only by the `Event` channel. 6.1
extends the established escape (`Event::PeerStatuses` /
`PeerStatusClient`, today handed solely to the fleet puller) with a
`MeshStatus` reply and a kernel handle. In scope: per-peer presence
state + reason + RTT + a **last-transition timestamp** (the offline demo
is legible only with "gone — keepalive timeout, 14 s ago") + the
**path kind** (direct vs relay, and which relay — today debug-log-only
`path_report` telemetry, so 6.1 adds small RAM-only last-path retention;
the phase-4 `path_changes` precedent for exactly this class); the
membership entries (`device_uuid`, `endpoint_id`, `capability_pubkey` —
6.4's compose baseline); the ceiling (authorized entries + the
`relay_selection` names + the effective set + bootstrap/staged posture);
the coordinator serving flag + the seat's own client-side coordinator
connections. Deliberately OUT: the embedded coordinator's
connected-client roster — untracked today, and exposing it is the
observe-served-traffic posture ADR 0020 deliberately avoided (RAM-only
and unaudited would honor the letter, not the spirit; the org-era
trigger is recorded there). Gating: `PoolManage`, matching tag 97 — the
app's owner session already holds it; the `PoolObserve` split stays
deferred (non-goals). Mesh off: a clean `enabled = false` response, so
the pane's empty state needs no error-code archaeology.

**3 — Ceremony compose is IN, scoped to CEILING-ONLY ceremonies over the
unchanged membership.** The phone side (diff rendering, the replay
ledger, SE signing) is finished and consumes v3 JSON as-is; compose is
today a pure-JSON spike CLI plus a by-hand AirDrop — the operator ran
that loop three times in m55. The seat's installed snapshot already
contains the full compose baseline for a ceiling change (members +
relay set), so 6.4 needs only the 6.1 read, pure JSON emission with
mint-rule validation, and a save/share hand-off. Member add/remove is
the expensive half (new-seat key exchange the app cannot reach) and
stays CLI — recorded trigger in non-goals. The app composer gains
**fixture parity** with `spikes/iroh-mesh/src/ceremony.rs` (the
reference implementation the phone provably accepts — m55) rather than
importing spike code. Alternatives recorded: full compose incl. member
churn (rejected — a key-exchange UX turns a UI phase into a
trust-workflow phase); compose stays CLI entirely (rejected — the
authorize-a-region workflow is the phase's headline story and its
by-hand cost is documented three-fold in m55).

**4 — ONE Fleet pane, ALWAYS visible, table-first.** A single new pane
(`Fleet`) with sections — header (epoch/membership/this-seat), Peers,
Relays (+ the 6.3 editor), Coordinator, and the 6.4 compose entry — not
multiple nav entries for one subsystem. Always in the nav: a runtime
nav insertion on mesh-detect would fight the no-CLS rule, and an
always-on pane doubles as feature discoverability; when the daemon runs
without `[mesh]` the pane renders a friendly "mesh isn't enabled on
this daemon" empty state (the standing "Not connected" degrade
pattern). No topology graph (non-goals). Alternatives recorded:
mesh-gated nav (rejected — CLS + hides the feature); multiple panes
(rejected — nav weight for one subsystem).

**Update (2026-12-29, #1172):** `proxd join` now writes a settings file of its
own, `join.toml`, which stands under `config.toml` and turns the mesh on as a
`[mesh]` table does.

**5 — Freshness is a FAST FIXED POLL for the Fleet pane (2.5 s, the
route-decided-feed precedent), not the `refreshMs` ladder; no daemon
push.** The operator's demo requirement decomposes: daemon detection =
the keepalive machine (interval × misses, both config knobs — the floor
this phase does not change); wire freshness = tag 98 reads the live
registry (no puller-staleness fold); UI freshness = the poll. A 2.5 s
poll of a local-UDS RAM read is cheap and makes UI lag negligible, so
end-to-end offline latency ≈ the tuned keepalive bounds. The jobs-style
Rust-core watcher (poll + emit-on-change) is the recorded fallback if
pane-side polling proves janky; a daemon-side subscription wire pattern
is rejected for this phase (trigger: non-goals).

**6 — No write-capability question exists: mooted by entry 1.** The
phase adds no daemon write surface, so no grant decision arises. If
`future/0045` fires, the grant question (reuse `PoolManage` vs a
mesh-policy grant) is decided THERE with its ADR — recorded so the
upgrade session doesn't inherit a silent default.

**7 — Platform gating: the existing `desktop` cargo feature, macOS AND
Linux; no Windows app.** The pane and both write-side features ship on
both platforms in the same milestone (the platform-milestone
convention: cross-platform validation is discrete and named, never a
"follow-up"); the capstone names both, and any deferral is an honest
descope that becomes the next phase's hard gate. The DTO half of
`proxenos-app` stays cross-platform (the ts-rs drift check runs
webkit2gtk-less).

**Rider — audit kinds (NONE; the count citations do NOT move).** The
read is RAM-only advisory observability of the seat's OWN state (tag-97
parity — reads are not consequential operations; the existing
`route.decided`/`mesh.*` kinds are untouched); the write is the
operator's own config file, outside the daemon (the `http_listen`
precedent is likewise unaudited — the daemon audits what it DOES at
launch, not file edits). Recorded trigger for revisiting: `future/0045`
(an applied live policy change is a consequential daemon operation and
likely audits), and the org-era relay-policy evidence trigger (the
phase-5 audit-kinds rider, unchanged).

**Rider — wire/tag/registry allocations (all append-only).** ONE new IPC
tag: `query_mesh_status = 98` in both oneofs, + its messages (field tags
append-only from birth). NO new grants, NO new ALPNs, NO new a2a ops,
NO new coord frames, NO new MeshEvent names, NO proto field changes to
existing messages, NO migration. The `GoneReason`/state discriminants
cross the wire as parsing-stable strings mirroring the supervisor's
sets (append-only; executor verifies the exact variant list against
`presence.rs`).

**Rider — the ONE flagged dep: `toml_edit`, app core only.**
`relay_selection` is a TOML array (possibly multi-line), so the
`endpoint.rs` line-strip idiom does not suffice; `toml_edit`
(format-preserving TOML editing; the `cargo`-family standard) lands in
`proxenos-app` ONLY — never the daemon (the daemon keeps its strict
serde parse). Flagged per the dep convention; the recorded fallback if
vetoed at implementation: a hand-rolled key-scoped rewrite with
preserved-unknown-lines semantics (more code, no dep).

**Rider — supervisor state additions are RAM-only advisory.** Last-path
retention (path kind + relay URL, sampled where `path_report` already
samples) and last-transition timestamps live in the supervisor's
in-memory registry, advisory by the standing presence rules (presence is
proxd's, observation-based) — never persisted, never authorization
inputs, gone at restart. Timestamps follow the house `time`/RFC-3339
convention.

## Architecture

```
        THE SEAT (proxd)                                THE APP (Tauri, macOS + Linux)
┌──────────────────────────────────────┐   ┌────────────────────────────────────────┐
│ MeshSupervisor loop (owns everything)│   │  FleetPane (always visible; 2.5s poll) │
│  registry: presence machine per conn │   │   header: epoch · members · this seat  │
│   Up|Degraded|Gone(+reason)          │   │   Peers: state·reason·rtt·path·when    │
│   + last-transition ts (6.1, RAM)    │   │   Relays: authorized ∩ selected =      │
│   + last path kind/relay (6.1, RAM)  │   │     effective · bootstrap/staged badge │
│  RelayCeiling {authorized, effective}│   │     └ 6.3 selection editor ────────┐   │
│  InstalledSnapshot {epoch, members}  │   │   Coordinator: serving+epoch ·     │   │
│  CoordServerState (serving; NO       │   │     client connections             │   │
│   fetcher roster — ZDR, ADR 0020)    │   │   └ 6.4 compose (ceiling-only) ──┐ │   │
│        │ Event::MeshStatus (reply —  │   └───────────────────────────────── │─│───┘
│        ▼  the PeerStatuses idiom)    │        │ ipc.ts → Tauri cmd →        │ │
│  MeshStatusClient ──► Kernel handle  │        │ session_cap("pool_manage")  │ │
│  (the fleet_view OnceLock idiom)     │        ▼                             │ │
│        │                             │   tag 98 QueryMeshStatus (read-only, │ │
│        ▼                             │◄── RAM-only; mesh-off ⇒ enabled=false│ │
│  dispatch/mesh.rs: tag 98, gated     │                                      │ │
│  PoolManage (the tag-97 twin)        │   config.toml [mesh].relay_selection │ │
│                                      │◄── key-scoped toml_edit write ───────┘ │
│  launch: reads config.toml ONCE      │    + "applies at restart" + the        │
│  (selection stays launch-default;    │    restart affordance (NO daemon       │
│   the A′ live-reload = future/0045)  │    write surface — ledger entry 1)     │
└──────────────────────────────────────┘                                        │
   PROXENOS ROOT (phone, SE; untouched)     ceremony request v3 JSON ◄──────────┘
   diff → replay ledger → sign epoch N+1    (members UNCHANGED from the read;
   ◄── save/AirDrop hand-off ──────────     relays edited; mint-rule validation;
   kinds stay 51 · ONE new tag (98) ·       fixture parity vs the spike composer;
   no grants · no migration                 root fingerprint rendered)
```

## The fleet-surface contract (normative)

The checkable rules the milestone specs implement — the app-block and
mesh-block invariants applied to this phase's two new surfaces.

**The read is advisory observability of the seat's OWN state, and
nothing else.** Tag 98 never dials, never mints, never blocks on the
network (tag-97 parity); presence/path/RTT are advisory by the standing
rules (observation-based, never authorization inputs); the report is
computed from state the supervisor already owns plus the two RAM-only
6.1 retentions. **The ZDR line holds structurally:** the response
carries NOTHING about served coordinator traffic — no fetcher roster, no
fetch counts, no publish origins beyond the seat's own already-audited
install transitions; the crate boundary (proxenos-mesh takes no
store/audit edge, CI-pinned) is untouched because the read rides the
existing Event channel out of the loop.

**The app stays an ordinary IPC client (Principle 17).** Everything
rides the owner session's existing `PoolManage`; no daemon path knows
the app is the caller; the pane is replaceable by construction. DTOs are
codegen'd (`types.rs` → `bindings/`; drift = build error); `ipc.ts`
stays the only command-string namer; runes-only; no-CLS (churning peer
rows follow the PoolsPane table discipline; transient states fill
reserved slots).

**The write is the operator's config file, key-scoped, restart-honest.**
The app writes ONLY the `[mesh].relay_selection` key (and the
pre-existing `http_listen`): format-preserving, refusing to touch a
malformed file (surface the parse error, never clobber), never writing
`relay_urls` or any other key. The UI states "applies at daemon restart"
plainly and renders configured-vs-effective as an explicit staged badge
until the restart lands. Selection can never widen the ceiling — the
daemon enforces (authorized ∩ selected); the UI merely mirrors, and
renders unknown selection names as warnings exactly as the daemon WARNs.
The daemon gains no write surface, no config re-read, no new behavior:
the config.toml launch-defaults invariant stands verbatim.

**Compose emits what the phone already accepts, and the phone stays the
gate.** 6.4 emits ceremony-request v3 (the frozen schema: members
UNCHANGED from the installed snapshot; `relays` REQUIRED, may be empty
only behind an explicit LAN-only confirmation — the composer XOR
discipline mirrored), validating exactly as mint does (canonical https
URLs, unique names, unique parsed URLs). The app renders the seat's root
fingerprint (the m55 mandatory verify step) and the diff-from-current;
the phone's own diff + replay ledger remain the second gate and the
authority. The app never signs, never touches key custody, never scans.

**The seat boundary and every frozen registry are untouched.** No host
listener growth, no new mesh ops/ALPNs/frames, no envelope change, no
snapshot-format contact (the v2 freeze discipline continues); the egress
proxy and the endpoint are not on any path this phase adds.

## Implementation plan (milestones — each section is the executable spec)

**byzantion/6.1 — the mesh-status read (the daemon milestone; the
phase's one wire addition).**

> **Status: CLOSED 2026-07-11** (one commit on the phase-long
> `feat/byzantion-phase-6`; the default `--workspace` gate + the mesh lane
> green; kinds 51, no new grants/ALPNs/MeshEvent names/migrations, no
> version bump; the 6.1 staged annotation applied to invariants.md in the
> same commit). Landed as specced; the executor-refined shapes, recorded:
> **the retention is a peer-keyed record** (`last_presence`'s value grew
> into the fold + timestamp + gone-reason + last-path record), not fields
> on the registry entries — Gone connections LEAVE the registry
> (`remove_and_report`), and the offline demo reads reason/timestamp/path
> AFTER removal; the stamping sites are the PRD's exactly (the presence
> fold recomputes on every `ConnMachine` state change; the `path_report`
> tick is the one path sample). **Coordinator client connectedness is a
> new INTERNAL `Event::CoordinatorSession` edge** from the client tasks'
> existing connected/disconnected sites (coordinator connections are
> deliberately non-registry — liveness is fetch success — so the report
> needed its own signal into the loop; the `MeshEvent` registry is
> untouched). **The report assembles the proto response directly inside
> the loop** (the a2a precedent — proto is already the loop's
> cross-boundary currency; no parallel report type), and the kernel seam
> is a `MeshStatusSource` trait-object OnceLock (the `peer_audit` idiom —
> the kernel keeps no mesh edge; the PRD's "fleet_view OnceLock idiom" is
> the storage shape). **Members decode at reply time from the installed
> artifact** (verified at install — decode-only, filtered to the CURRENT
> authorized set so revoked members never render); `AuthorizedSet`
> retention and mesh-cert are untouched. `peers[]` = non-self members (a
> registry peer resolvable in the set IS a member, so the spec's union
> collapses; unresolvable registry peers omit — the byzantion/4.2
> fail-closed rule). Wire details: `rtt_ms` u32 ms with 0 = unmeasured
> (the tag-97 `round_rtt` shape), endpoint ids as bytes (hex-rendered
> client-side), `not_after` RFC 3339. The mesh lane's "two-daemon" arms
> landed in the lane's established two-supervisor/wedged-peer harness
> (software certs, `AllowDevSoftware` stated); the dispatch
> gating/mesh-off/relay/unavailable arms in the kernel's hermetic suite
> (a fake source at the daemon's adapter seat); `fleet status` on the
> test client with a rendering unit.

*What lands where:* `proto/ipc.proto` — `QueryMeshStatusRequest {} = 98`
/ `QueryMeshStatusResponse = 98` + the status messages; `proxenos-mesh`
— last-path + last-transition retention in the supervisor registry
(RAM-only), the `Event::MeshStatus` reply arm + the report assembly, a
`MeshStatusClient` (the `PeerStatusClient` twin) exposed from
`MeshSupervisor`; `proxenos-daemon` — `main.rs` wires the client onto
the kernel whenever mesh is on (NOT gated on `use_fleet_inference` —
unlike the fleet puller); `proxenos-kernel` — the tag-98 handler in
`dispatch/mesh.rs` (gated `PoolManage`, the tag-97 twin) + the
`dispatch/mod.rs` match arm; `proxenos-test-client` — a `fleet status`
subcommand rendering the report (the operator's pre-app read + the mesh
lane's assertion surface). NO audit kinds, NO grants, NO migration.

*Resolved shapes (the executor refines into a step plan, verifying seams
against the tree first; shapes indicative, semantics normative):*

- **The response**: `enabled` (false + empty body when the kernel holds
  no mesh handle — mesh-off daemons and pre-wire windows read clean);
  the seat's own `device_uuid`/`endpoint_id`; `installed_epoch`;
  `members[]` (per cert: `device_uuid`, `endpoint_id`,
  `capability_pubkey`, `user_id`, `not_after` — NOTE: `CertPayload`
  carries NO member name, verified at kickoff; names are a 6.4 concern,
  see the risk entry); `relays` (authorized entries
  `{name, url, roles, region}` from the installed set; the
  `relay_selection` names as-configured with an explicit
  present/absent marker — absent = all-authorized; the effective set
  `{name, url}`; `bootstrap_active` — installed epoch 0, config
  `relay_urls` in force; `staged_rebind` — a nonempty effective set
  with no relay transport bound, the 0→n floor); `peers[]` (per
  non-self member ∪ registry entry: `device_uuid`, `endpoint_id`,
  presence state `up|degraded|gone` + `gone_reason` string +
  `last_transition_at` RFC 3339 + `rtt_ms` + path
  `{kind: direct|relay|mixed|unknown, relay_url}` + the service flags
  the supervisor already tracks, e.g. `advertises_inference`; a member
  with no connection history reads `gone` with no transition — never
  an error); `coordinator` (`serving` bool + the served epoch;
  `connections[]` — the seat's OWN client-side coordinator targets:
  endpoint id, `static|derived` origin, connected). NO fetcher roster
  (the contract section).
- **Supervisor retention**: last-transition timestamps stamp on every
  `ConnMachine` state change; last-path (kind + relay URL) samples
  where the `path_report` tick already samples (one source, no second
  path probe). Both live on the registry entries; peer-level fold
  follows `derive_peer`. RAM-only, advisory, reset at restart.
- **The reply arm**: `Event::MeshStatus { reply }` mirrors
  `Event::PeerStatuses` (`supervisor.rs:383-389`); the report assembles
  inside the loop from the Arcs + registry the loop already owns
  (ceiling, installed, registry, coord state, config-echoed selection);
  `MeshStatusClient` mirrors `PeerStatusClient` (`supervisor.rs:449-469`).
  The kernel stores it via the `fleet_view` OnceLock idiom; dispatch
  answers `unavailable` if the supervisor is gone mid-shutdown (the
  standing wire codes; no new strings).
- **Gating**: `require_session_grant(…, PoolManage, "query_mesh_status")`
  — byte-parallel to tag 97 (`dispatch/mesh.rs:157-229`). The
  `PoolObserve` split comment carries forward verbatim.

*Test matrix (hermetic + the mesh lane):* hermetic — gating (no grant ⇒
`permission_denied`), the mesh-off shape (`enabled = false`, no error),
report projection units (presence states + `GoneReason` strings
parsing-stable and exhaustive against `presence.rs`; last-transition
monotonic under a scripted machine; selection present/absent marker;
`staged_rebind` truth table), proto roundtrip; mesh lane (two-daemon,
software certs, `AllowDevSoftware` stated) — a live peer reads `up`
with a path; killing it drives `degraded` → `gone(keepalive_timeout)`
within the configured bounds WITH advancing `last_transition_at`;
ceiling/effective/epoch fields match the installed snapshot;
`serve_coordinator = true` flips the serving flag; the test-client
`fleet status` renders it all.

*Milestone non-goals:* no app work (6.2's), no write path of any kind,
no keepalive-floor changes (config knobs stand), no `PoolObserve`, no
roster.

*Exit:* default `--workspace` gate green; the mesh lane green; kinds
still 51; the 6.1 staged annotation applied at close (the mesh-block
read line).

**byzantion/6.2 — the Fleet pane (the read-only surface; both
platforms).**

> **Status: CLOSED 2026-07-11** (one commit on the phase-long
> `feat/byzantion-phase-6`; the full gate + the app checks green
> (codegen drift clean, svelte-check + tsc, the production bundle, the
> desktop clippy/nextest legs); kinds 51, **the daemon diff is EMPTY**,
> no version bump; the 6.2 staged annotation applied to invariants.md in
> the same commit). Landed as specced; the as-built recasts, recorded
> (accuracy-beats-staged-verbatim, the byzantion/5.2 ruling): **fleet.rs
> takes NO `session_cap` step** — the 6.1 as-built request is empty and
> the daemon gates on the session HOLDING `PoolManage`
> (`require_session_grant`), so there is no capability id to thread and
> a missing grant surfaces as the wire's own `permission_denied` (the
> spec's `session_cap("pool_manage")` arrow predates the landed shape);
> **the staged annotation's "tags 97/98" is recast to tag 98** — the
> pane's ONLY wire read as-built (the ratified sections need none of the
> tag-97 inventory; the phrase named the shared gate); **"presence dot +
> state" landed as a dot-bearing badge** (a `::before` dot riding the
> badge's own text color, so every discriminant — and any future one —
> colors consistently). Shapes: ONE command (`fleet_status`) over a
> total pure projection (`mesh_status_view` — the mesh-off default flows
> through the same path); sentinel normalization mirrors the
> test-client's rendering rules exactly and is golden-tested (7 units:
> disabled-default, lowercase hex, empty-string→None byte-exact incl. a
> parametrized `peer_closed(…)`, rtt-0, selection-marker-not-emptiness,
> gone-retains-path, enabled-with-empty-uuid); the wire
> `selection_present` marker folds into `Option<Vec<String>>` and never
> crosses the webview boundary; the pane's lookup maps are `$derived.by`
> (the inline form would flow-narrow the nullable status to its `null`
> initializer); reserved slots = the header status strip (one
> always-mounted min-height slot), the error line, and the two relay
> banner lines (bootstrap / staged-rebind — the 6.3 editor's standing
> neighbors). Live (macOS): the mac seat booted its epoch-9 file and
> installed epoch 11 from fsn1's coordinator; the wire read
> cross-checked against `fleet status` (five members, gone-no-history
> peers post-m55, the fsn1-only ceiling with selection null, the static
> coordinator target CONNECTED at served epoch 11); mesh-off verified
> against a scratch mesh-less daemon (`enabled: false`, a state not an
> error); the pane's visual pass recorded in the milestone commit body.
> The Linux live pass lands at 6.5 (named, per fork 7 — the Linux BUILD
> legs are green in CI here).

*What lands where:* `app/src-tauri/src/types.rs` — the fleet DTOs
(`#[derive(TS)]`, codegen → `app/src/lib/bindings/`);
`app/src-tauri/src/fleet.rs` — the command module on the `pools.rs`
pattern (`session_cap("pool_manage")` → `round_trip(QueryMeshStatus)` →
project to views) + registration in `lib.rs`'s `generate_handler!`;
`app/src/lib/ipc.ts` — the typed wrapper (still the only
command-string namer); `app/src/lib/ui.svelte.ts` — `Fleet` joins
`ALL_PANES` (always visible; NOT the Critic dev-gate);
`app/src/App.svelte` — the ladder arm;
`app/src/lib/panes/FleetPane.svelte` — the pane;
`app/src/lib/format.ts` — presence/path/reason labels + relative
times. NO daemon change.

*Resolved shapes:*

- **Sections, in order**: a plain-language intro (`<p class="hint">`,
  the house style — what the mesh is, what this pane shows); the
  header strip (installed epoch, member count, this seat's identity,
  mesh-off/daemon-down states in a reserved slot); **Peers** (a table:
  name-or-short-id, presence dot + state, reason when gone, RTT, path
  — "direct" / "relay (fsn1)", last-transition relative time);
  **Relays** (the authorized ceiling as rows: name, region, URL;
  per-row badges for selected/effective; the bootstrap-window and
  staged-rebind banners in reserved slots; the 6.3 editor mounts
  here); **Coordinator** (serving + epoch; the seat's coordinator
  connections with static/derived origin).
- **Freshness**: a 2.5 s `setInterval` in an `$effect` with teardown
  while the pane is active (the PoolsPane feed precedent);
  `loadQuiet`-style silent refresh (no spinner churn — no-CLS);
  `last_transition_at` re-rendered on a ticking "now" like
  CredentialsPane.
- **Degrades**: daemon-down → the standing "Not connected" + Connect
  button; connected-but-mesh-off → the friendly empty state ("Mesh
  isn't enabled on this daemon") + a docs pointer; connected-but-empty
  membership (epoch 0) → the bootstrap explanation. All in reserved
  slots.
- **Runes discipline**: `$state`/`$derived`/`$effect` only; xterm-style
  non-reactive escapes are not needed here; svelte-check + the codegen
  drift check gate it in CI.

*Test matrix:* `cargo test -p proxenos-app --lib` (DTO projection units
+ codegen regeneration committed clean); svelte-check green; the CI
`app` job (both the macOS and Linux build legs); a live manual pass
against the operator's mesh daemon on macOS (recorded in the milestone
commit body) — the Linux live pass may land here or at 6.5, but the
capstone NAMES it either way.

*Milestone non-goals:* no editor (6.3), no compose (6.4), no graph, no
nav gating.

*Exit:* the gate + app CI legs green; the pane renders the live fleet
on macOS; the 6.2 staged annotation applied at close (the app-block
fleet-pane line).

**byzantion/6.3 — the relay-selection editor (the `future/0043` §2 UX;
the write side, ledger entry 1).**

> **Status: CLOSED 2026-07-11** (one commit on the phase-long
> `feat/byzantion-phase-6`; the full gate + the app checks green
> (codegen drift clean, svelte-check + tsc, the desktop clippy/nextest
> legs); kinds 51, **the daemon diff is EMPTY**, no version bump; the
> 6.3 staged annotation applied to invariants.md in the same commit —
> verbatim, the as-built matches it). Landed as specced with
> `mesh_config.rs` (the sanctioned sibling — fleet.rs stays pure wire
> projection) and `toml_edit` (the flagged dep: workspace-declared,
> app-core-only behind `desktop`, one parser for status truth AND write
> refusal). The as-built recasts + additions, recorded:
> **the commands target the CONNECTED daemon's state dir, never
> `default_state_dir()` blindly** — `resolve_socket_path` became
> `resolve_state_and_socket` and the session carries the resolved dir
> (the discovery convention makes it the connected daemon's own), so
> the staged diff is coherent by construction (the `endpoint.rs`
> precedent's default-dir-only shape would edit the WRONG file under a
> Settings/env override; `endpoint.rs` itself untouched);
> **`FleetSelectionStatus.default_state_dir` gates the restart offer**
> — the login service manages the DEFAULT-dir daemon, and kickstarting
> any daemon other than the one being edited would never converge the
> badge (the dev-loop degradation is a visible-but-disabled Restart
> with the "restart manually" hint); **`proxd_restart` landed in BOTH
> lifecycle modules** (the verify-first found macOS had none):
> `launchctl kickstart -k gui/<uid>/…` / `systemctl --user restart
> proxd.service`, returning `LaunchAgentStatus` via the
> `daemon_lifecycle` alias; **Save normalizes an enumerated-all draft
> to key-ABSENT** (the strongest reading of "never an enumerated-all
> array" — the mode visibly snaps back to "All authorized");
> **unknown-name removal is an immediate targeted write** (the literal
> one-click; checkbox edits stay working-copy + explicit Save, which
> never silently drops an unknown name); **the pane truth-checks the
> session on a failed read** (a live-pass finding: a daemon restart
> under the pane — 6.3's own apply flow — left a dead session reading
> stale-"connected" with no reconnect affordance; a failed read now
> triggers the shared `refresh()` ping, flipping to the honest
> disconnected state with Connect). Two operator asks folded in live:
> Restart sits beside Save/Revert (always visible, tooltip-explained
> when disabled); the unknown-row Remove sits in the Use column.
> Live (macOS, the m24 seat, epoch-11 fleet, fsn1-only ceiling — every
> arm operator-passed with byte-diff evidence): opt-out (uncheck →
> Save → exactly `+relay_selection = []` → restart → selection/
> effective `[]` live, and the opt-out visibly cost the coordinator
> path — the seat fell back to its boot epoch 9 until restore, the
> posture's real price); restore/normalize (re-check → Save → the key
> REMOVED, the file byte-identical to the pre-smoke baseline); warning
> (a hand-edited ghost name rendered the WARN-mirror row within a poll
> tick; one-click Remove wrote `["fsn1"]` key-scoped); refusal (an
> unclosed string disabled the editor with the parse error in the
> reserved line, the write refused, the file untouched); convergence
> (restart returned epoch 11 / all-authorized / effective fsn1, the
> badge cleared). **The in-app restart-button CLICK is not live-proven
> here** — the dev seat isn't launchd-managed, so the affordance is
> verified visible-and-honestly-disabled only; the packaged-app button
> leg lands at 6.5 beside the Linux pass (named, per the
> honest-descope convention).

*What lands where:* `app/src-tauri/Cargo.toml` — `toml_edit` (the
flagged dep, app core only); `app/src-tauri/src/fleet.rs` (or a
sibling `mesh_config.rs`, executor's call) — `fleet_selection_status` /
`fleet_selection_set` commands: read = parse `[mesh].relay_selection`
from the resolved state dir's `config.toml` (absent key ⇒
all-authorized, surfaced explicitly); write = a key-scoped
`toml_edit` edit (set the array / remove the key to restore the
default), preserving comments, layout, and every other key;
`app/src-tauri/src/{launchd,systemd}.rs` — verify the restart
affordance covers this flow on BOTH platforms (Linux: the existing
`systemctl --user restart` path; macOS: `launchd.rs` is
refresh-no-op today — add a small app-side restart command,
`launchctl kickstart -k`-shaped, if none exists; executor verifies
first); `FleetPane.svelte` — the editor UI in the Relays section. NO
daemon change, NO new wire surface.

*Resolved shapes:*

- **The editor**: a checkbox row per AUTHORIZED relay (from the 6.1
  read — the editor can only ever narrow; the ceiling is the list);
  an explicit "All authorized (default)" state that maps to
  key-ABSENT (never an enumerated-all array — the transparency
  default must survive future ceremonies); selection names present in
  config but absent from the ceiling render as warnings (mirroring
  the daemon's WARN-and-skip), with one-click removal.
- **Write safety rails**: refuse to write when the file fails to
  parse (surface the error; never clobber); write ONLY the
  `relay_selection` key under `[mesh]`; a missing `[mesh]` table is
  the mesh-off case — the editor is not rendered (the pane's empty
  state governs).

  **Update (2026-12-29, #1172):** `proxd join` now writes a settings file of
  its own, `join.toml`, which stands under `config.toml` and turns the mesh on
  as a `[mesh]` table does. On a machine that has `join.toml` and no `[mesh]`
  table, the pane is shown, and its relay section says that relays can't be
  chosen there until a person adds the table (owed release-readiness/t13/97).
- **Restart honesty**: the editor states "applies at daemon restart"
  in place (reserved slot); after a write, the Relays section renders
  the configured-vs-effective diff as a staged badge until a restart
  makes them converge; the restart affordance sits beside the badge.
  The A′ upgrade pointer (`future/0045`) lives in the code comment,
  not the UI.

*Test matrix:* unit tests on the edit helper — set/replace/remove
against fixture files (comments + unknown keys + multi-line arrays
preserved byte-for-byte outside the key; absent-table refusal;
malformed-file refusal); `fleet_selection_status` truth table
(absent/empty/partial/unknown-name); the live pass — edit → restart →
the 6.1 read shows the narrowed effective set (recorded; the capstone
re-proves it fleet-live).

*Milestone non-goals:* no live-reload (`future/0045`), no daemon
change, no editing any other key, no `relay_urls` surfacing beyond the
read-only bootstrap banner.

*Exit:* gate + app legs green; the edit-restart-observe loop proven on
at least one platform live (both by 6.5); the 6.3 staged annotation
applied at close (the app-block config-write recast).

**byzantion/6.4 — ceremony compose, ceiling-only (the m55 workflow
gets a surface).**

> **Status: CLOSED 2026-07-11** (one commit on the phase-long
> `feat/byzantion-phase-6`; the full gate + the app checks green
> (codegen drift clean, svelte-check + tsc, the desktop clippy/nextest
> legs); kinds 51, **the daemon diff is EMPTY**, no version bump; the
> 6.4 staged annotation applied to invariants.md in the same commit —
> verbatim, the as-built matches it). Landed as specced: `ceremony.rs`
> beside its 6.3 sibling, `ceremony_preview` +
> `compose_ceiling_request`, the FleetPane compose dialog, four
> committed parity fixtures. The executor calls + as-builts, recorded:
> **the member-NAME risk resolved MOOT** (the risk-entry verification,
> option (a) first): the advisory `NodeAddr` carries no name field —
> (a) is dead — but name == device_uuid in the phone's baseline (the
> spike's one `--device`/`--member` arg feeds both cert and request;
> every signed m55 request carries mac/odin/frigg/agora/pub verbatim),
> so the composer emits `name = device_uuid` from a FRESH tag-98 read
> at compose time — no operator-entered names, no client-side
> persistence, option (b) never needed; the phone diff stays the gate.
> **Parity is BYTE-IDENTICAL** (the call the spec left open, recorded
> in the tests): both composers serialize `serde_json::to_vec_pretty`;
> the app emits via structs whose field DECLARATION order pins the
> spike's BTreeMap-alphabetical key order (feature-unification-proof —
> a `preserve_order` flip reorders a `Value`, never a struct); the
> fixtures are the spike composer's exact bytes, regenerated by
> `spikes/iroh-mesh/examples/gen_ceremony_fixtures.rs` (the one
> bridge; the app never imports spike code). **The save dialog runs
> from the Rust core** (`DialogExt` save-file inside
> `compose_ceiling_request` — a deliberate deviation from the panes'
> JS-side `open()` pickers: compose→emit stays one atomic surface and
> the app grows no generic write-a-file command); `dialog:default`
> already grants `allow-save` — NO permission growth. **Validation
> mirrors mint verbatim but COLLECTS** (`relay_url_canonical` kept
> textually in lockstep; uniqueness by `url::Url` parsed equality —
> the invariants' "NORMALIZED URLs" and this section's "parsed URLs"
> are the same rule; mint refuses first, a preview wants them all);
> a RELATIVE configured `root_pub_path` refuses the fingerprint
> (daemon-cwd-relative — unknowable from the app; absent → the
> daemon's default, absolute → verbatim). Live (macOS, the m24 seat,
> the epoch-11 fleet, headless): the booted seat installed epoch 11
> from fsn1; the tag-98 baseline projected through the composer's
> emission rules came out **byte-equal to
> `request-epoch11.json` modulo `ceremony_id`** — the EXACT artifact
> the phone signed for the live fleet (member order included); the
> seat's root-pub fingerprinted `9ed0 16be c53d f028` = the phone's
> stored root (the 65-byte SEC1 file, the runbook recipe). **The
> in-dialog click-through (seeded editor → save-file gesture →
> rendered fingerprint) is not operator-passed here** — named per the
> honest-descope convention; the m65 compose arm (epoch 12, the paper
> region) is the phase's standing re-proof of exactly that flow.

> **Amended (release-readiness, 2026-11-17, #862):** the app no longer
> keeps a textual copy of mint's relay rules. Its validation calls mint's
> own relay set rule (`proxenos_mesh_cert::relay_set_input_errors`) and
> shows every refusal, each named by its position; see the phase-5
> rider's amendment. "Mirrors mint" above now holds by construction.

> **Amended (phone-ux, 2026-12-29, rr-operator-3272):** the third
> composer exists: LLM Root prepares its own renewals, and the request for
> a machine that is added on the phone. It shares no crate
> and no fixtures with the other two, because its request never leaves
> the phone. "No shared crate until a third composer exists" below is no
> longer a plan for one.

> **Amended (phone-ux, 2026-12-30, rr-operator-3544):** LLM Root also
> prepares the request for the managed relay that its build names. It
> adds that relay and the relay's coordinator to the list.

*What lands where:* `app/src-tauri/src/ceremony.rs` — the composer
(pure v3 JSON emission + mint-rule validation) + a
`compose_ceiling_request` command; fixture-parity tests against
`spikes/iroh-mesh/src/ceremony.rs` output (shared JSON fixtures
committed beside the app core's tests; the spike stays the reference
implementation — no spike import, no shared crate until a third
composer exists); `FleetPane.svelte` — the compose flow (a dialog,
out-of-flow per no-CLS): relay-set editor seeded from the current
ceiling → validation → the diff-from-current rendered as relay rows →
the root fingerprint → save. Save/hand-off rides the existing
`tauri-plugin-dialog` (save-file) — AirDrop stays the operator's
gesture from Finder/Files, exactly as the m55 runbook records. NO
phone change, NO daemon change.

*Resolved shapes:*

- **The baseline**: members verbatim from the 6.1 read (name handling
  per the risk entry — the composer must emit the SAME names the
  phone's baseline holds, or the phone diff renders member churn and
  the operator aborts; the phone remains the gate); relays seeded
  from the authorized set. Only the relay list is editable
  (add/remove/edit `{name, url, region?}`).
- **Validation mirrors mint** (the phase-5 canonical-form rider):
  parseable https URL, non-empty host, no trailing dot, no
  userinfo/query/fragment, non-empty unique names, unique parsed
  URLs. An EMPTY relay set requires an explicit "compose LAN-only"
  confirmation — the composer-side XOR discipline mirrored (an
  accidental empty ceiling must be impossible to emit silently).
- **The verify affordance**: the app computes and renders the seat's
  root fingerprint (SHA-256 of `root_pub_path` bytes, first 8 bytes
  as four hex groups — the `RootQR` recipe) so the operator performs
  the m55 mandatory phone-fingerprint comparison without a terminal.
  The replay digest is NOT rendered (phone-internal by design).
- **`ceremony_id`**: fresh UUID per compose (matching the spike;
  executor verifies the spike's exact field shape when pinning the
  parity fixtures).

*Test matrix:* fixture parity — for a table of inputs (fsn1-only;
fsn1+second-region; LAN-only-confirmed; region-tag change), the app
composer's JSON is byte-identical (or key-order-canonicalized
identical, whichever the parity fixture pins — executor's call,
recorded in the test) to the spike composer's; validation refusal
arms (trailing-dot, userinfo, dup name, dup parsed-URL,
empty-without-confirm); the diff-row projection table. The live
sign-and-distribute is deliberately 6.5's.

*Milestone non-goals:* no member churn, no signing/custody, no QR
scanning, no phone work, no distribution wiring (the snapshot
distributes over the existing channels).

*Exit:* gate + app legs green; parity fixtures committed; the 6.4
staged annotation applied at close (the ceremony-block second-composer
sentence).

**byzantion/6.5 — the m65 capstone: the operator drives the fleet from
the app (recorded-live; the close IS the phase close at `0.18.0`).**

> **Status: CLOSED 2026-07-12** (the closing commit IS the phase close:
> `0.18.0` + the CLAUDE.md citations in the same commit, after
> `cargo clean`; kinds STAY 51). `results/M6.5.jsonl` **PASS on all 10
> gating criteria, ZERO deferrals** — the Linux twin RAN (no descope;
> the platform-milestone convention held). The recorded run,
> 2026-07-11/12 (operator-in-the-loop; ~2 h wall): both app seats ran
> the REAL restart-affordance shape — launchd `systems.proxenos.daemon`
> (mac) / `proxd.service` user unit (odin), each over an OS-default
> state-dir SYMLINK onto the standing m24 seat state (the
> `restartOffered = launchAgent.running && default_state_dir` gate,
> satisfied honestly, no app change) — booting a deployment-authored
> epoch-11 boot file. Arms as-run: pane-live cross-checked wire-vs-pane
> on both platforms; the offline demo under TUNED keepalive (2 s/2/4,
> named; stated bound 10.5 s) recorded `degraded`→`gone`/
> `keepalive_timeout` at **10.1 s** with advancing last-transition,
> and the clean stop `peer_closed(code=0)` at **2.0 s**; the path arm
> (frigg UDP-blocked dual-stack) rendered **"relay (fsn1)" beside
> odin's "direct"**, matching the seat's own `path_report`; the
> selection arm round-tripped the explicit `[]` opt-out through the
> app's editor AND ITS RESTART BUTTON on BOTH platforms (the 6.3 named
> leg DISCHARGED twice: `launchctl kickstart -k` and `systemctl --user
> restart` both behind one click; configs differ ONLY in
> `relay_selection` per stage, restored byte-identical; the opt-out
> honestly severed the relay path — on odin the pane showed the fleet
> unreachable until restore, the recorded 6.3 fallout); the compose arm
> DISCHARGED the 6.4 named leg in full — the epoch-12 ceiling ADD
> (the PAPER second region: hel1's name + URL reused as a pure ceiling
> statement, no box) composed in-dialog, saved via the real save-file
> gesture, Face-ID-signed, published via fsn1, pane-reflected on the
> next poll — and the operator TOOK the epoch-13 revert (same flow,
> one relay REMOVE row), both passes fingerprint-compared
> (`9ed016bec53df028` = the M1.5 SE root, `Production` everywhere);
> the read gate refused live (a same-session `pool_manage` self-revoke
> → tag-98 `permission_denied` — the runner's IPC probe, since owner
> caps re-mint per session); the zdr window read byte-identical
> (`mesh/` + `config.toml`, `state.db*` the recorded exclusion), zero
> in-window `mesh.*` rows, and the tag-98 schema equal to the reviewed
> fetcher-free pin. **Two run-surfaced app defects, fixed in the
> pre-close app commit** (the m24-findings precedent): (1) the pane's
> relay-NAME lookup matched URLs byte-exact, so the transport's
> normalized `relay_url` (trailing slash) missed the ceiling's signed
> raw string and the path column fell back to the URL host —
> canonicalized on both sides (`canonRelayUrl`); (2) the compose
> dialog's ceremony fields inherited the platform's auto-capitalize —
> macOS silently rewrote `hel1`→`Hel1` and the runner's request
> preflight REFUSED it (the gate working as designed; the operator
> re-saved) — `autocapitalize/autocorrect/spellcheck` now off on all
> three row fields. One operator near-miss, recorded not fixed: with
> both platforms' panes open, a selection save landed on the wrong
> machine's window (the two panes render identically); caught by the
> staged-stage capture reading an unchanged file, recovered by
> restoring the stray write before any restart. **End state: the fleet
> at epoch 13, fsn1-only ceiling, phone `last_signed = 13`; every seat
> boot file + fsn1's agora boot file refreshed to the epoch-13 export
> (cold-restart probe `fetch newer epoch=13 verified=true`); seats
> stopped; the dogfood daemon + default state dirs restored.**

> Sequencing within the run: land-everything precondition (6.1–6.4
> merged; gate green) → the macOS app arms (pane-live, offline,
> path, selection-edit) → the Linux app arms (the same, on odin —
> the named twin) → the compose arm (ONE phone pass: the epoch-12
> ceiling ceremony composed IN-APP, signed on the phone, distributed;
> a second pass reverting it is the operator's run-time call) → close.
> Fleet baseline: epoch 11, fsn1-only ceiling, phone `last_signed = 11`
> (the m55 end state); the compose arm signs epoch 12.

*What lands where:* the `m65` runner in the spike workspace (the
m44/m55 machinery reused; JSONL, runtime-computed pass,
deferred-never-masks-pass); `results/M6.5.jsonl`; the close
annotations; the close commit bumps `0.18.0` + the CLAUDE.md citations
in the same commit (after `cargo clean` — the version-bump rebuild
rule).

*Resolved shapes — falsifiable criteria (gating, runtime-computed;
policy + hardware named per run; `production_policy_named` on every
fleet-touching arm; `same_root_as_m15` — the standing fingerprint
recipe):*

- `pane_live_arm` — the macOS app's Fleet pane renders the real fleet:
  epoch 11, the durable membership, fsn1 in the ceiling, per-peer
  presence with paths; values cross-checked against the test-client
  `fleet status` read of the same seat.
- `offline_demo_arm` — a fleet peer is killed mid-view; the pane
  shows `degraded` then `gone` with reason `keepalive_timeout` and an
  advancing last-transition time, within (keepalive interval ×
  gone-misses) + one 2.5 s poll of the kill (the TUNED keepalive
  values named in the artifact — the demo promise is stated against
  them, not against wall-clock magic); a clean daemon stop on the
  peer renders the immediate `peer_closed` variant.
- `path_render_arm` — a UDP-blocked peer (the m14 `block-udp` recipe)
  renders path "relay (fsn1)" while a LAN peer renders "direct"; the
  values match the seat's own `path_report` telemetry.
- `selection_edit_arm` — from the app: selection narrowed to an
  explicit subset → the staged configured-vs-effective badge renders
  → the app's restart affordance recycles the daemon → the pane shows
  the narrowed effective set; then selection restored to the
  absent-key default the same way. Asserted: `config.toml` differs
  ONLY in the `relay_selection` key across the whole arm (byte-diff);
  the daemon's effective set matches the 6.1 read at each step.
- `compose_ceremony_arm` — an epoch-12 ceiling ceremony composed
  ENTIRELY in-app (default shape: authorize a second region entry as
  a paper authorization — a ceiling statement needs no provisioned
  box, m55 proved the live-dial half; the operator may amend to a
  real region at run time): the app-rendered fingerprint matches the
  phone (`9ed016bec53df028` — the standing root); the phone diff
  renders the change as RELAY rows with member rows untouched (the
  composed member names matched the phone baseline — the risk-entry
  gate); Face ID signs exactly epoch 12; the snapshot distributes
  over the existing channels; the pane reflects epoch 12 + the new
  ceiling on the next poll. If the operator amends to revert (epoch
  13, the same in-app flow), the arm records both.
- `linux_twin_arm` — `pane_live` + `selection_edit` repeated on the
  Linux app (odin; the AppImage or the dev build, stated) against the
  same fleet. Discrete and named (the platform-milestone convention);
  if deferred at run time, the close text records the honest descope
  and it becomes the next phase's hard gate.
- `read_gate_arm` — a session WITHOUT `PoolManage` gets
  `permission_denied` on tag 98 (the refusal arm, live).
- `zdr_footprint_arm` — the serving seat's state dir is byte-unchanged
  across a pane-watching window (reads retain nothing); the audit
  kind set stays 51 (citations unmoved); no fetcher-identifying field
  exists anywhere in the tag-98 response (schema-checked).

*Milestone non-goals:* no entitlement arm (phase-7); no member-churn
ceremony; no new relay infrastructure REQUIRED (the paper-region
default; a real region is an operator amendment); no Windows arm.

*Exit:* `results/M6.5.jsonl` PASS on every gating criterion; the
staged 6.5 close annotations applied verbatim; the close commit bumps
**`0.18.0`** + CLAUDE.md citations in the same commit (after
`cargo clean`); the byzantion README marks phase-6 closed; the
versioning row drops PLANNED; the `future/README` 0043 cell records
the §2 selection UX resolved (§5 → phase-7 stands); the phone-baseline
memory note updates (epoch 12 or 13 per the run).

## The m65 runbook (byzantion/6.5 prerequisites)

1. Fleet baseline: the m55 end state — epoch 11, the durable five
   members, fsn1-only ceiling, phone `last_signed = 11`. The compose
   arm signs epoch 12 (and 13 if the operator amends to revert).
2. The offline arm needs TUNED keepalive values on the observing seat
   (`keepalive_interval_secs` + miss counts — the existing knobs; name
   the values in the artifact). Tune for the demo, restore after; the
   arm's latency claim is stated against the tuned bounds.
3. The path arm reuses the m14 `block-udp` dual-stack recipe on one
   peer (frigg-shaped) to force the fsn1-homed path.
4. The Linux twin runs on odin (the standing GUI recipe:
   `WEBKIT_DISABLE_DMABUF_RENDERER=1` on NVIDIA/Wayland; AppImage or
   dev build, stated in the artifact).
5. The compose arm's phone pass follows the standing seven-step
   runbook with ONE substitution: step-1 composition happens in the
   app (6.4), not `mesh-root compose-request`; the fingerprint
   comparison stays MANDATORY (the app renders the seat-side value).
   AirDrop of the saved request JSON is the operator's gesture, as
   recorded.
6. Post-run: refresh fsn1's boot file to the final epoch; update the
   relay-infra + phone-baseline memory notes.

## Staged annotations (applied at the named close, verbatim; nothing lands before the code/run it describes)

*At byzantion/6.1 close — invariants.md, the mesh block ADDs:*

> **The mesh-status read (byzantion/6.1, ADR 0021).** `query_mesh_status`
> (IPC tag 98, `PoolManage`-gated — the tag-97 twin; the `PoolObserve`
> split stays the recorded org-tier trigger) surfaces the seat's OWN
> mesh state out of the supervisor loop via the `Event`-reply idiom:
> per-peer presence (state + `GoneReason` string + last-transition
> timestamp + RTT + last path kind/relay — RAM-only advisory retention,
> observation-based, never authorization inputs, reset at restart), the
> installed epoch + membership, the relay ceiling + `relay_selection` +
> the effective set + bootstrap/staged posture, and the coordinator
> SERVING flag. It never dials, never mints, and adds NO audit kinds.
> **It exposes nothing about served coordinator traffic** — no fetcher
> roster, no fetch counts (the ADR 0020 ZDR posture; the org-era
> durable-evidence trigger recorded there governs any revisit). A
> mesh-off daemon answers `enabled = false`, never an error.

*At byzantion/6.2 close — invariants.md, the "Control-plane app +
distribution" block ADDs:*

> **The Fleet pane (byzantion/6.2) is an ordinary read surface.** It
> rides the owner session's existing `pool_manage` over tags 97/98 (no
> new authority — Principle 17 verbatim), polls on a fast fixed cadence
> (client-side; no daemon push channel exists), and is ALWAYS in the
> nav — a daemon without `[mesh]` renders the friendly empty state
> (runtime nav insertion is rejected under no-CLS). Its DTOs are
> codegen'd like every other command's.

*At byzantion/6.3 close — invariants.md, the same block's config.toml
paragraph gains (after the "App UI preferences stay client-side"
sentence):*

> The app's config-file write surface is KEY-SCOPED and enumerated:
> `http_listen` (v1.0/8.6) and `[mesh].relay_selection`
> (byzantion/6.3, ADR 0021 — format-preserving via `toml_edit`, app
> core only; refuses a malformed file; never touches another key).
> Both are launch-defaults semantics — "applies at daemon restart" is
> stated in the UI, and the daemon gains no write RPC and no config
> re-read (`future/0045` records the live-reload upgrade + its
> triggers).

*(2026-12-24, rr-operator-http-key-1: the app also writes `http_listen_require_key`.)*

*At byzantion/6.4 close — invariants.md, the ceremony-request block
gains:*

> The app carries a SECOND composer (byzantion/6.4, ceiling-only over
> the unchanged membership): it emits the same v3 schema under the same
> mint-mirror validation and the same explicit-LAN-only discipline;
> `spikes/iroh-mesh` remains the reference implementation and composer
> parity is fixture-pinned in the app core's tests. The phone's diff +
> replay ledger remain the gate; the app never signs and holds no key
> custody.

*At byzantion/6.5 close (= the phase close):* CLAUDE.md — the phase-6
status entry (SHORT closed form) + `workspace version **0.18.0**`
citation in the same commit as the bump (kinds citation UNCHANGED at
51) + the checklist one-liners for the four invariants above; this
PRD's Status → CLOSED with the close text in the 6.5 milestone
section; the byzantion README marks phase-6 closed;
`docs/versioning.md` — the `0.18.0` row drops PLANNED;
`docs/future/README.md` — the 0043 cell records the §2 selection UX
resolved at byzantion/phase-6 (§5 entitlement → phase-7 stands);
invariants.md ADDs the graduation line:

> **The fleet UI is recorded-live as of byzantion/6.5**
> (`results/M6.5.jsonl`): the operator drove the real fleet from the
> control-plane app on macOS AND Linux — live offline detection with
> reasons and timestamps, per-peer path attribution, a relay-selection
> change applied through the config file + restart with the staged
> state rendered honestly, and a ceiling ceremony composed in-app and
> signed on the phone as a real epoch advance — with the audit kind
> set untouched at 51 and the daemon's only growth one read RPC.

## Testing strategy

- **Hermetic (the default gate — stays iroh-free):** the tag-98
  dispatch gating + mesh-off arms and the report-projection units
  (6.1); the DTO projection + codegen drift check, `svelte-check`
  (6.2, the CI `app` job); the toml-edit helper fixture suite + the
  selection-status truth table (6.3); the composer parity fixtures +
  validation refusal arms (6.4).
- **The CI mesh lane (grows):** the 6.1 two-daemon read arms (presence
  transitions with timestamps under tuned keepalive; ceiling/epoch
  field fidelity; the serving flag; the test-client `fleet status`
  rendering).
- **Recorded-live:** m65 (JSONL, runtime-computed pass,
  deferred-never-masks-pass; policy + hardware named; every claim
  naming its enforcing component — the criterion list in 6.5; the
  Linux twin discrete and named).
- Property tests follow the standing convention where a non-trivial
  invariant appears (`*_proptest.rs` + sibling `*_table.rs`); the
  likely candidate is the toml-edit helper (arbitrary
  config-preservation outside the key).

## Acceptance criteria

1. Tag 98 exists and is the phase's ONLY wire addition: `PoolManage`-
   gated, RAM-only, never dials/mints; mesh-off answers
   `enabled = false`; per-peer health + reason + last-transition +
   path; ceiling/selection/effective + bootstrap/staged; the
   coordinator serving flag; NO fetcher-identifying field in the
   schema. (6.1; evidence: the dispatch + projection suites + the
   mesh lane.)
2. The Fleet pane renders the live fleet on macOS AND Linux on the
   fast poll, with the mesh-off/daemon-down empty states, runes-only,
   no-CLS, and clean codegen. (6.2 + 6.5 `pane_live_arm` +
   `linux_twin_arm`.)
3. The offline demo holds live: a killed peer renders `degraded` →
   `gone` with reason + timestamp within the tuned keepalive bounds +
   one poll; a clean stop renders `peer_closed` immediately. (6.5
   `offline_demo_arm`.)
4. The selection editor writes ONLY `[mesh].relay_selection`,
   format-preserving, refusing malformed files; absent-key =
   all-authorized is first-class; the staged configured-vs-effective
   state renders until the app-offered restart applies it; the daemon
   gains no write surface. (6.3 + 6.5 `selection_edit_arm`; evidence:
   the byte-diff assertion.)
5. An in-app-composed ceiling ceremony is signed on the phone as a
   real epoch advance and the pane reflects it — with the app-rendered
   root fingerprint matching the phone and the phone diff rendering
   relay rows only. (6.4 + 6.5 `compose_ceremony_arm`.)
6. Composer parity is fixture-pinned against the spike reference, and
   every mint validation rule refuses composer-side (incl. the
   explicit-LAN-only confirmation). (6.4; evidence: the parity +
   refusal suites.)
7. Audit kinds STAY 51 with citations unmoved; NO new grants, ALPNs,
   a2a ops, coord frames, MeshEvent names, proto field changes to
   existing messages, or migrations; the host listener, egress proxy,
   endpoint, envelope, and snapshot formats are byte-untouched.
   (Evidence: the diffs + standing freeze tests.)
8. The ZDR posture holds through the new surfaces: no served-traffic
   observability anywhere; the serving seat's state dir byte-unchanged
   under pane use. (6.1 + 6.5 `zdr_footprint_arm`.)
9. `results/M6.5.jsonl` PASS on every gating criterion under
   `Production` + the SE root for every fleet-touching arm; tag-98
   refusal proven live (`read_gate_arm`); any Linux deferral is an
   honest descope named in the close text and the next phase's hard
   gate. (6.5.)
10. The gate stays green throughout; NO version bump before close; the
    close bumps to **`0.18.0`** with the CLAUDE.md citation in the
    same commit (after `cargo clean`); `toml_edit` is the phase's only
    dep addition, app core only.

## Risks and open questions

- **The member-NAME gap is real (verified at kickoff):** `CertPayload`
  carries no member name — the installed snapshot gives 6.4
  `device_uuid`/`endpoint_id`/`capability_pubkey` but NOT the
  ceremony names the v3 schema requires, and a name mismatch against
  the phone's baseline renders as member churn (the operator would
  abort). Resolution order for the executor, recorded: (a) verify
  whether the advisory directory's self-published entries carry the
  seat node-name — if yes, pre-fill from membership ∩ directory
  (advisory pre-fill, operator-confirmable); (b) else
  operator-entered names persisted client-side (five seats — cheap),
  cross-checked by the phone diff as the gate either way. NOT a cert
  format change (a v3 format bump for a display name is out of all
  proportion; if a durable name home is ever wanted, that is an ADR
  event).
- **The macOS restart affordance may not exist** (`launchd.rs` is
  refresh-no-op by design — the atomic bundle swap). 6.3 verifies
  first and adds a small app-side restart command if needed
  (launchctl-kickstart-shaped, app-side only). Small, but on the
  critical path of the selection arm.
  *(Note, 2026-12-25: `launchd.rs` has a refresh since #1090.)*
- **`toml_edit` is a new dep** (flagged rider). Mitigation: app core
  only, never the daemon; the hand-rolled fallback is recorded; the
  dep decision is re-checked at 6.3 implementation against the
  then-current tree.
- **The offline demo's latency promise is keyed to keepalive tuning**
  — the pane can never beat the daemon's detection floor. Mitigation:
  the arm states its claim against the TUNED values named in the
  artifact; the runbook restores defaults after.
- **The paper-region ceremony consumes real epochs (12, maybe 13)**
  and advances the phone baseline. Accepted — epochs are cheap and
  the monotonic guard is per-request; the runbook + memory notes
  record the end state (the m55 precedent).
- **Row churn vs no-CLS**: peers appear/disappear as membership and
  presence change. Mitigation: the PoolsPane table discipline
  (stable keying by `device_uuid`, reserved slots for transient
  banners); reviewed at the 6.2 pane review (the design-notes
  tripwire applies).
- **App-side testing has no UI e2e harness** — the pane's live
  behavior is proven by the m65 arms, not CI. Accepted (the standing
  app posture: codegen drift + svelte-check + core-unit tests in CI;
  live proof at capstones).
- **Scope-creep tripwire:** any pull toward entitlement, member-churn
  compose, live-reload, push channels, topology graphs, rosters, or a
  `PoolObserve` split is recorded-trigger material — STOP and defer
  (the non-goals name every trigger).
- **Open (deliberately deferred, recorded):** the A′ grant + audit
  shape (decided at `future/0045` with its ADR); the `PoolObserve`
  split (org tier); a durable member-name home (ADR event, if ever).

## What this phase does NOT cover

Relay entitlement + billing (byzantion/phase-7 — `future/0043` §5);
member-churn ceremony compose (the spike CLI stands; trigger recorded);
the A′ live-reload write path (`future/0045` — the recorded upgrade,
with the operator's "unless something more elegant emerges" rider);
served-traffic observability of any kind (ADR 0020's org-era trigger
governs); `PoolObserve` (the org-tier read-only role); fleet topology
visualization and daemon push channels (one shared trigger: a
real-time topology need); third-party model surfacing (`future/0041`
item 3 — re-deferred at this kickoff to the Android app / the first
mesh-client phone app); phone-app changes of any kind; a
mesh-enablement wizard (config-file enablement stands); Windows
(seat: `future/0036`; app: standing non-goal); multi-region agora
identity, agora packaging, and every other phase-5 deferral (their
triggers unchanged).
