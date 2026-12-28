# PRD: byzantion/phase-5 — Fleet discovery & the embedded coordinator (the signed relay ceiling + coordinator serving in proxd)

> **Status: CLOSED 2026-07-10 (`0.17.0`)** — all five milestones landed on
> `feat/byzantion-phase-5`; the m55 capstone `results/M5.5.jsonl` PASS on all
> 12 gating criteria (close text in the 5.5 section below). Spec ratified in
> the phase-planning session — operator sign-off on all eleven forks,
> 2026-07-07 — the resolved-decisions ledger
> below; five milestones, the executable-spec pattern (each milestone
> section IS the spec the implementation session executes; the `5d90608` /
> phase-4 precedent). Two ADRs ride this PRD and were ratified with it:
> [ADR 0019](../../decisions/0019-mesh-cert-format-v2-relay-set-and-domain-separation.md)
> (mesh-cert format v2 — the authorized relay set + signature domain
> separation; `future/0042` discharged whole) and
> [ADR 0020](../../decisions/0020-embedded-coordinator-serving-in-proxd.md)
> (the coordinator SERVING half in proxd — the `future/0043` §7 plan of
> record executed; the ZDR guard examined FIRST and passed).
> **Planned in parallel with byzantion/phase-4's implementation:** this PRD
> is specced against phase-4's RATIFIED END STATE (kinds 51,
> `proxenos/inference/1` bound, the fleet view, the 4.2 supervisor
> presence/RTT surfaces, `ConnKind::{Presence, A2a, Inference}`) — cited as
> assumed-landed; if phase-4 descopes anything named here, reconcile at the
> first phase-5 implementation session. Implementation lands rebased on the
> post-4.4 tree.
> **Read first (verify against the tree — don't trust this PRD's summaries):**
> `future/0043` (ALL sections — the operator-stated plan of record this
> phase executes; §5 stays phase-7, §6's LAN-only posture is partially
> realized here), `future/0042` (the domain-separation pairing rule this
> phase discharges), the phase-4 PRD's ledger entry 1 + non-goals (the
> re-placement that created this phase),
> [ADR 0010](../../decisions/0010-coordinator-open-closed.md) (the
> zero-knowledge licensing line — the ceiling verify + seat-side selection
> stay AGPL), [ADR 0012](../../decisions/0012-zero-knowledge-boundary.md)
> (the data inventory + the authorization-vs-policy split §2 applies),
> [ADR 0015](../../decisions/0015-mesh-transport-iroh.md) /
> [ADR 0016](../../decisions/0016-cert-format-multi-authority-reservations.md)
> (the frozen seven-item checklist this phase's v2 SUCCEEDS — the freeze
> discipline continues at v2), `invariants.md` "Mesh coordinator & device
> identity" (the base-coordinator rules, the directory rules, "push never
> the only path", the ceremony-v2 block, the inbound-coord prohibition this
> phase retires deliberately), the byzantion/phase-2 PRD's agora
> data-inventory section (the ZDR posture the §7 guard preserves),
> `crates/proxenos-agora` (the serving half this phase lifts; the RELAY half
> that never moves), `crates/proxenos-mesh` (`supervisor.rs` `register()` —
> the routing that grows; `coord.rs` — the frame types + the tripwire doc;
> `coordinator.rs` — the client source), `crates/proxenos-mesh-cert` (+
> `tests/vectors/` — the frozen v1 bytes that become refusal fixtures),
> `ios/ProxenosRoot` + `ios/mesh-cert-ffi` (the ceremony/replay machinery
> v3 extends).
> **Sequencing:** byzantion/5.1 → 5.2 → 5.3 are the serialized trunk (5.2
> signs what 5.1 defines; 5.3 enforces what 5.2 can mint); 5.4 (the
> embedded coordinator) is format-independent and may proceed in parallel
> any time after the phase opens; 5.5 is the capstone (depends on all) and
> its close IS the phase close.
> **Version:** NO bump during the phase (bump-at-close only). Close version:
> **`0.17.0`** — the next `0.x` minor (`docs/versioning.md`; the row is
> pre-written marked PLANNED; the close drops the marker). Audit kinds
> **STAY 51** — this phase adds ZERO kinds, deliberately (ledger entry 7's
> ZDR posture); the `docs_cite_current_*` citations do not move.

## Phase summary

byzantion/phase-4 made the fleet one inference surface — but the fleet's
own *infrastructure knowledge* is still hand-carried: a seat uses a relay or
feeds a coordinator only if its `[mesh]` file config says so
(`relay_urls`, `[[mesh.coordinators]]`), so adding a relay region means
edit-N-files-and-restart — rejected outright by the operator's transparency
requirement (`future/0043` §1, normative for this design). And the
authorization question underneath is real: relays never see payload (E2E
QUIC/TLS 1.3), but they DO see the ADR 0012 §2 conceded metadata envelope —
*whose infrastructure may observe that* is a genuine authorization
decision, currently expressed nowhere. Meanwhile the coordinator serving
half runs only in the standalone `proxenos-agora` persona, so a LAN-only
customer needs an extra deployable for membership distribution — and the
operator has already ratified the fix ("yes, for the coordinator half";
0043 §7, 2026-07-06).

This phase closes all of it, in two arcs:

1. **The signed relay ceiling** (0043 §2/§4, ADR 0019): the membership
   snapshot grows a phone-signed **authorized-relay set** — mesh-cert
   format v2, the ONE format bump, with `future/0042`'s signature domain
   separation riding the same bump for all three root-signed types.
   Changing the ceiling is a ceremony action (request schema v3); per-seat
   *selection* beneath it is mutable policy (`relay_selection`, absent =
   all-authorized — the default IS the transparency property). Static
   relay/coordinator config demotes to **bootstrap + manual override**;
   everything past the first connection is learned live (iroh's
   `insert_relay`/`remove_relay` make within-posture changes zero-restart).
   Relay entries are authorization + service metadata, **never mesh
   peers**. The empty set is the LAN-only posture, coherently.
2. **The embedded coordinator** (0043 §7, ADR 0020): the coordinator
   SERVING half (verify-on-ingest, serve-latest, push, directory —
   RAM-only) lifts into `proxenos-mesh` and proxd serves
   `proxenos/coord/1` behind `serve_coordinator = false` — the deliberate
   `register()` routing growth the phase-2 tripwire reserved, executed
   with its ADR. The **ZDR-inside-a-persistent-daemon guard was designed
   FIRST and passed**: the serving half lives in a crate that structurally
   cannot name `Store` or `AuditLog`, served traffic is never audited (a
   per-fetch entry in the durable hash chain would itself RETAIN the
   conceded metadata envelope), and the whole phase adds zero audit kinds.
   The RELAY half (iroh-relay embed, ACME, public 80/443) does NOT enter
   proxd — the minimal-blast-radius posture is kept deliberately; the
   standalone agora binary stays the infrastructure persona, its
   coordinator-only mode formalized (0043 §6 item 1).

The capstone records it live on the graduated fleet under `Production` and
the SE root: a second relay region added — and then de-authorized — with
**zero seat config edits and zero restarts**, the ceiling stripping an
unauthorized relay hint, a v1 artifact refused by name, and a proxd-embedded
coordinator distributing an epoch to a peer with the standing relay's agora
out of the loop.

## Goals

1. **Mesh-cert format v2** (byzantion/5.1): `SnapshotPayload` grows the
   authorized-relay set (`RelayEntry`, tag 6 — name/url/roles/region;
   relays-only, never peers); all three root-signed types gain per-type
   domain-separation labels (`future/0042` discharged whole); verifiers are
   strict v2-only (v1 refused loudly by name — the committed v1 vectors
   become executable refusal fixtures); epoch monotonicity, the install
   gates, and the coord protocol are UNTOUCHED (the snapshot stays opaque
   bytes on the wire).
2. **Ceremony request v3** (byzantion/5.2): the phone displays and signs
   relay changes as first-class diff rows; `relays` is REQUIRED (may be
   empty — LAN-only is explicit, never an omission accident); Proxenos
   Root accepts v3 ONLY; the custody-closed FFI moves to signing-bytes
   entry points carrying the relay set; the replay ledger is unchanged (no
   second baseline).
3. **The ceiling enforced seat-side, selection beneath it**
   (byzantion/5.3): effective relays = authorized ∩ selected at the bind;
   peer-advertised relay hints outside the ceiling are STRIPPED at dial
   time (the advisory directory can never route metadata through
   unauthorized infrastructure); config `relay_urls` demotes to the
   epoch-0 bootstrap window; within-posture relay changes apply LIVE
   (`insert_relay`/`remove_relay`); the every-tick sweep tears down
   connections transiting a de-authorized relay.
4. **The embedded coordinator** (byzantion/5.4, rides ADR 0020): ONE
   state, ONE gate — `CoordServerState` is a projection over the
   supervisor's own installed set + retained snapshot bytes;
   `ConnKind::Coord` joins the `register()` match; `proxenos/coord/1` is
   offered IFF `serve_coordinator` (fail-closed); inbound `Publish` feeds
   the seat's own install gate + immediate sweep; the directory service
   string `coord` is self-published and CONSUMED (derived coordinator
   polling — static `[[mesh.coordinators]]` demotes to bootstrap +
   override); agora's test matrix stays green over the ONE shared protocol
   implementation; coordinator-only agora mode is formalized.
5. **Recorded-live proof (m55)**: the v2 rollout (mint-first, per-seat
   atomic flip) and the transparency/ceiling/refusal/embedded-coordinator
   arms on the real fleet under `Production` + the SE root, every claim
   naming its enforcing component.

## Non-goals (each with its recorded trigger)

- **Multi-region agora IDENTITY (`future/0043` §3)** — explicitly
  re-deferred, decided-inside-this-design as 0043 instructs: the relay-set
  shape does not foreclose it (the reserved `coord` role bit; per-instance
  member certs with ceremony-scoped revocation remain available — the
  property that cut hetz). A relay-only second box does NOT trip it (pure
  relays have no mesh identity; the m55 hel1 box is exactly this). Trigger:
  a real second AGORA region.
- **Relay entitlement (`future/0043` §5)** — byzantion/phase-7, unchanged:
  the voucher design is relay-side and never reads the snapshot; no
  operator/billing fields are minted into `RelayEntry` (a future *advisory*
  field is an additive append on v2; any authorization-semantic field is a
  version bump).
- **The relay-selection app UX** — byzantion/phase-6 (the fleet UI): this
  phase ships the enforcement mechanism + the `relay_selection` config key
  only. Trigger: phase-6 opens.
- **Standalone agora packaging (OCI image; 0043 §6 item 2)** — deferred
  (ledger entry 9): agora is an ordinary network service and packaging is
  an infra convenience, not load-bearing for this phase's story. Trigger:
  the first agora deployment outside the operator's own boxes.
- **Dial topology / directory pagination** — full mesh stands; the
  phase-4 re-pointer ("fleet-scale topology work, byzantion/phase-5+")
  does NOT fire this phase — five seats + derived coordinator polling
  need no pagination. Trigger: fleet-scale pain (unchanged).
- **An external revocation-list producer** — the `RevocationList` type
  gains its domain label at 5.1 but still has no producer (omission from
  the snapshot still expresses retirement). Trigger unchanged.
- **A DNS/transparent-proxy relay-discovery channel** — discovery is the
  signed snapshot + the advisory directory, full stop; no new network
  machinery. Trigger: none foreseen (recorded to keep the surface closed).
- **The envelope format** — `CapabilityEnvelope` is UNTOUCHED
  (`ENVELOPE_FORMAT_VERSION` stays 1): it is already domain-separated
  (the in-repo precedent the 5.1 labels follow) and carries no relay
  semantics. Any appearance of needing an envelope change is an ADR event,
  not a phase detail.
- **Any further format change beyond ADR 0019's v2.** The v2 formats are
  byte-stable from the 5.1 vectors onward — the byzantion/1.2 freeze
  discipline continues at v2 verbatim (append-only tags, reject-unknown,
  new trust semantics = v3 + a new ADR).

## The resolved decisions ledger (operator sign-off 2026-07-07)

Eleven forks were resolved in the planning session (run in parallel with
phase-4's implementation; the five phase-4 contact surfaces were checked
and named — all clean, with the format bump raised here BY DESIGN as its
own ratification rather than a mid-phase-4 stop). Recorded with rationale
so the implementation sessions never re-derive them.

**1 — Format shape: the relay set rides the SNAPSHOT (`future/0043` §4
option (a)); `SNAPSHOT_FORMAT_VERSION` 1 → 2.** The snapshot's
one-signature atomicity is precisely the property the relay ceiling wants:
membership and the ceiling can never skew under an untrusted cache (the
freeze checklist's item ⑤ generalized). Option (a) reuses epoch
monotonicity (no second replay ledger, no second phone baseline), the
coord protocol (opaque bytes — ZERO wire change), the ONE install gate at
every consumer, and the whole distribution stack. Alternatives recorded:
a SECOND phone-signed artifact type (rejected — its own
replay/monotonicity ledger, baseline field, FFI pair, and distribution
channel, and it re-opens exactly the membership/ceiling skew item ⑤
closes); role/service-tagged member certs (rejected — violates 0043 §2's
own constraint verbatim: "relay entries are authorization + service
metadata, never mesh peers"; a pure relay would need a minted identity
entering `AuthorizedSet.ids` as an admissible peer).

**2 — The `future/0042` rider lands WHOLE: cert `FORMAT_VERSION` 1 → 2 in
the same ADR; all three root-signed types get per-type labels.** Every
ceremony re-mints ALL member certs (the `CeremonyEngine` loop), so the
cert bump is free at the first v2 ceremony; a snapshot-only prefix would
leave the cert's separation emergent for another format generation and
buy a second ADR + vector-churn event later for zero savings now. The
labels follow the envelope precedent (per-type, per-version,
NUL-terminated, append-only-versioned constants — a v3 gets NEW consts,
never an edit): `proxenos-device-cert-v2\0`,
`proxenos-membership-snapshot-v2\0`, `proxenos-revocation-list-v2\0`.
Signed message = `LABEL || payload_bytes`; the wire containers
(`{payload, sig}`) are unchanged. `RevocationPayload` versions WITH the
snapshot (it has no version field and travels only inside the snapshot;
the label is its own — separation by construction, not by container).

**3 — Verifiers are STRICT v2-only; the rollout is MINT-FIRST, then a
per-seat atomic flip.** No dual-accept release: v2-only verifiers fail
closed on v1 (`Unsupported…FormatVersion`, installed set kept), which is
downgrade-resistant by construction — a signing-prefix hardening that
still accepted unprefixed artifacts would be theater. The rollout
ordering consequence, recorded loudly because it INVERTS the phase-4
binary-before-config instinct: deploying strict-v2 binaries fleet-wide
FIRST would have every upgraded seat refuse its still-v1 `snapshot_path`
file at restart and boot deny-all. The correct order: land code → update
the phone → the ceremony mints the first v2 snapshot → per box, ONE
atomic action (v2 binary + the new snapshot file + restart), in ANY fleet
order — no outage window, because admission interop depends on membership
CONTENT (EndpointIds), which is identical across the version boundary;
mixed v1/v2 seats keep meshing throughout. Laggards refuse v2 coordinator
pushes loudly (`snapshot_rejected` every poll — visible, bounded by the
cert validity window). The committed v1 golden vectors are RETAINED as
executable refusal fixtures in the default gate.

**4 — `RelayEntry` is minimal-frozen: `{name, url, roles, region}`;
roles are closed bitflags; the signed set is RELAYS-ONLY.**
`name` is the stable human handle (the diff/display/selection key; URLs
may rotate under a name by ceremony); `url` is the enforcement key —
signed as the exact string, compared seat-side as PARSED `RelayUrl`
equality, never raw strings (the canonical-form rider below); `roles` is
a `u32` bitflag set (`RELAY_ROLE_RELAY = 1` — the only bit v2 mints; bit
2 documented-reserved for `coord`, a future const append, NOT a format
bump — the key-provenance token-growth idiom), per-bit ignore-unknown
because that is fail-closed for a GRANT (an old verifier that ignores a
new bit merely declines to use the new service; an entry with NO known
bit contributes nothing — the individually-invalid-cert drop idiom);
`region` is an advisory display/grouping tag, never enforcement.
**Coordinator endpoints are NOT entries**: coordinators are members
serving a self-authenticating artifact (root-signed, install-iff-greater,
consumers always re-verify — H9), so a rogue coordinator can serve only
valid snapshots or refusable garbage — there is no authorization decision
for a ceiling to bind; discovery is the directory `coord` service flag +
membership (ledger entry 8). Deliberately omitted: operator/provenance
fields (phase-7's voucher never reads the snapshot). **The empty set is
the LAN-only posture** (0043 §6): effective ∅ → `RelayMode::Disabled` —
today's empty-`relay_urls` shape, now signed and explicit.

**5 — Selection is mutable policy BENEATH the ceiling: `[mesh]
relay_selection` by NAME; absent = all-authorized.** The
authorization-vs-policy invariant applied exactly as 0043 §2 instructs:
the ceiling changes by ceremony; which authorized relays a seat actually
uses changes by config (and by app UX in phase-6) with no re-issue. The
absent-key default IS the §1 transparency property — a newly authorized
relay reaches every default seat with zero config edits. Unknown names
WARN and are skipped (non-fatal — selection can never widen the
ceiling). Enforcement is THREE points, all seat-side (the ceiling is
FLEET policy enforced by the seats, per 0043 §5's enforcement-direction
split): (i) the own bind — effective = authorized ∩ selected; (ii)
peer-advertised relay hints (directory + static peers) at dial time —
an out-of-ceiling hint is STRIPPED, not the dial refused (refusing would
hand a tampered directory entry a connectivity-DoS lever; the dial still
attempts direct/mDNS paths), and the seat's own self-published
`relay_url` derives from the effective set (a seat never advertises
outside the ceiling); (iii) the bootstrap window — config `relay_urls`
serves ONLY while the installed epoch is 0; post-install the ceiling
governs and an out-of-ceiling bootstrap relay is dropped LOUDLY, naming
the URL.

**6 — Within-posture relay changes apply LIVE; posture transitions
(0 ↔ n) are stage-until-rebind, the recorded floor.** Verified in the
vendored iroh 1.0.1 source: `Endpoint::insert_relay` /
`Endpoint::remove_relay` mutate the shared `RelayMap` and wake the relay
actor — so an epoch advance that adds/removes/changes relays applies to
a RUNNING seat with zero restarts (the m55 transparency arm proves it
live). The caveat, equally verified: under `RelayMode::Disabled` no
relay transport is constructed at all, so a LAN-only seat cannot gain
its first relay (or a relay seat lose its last) without a rebind — the
0↔n posture flip stages until restart, WARN-logged and recorded as the
honest floor (§1 requires no config EDITS; the rare posture flip may
restart). The de-authorization teardown: on epoch advance the relay
leaves the map immediately (no new paths) and the every-tick sweep gains
a second clause — terminate registered connections whose active path
transits a de-authorized relay (the `path_report` machinery is the
attribution source), exposure bounded to one poll interval, the exact
contract the revocation sweep already records. If iroh 1.0 multipath
attribution proves unreliable in implementation, the recorded fallback
floor is map-removal + forced re-dial at the next reconcile — the 5.3
close text states which shape shipped.

**7 — The ZDR guard (designed FIRST, per 0043 §7 — the one gate that
could have reopened the embed decision): EXAMINED AND PASSED; this phase
adds ZERO audit kinds.** Three structural layers, normative in ADR 0020:
(1) *dependency-graph* — the serving half lands in `proxenos-mesh`,
which has NO `proxenos-store`/`proxenos-audit` edge (already true; the
supervisor is documented audit-free); a violation is a visible
`Cargo.toml` diff, and a CI `cargo tree` deny-step pins it for
`proxenos-mesh` AND `proxenos-agora`. (2) *wiring* — the serving state
is constructed inside `MeshSupervisor::start` from Arcs the supervisor
already owns; no injection parameter exists through which the daemon
could pass a store or audit handle. (3) *posture* — served traffic
(fetch/dirpublish/dirquery) emits ZERO MeshEvents and is NEVER audited:
a per-fetch entry in the seat's hash-chained durable log would itself
durably RETAIN the ADR 0012 §2 conceded metadata envelope (who fetched
what, when) — the exact thing ZDR retention-minimization forbids;
serving observability stays on tracing target `agora` (the standalone
persona's stream, parsing-stable names, both personas). The only
MeshEvent growth in the phase: the existing `source` string set gains
`"publish"` (`{file, coordinator, publish}`, append-only) — an inbound
publish that INSTALLS is the seat's OWN trust-state transition, already
durable-audited for the other two sources; a byte-identical re-publish
(`AlreadyCurrent`) emits nothing. The embedded coordinator's boot state
is the seat's existing read-only `snapshot_path` (poll-vs-SIGHUP is
intake cadence, not authorship — the "deployment-injected and read-only
to the service" invariant holds verbatim; no second boot file).

> **Amended (2026-12-23, release-readiness/t13/215):** a seat now also starts
> from the member list it kept, `<state_dir>/mesh/snapshot.kept.bin`, beside
> `snapshot_path` (ADR 0020 decision 1). The `source` set has since gained
> `reevaluate` and, for an install from the kept list, `kept`.

**8 — The embed shape: the serving half lifts INTO `proxenos-mesh`
(`coord_server.rs`); ONE state, ONE gate; the standalone binary
composes the same implementation.** Crate placement is forced, not
taste: the supervisor must hold and route to the serving state (the
one-gate design shares the supervisor's own `AuthorizedSet` +
`InstalledSnapshot` Arcs — impossible from a crate that depends on
proxenos-mesh), and an agora feature-split alternative fails dependency
hygiene structurally (workspace feature unification would drag
iroh-relay/ACME into proxd's build graph invocation-dependently; with
the lift, proxd's dependency set is UNCHANGED and iroh-relay stays
confined to the leaf `proxenos-agora`). A new `proxenos-agora-core`
crate is premature — proxenos-mesh already hosts the coord frame types,
the coord CLIENT, and both sides of two other protocols.
`CoordServerState` = the shared `AuthorizedSet` Arc + the shared
`InstalledSnapshot` (bytes + epoch; moves `pub` from the supervisor) +
the full-fidelity serving directory (the supervisor's lossy consumer
projection STAYS — it is a different view for a different job) + the
epoch watch for push. `fetch`/`directory_publish`/`directory_list` move
VERBATIM from `AgoraState`; `handle_request` moves verbatim; a per-conn
`serve_conn` (request streams + epoch-watch → membership check → Notify
or `CLOSE_REVOKED`) honors the 4.3 structural invariant "the supervisor
loop never pumps bytes". Inbound `Publish` routes through the seat's
own gate (`Event::InboundPublish` → `try_install` →
`SnapshotSource::Publish` → IMMEDIATE sweep — the coordinator-source
parity) via a two-implementation `CoordInstallSink` seam (embedded:
the loop; standalone: `AgoraState`). No second root, no second policy
knob, no second epoch — divergence is unrepresentable. One recorded
simplification: agora's per-authority snapshots map (≤1 entry, item ⑤
keying) collapses into the single shared installed slot; `fetch` still
byte-checks the authority claim and refuses unknown authorities; the map
returns when a second authority is real (the ledger-entry-1 §3 trigger).
Discovery composes: the seat self-publishes the directory service string
**`coord`** IFF `serve_coordinator` and CONSUMES it — derived
coordinator polling (membership ∩ directory-`coord`, the derived-dialing
pattern applied; static `[[mesh.coordinators]]` demotes to bootstrap +
manual override). Agora's existing integration matrix runs unchanged
over the shared implementation — the behavior-preservation bar; the
coord/1 WIRE protocol is byte-untouched (fsn1 needs no redeploy for the
embed itself; it redeploys once this phase for the v2 VERIFIER, ledger
entry 3's rollout).

**9 — 0043 §6: coordinator-only agora mode is IN (formalized);
OCI packaging is OUT (deferred).** Coordinator-only already exists
structurally (`relay`/`coordinator` are independent optional config
sections); formalizing costs one integration arm + a README statement
naming it the LAN-only membership-distribution answer. Packaging is an
infra convenience with a recorded trigger (non-goals).

**10 — §3 (multi-region agora identity) is explicitly re-deferred with
its trigger; the shape is kept open, not decided.** See non-goals — the
reserved role bit and per-instance member certs keep both candidate
shapes available; deciding now would be deciding without the real
second region 0043 §3 says to wait for.

**11 — The capstone provisions a REAL second relay region and then
de-authorizes it.** `hel1.relay.proxenos.systems` (Hetzner cx23, ~€4/mo,
relay-ONLY — no agora, no member cert, deliberately exercising the
pure-relay shape): epoch +1 authorizes it (the transparency arm — zero
seat config edits, zero restarts, a relay-homed dial completes), epoch
+2 removes it (the de-authorization teardown arm on real
infrastructure). Default end state: hel1 de-authorized and the box
deleted after the run (no standing cost; fsn1 remains the standing
region); the operator may amend at run time to keep it — KEEPING a relay
is config-free by construction, which is the point of the phase. The
LAN-only arm runs on a co-located throwaway software-root pair
(`AllowDevSoftware`, stated) — it proves the empty-set mechanism, not
fleet posture; the `Production` arms are the headline.

**Rider — audit kinds (NONE; the count citations do NOT move).** This
phase registers zero kinds: coord serving is never audited (ledger entry
7); relay-ceiling actions surface as tracing WARNs with parsing-stable
names (`relay_dropped`, `relay_hint_stripped` — the observability
contract's append-only event registry, `path_report` parity) and as the
seat's own `snapshot_installed`/`snapshot_rejected` audit trail (epoch
installs already audit; a v1 refusal IS a `snapshot_rejected`). The m55
arms assert against those two surfaces. Recorded trigger for revisiting:
the org/multi-seat era, where relay-policy violations may need durable
per-event evidence (`ee/`-adjacent, beside `PoolObserve`).

**Rider — wire/tag/registry allocations (all append-only).** NO new IPC
tags, NO new capability grants, NO new ALPNs, NO new a2a ops, NO new
coord frame tags — the phase's only wire-adjacent growth: `SnapshotPayload`
gains `relays` (tag 6, under format v2; tags 1–5 untouched); the
directory `services` string registry gains **`coord`**; the MeshEvent
`source` string set gains **`"publish"`**; the supervisor-internal
`Event` enum gains `InboundPublish` (not a registry); `ConnKind` gains
`Coord`. `proxenos/coord/1` is REUSED (its registry row text updates at
5.4 close — served by agora AND by proxd IFF `serve_coordinator`); a
coord semantic break would be `proxenos/coord/2`, unneeded here.

**Rider — config keys (`[mesh]`, file-only, `deny_unknown_fields`).**
`serve_coordinator = false` (default; true ⇒ bind + serve
`proxenos/coord/1`, publish the `coord` directory flag) and
`relay_selection = [<names>]` (optional; ABSENT = all-authorized —
the transparency default; never widens the ceiling). Explicit non-keys,
recorded: no `[mesh.coordinator]` subtable, no second boot file, no
separate coordinator root/policy/transport-key knobs, no sweep-cadence
knob (the poll tick is the ONE cadence). `relay_urls` is NOT removed —
it demotes to bootstrap-only semantics (ledger entry 5) with its doc
text rewritten. Because `MeshFileConfig` refuses unknown keys, the
rollout is binary-before-config for THESE keys — and since the ledger-3
flip already puts the 5.x binary on every seat before any new key is
written, the joint phase-4+5 runbook rider is satisfied by ordering
alone.

> **Amended (2026-12-23, release-readiness/t13/215):** the member list a seat
> keeps is a second boot file (ADR 0020 decision 1). It has no key of its own:
> its place in the state directory is fixed.

**Rider — the URL canonical form (pinned; the real iroh gotcha).**
iroh's `RelayUrl` wraps `url::Url` with standard normalization
(lowercased host, trailing slash) and treats `host.` and `host` as
DIFFERENT urls. Mint-side validation therefore requires: parseable
`https` URL, non-empty host, NO trailing dot, no
userinfo/query/fragment; uniqueness after parse. Seat-side comparison is
parsed-`RelayUrl` equality, NEVER raw string compare (the directory's
self-published `relay_url` round-trips through iroh in normalized form).
Phone-side v3 validation mirrors the same rules (pre-validated
on-request-import exactly as mint enforces — the capability-key v2
lesson applied).

> **Amended (release-readiness, 2026-11-17, #862):** mint, and every
> door before it (the phone's request decode and both composers), also
> refuses a relay entry unless (a) its `url` is already in the parser's
> canonical spelling: exactly the string `url::Url` serializes it to, or
> that string less its final `/` when the path is `/` alone; and its host
> is lowercase ASCII letters, digits and hyphens in dot-separated labels
> (`xn--` labels included), no label starting or ending with a hyphen,
> at most 63 bytes a label and 253 in all, or a dotted-quad IPv4 address. So the
> signed and shown address is ASCII, its host is the form
> `canonical_endpoint_host` derives (IDNA to punycode, lowercase, the
> dotted-quad IPv4), and no invisible or non-ASCII character rides in
> it; a spelling refusal names the canonical spelling as the fix, and no
> refusal shows an invisible or non-ASCII character from the entry. And
> (b) its `name`, and its `region` when present, match the grant-id
> grammar (`[a-z0-9]+(?:-[a-z0-9]+)*`, at most 128 bytes). And (c)
> across the set, names are unique and URLs are unique after parse, at
> every door; a duplicate is refused by its position and the position
> it repeats. One implementation in `proxenos-mesh-cert`
> (`relay_set_input_errors`) serves every door; the phone calls it
> through the FFI shim. Verification is unchanged: a seat parses an
> already-signed entry exactly as before.

## Architecture

```
      PROXENOS ROOT (phone, SE)                 THE FLEET (each seat = proxd)
┌───────────────────────────────┐   ┌──────────────────────────────────────────┐
│ ceremony request v3           │   │  [mesh] config                           │
│  members[] + relays[] (REQ'D, │   │   relay_urls        → BOOTSTRAP ONLY     │
│  may be []; diff rows show    │   │   relay_selection   → policy BENEATH the │
│  relay adds/removes/changes)  │   │                       ceiling (absent =  │
│   │ sign epoch N+1            │   │                       all-authorized)    │
│   ▼                           │   │   [[mesh.coordinators]] → bootstrap +    │
│ SignedSnapshot v2             │   │                       manual override    │
│  LABEL||payload signatures    │   │   serve_coordinator → serve coord/1      │
│  certs v2 · revocation ·      │   │                                          │
│  relays[] (tag 6): the        │   │  install(v2 snapshot) ⇒                  │
│  AUTHORIZED-RELAY CEILING     │   │   • AuthorizedSet + relays()             │
└──────────────┬────────────────┘   │   • effective = authorized ∩ selected    │
               │ distribution:      │   • LIVE insert_relay/remove_relay       │
               │ file · agora ·     │     (0↔n posture: stage-until-rebind)    │
               │ EMBEDDED coord ·   │   • dial hints ∉ ceiling: STRIPPED       │
               │ publish/fetch      │   • sweep: conns via de-authorized       │
               ▼                    │     relay torn down (≤ one tick)         │
┌───────────────────────────────┐   │                                          │
│ standalone proxenos-agora     │   │  serve_coordinator = true ⇒              │
│  RELAY half (iroh-relay,      │   │   ConnKind::Coord in register();         │
│  ACME, 80/443) — NEVER in     │   │   CoordServerState = projection over     │
│  proxd; coordinator-only      │   │   the supervisor's OWN set/bytes; RAM-   │
│  mode formalized; composes    │   │   only; NO store/audit edge (CI-pinned); │
│  the SAME coord_server impl   │   │   served traffic NEVER audited (ZDR);    │
└───────────────────────────────┘   │   directory flag `coord` published +     │
   relays: authorization +          │   CONSUMED (derived coordinator polling) │
   service metadata in the          └──────────────────────────────────────────┘
   snapshot — NEVER mesh peers        kinds stay 51 · no new IPC/grant/ALPN
```

## The relay ceiling + ZDR-serving contract (normative for the trust claim)

The ADR-0012 inventory pattern applied to the phase's two new surfaces —
the checkable contract the milestone specs implement.

**What the signed relay set binds:** *whose infrastructure may observe the
ADR 0012 §2 conceded metadata envelope* (connection metadata, liveness,
opaque relay bytes). Relays never see payload (E2E QUIC/TLS 1.3) — the
ceiling is an authorization statement about metadata exposure, which is
exactly why it is phone-signed rather than advisory (`future/0043` §2).
Relay entries carry NO mesh identity: a relay cannot dial, cannot be
dialed as a peer, cannot enter admission — the relay data plane stays
web-PKI. The ceiling binds authorization; `relay_selection` (and the
phase-6 UX above it) is mutable policy beneath it, never widening it.

**Ceiling enforcement (every seat, fail-closed, three points):** (i) the
endpoint binds effective = authorized ∩ selected, reconciled LIVE on epoch
advance (within posture); (ii) every dial composes peer relay hints
(directory-derived AND static-`[[mesh.peers]]`) through the ceiling filter
— out-of-ceiling hints are stripped with a loud parsing-stable event, the
dial proceeds on remaining paths; the seat's own self-published
`relay_url` derives from the effective set; (iii) config `relay_urls` is
honored ONLY at installed-epoch 0 (bootstrap); post-install an
out-of-ceiling bootstrap relay is dropped loudly by URL. De-authorization
is sweep-covered: a connection transiting a de-authorized relay dies
within one poll tick (or, if path attribution proves unreliable, the
recorded fallback: no new paths + forced re-dial at next reconcile — the
5.3 close states which shipped). An empty effective set is
`RelayMode::Disabled` — the LAN-only posture, admission unchanged
(admission-beats-discovery stands).

**What the embedded coordinator holds (RAM-only, by construction):** the
seat's ONE installed `AuthorizedSet` + retained snapshot bytes (shared
Arcs — the same objects admission and the sweep read; no second copy, no
second epoch) and the full-fidelity advisory directory (self-published
about-self entries, membership-pruned on every epoch advance, no member
IPs — the standing directory rules verbatim). It persists NOTHING it
receives: no snapshot file writes (the seat's `snapshot_path` stays
operator-authored, read-only to the daemon), no directory writes, no
audit entries for served traffic — the durable chain records only the
seat's OWN install transitions (`source ∈ {file, coordinator, publish}`,
append-only). Structural guarantee, CI-pinned: the crate hosting the
serving half cannot name `Store` or `AuditLog`.

> **Amended (2026-12-23, release-readiness/t13/215):** a seat now keeps the
> newest member list it installed, a published one included, in a file of
> its own, `<state_dir>/mesh/snapshot.kept.bin` (ADR 0020 decision 1).
> `snapshot_path` stays read-only to the daemon, and everything else
> received stays in RAM. An install from the kept list is recorded with
> `source` `kept`.

**What a coord client learns from a proxd-embedded coordinator:** exactly
what agora serves — the latest installed snapshot for the claimed
authority (self-authenticating; the client re-verifies against ITS pinned
root under ITS policy — H9 unchanged), `SendMeYours` reconciliation, and
the advisory directory listing. Serving is membership-admission-gated
ONLY (no capability envelope — coord frames distribute self-authenticating
public artifacts and exercise no authority; the a2a five-clause gate is
deliberately NOT cloned here, recorded).

**What the relay half is, permanently:** internet-facing infrastructure
that never enters proxd — today's split keeps the public box running a
component with no credentials, no sandboxes, no capability engine
(minimal blast radius, 0043 §7). The standalone agora binary remains the
infrastructure persona; coordinator-only mode is its LAN shape.

## Implementation plan (milestones — each section is the executable spec)

**byzantion/5.1 — mesh-cert format v2 (hermetic; the ONE format bump,
rides ADR 0019).**

> **Status: CLOSED 2026-07-09** (one commit on the phase-long
> `feat/byzantion-phase-5`; the default `--workspace` gate green, kinds 51,
> no version bump; NOTHING fielded — the fleet stays on v1 until the 5.5
> mint-first rollout). Landed as specced; the executor-refined shapes,
> recorded: **`MeshRoot::sign_snapshot` keeps its 3-arg signature** (stamps
> v2 with the EMPTY ceiling — the signed LAN-only shape every pre-phase-5
> caller meant; that is what realizes "NO consumer change": every workspace
> caller is test code and recompiled untouched), with
> `sign_snapshot_with_relays(…, relays) -> Result` beside it (relay
> validation can refuse; the empty path cannot). **The version gate moved
> BEFORE the signature check** in both verifiers — under labeled signing a
> v1 artifact would otherwise surface as `BadSignature`; refusal-by-name
> requires the reorder (error-code selection on an unverified payload, fail
> closed either way). Labels follow the envelope precedent verbatim:
> unversioned const NAMES (`CERT_DOMAIN_LABEL` etc.), versioned values, a
> private `labeled()` mirroring `domain_separated()`; the envelope module
> is byte-untouched. The URL canonical-form parse lives IN the crate
> (`url` + `tracing` wired — both workspace-registered): mint strict
> (`CertError::InvalidRelayEntry(reason)`), verify drop-with-WARN
> (no-known-role-bit / non-canonical URL / duplicate name keep-first —
> ceiling-shrink). The assemblers validate + strip the label
> (`CertError::SigningBytesLabelMismatch`); old external fns deleted (the
> ios shim is its own workspace — breaks at ITS next build, 5.2 owns it).
> Vectors: NEW `cert-v2{,-payload,-sig}.bin` +
> `snapshot-v2-{1,2,empty-relays}.bin` (fsn1-shaped entry / re-mint /
> LAN-only); ALL committed v1 files (incl. `swift-*`, `snapshot-4.bin`)
> retained as refusal fixtures asserting `Unsupported…FormatVersion` by
> name under BOTH policies; the Swift BYTE-COMPARE arms are suspended
> until 5.2 regenerates the fixtures through the new shim;
> `regenerate_golden_vectors` writes ONLY the v2 + envelope families (the
> envelope family regenerated byte-identical, proving the format
> untouched). The epoch-4 rekey functional arms moved to in-memory v2
> rebuilds. The staged annotations applied (invariants freeze-block v2
> succession; `future/0042` → Resolved).

*What lands where:* `proxenos-mesh-cert` ONLY (+ its vectors): the three
domain labels, `FORMAT_VERSION = 2` / `SNAPSHOT_FORMAT_VERSION = 2`,
`RelayEntry` + `SnapshotPayload.relays` (tag 6), `RELAY_ROLE_RELAY`,
`AuthorizedSet::relays()`, the signing-bytes external-signer API, the v2
vectors + the v1-refusal fixtures. NO consumer change (mesh, daemon,
agora, ios untouched this milestone), NO config keys, NO audit kinds.

*Resolved shapes (the executor refines into a step plan, verifying seams
against the tree first; shapes indicative, semantics normative):*

- **Labels + preimages** (ledger entry 2): the three constants; every
  sign AND verify path for cert/snapshot/revocation moves to
  `LABEL || payload_bytes` (the envelope's `domain_separated()` idiom —
  reuse or mirror it, executor's call); `MeshRoot::mint`/`sign_snapshot`
  stamp v2 and sign labeled; the `#[cfg(test)]` raw signers follow. The
  envelope module is untouched.
- **`RelayEntry`** (ledger entry 4): `{ name = 1, url = 2, roles = 3,
  region = 4 }`, message tags append-only from birth; builders
  force-stamp `roles = RELAY_ROLE_RELAY` (proto3 default 0 = grants
  nothing = fail-closed on any builder bypass); mint-side validation =
  the URL canonical-form rider + non-empty unique names + uniqueness
  after parse — malformed input REFUSES at mint (the force-stamp
  discipline; an honest phone never emits a bad entry).
- **`from_snapshot` v2**: strict `format_version == 2` (v1 →
  `UnsupportedSnapshotFormatVersion`, consumer keeps its installed set);
  relay entries failing the canonical-form check or carrying no known
  role bit DROP with a WARN (ceiling-shrink is the fail-closed
  direction; the individually-invalid-cert idiom); the parsed set lands
  as `relay_entries` on `AuthorizedSet` behind a `relays()` accessor
  (name/url/roles/region records — the seat layer parses to `RelayUrl`;
  this crate stays iroh-free). `verify_cert` strict v2 the same way.
  Epoch semantics, `contains`, the member accessors: byte-unchanged.
- **The external-signer API** (the custody-closed discipline, renamed to
  match what it now returns): `external_cert_signing_bytes` /
  `external_snapshot_signing_bytes(…, relays)` return the EXACT labeled
  message to sign (Swift signs opaque bytes; zero trust logic crosses);
  `assemble_cert_from_signing_bytes` / `assemble_snapshot_from_signing_
  bytes` validate + strip the known label (marshaling, not trust — a
  mismatched label is an error) and store the bare payload. Old fns
  deleted — a stale caller fails at compile/link, loudly.
- **Vectors**: the committed v1 files are RETAINED and re-purposed — the
  freeze table gains executable refusal arms (v2 verifiers refuse
  `cert.bin`/`snapshot-1.bin`/`snapshot-2.bin` naming the version, in
  the default gate); NEW v2 vectors beside them: `cert-v2.bin`,
  `snapshot-v2-1.bin` (one fsn1-shaped relay entry),
  `snapshot-v2-empty-relays.bin` (the LAN-only shape),
  `snapshot-v2-2.bin` (the epoch-advance re-mint shape); the regenerate
  flow and the fixed vector keys unchanged; `format_freeze_proptest`
  extends to pin v2 bytes including tag-6 ordering.

*Test matrix (hermetic, default gate):* the v1-refusal fixtures (cert +
snapshot + the rollback-fixture pair); cross-type label separation (a
labeled snapshot preimage can never verify under the cert label even with
contrived payloads — the 0042 property, now BY CONSTRUCTION and tested);
relay-entry drop rules (malformed URL, no known bit, dup names) WARN +
shrink, never error; empty-relays roundtrip; epoch/install-iff-greater
tables unchanged and green; v2 vector byte-pins; builder refusal arms
(trailing-dot URL, userinfo, dup name).

*Milestone non-goals:* no consumer wiring, no phone/FFI, no seat
enforcement, no live artifacts (the fleet stays on v1 until 5.5's
rollout).

*Exit:* default `--workspace` gate green; the v1-refusal arms committed
in the default gate; kinds untouched; the 5.1 staged annotations applied
at close (the invariants freeze-block v2 succession + `future/0042` →
Resolved).

**byzantion/5.2 — ceremony request v3 + Proxenos Root (the
platform/device milestone).**

> **Status: CLOSED 2026-07-09** (one commit on the phase-long
> `feat/byzantion-phase-5`; the main gate + both quarantined workspace
> gates green; kinds 51, no version bump; NOTHING fielded — the phone app
> build the fleet ceremony uses is 5.5's deploy). The simulator suite ran
> green (40 test cases + fixture production, iPhone 17 Pro simulator) and
> the **on-device smoke is recorded: Loki (iPhone 17 Pro, iPhone18,1),
> 2026-07-09 — `TEST SUCCEEDED`, 41 tests in 9 suites** (the software-root
> matrix incl. the v3 sign round-trip through the DEVICE slice of the new
> shim; the 8 skips are the Mac-path-gated vector/fixture tests;
> `SoftwareSigner` + `InMemoryBaselineStore` — the real SE root and fleet
> baseline untouched, exactly as specced: the real-fleet ceremony is
> deliberately 5.5's). Landed as specced, plus ONE operator-approved scope
> rider: **the `future/0044` fix rode this milestone** (persist signed
> artifacts under `Documents/SignedArtifacts/epoch-<N>/` + a standing
> per-epoch export list DECOUPLED from import state — the monotonic-guard
> replay re-import can no longer clobber an export; 0044 → Resolved; the
> m55 three-pass runbook drops the export-first workaround). The
> executor-refined shapes, recorded: the FFI relay set crosses as three
> parallel string columns (names/urls/regions, each a ptr+len array pair;
> empty region = unspecified; roles never cross — crate-stamped); error
> codes appended `PXM_ERR_INVALID_RELAY_ENTRY = 6` +
> `PXM_ERR_SIGNING_BYTES_LABEL = 7`; the assemblers are now fallible
> (label validated + stripped shim-side by the crate). The Swift
> `Relay.normalizedURL()` mirrors the mint rules via `URLComponents`
> (lowercased host, default port dropped, empty path = "/") — the crate
> re-validates authoritatively at mint. The digest's v3 relay block is
> sorted length-prefixed (name, url, region) AFTER the member block; the
> empty set contributes nothing (its explicitness = the REQUIRED key +
> the version prefix). `Baseline.relays` is Codable-optional with a nil
> default (pre-phase-5 baselines decode; nil = never-recorded ⇒
> first-v3-diff-all-additions; the recorded EMPTY set stays
> distinguishable from nil). The composer
> (`spikes/iroh-mesh/ceremony.rs::ceremony_request_v3` +
> `mesh_root compose-request`) requires the ceiling STATED:
> `--relay 'name=url[|region]'` repeatable XOR `--lan-only` — neither
> refuses (the omission-accident protection mirrored composer-side; the
> phone diff stays the second gate). The `swift-v2-*` fixtures carry
> SIGNING BYTES verbatim (Swift stays marshaling-dumb; the Rust arms
> strip the label) and the fixture snapshot is RELAY-BEARING — the relay
> columns crossed the real shim slice on-simulator; the suspended Swift
> byte-compare arms are restored over them (the v1 swift files stay
> refusal-only). The spike's m15/m34 evidence rebuilds moved to the
> signing-bytes API (label-stripped compares; the snapshot rebuild takes
> `payload.relays` — encode/decode identity), with fmt-only fallout in
> three untouched spike files (their formatting had drifted from the
> spike's own `cargo fmt --check` gate). The annotations applied with an
> OPERATOR-DIRECTED accuracy recast (accuracy beats the staged verbatim —
> ruled at this close): the invariants ceremony block is written to the
> AS-BUILT v3 — the URL-uniqueness + normalization mirror with the
> crate-authoritative note, the composer-side XOR discipline, the digest
> block shape, nil-vs-empty baseline semantics, the LAN-only banner, the
> 0044 signed-artifacts-persist rule as a first-class invariant, the
> capability-custody tail retained — and the external-signer block gained
> the signing-bytes/label/relay-columns sentence; CLAUDE.md one-liner;
> `future/0044` → Resolved in README + note.

> **Amended (release-readiness, 2026-11-17, #862):** `Relay.normalizedURL()` and the phone's own
> uniqueness key are gone. The phone pre-validates a relay set through the certificate shim with the
> crate's own set rule (`relay_set_input_errors`), as the rider's amendment note above states. So
> addresses are unique after parse, not after the old normalization (`/a` and `/%61` are two
> relays), and an IPv6 literal host is refused. Both changes were approved by the operator
> (rr-relay-set-rule-1, rr-relay-host-profile-1).

*What lands where:* `ios/mesh-cert-ffi` — the replaced entry points
(`pxm_external_cert_signing_bytes_se`,
`pxm_external_snapshot_signing_bytes` gaining the relay set as three
parallel string arrays + count (empty region string = unspecified; the
crate validates + force-stamps roles), `pxm_assemble_*_from_signing_
bytes`; old symbols DELETED — shim and app version together, the
custody-closed ABI keeps exactly one entry point per payload type per
custody class); `ios/ProxenosRoot` — `CeremonyRequest` v3, `Baseline`,
`MembershipDiff`, `CeremonyEngine`, `ContentView`, `MeshCertFFI`; the
Mac-side ceremony-request composer (the m-runner tooling — executor
locates the current composer and moves it to v3 emission); the `swift-*`
layer-2 vectors regenerated through the new shim.

*Resolved shapes:*

- **`CeremonyRequest` v3**: `supportedVersion = 3`; v1/v2 refused via
  the existing `unsupportedVersion` loud-refusal idiom (naming the
  version). **`relays` is REQUIRED and may be `[]`** — LAN-only must be
  explicit, never an omission accident (the v2 capability-key lesson: a
  v2 decoder would silently drop an unknown `relays` key, so a stale
  composer could silently mint an empty ceiling and cut the fleet's
  relay at the next epoch; requiring the key makes the stale composer
  fail LOUDLY instead). Per-entry decode-is-validation mirrors mint:
  non-empty unique names, canonical unique URLs (the rider's rules),
  optional region. `canonicalDigest`: the version-interpolated domain
  prefix already separates v3 from v2 ledger entries; v3 folds a second
  sorted length-prefixed block (name, url, region per relay) after the
  member block — two requests differing only in relays are different
  ceremonies.
- **`Baseline`**: gains Codable-OPTIONAL `relays` (pre-phase-5 stored
  baselines decode; `nil` = never-recorded, so the first v3 diff shows
  every relay as an ADDITION — correct and loud). The replay ledger
  mechanism is UNCHANGED — no second ledger, no new monotonicity state;
  epoch stays `last_signed + 1`.
- **`MembershipDiff` + display**: relay categories
  (`relaysAdded`/`relaysRemoved`/`relayChanged` — url-or-region change
  keyed by name, the `KeyChange` idiom) rendered DISTINCTLY from member
  rows (the first relay ceremony must read as "relay authorized: fsn1",
  never member churn); an explicit "LAN-only — no relays authorized"
  banner state when the requested set is empty; `hasChanges` includes
  the relay categories.
- **`CeremonyEngine`**: guard order unchanged (ledger → epoch → mint
  loop → snapshot → persist-baseline → return); the snapshot call
  carries the request's relay set; persist writes the relays into the
  advanced baseline.

*Test matrix:* ProxenosRootTests (SoftwareSigner) — v1/v2/v3 version
arms, missing-`relays` refusal, per-entry validation arms, digest
distinctness (relays-only delta ⇒ different digest), baseline
decode-compat (a stored v2-era baseline JSON decodes; first-diff-shows-
additions), diff-category tables incl. the empty-set banner state;
layer-2 `swift-*` fixtures byte-checked against the crate vectors
(operator-run simulator suite, the standing recipe).

*Milestone non-goals:* no fleet ceremony (5.5's), no seat-side change,
no app-store/packaging work (`future/0041` unchanged).

*Exit:* the simulator layer-2 suite green + an on-device sign SMOKE
(throwaway software-root request → v2 snapshot verified by the crate;
recorded) — the real-fleet SE ceremony is deliberately 5.5's; the 5.2
staged annotations applied at close (the ceremony-v2 invariant block →
v3).

**byzantion/5.3 — the seat-side ceiling + relay discovery (the
enforcement milestone).**

> **Status: CLOSED 2026-07-09** (one commit on the phase-long
> `feat/byzantion-phase-5`; full gate + all four mesh lanes + mesh
> clippy/doc green; kinds 51, no IPC tags, no version bump; NOTHING
> fielded — the mint-first rollout stays 5.5's). Landed as specced; the
> ledger-6 decision and the executor-refined shapes, recorded: **the
> sweep clause SHIPPED on live-path attribution** — the map-removal +
> forced-re-dial fallback stays on the shelf. The predicate keys on the
> connection's SELECTED path via `MeshConn::path()`:
> `PathKind::Relay`/`Mixed` with an out-of-ceiling `relay_url` ⇒
> terminate (close 5 `relay-deauthorized`, reason `relay_deauthorized` —
> full `Input`/`GoneReason`/close-table parity with the revocation arm);
> a merely-present-but-unselected relay path reports `Direct` and never
> kills, `Unknown` (unmeasured) never kills, and the no-selection
> `Relay`/`Mixed` shapes fail closed toward terminate. The 0↔n
> asymmetry, refined as-built: 0→n stages until rebind exactly as
> recorded, but n→0 removals LAND LIVE — enforcement arrives
> immediately, with the idle relay transport as the WARN-logged rebind
> remnant (the staged symmetric "0↔n stages" reading was recast to this
> in the invariants paragraph — the 5.2 accuracy-beats-staged-verbatim
> ruling applied). **A third dial site was discovered and covered**: the
> coordinator client's config-sourced `relay_url`
> (`[[mesh.coordinators]]`) passes the same chokepoint per attempt —
> beyond this section's "both composition sites," for the same reason
> (post-install seat traffic must not transit a de-authorized relay);
> strip-not-refuse, inert in the epoch-0 bootstrap window, so
> coordinator-bootstrap-over-relay stays open. Reconcile ops execute on
> ONE ordered executor task drained in `run()` (interleaved per-op
> spawns could reorder an add/remove pair across installs);
> self-publish derives from the ceiling PER PUBLISH (live re-derivation
> — the plumbing stayed small). The boot install runs pre-bind through
> the ONE gate, extracted as a free function over the shared Arcs
> (`install_snapshot`; the `try_install` wrapper adds the loop-owned
> reconcile + the `relay_hint_stripped` once-per-(peer, epoch) dedup,
> pruned at each install); the boot `snapshot_installed{source=file}`
> fires once and the first tick dedups. Hermetic seam-level RelayMap
> observation is the insert/remove RETURNS (iroh exposes no live map
> getter) — asserted in the ipc lane — plus the supervisor's ordered-op
> queue and reconcile tap in the mesh lane; real relay-homed dials stay
> the m55 capstone's, as specced.
>
> Corrected 2026-12-22 (release-readiness t13/203): the relay transport that
> stays is not idle. It still uses a relay that a dial names, and one that iroh
> remembers for a peer. Measured with one of two relays removed; for the last
> one it is read in the code.

*What lands where:* `proxenos-mesh` — the effective-set computation, the
bind-order change, live reconcile, the dial-time ceiling filter (both
composition sites), the effective-set-derived self-publish, the
de-authorization sweep clause, the two parsing-stable WARN events;
`proxenos-ipc` — the `IrohTransport` `insert_relay`/`remove_relay` seam;
`proxenos-daemon` — `relay_selection` in `MeshFileConfig` +
`config_from_file`, the boot-order change (attempt the file-snapshot
install BEFORE bind), the `relay_urls` bootstrap-demotion doc text. NO
audit kinds, NO IPC tags.

*Resolved shapes:*

- **Boot order**: the daemon attempts the `snapshot_path` install BEFORE
  binding the endpoint; if a v2 set installed → bind from effective =
  authorized ∩ selected and IGNORE config `relay_urls`; else (epoch 0)
  → bind from config `relay_urls` (the bootstrap window). Post-bootstrap
  first install: out-of-ceiling bootstrap relays are dropped loudly
  (`relay_dropped`, naming the URL) — within-posture drops apply live;
  a 0↔n posture flip stages until rebind with a WARN naming the floor
  (ledger entry 6).
- **Live reconcile**: on every install where the effective set changes,
  the supervisor diffs old→new and calls the transport seam
  (`insert_relay`/`remove_relay`); the seam is mechanical plumbing on
  `IrohTransport` (no policy in proxenos-ipc — the ceiling logic stays
  supervisor-side).
- **The dial filter**: one chokepoint helper (parsed-`RelayUrl`
  membership in the effective set) applied at BOTH relay-hint
  composition sites — the presence-dial path (static
  `[[mesh.peers]].relay_url` + directory-derived) and the a2a/inference
  dial path; strips emit `relay_hint_stripped` once per (peer, epoch);
  the dial proceeds on remaining paths. Self-publish: the seat's
  advertised `relay_url` derives from the effective set (first
  effective relay; none ⇒ absent).
- **The sweep clause**: on-tick, registered connections whose active
  path transits a de-authorized relay terminate (the `path_report`
  attribution machinery; `CLOSE`-code and reason naming parity with the
  revocation sweep). The implementation proves live-path attribution OR
  ships the recorded fallback (map-removal + forced re-dial at next
  reconcile) — the close text states which (ledger entry 6).
- **`relay_selection`**: optional `Vec<String>` by entry NAME; absent =
  all-authorized; unknown names WARN + skip; selection is applied at
  the effective-set computation ONLY (one site — bind, reconcile, dial
  filter, and self-publish all read the effective set).

*Test matrix:* hermetic — effective-set tables (absent/partial/unknown
selection; empty ceiling ⇒ Disabled posture; selection can never admit
an unauthorized URL), bootstrap-window semantics (epoch-0 honored;
post-install out-of-ceiling dropped; in-ceiling bootstrap relay
retained), the dial-filter unit (normalized-URL equality — the
trailing-dot/case cases), boot-order (install-before-bind observable via
the constructed relay mode); mesh lane (two-daemon, software certs,
`AllowDevSoftware` stated) — epoch advance adds a relay → the transport
seam called + the RelayMap state reflects it (assert seam-level; real
relay-homed dials are the capstone's — hermetic runs have no relay
server), epoch advance de-authorizes → removed + (sweep clause or
fallback) exercised, out-of-ceiling directory hint stripped while the
dial still completes direct on loopback, `relay_hint_stripped`/
`relay_dropped` events parsing-stable.

*Milestone non-goals:* no coordinator serving (5.4), no phone work, no
live relay infrastructure, no `relay_urls` key removal (demotion only).

*Exit:* default gate green WITHOUT iroh; the mesh lane green; kinds
still 51; the 5.3 staged annotations applied at close (the mesh-block
ceiling paragraph + the `relay_urls` demotion sentence).

**byzantion/5.4 — the embedded coordinator (rides ADR 0020; the
tripwire retired deliberately).**

> **Status: CLOSED 2026-07-10** (one commit on the phase-long
> `feat/byzantion-phase-5`; full gate + all four mesh lanes + mesh
> clippy/doc green; the ZDR `cargo tree` CI step live; kinds 51, no IPC
> tags, no version bump; NOTHING fielded — the mint-first rollout stays
> 5.5's). Landed as specced — ONE state/ONE gate over the supervisor's
> own Arcs, the two-impl `CoordInstallSink` seam, the per-conn
> `serve_conn`, fail-closed `COORD_ALPN` binding, `source="publish"`
> with the immediate sweep, `coord` published AND consumed, the agora
> regression matrix green UNCHANGED over the shared impl. As-built
> recasts, flagged per the 5.2 ruling: **(1) the parity suite's
> realization** — `SupervisorCore::try_install` is crate-private, so
> "one table driving both gates" landed as the agora-side
> `install_gate_parity_across_personas` (the SAME minted case sequence
> driving `AgoraState::install` directly AND the embedded gate over the
> wire, dispositions read off the response + the MeshEvent feed) plus
> per-crate proptest siblings over the SAME classification model (agora's
> existing one; the mesh twin drives `try_install`); **(2) agora's serve
> loop** — the central ConnMap/sweep/notify collapsed into the shared
> per-conn `serve_conn` (epoch-watch → membership recheck → Notify or
> `CLOSE_REVOKED`, with a subscribe-then-recheck at entry closing the
> admit-vs-register race the byzantion/2.1 tick sweep existed for);
> `notify_pushed` keeps its parsing-stable name, now per-(conn, epoch)
> with a `peer` field beside `epoch`. Executor refinements within the
> ledger shapes: the byte-identical `AlreadyCurrent` pre-check sits in
> the shared gate in agora's verify-first order (the one pre-existing
> arbitration-test arm asserting a rollback refusal for a byte-identical
> coordinator re-delivery was recast to the silent arm — deliberate
> semantics, not drift); `try_install`/`install_snapshot` return the
> shared `InstallDisposition`; the serving seat's self-seed lands at
> start AND re-seeds per install (post-prune — heals the deny-all boot
> and tracks the ceiling-derived `relay_url`); derived coordinator
> clients reconcile on the tick under per-target child tokens of run()'s
> shutdown (cancelled when a target stops qualifying), with the serving
> directory feeding BOTH derived dialing and derived coordinator
> targets; the self-published services vec composes once in `start()`
> (the core's `advertise_inference` copy dissolved into it). The
> embedded ZDR state-dir arm is the agora test's full port — byte-stable
> across served traffic INCLUDING an installing publish.

*What lands where:* `proxenos-mesh` — `coord_server.rs`
(`CoordServerState`, `serve_conn`, `handle_request`, `CoordInstallSink`;
`InstalledSnapshot` moves here, `pub`), `ConnKind::Coord` +
the `register()` arm + fail-closed `COORD_ALPN` binding, the
`Event::InboundPublish` loop arm + `SnapshotSource::Publish` + immediate
sweep, `try_install` → `InstallDisposition` (+ byte-identical
`AlreadyCurrent` pre-check) + the `on_installed` hook, the `coord`
service string published + CONSUMED (derived coordinator polling), the
tripwire doc-paragraph replacements (→ ADR 0020); `proxenos-agora` —
`store.rs`/`coord.rs` refactored to compose `coord_server` (the gate
wrapper + the accept loop spawning the shared `serve_conn`; relay half
untouched), the coordinator-only formal arm + README statement;
`proxenos-daemon` — `serve_coordinator` in `MeshFileConfig` +
`config_from_file` + the audit-pump `source="publish"` growth;
`.github/workflows/ci.yml` — the ZDR `cargo tree` deny-step. NO audit
kinds, NO IPC tags.

*Resolved shapes:* ledger entries 7 + 8 ARE the shapes (the guard stack,
the crate lift, one-state-one-gate, the sink seam, the per-conn serve
loop, the directory dual-view, the collapse-with-trigger). Additions the
executor lands around them:

- **Derived coordinator polling**: fetch targets = static
  `[[mesh.coordinators]]` (first-class, the manual override) ∪
  directory-learned members advertising `coord` (membership-checked
  pre-dial, self excluded, the derived-dialing pattern); one client task
  per target (the existing `coordinator::client` machinery); semantic
  bar: a seat that reaches ANY one coordinator learns the others without
  config, and a static entry always wins a conflict. Executor-refined:
  the join/spawn mechanics in the reconcile path, mirroring
  `dial_targets()`.
- **The registry/doc retirements** (the deliberate routing growth):
  `coord.rs`'s "never accepts coord connections … stop and re-ratify"
  paragraph → the served-by-both-personas statement + the ADR 0020
  pointer; the lib.rs ALPN-registry row and crate-doc prohibition
  sentence likewise; `coordinator.rs` module docs likewise. The
  unknown-ALPN warn+close arm in `register()` STAYS (still the
  fail-closed arm for genuinely unknown ALPNs).
- **A serving seat seeds its OWN NodeAddr** into the serving directory
  at start (about-self trivially true; advisory), and `dial_targets()`
  additionally merges serving-directory presence entries (a
  coordinator-serving seat that polls no upstream still derives dials
  from members that publish TO it).

*Test matrix:* install-gate parity (one table + one parity proptest
driving `SupervisorCore::try_install` AND `AgoraState::install` over the
same sequence — tampered/foreign-authority/garbage/rollback/equal-epoch-
different-bytes/byte-identical/strictly-greater — equivalent
dispositions); `register()` routing (stubbed conn: serving-on → Coord
registered + sweep-closes-revoked; serving-off → closed
`coord-not-served`; unknown-ALPN unchanged); the two-daemon integration
spine (`tests/coord_serving.rs`, consolidated binary — the macOS
test-binary budget): fetch/`SendMeYours`-restart-refeed/publish-newer →
install + `source="publish"` MeshEvent + immediate sweep + Notify
pushed/dirpublish + dirquery full entries/byte-identical re-publish →
no event/stranger refused at admission before any coord byte; ZDR —
state-dir byte-unchanged after served traffic (the agora ZDR-test port),
served traffic emits ZERO MeshEvents (drained channel), the daemon
audit-pump arm for `source="publish"` asserts the KIND SET unchanged;
derived-coordinator promotion (seat learns a second coordinator from the
directory and fetches from it); config parse (default lane); the agora
regression matrix green over the shared impl + the coordinator-only
formal arm.

*Milestone non-goals:* no relay-half movement EVER (the contract
section); no coord/2; no push-only distribution (the poll backstop
stands); no agora config-surface change beyond composing the shared
impl; fsn1 untouched by this milestone (its one redeploy is the 5.5
rollout).

*Exit:* default gate green WITHOUT iroh; the mesh lane green; the ZDR CI
step live; kinds still 51; the 5.4 staged annotations applied at close
(the ALPN-row rewrite, the prohibition-sentence replacement, the
base-coordinator block's embedded-serving growth).

**byzantion/5.5 — the m55 capstone: the fleet discovers (recorded-live;
the close IS the phase close at `0.17.0`).**

> Sequencing within the run: land-everything precondition (5.1–5.4
> merged; gate green) → phone updated (shim embedded) → **epoch +1** (the
> first v2 ceremony: the durable five members + the fsn1 relay entry) →
> the per-box atomic flips (any order; ledger entry 3), fsn1's agora
> binary + boot file refreshed in the same window → the laggard-refusal
> observation BEFORE the last seat flips → the ceiling/embedded arms →
> **epoch +2** adds hel1 (the transparency arm) → **epoch +3** removes
> hel1 (the de-authorization arm) → hel1 box deleted → end state: the
> durable five-member fleet, fsn1-only ceiling, all-v2. Phone
> choreography: three passes of the standing seven-step runbook
> (baseline = the post-m44 value; every epoch number below is
> RELATIVE — written as +n against it).

*What lands where:* the `m55` runner in the spike workspace (the
m3x/m44 machinery reused; JSONL, runtime-computed pass,
deferred-never-masks-pass; strip-ANSI before key=value matching);
`results/M5.5.jsonl`; the close annotations; the close commit bumps
`0.17.0` + the CLAUDE.md citations in the same commit (after
`cargo clean` — the version-bump rebuild rule).

*Resolved shapes — falsifiable criteria (gating, runtime-computed;
policy + hardware named per run; `production_policy_named` on every
`mesh_started` line; `same_root_as_m15` — the standing fingerprint
recipe):*

- `v2_rollout` — every seat + fsn1 agora on v2 binaries with the epoch
  +1 snapshot installed; each seat's chain shows the
  `snapshot_installed` transition; mixed-fleet meshing held during the
  flip (no admission outage observed across the window).
- `laggard_refusal_arm` — before the LAST seat flips, a v2 coordinator
  push to it is refused loudly (`snapshot_rejected` naming the version
  on its chain; installed v1 set kept; it still meshes).
- `v1_refusal_arm` — the retained epoch-(baseline) v1 snapshot fed to a
  flipped seat → refused naming the version, set kept (plus the
  committed-vector refusal arms already in the default gate).
- `transparency_arm` — epoch +2 authorizes hel1: ZERO seat config
  edits, ZERO seat restarts (asserted: config mtimes unchanged, daemon
  PIDs unchanged); every seat's effective set gains hel1 live
  (`insert_relay` observed); a relay-homed dial completes via hel1 (the
  UDP-blocked peer-box recipe forces the relay path — the m14
  `block-udp` idiom).
- `ceiling_strip_arm` — a static-peer relay hint outside the ceiling is
  STRIPPED (`relay_hint_stripped` in the seat's log; the dial still
  completes on an allowed path); a seat started with an out-of-ceiling
  bootstrap `relay_urls` entry drops it loudly post-install
  (`relay_dropped` naming the URL).
- `deauthorization_arm` — epoch +3 removes hel1 MID-CONNECTION: the
  relay leaves every map live; the connection homed through it is torn
  down within one poll tick (or the recorded 5.3 fallback shape,
  matching what shipped); re-establishment proceeds without hel1.
- `embedded_coord_arm` — a durable seat sets `serve_coordinator = true`
  (config write = one edit on ONE seat, the serving opt-in — not a
  ceiling change); a second seat with NO static entry for it learns it
  via the directory `coord` flag and fetches from it (derived
  promotion); with fsn1's agora STOPPED, an epoch install published to
  the serving seat propagates to the second seat via the embedded
  coordinator (Notify or poll); fsn1 agora restarted and reconciled
  after.
- `zdr_arm` — the serving seat's state dir: NO new/changed
  snapshot/directory files across the serving window; its audit chain
  gained ONLY the expected own-install entries (kind set unchanged —
  51); served fetches appear in tracing only.
- `lan_only_arm` (dev-policy, stated) — a co-located throwaway
  software-root pair under an empty-relay v2 snapshot:
  `RelayMode::Disabled`, mDNS dial works, a relay hint strips; the
  posture-flip-needs-rebind floor observed and recorded.
- `phone_monotonic_guard_held` — epochs +1/+2/+3 each sign exactly
  `last_signed + 1`; the replay re-import refuses on-device.

*Milestone non-goals:* no entitlement arm (phase-7); no multi-region
agora identity (hel1 is relay-only BY DESIGN); no selection-UX arm
(phase-6); no new durable seats.

*Exit:* `results/M5.5.jsonl` PASS on every gating criterion; hel1
deleted (or the operator's recorded amendment); the staged 5.5 close
annotations applied verbatim; the close commit bumps **`0.17.0`** +
CLAUDE.md citations in the same commit; the byzantion README marks
phase-5 closed; the versioning row drops PLANNED; the `future/0043`
README cell marks §1–§4+§6(part)+§7 resolved (§5 → phase-7 stands).

> **Status: CLOSED 2026-07-10 (`0.17.0`).** `results/M5.5.jsonl` records a
> single run, verdict **PASS** on all **12** gating criteria, zero deferrals,
> under `Production` + the durable M1.5 iPhone Secure-Enclave root (fingerprint
> `9ed016bec53df028`, byte-equal on the phone and every recomputation across
> all three passes). The run executed the runbook in order: the fleet up on the
> v1 (epoch-8) world → **epoch 9** (the first v2 ceremony, the durable five +
> the fsn1 relay row) → the per-box ATOMIC flips (mac → odin → fsn1, frigg held
> as the laggard) with the mixed fleet meshing intact (the v2 mac admitted the
> v1 odin+frigg by EndpointId) → the ceiling-strip arm → the embedded-coordinator
> opt-in + derived promotion + the v1-refusal feed → hel1 provisioned (a real
> Hetzner cx23 relay-only region, Let's Encrypt TLS) → **epoch 10** (adds hel1,
> distributed by odin's EMBEDDED coordinator with **fsn1's agora STOPPED**;
> zero seat config edits, zero restarts; odin's mesh-state inventory
> byte-identical pre/post the serving window) → the relay-homed dial (frigg
> UDP-blocked + pinned to hel1, mac↔frigg transiting hel1) → **epoch 11**
> (removes hel1; the sweep de-authorized the hel1-homed connection mid-flight,
> `relay_deauthorized` + wire close 5, within one tick) → hel1 de-authorized and
> the box deleted → the LAN-only arm (a co-located throwaway software-root pair,
> `AllowDevSoftware` STATED) → fsn1's boot file refreshed to epoch 11. End
> state: the durable five-member fleet, all-v2, epoch 11, fsn1-only ceiling.
>
> **As-built recasts (flagged per the 5.2 ruling, recorded not masked):**
> - **The laggard refuses by SIGNATURE, not by version name.** A v1 verifier
>   predates the 5.1 version-first gate, so a v2 snapshot fails its outer
>   signature check (the v2 domain label rebinds the signed bytes) —
>   `snapshot_rejected error="bad signature (chain to trusted root failed)"`,
>   the loud refusal + kept v1 set + still-meshing all intact. The
>   version-NAMING refusal is the v2-verifier direction, proven by the
>   `v1_refusal_arm` (v1 bytes → odin's v2 embedded gate → `unsupported snapshot
>   format_version`) and the committed v1-vector fixtures in the default gate.
> - **The de-authorization sweep landed as the recorded map-removal FALLBACK
>   shape, not a single clean tick.** The sweep de-authorized the hel1-homed
>   connection within one tick (`relay_deauthorized`, close 5, the live map
>   drop, the composed-hint strip), but it then FLAPPED on hel1: iroh 1.0.1's
>   cached relay path to the peer outlives `remove_relay`, and the vehicle was
>   artificially stuck on hel1 (`relay_selection=[hel1]` + UDP-blocked +
>   coordinator-isolated, so it never learned epoch 11 to move off) — exactly
>   the "path attribution may prove unreliable under 1.0 multipath; the
>   map-removal fallback floor" this PRD recorded in advance. The
>   de-authorization's PURPOSE (sever the authorized-relay path on epoch
>   advance) is proven; a real de-authorized peer also advances epoch and
>   moves off, so it does not re-home. Re-establishment via fsn1 (never hel1)
>   is proven once the vehicle is restored.
> - **The transparency arm's "insert_relay observed" is log-silent as built**
>   (`TapEvent::RelayReconciled` is `#[cfg(test)]`-only; set GROWTH emits no
>   production line). The live hel1 gain is proven behaviorally — the
>   relay-homed dial through hel1 + hel1's own relay-access records.
> - **The embedded-epoch-10 publish reached the serving seat by a direct
>   socket-addr hint** (`coord-publish --hint`, added to the m55 driver): with
>   fsn1's whole agora stopped, the serving seat had no relay path, so the
>   publisher dialed its LAN QUIC address directly. No product change — a
>   spike-runner reachability affordance.
>
> The kind set stays **51** (no `mesh.*` growth), no IPC tags, no proto/
> migration/dep change — the m55 runner is spike-workspace evidence machinery
> over the shipped 5.1–5.4 wire. Evidence: `results/M5.5.jsonl` +
> `spikes/iroh-mesh/src/{m55.rs,bin/m55.rs}`.

## The v2 rollout + fleet runbook (byzantion/5.5 prerequisites)

1. **MINT FIRST (ledger entry 3 — the inverted ordering, stated
   loudly):** do NOT deploy strict-v2 binaries fleet-wide before the
   ceremony — an upgraded seat refuses its v1 snapshot file at restart
   and boots deny-all. Order: code landed → phone updated → epoch +1
   ceremony (five members + fsn1 entry: `{name: "fsn1", url:
   "https://fsn1.relay.proxenos.systems", region: "eu-fsn1"}`) →
   per-box atomic flip (binary + snapshot file + restart), any order.
2. fsn1's flip refreshes BOTH the agora binary (the v2 verifier + the
   shared coord_server impl) and `boot_snapshot`; probe
   `fetch newer … verified=true` after (the 2.2 cutover recipe).
3. Keep each seat's `relay_urls = ["https://fsn1…"]` line — it is the
   documented bootstrap channel (harmless post-install; load-bearing on
   state-dir loss).
4. hel1 provisioning (relay-ONLY): the fsn1 box recipe minus agora —
   Hetzner cx23 hel1, `hel1.relay.proxenos.systems` A record
   (grey-cloud, the standing DNS rule; mind the homelab
   negative-cache gotcha — create the record before first query),
   ACME TLS-ALPN-01 on 443; NO member cert, NO agora config. The
   relay-homed dial arm needs one UDP-blocked peer (the m14
   `block-udp` dual-stack recipe).
5. The embedded-coordinator arm's serving seat: a durable seat
   (operator's pick at run time); `serve_coordinator = true` is written
   AFTER its v2 flip (binary-before-config, trivially satisfied by the
   rollout order).
6. Three phone passes (epochs +1/+2/+3 against the post-m44 baseline;
   the step-5 fingerprint comparison MANDATORY each pass); the epoch
   +3 request differs from +2 ONLY in the relay set — the diff must
   render as relay rows, member rows untouched (the 5.2 display
   property, verified live).
7. Post-run: delete the hel1 box via hcloud (the default; the operator
   may amend to keep it — keeping it needs NO seat work, which is the
   phase's thesis); update the relay-infra memory note.

## Staged annotations (applied at the named close, verbatim; nothing lands before the code/run it describes)

*At byzantion/5.1 close — invariants.md, the cert-format freeze bullet
(the "FROZEN at byzantion/1.2" text) is SUCCEEDED by:*

> The cert/snapshot formats are **v2 as of byzantion/5.1 (ADR 0019)**:
> every root-signed type (cert, snapshot, revocation) signs
> `LABEL || payload` under a per-type, per-version, NUL-terminated
> domain label (`future/0042` discharged — separation by construction,
> not field-layout accident); the snapshot payload carries the
> **authorized-relay set** (`RelayEntry { name, url, roles, region }`,
> tag 6 — authorization + service metadata, NEVER mesh peers; roles are
> closed bitflags, per-bit ignore-unknown; the empty set is the
> LAN-only posture). Verifiers are STRICT v2-only (v1 refused loudly by
> name — the retained v1 vectors are executable refusal fixtures). The
> byzantion/1.2 freeze DISCIPLINE continues at v2 verbatim: tags and
> label constants are append-only, verifiers reject unknown versions,
> and any further trust-affecting change is a v3 + a new ADR
> (`0042`-class riders fold in). The capability envelope is untouched
> (`ENVELOPE_FORMAT_VERSION` 1 — already domain-separated).

*At byzantion/5.1 close — `docs/future/README.md`, the 0042 Blocking
cell:* "**Resolved (byzantion/5.1, ADR 0019)** — all three root-signed
types sign under per-type domain labels; rode the v2 bump exactly as
recorded."

*At byzantion/5.2 close — invariants.md, the ceremony-request block:
"The ceremony request schema is version 2 (byzantion/3.3) …" is
REPLACED by:*

> The ceremony request schema is **version 3 (byzantion/5.2)**:
> `capability_pubkey` stays required per member (the v2 rules), and
> **`relays` is REQUIRED — may be empty** (LAN-only is explicit, never
> an omission accident; a stale v2 composer fails loudly instead of
> silently minting an empty ceiling). Proxenos Root accepts v3 ONLY
> (v1/v2 → `unsupportedVersion`, loudly, naming the version); relay
> entries pre-validate on-phone exactly as mint enforces (canonical
> https URL, unique names); the replay digest folds the relay block
> (version-interpolated domain prefix — v3 digests can never collide
> with v2 ledger entries); relay diffs render as their OWN rows, never
> member churn. The request stays epoch-free; the ledger mechanism and
> baseline monotonicity are unchanged (no second ledger).

> **Later (2026-11-16, #859):** LLM Root now accepts a ceremony member that
> holds no capability key. It mints that member's certificate with an empty
> capability slot, and it refuses a request that drops the recorded key of a
> member that stays in the mesh. A request can still drop a key by removing
> the member and adding its endpoint back as a new member: the approval
> screen warns when both are in one request, and shows no warning when the
> re-add comes in a later request (owed t9/51). A seat-side rule that a
> keyless member may only coordinate is planned, not built. The text above
> is left as it stood at this close. Recorded in the rulings ledger as
> rr-keyless-approval-1 and rr-keyless-c-1.
>
> **Later (2026-12-27, #1120):** LLM Root now also warns when the re-add
> comes in a later request, and names the last holder of every new or
> changed endpoint and capability key. It can't name one that a member
> gave up before the phone's key history starts; where it names nobody,
> the review says from which epoch on it holds earlier keys, or that it
> has no member list. Recorded in the rulings ledger as
> rr-operator-readd-later-3.

*At byzantion/5.3 close — invariants.md, the mesh block ADDs:*

> **The relay ceiling is enforced seat-side (byzantion/5.3, ADR
> 0019).** A seat's effective relay set = the snapshot's authorized set
> ∩ `relay_selection` (absent = all-authorized — the transparency
> default); config `relay_urls` is BOOTSTRAP-ONLY (honored at installed
> epoch 0; post-install an out-of-ceiling bootstrap relay is dropped
> loudly by URL). Peer-advertised relay hints (directory AND static)
> outside the ceiling are STRIPPED at dial time — never dial-refused
> (no DoS lever) — and the seat's self-published `relay_url` derives
> from the effective set. Within-posture ceiling changes apply LIVE
> (`insert_relay`/`remove_relay`); the 0↔n posture flip is
> stage-until-rebind (the recorded floor); de-authorized relays are
> sweep-covered within one poll tick. URL comparison is
> parsed-`RelayUrl` equality, never raw strings. Selection is mutable
> policy BENEATH the ceiling and can never widen it.

*At byzantion/5.4 close — invariants.md, the ALPN-registry
`proxenos/coord/1` row becomes:* "`proxenos/coord/1` (bound — the
coordination service: served by `proxenos-agora` AND, as of
byzantion/5.4, by the daemon supervisor IFF `serve_coordinator`
(fail-closed; ADR 0020); spoken client-side by every seat)"; *the
sentence "inbound `proxenos/coord/1` remains prohibited (`future/0043`
§7 — byzantion/phase-5 …)" is REPLACED by:*

> Inbound `proxenos/coord/1` on the daemon endpoint is SERVED as of
> byzantion/5.4 (`serve_coordinator`, default false — the phase-2
> tripwire retired deliberately with ADR 0020, exactly as the plan of
> record instructed).

*At byzantion/5.4 close — invariants.md, the base-coordinator block
ADDs:*

> **The coordinator serving half is embedded in proxd as of
> byzantion/5.4 (ADR 0020) — under the ZDR guard, structurally.** ONE
> state, ONE gate: the embedded coordinator serves the seat's OWN
> installed set/bytes (no second root, policy, or epoch); inbound
> `Publish` feeds the seat's install gate (`source = "publish"`,
> append-only) with the immediate sweep; served traffic (fetch/
> directory) is NEVER audited and emits NO MeshEvents — a per-fetch
> entry in the durable chain would itself retain the conceded metadata
> envelope; serving telemetry is tracing-level (target `agora`). The
> crate hosting the serving half (`proxenos-mesh`) takes NO
> `proxenos-store`/`proxenos-audit` edge — CI-pinned (the `cargo tree`
> deny-step; agora likewise). The RELAY half NEVER enters proxd
> (minimal blast radius — the standalone agora binary stays the
> infrastructure persona; coordinator-only mode is its formalized LAN
> shape). Coordinators self-advertise the append-only directory
> service string `coord`; seats derive coordinator fetch targets from
> membership ∩ directory (static `[[mesh.coordinators]]` = bootstrap +
> manual override). Coord serving is membership-admission-gated only —
> deliberately NO capability envelope (it distributes
> self-authenticating artifacts and exercises no authority).

*At byzantion/5.5 close (= the phase close):* CLAUDE.md — the phase-5
status entry (SHORT closed form), `workspace version **0.17.0**`
citation in the same commit as the bump (kinds citation UNCHANGED at
51); `docs/versioning.md` — the `0.17.0` row drops PLANNED; this PRD's
Status → CLOSED with the close text in the 5.5 milestone section; the
byzantion README marks phase-5 closed; `docs/future/README.md` — the
0043 Blocking cell records §1–§4 + §6(coordinator-only) + §7 resolved
at byzantion/phase-5 (§5 entitlement → phase-7 stands, §6 packaging
deferred with its trigger); invariants.md ADDs the graduation line:

> **Fleet discovery is recorded-live as of byzantion/5.5**
> (`results/M5.5.jsonl`): a relay region was authorized and later
> de-authorized by phone ceremony alone — zero seat config edits, zero
> seat restarts, the ceiling stripping unauthorized hints and the
> sweep tearing down de-authorized paths — and a proxd-embedded
> coordinator distributed an epoch with the standing relay's agora out
> of the loop, under `Production` + the durable SE root, with the
> serving seat's state dir byte-unchanged and the audit kind set
> untouched.

## Testing strategy

- **Hermetic (the default gate — stays iroh-free):** the entire 5.1
  format milestone (labels, refusal fixtures, relay-entry rules,
  vectors — the freeze suites are the standing bar); the effective-set
  / bootstrap-window / dial-filter tables (5.3); the install-gate
  parity table + proptest and the config parses (5.4);
  `ProxenosRootTests` runs on the operator's simulator lane (5.2, the
  standing recipe).
- **The CI mesh lane (grows):** the 5.3 two-daemon ceiling arms
  (seam-level relay assertions — hermetic runs have NO relay server;
  relay-homed dials are capstone-only, stated); the 5.4
  `coord_serving.rs` spine (serve/fetch/publish/notify/ZDR/derived
  promotion) + the agora regression matrix over the shared impl; the
  new ZDR `cargo tree` deny-step.
- **Recorded-live:** m55 (JSONL, runtime-computed pass,
  deferred-never-masks-pass; policy + hardware named; every claim
  naming its enforcing component — the criterion list in 5.5; the
  LAN-only arm dev-policy-stated).
- Property tests follow the standing convention (`*_proptest.rs` +
  sibling `*_table.rs`, `ProptestConfig::cases` in code).

## Acceptance criteria

1. Mesh-cert v2: all three root-signed types sign under per-type domain
   labels; the snapshot carries the relay set (tag 6, relays-only);
   verifiers are strict v2-only with the v1 refusal executable in the
   default gate; `future/0042` is discharged whole. (5.1; evidence: the
   freeze/refusal suites + vectors.)
2. Ceremony v3: `relays` required-explicit (empty = LAN-only, loudly);
   v1/v2 refused by name; relay diffs render distinctly; the replay
   digest folds the relay block; no second ledger. (5.2; evidence: the
   ProxenosRootTests arms + the on-device smoke.)
3. The ceiling is enforced at all three seat-side points (bind ∩,
   dial-time strip, bootstrap window) with parsed-URL equality;
   selection mutates beneath it without re-issue and can never widen
   it; the empty set is the LAN-only posture. (5.3; evidence: the
   tables + mesh-lane arms.)
4. Within-posture ceiling changes apply with zero config edits AND zero
   restarts; the 0↔n floor and the de-authorization teardown shape are
   recorded as shipped. (5.3 + m55; evidence: the transparency +
   de-authorization arms.)
5. proxd serves `proxenos/coord/1` IFF `serve_coordinator`,
   fail-closed, over ONE shared protocol implementation (agora's matrix
   green, wire byte-unchanged); the relay half's absence from proxd's
   dependency graph is CI-pinned. (5.4; evidence: parity + regression +
   the tree step.)
6. The ZDR guard holds structurally: no store/audit edge, served
   traffic un-audited and MeshEvent-silent, state dir byte-unchanged
   under serving, audit kinds STAY 51 with citations unmoved. (5.4 +
   m55 `zdr_arm`.)
   *Amended (2026-12-23, release-readiness/t13/215):* the state dir now
   changes in one place, the member list the seat keeps when it installs
   one. The `zdr_arm` record describes the build of its time.
7. Coordinator discovery composes: the `coord` flag published +
   consumed; a seat learns coordinators it never configured; static
   config is bootstrap + override for BOTH relays and coordinators.
   (5.4 + m55 `embedded_coord_arm`.)
8. `results/M5.5.jsonl` PASS on every gating criterion under
   `Production` + the SE root (the LAN-only arm dev-policy-stated);
   epochs sign baseline+1 each pass. (5.5.)
9. The host listener, egress proxy, IPC tag set, grant set, a2a op set,
   coord frame set, and the capability-envelope format are
   byte-untouched by this phase. (Evidence: the diffs + standing freeze
   tests.)
10. The gate stays green throughout; NO version bump before close; the
    close bumps to **`0.17.0`** with the CLAUDE.md citation in the same
    commit (after `cargo clean`).

## Risks and open questions

- **The rollout inversion is the phase's sharpest operational edge**
  (mint-first vs the phase-4 binary-before-config instinct — BOTH are
  real rules with opposite orderings, keyed on strict verifiers vs
  `deny_unknown_fields`). Mitigation: the runbook states it in step 1
  with the failure mode named; the laggard-refusal arm proves the
  mixed-fleet window live; the bootstrap `relay_urls` line survives
  state-dir loss.
- **A laggard seat's window is bounded by cert validity, not by the
  runbook** — a seat that never flips keeps meshing on the v1 epoch set
  until its certs expire, refusing every v2 push loudly. Accepted for a
  five-seat fleet (the refusals are chain-visible every poll); the
  org-era mitigation is the phase-6+ fleet UI surfacing them.
- **iroh path attribution for the de-authorization sweep clause** may
  prove unreliable under 1.0 multipath — the fallback floor
  (map-removal + forced re-dial at reconcile) is recorded IN ADVANCE
  and the 5.3 close states which shipped; the m55 arm asserts whichever
  shape is the shipped one.
- **The 0↔n posture flip requires a rebind** (no relay transport exists
  under `Disabled`) — recorded floor, WARN-logged, exercised in the
  LAN-only arm. §1 is satisfied (no config edits); a restart on the
  rare posture flip is honest.
- **The phone/device dev-loop** gates 5.2 (simulator suite +
  on-device smoke; the standing `ios/` recipe) — schedule the device
  window early; the fleet ceremony itself is 5.5's and needs the
  operator regardless.
- **Parallel-session merge adjacency with phase-4** (ten named sites:
  the `start()` ALPN vec, the services vec, the `Event` enum,
  `MeshFileConfig` + `empty_table()`, the lib.rs doc tables, the
  watcher pattern, the audit-count lockstep sentences, `SupervisorCore`
  fields, the joint runbook, the `InstalledSnapshot` move). All
  mechanical; resolution: phase-5 implementation lands REBASED on the
  post-4.4 tree and edits the post-4.3 text. No design conflict was
  found in planning.
- **fsn1 is a single point of coordination during its own flip** —
  mitigated by the file channel (first-class) and the flip being
  minutes-long; the embedded-coordinator arm afterwards proves the
  single-point era is over.
- **Scope-creep tripwire:** any pull toward entitlement/vouchers,
  selection UX, multi-region agora identity, agora packaging, or a
  second authority is phase-6/7 / recorded-trigger material — STOP and
  defer (the non-goals name every trigger). Any apparent need for a
  FURTHER format change (v3) is an ADR event, never a phase detail.
- **Open (deliberately deferred, recorded):** the §3 identity shape
  (trigger: a real second agora region); relay entitlement fields
  (phase-7; advisory-append vs bump rule recorded in ledger entry 4);
  per-event relay-policy audit kinds (the org-era trigger, audit-kinds
  rider); the per-authority snapshots map (returns with a second
  authority).

## What this phase does NOT cover

Relay entitlement + the voucher service (byzantion/phase-7 — 0043 §5);
the fleet UI incl. the relay-selection UX (byzantion/phase-6 — selection
ships config-only here); multi-region agora identity (0043 §3 — trigger:
a real second agora region; hel1 is deliberately relay-only); standalone
agora OCI packaging (0043 §6 item 2 — trigger recorded); any coordinator
push-only distribution (the poll backstop is permanent); a second mesh
authority / organizational roots (`future/0038` — the per-authority map
returns with it); session/cache affinity, hosted-cross-node, and every
other phase-4 deferral (their triggers unchanged); Windows seats
(`future/0036`); the revocation-ceremony producer (omission still
expresses retirement); any v3 format work (the v2 formats are byte-stable
from 5.1 — the freeze discipline continues).
