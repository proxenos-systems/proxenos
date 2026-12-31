# PRD: byzantion/phase-2 — Fleet coordination (the base coordinator: agora, automated membership distribution, the durable-root graduation)

> **Status: CLOSED 2026-07-06 at `0.14.0`** — all four milestones closed; the
> 2.4 close text (= the phase close) is in its milestone section.
> Spec ratified in the phase-planning session
> (operator sign-off on all seven forks, 2026-07-04 — the resolved-decisions
> ledger below); four milestones, the executable-spec pattern (each milestone
> section IS the spec the implementation session executes; the `e92e273`
> precedent).
> **Read first (verify against the tree — don't trust this PRD's summaries):**
> [ADR 0010](../../decisions/0010-coordinator-open-closed.md) (the base
> coordinator = cert distribution + discovery/signaling + relay, ONE component;
> the zero-knowledge licensing line), [ADR 0012](../../decisions/0012-zero-knowledge-boundary.md)
> (the boundary enumeration this phase implements against; §5 control-channel
> auth; §2 the conceded metadata envelope),
> [ADR 0014](../../decisions/0014-trust-posture-and-recovery-reservation.md)
> (the reserved recovery counter/epoch — discharged at snapshot scope by
> byzantion/1.2 ⑤; noted below), [ADR 0015](../../decisions/0015-mesh-transport-iroh.md) /
> [ADR 0016](../../decisions/0016-cert-format-multi-authority-reservations.md)
> (the FROZEN format; authority-scoped epochs), `invariants.md` "Mesh
> coordinator & device identity", `future/0041` (Track A starts here; the
> phase-4 non-foreclosure guards), `future/0038` (multi-authority is budgeted,
> not built), `future/0022`+`0040` (FleetPeer — byzantion/phase-3, NOT here),
> the byzantion/phase-1 PRD M1.5 close text (the honest-close gaps this phase
> discharges), `crates/proxenos-mesh` (the supervisor), `crates/proxenos-mesh-cert`
> (the frozen format + external-mint API), `spikes/iroh-mesh` (relay_server —
> the migration source; the m1x runner pattern), `ios/ProxenosRoot`.
> **Sequencing:** byzantion/2.1 → 2.2 are the serialized trunk (2.2 consumes
> 2.1's binary); 2.3 → 2.4 are hardware-gated, discrete, end-of-phase (the
> platform-milestone convention); 2.4 depends on 2.2 + 2.3.
> **Version:** NO bump during the phase (bump-at-close only). Close version:
> **`0.14.0`** — the next `0.x` minor (`docs/versioning.md`; the row is
> pre-written marked PLANNED; the close drops the marker).
>
> **Note (2026-11-26):** the fleet operations this phase built on
> `proxenos/a2a/1` (and its `a2a` service string and `mesh.a2a_*` audit kinds)
> moved to `proxenos/stoa/1`, `stoa` and `mesh.stoa_*` at release-readiness
> t13/104. This record is left as written.

## Phase summary

byzantion/phase-1 proved the transport and froze the trust format, but left
membership distribution manual: an operator drops a signed `snapshot.bin` on
every consumer's `snapshot_path` (and scp's it to the relay). Three recorded
phase-1 leftovers define this phase:

1. **The graduation trigger (ratified at M1.2/M1.5):** fsn1 moves to the
   durable Secure-Enclave root when the coordinator automates membership
   distribution — the phone signs, the coordinator distributes; SE +
   `Production`, whole (a policy hybrid is incoherent).
2. **The durable-root gap (M1.5 honest close):** the SE root has never signed
   epoch > 1 — Proxenos Root has no such flow.
3. **The distribution/enforcement split (H9, proven):** untrusted caches serve
   signed state; consumers re-verify against the pinned root under explicit
   policy. The coordinator is distribution + naming, NEVER enforcement and
   NEVER a signer.

This phase builds **agora** (`proxenos-agora`) — the ADR-0010 base coordinator
as ONE graduated workspace component: the embedded relay (promoted from the
spike), membership distribution over the frozen `SignedSnapshot` format, and
the advisory NodeAddr directory — then teaches proxd to consume it, teaches
Proxenos Root to sign epoch > 1, and closes with the capstone: the SAME M1.5
SE root signing new epochs that flow phone → agora → fleet with no consumer
file touches, and fsn1 graduating to SE + `Production` permanently.

Product frame (operator, recorded): the mesh sells itself — an app that
connects all of a customer's endpoints is a product in its own right, with
brokering/sandboxing able to launch as a beta layer. The infra binary is a
first-class product artifact, which is why the relay graduates now.

## Goals

1. **Automate membership distribution**: one publish reaches every configured
   consumer (daemons over the mesh; the relay in-process) with zero
   per-consumer file operations — hermetically proven and live-recorded.
2. **Graduate the base coordinator**: `proxenos-agora` (relay + distribution +
   directory) as an AGPL workspace crate + binary behind the mesh-style
   feature gate; fsn1 cut over to it.
3. **Zero-Data-Retention infra posture** (operator requirement): agora never
   persists received membership/directory state — RAM-only, deployment-injected
   boot state, designed for scale-up/down and rolling updates.
4. **Discharge the durable-root gap and the graduation trigger**: the M1.5 SE
   root signs epoch > 1; fsn1 ends the phase on SE + `Production`, permanently.
5. **First mesh audit kinds**: coordinator-delivered membership makes mesh
   lifecycle production-consequential on the seat — the M1.3 deferral's own
   named trigger fires, and the three `mesh.*` kinds land (43 → 46).

## Non-goals (each with its recorded trigger)

- **`Requestor::FleetPeer` / attribution over the mesh** (`future/0022`,
  `future/0040`) — byzantion/phase-3. No attribution machinery enters this
  phase; mesh audit events are kernel-initiated (all-`None` actors).
- **Binding `proxenos/inference/1` or `proxenos/a2a/1`**, and the cross-node
  model namespace — byzantion/phase-4 (`future/0041` Track A: the namespace is
  quasi-frozen the first time an external client reads it — its own ADR before
  any beta exposure). This phase publishes the NodeAddr `"presence"` flag only;
  the inference/a2a slots exist and stay unbound. NO model IDs or namespace
  strings anywhere in the directory schema.
- **Routing off presence or path data** — byzantion/phase-4 (advisory stands).
- **The fleet UI** (byzantion/phase-5); **billing** (byzantion/phase-6).
- **The phone-driven revocation ceremony** (external revocation-payload builder
  + app support) — trigger unchanged: the first operational need for a
  revocation (ban) that snapshot-omission (retirement) cannot express. The
  capstone proves teardown via omission; its close text says so.
- **Daemon↔daemon snapshot gossip** — members re-feed AGORA via fetch
  reconciliation, but daemons never serve `proxenos/coord/1` to each other.
  Agora down ⇒ members keep installed sets + keep meshing. Trigger: a
  demonstrated coordinator-availability need beyond that posture.
- **Multi-region agora / sibling-sync** — the mechanism is designed (the coord
  protocol pointed at siblings; `[[mesh.coordinators]]` is plural from birth)
  but a single instance ships. Trigger: the second region / the hosted tier —
  which also opens the recorded multi-region identity question (below).
- **Mesh on-by-default in proxd** — the feature-gate posture stands (the
  default `--workspace` gate grows no iroh). Trigger: the first release whose
  headline feature is mesh (likely the go-public packaging pass). Release
  artifacts build with the feature ON (the v1.0/phase-10 `desktop` precedent).
- **Multi-anchor verification / org authorities** (`future/0038`) — the store
  is authority-keyed from birth (ADR 0016 ⑤), but verifiers stay single-anchor.
- **Any trust-affecting wire change.** The cert/snapshot format is FROZEN; if
  any step in this phase appears to force one, STOP — that is a
  `format_version`/ADR event, never a phase detail.

## The resolved decisions ledger (operator sign-off 2026-07-04)

Seven forks were resolved in the planning session; the milestone specs below
apply them. Recorded here with rationale so the implementation sessions never
re-derive them.

**1 — Form factor: the combined base coordinator, `proxenos-agora`.** One
workspace crate + binary: embedded iroh-relay (graduated from the spike's
`relay_server.rs` + `MeshAccessControl`; the spike bin is deleted at
graduation — the `relay_deploy.rs` precedent; recorded JSONL evidence is never
touched) + membership distribution + the NodeAddr directory, roles
config-toggled (a pure relay and a relay-less LAN coordinator are both just
configs). This is ADR 0010's own definition — "cert distribution,
discovery/signaling, DERP-style relay" is ONE base-coordination component —
and the internal win is structural: relay admission and the served snapshot
share ONE verified `AuthorizedSet` install gate, in lockstep by construction.
Naming: polis names are reserved for generation codenames, so the component is
the **agora** — the gathering place + public notice board; the ALPN service
segment stays generic (`coord`) so the brand never freezes into the wire.
iroh-relay and its transitive tree enter the workspace behind the feature gate
and get the full `deny.toml` re-vet — THE dependency addition of the phase.
A proxd-embedded coordinator host stays possible later (the crate is
library-first); recorded trigger: demonstrated prosumer demand.

**2 — Transport: mesh-only, `proxenos/coord/1`, push-on-change + poll
backstop, any-member publish, join-packet bootstrap.** Agora's coordinator
half binds an iroh endpoint as an ORDINARY MEMBER (its own transport key and
phone-signed cert; zero-knowledge holds — it is a member, never an authority).
Admission IS ADR 0012 §5's mesh-trust-root-authenticated control channel;
HTTPS was rejected (a parallel client-auth invention, and unauthenticated
serving would disclose the member list to probers — against the
private-discovery posture). Fetch: poll at `snapshot_poll_secs` into the ONE
caller-owned install-iff-greater gate (file + coordinator sources; the highest
valid epoch wins; `snapshot_path` survives as the manual override). Push:
agora notifies live connections on every install; the client runs the SAME
fetch/install path — push is a latency optimization, NEVER the only path.
**Bidirectional epoch reconciliation:** the fetch request carries the client's
installed epoch, and a server BEHIND the claim pulls the snapshot from that
member (verify + install-iff-greater + sweep, as always — the artifact is
self-authenticating, so every member is a re-feeder; this is why the ZDR
posture costs ~one poll interval of restart freshness instead of a disk
cache). Publish: any member; agora verifies on ingest against its pinned
anchor (hygiene, not trust — consumers ALWAYS re-verify, H9). Bootstrap: the
JOIN PACKET — root-pub + an initial snapshot (including the new node AND
agora) + the `[mesh]` config naming agora; structurally required (symmetric
admission means a deny-all fresh node refuses even agora), and it is exactly
today's file mechanism used once.

**Update (2026-12-29, #1172):** `proxd join` now writes a settings file of its
own, `join.toml`, which stands under `config.toml` and turns the mesh on as a
`[mesh]` table does.

**3 — Phone ceremony: the phone owns epoch monotonicity; QR-display in; the
revocation ceremony deferred.** The ceremony request stays a versioned JSON of
the FULL desired membership ({name, endpoint_id} pairs, composed Mac-side) —
it carries NO epoch and NO prior-snapshot context. Proxenos Root signs exactly
`last_signed + 1` against its own on-device baseline (epoch + member list);
the diff the operator approves is computed against the phone's OWN records,
never request-supplied context. All certs re-mint per ceremony (one presence
evaluation per batch; refreshes validity windows; keeps omission semantics
clean). Root-pub QR-DISPLAY (output-only channel authentication — the
recorded M1.5 fix; QR-scanning stays resisted) ships with it.

**4 — NodeAddr + the stateless/ZDR agora.** Schema and retention below (the
data inventory is its own section). Headline calls: NO `direct_hints` in the
published directory — member IPs never enter it (iroh's relay-assisted path
negotiation is the product posture — byzantion/1.4 ran with hints unset
everywhere — and mDNS covers the relay-less LAN case); names need nothing new
(device_uuid→EndpointId is already phone-signed in every cert — distributing
the snapshot IS the name map); `[[mesh.coordinators]]` is PLURAL from birth;
agora never writes received membership/directory state to disk.

**5 — Audit kinds: mint the three-kind daemon-side set now (43 → 46).** The
M1.3 deferral named coordinator-delivered membership as the audit-worthy
moment; this phase fires that trigger — a seat's authorization state now
changes with no operator action on-seat. Agora-side stays an operational
event stream (ZDR-shaped), never the seat's tamper-evident chain.

**6 — ee/ scaffolding now** (operator call): `ee/` as its OWN workspace (the
`ios/mesh-cert-ffi` quarantine idiom — the one-way license edge becomes
structural), containing `README.md` + `COMMERCIAL-LICENSE.md` and NO crates
(the first crate arrives with the first entitlement-gated feature). The
license TEXT is a legal artifact: explicit operator sign-off before merge;
rides the ADR-0009 legal checklist. Everything this phase BUILDS stays AGPL —
the whole agora surface is the zero-knowledge floor, structurally un-tierable.

**7 — Four milestones** (2.1 trunk · 2.2 cutover+run · 2.3 phone · 2.4
capstone), specs below; m2x runners continue the spike-workspace JSONL
discipline (runtime-computed pass, deferred-never-masks-pass, policy AND
hardware named per run).

**mDNS LAN discovery** (rider on fork 1, operator call): IN-PHASE,
default-ENABLED when mesh is on, config-off. Honest posture: the H4
zero-knowledge evidence concerned PUBLIC discovery surfaces (n0 DNS/DHT —
still absent; the zero-n0 claim survives untouched); mDNS is a deliberate
local-segment identity/liveness broadcast, admission-gated so safety-neutral.
Verify iroh 1.0.1's actual mDNS API against docs at milestone start — never
asserted from memory (the first-hour-verify rule).

## Architecture

```
   Proxenos Root (iOS, SE P-256 root — the ONLY signer)
        │ ceremony: request JSON in → diff vs ON-PHONE baseline
        │           → signs epoch = last_signed + 1 → export
        ▼
   operator's Mac ── publish (proxenos/coord/1, a member) ──┐
                                                            ▼
   ┌─────────────────────── proxenos-agora (fsn1) ───────────────────────┐
   │  ONE verified AuthorizedSet install gate (install-iff-greater)      │
   │    ├── relay half: embedded iroh-relay + MeshAccessControl          │
   │    │   (admission + proactive disconnect — in lockstep)             │
   │    └── coord half: iroh endpoint, ORDINARY MEMBER, serves           │
   │        proxenos/coord/1: fetch(+epoch reconciliation) · publish     │
   │        · push-on-change · NodeAddr directory (advisory, RAM)        │
   │  state: RAM-ONLY (ZDR). boot = read-only deploy file / SIGHUP;      │
   │  re-feed = any member's fetch claim; transport key = injected       │
   └─────────────────────────────────────────────────────────────────────┘
              │ push-notify + poll                 │ (relay traffic:
              ▼                                    ▼  opaque, content-blind)
   proxd mesh supervisor: [[mesh.coordinators]] source + snapshot_path file
   source → ONE caller-owned install gate → sweep every tick (unchanged)
   + NodeAddr self-publish ("presence") + derived dialing + mDNS (LAN)
```

The trust posture is unchanged from byzantion/phase-1: the phone-rooted chain
is the only binding authority; agora holds no root key, no device keys (only
its own transport key), never signs, and every consumer re-verifies every
snapshot against its own pinned anchor under its own explicitly-chosen policy.

## The agora data inventory + retention posture (normative for the ZDR claim)

What agora holds in RAM while running, what each item enables, and what its
compromise buys — ADR 0012's enumeration made concrete per-component. This
section is the checkable contract for the Zero-Data-Retention posture.

1. **The membership snapshot (one `SignedSnapshot` per authority —
   authority-keyed from birth, ADR 0016 ⑤).** Contents: the root public key,
   epoch, every member cert (human-chosen device names via `device_uuid`,
   `user_id`, role, validity windows, `EndpointId`, the capability-key slot,
   key provenance), the revoked-device list. *Enables:* admission (both
   halves share the one verified set), serving updates, directory pruning.
   *Compromise impact:* read-only metadata — the fleet roster, size, custody
   class, re-mint cadence. No forgery (no root key), no member impersonation
   (no device secrets), no decryption (no session keys), no rollback
   (consumers' install-iff-greater refuses). **The stated freshness
   limitation:** a withholding or freshly-restarted coordinator delays
   updates — a freshly-revoked peer stays admitted at seats until the update
   arrives by another channel; the reconciliation + poll bound this window to
   ~one poll interval. Stated, not implied.
   *2026-12-31: up to about 75 s more after a coordinator has refused the list
   for minutes (owed t9/189).*
2. **The NodeAddr directory.** `{endpoint_id, services, relay_url,
   published_at_unix}` — deliberately NO member IPs (the `direct_hints` field
   was dropped from the schema at ratification; the most sensitive candidate
   item turned out unnecessary). *Enables:* derived dialing, service
   discovery (the phase-4 seam). *Compromise impact:* service/liveness
   metadata for current members; nothing not already derivable from the
   snapshot + connection presence.
3. **Live connection state (mostly the relay half).** Who is connected, from
   which source address, relaying how many opaque bytes — ADR 0012 §2's
   conceded envelope, measured and archived at byzantion/1.4. Content stays
   opaque (E2E QUIC/TLS; no session keys). The event log's destination is
   deployment-configurable; a strict-ZDR deployment ships it off-box or
   disables it.
4. **Agora's own transport key** (deploy-injected secret — the one item that
   is the operator's, not the fleet's). Stolen, it permits posing as the
   coordinator: withholding, directory lies (advisory-only — wasted dials),
   and the relay MITM position (content-blind). It cannot mint membership —
   consumers verify against the ROOT. The three-keys blast-radius design.

**Structurally absent, RAM included:** member private keys, credentials,
inference traffic (never transits the coord service; the relay sees only
ciphertext), seat audit logs.

**The retention rule (invariant text staged below):** agora NEVER writes
received membership or directory state to durable storage. Intake channels:
(a) a read-only, deployment/operator-authored boot file (re-read on SIGHUP —
the fsn1 ops contract; the service never authors it), (b) mesh publish,
(c) fetch-reconciliation pulls from members, (d) future sibling-sync. Restart
⇒ deny-all until re-fed by the deploy channel, then current within ~one poll
interval of the first member contact. Steady-state fleet operation does not
depend on agora at all (members keep installed sets and keep meshing). ZDR is
retention-MINIMIZATION of the conceded metadata envelope — not a new
zero-knowledge claim.

**Recorded open question (trigger: the second region / hosted tier):** agora's
member identity under horizontal scaling — a shared service transport key
(iroh duplicate-EndpointId behavior UNVERIFIED) vs per-region phone-signed
certs (a ceremony inside autoscaling is unacceptable per-instance). The
authority-keyed store + plural client config keep both doors open; decide with
a real second region on real iroh docs.

## Implementation plan (milestones — each section is the executable spec)

**byzantion/2.1 — proxenos-agora + the daemon consumer (the trunk).**

> **Status: CLOSED 2026-07-05** (parts 1–5 + the close commit on
> `feat/byzantion-2.1-agora`; exit criteria verified in the closing commit
> body). Recorded deviations, all operator-visible: the mDNS mechanism is
> the external `iroh-mdns-address-lookup` crate (iroh 1.0 ships no in-tree
> mDNS — the recorded PRD risk resolved GO, deny-vetted) under the
> Proxenos-scoped service name `proxenosv1` (the operator-ratified flip
> from the `irohv1` default); table/proptest siblings live as modules
> inside consolidated test binaries (the macOS test-binary budget,
> operator-approved); ee/'s own workspace manifest arrives with the first
> crate (cargo refuses a member-less workspace); `COMMERCIAL-LICENSE.md`
> rides the close review for the ratified operator sign-off.

*What lands where:* a NEW workspace crate `crates/proxenos-agora` (library +
the `proxenos-agora` binary), empty under the default gate behind its own
`mesh`-style feature (`mesh = ["proxenos-mesh/mesh", …]`; the default
`--workspace` gate grows NO iroh/iroh-relay dependency); `proxenos-mesh` gains
the shared protocol types + the daemon-side consumer machinery;
`proxenos-daemon` gains config wiring only; `proxenos-audit` gains the three
kinds; `ee/` scaffolding (own workspace, no crates); CI lanes grow.

*Resolved shapes (the executor refines into a step plan, verifying seams
against the tree first):*

- **The agora crate**: migrate `MeshAccessControl`/`relay_access` + the
  embedded-relay serving from `spikes/iroh-mesh` (delete the spike's
  `relay_server.rs` bin in the same commit; `results/*.jsonl` untouched);
  iroh-relay enters `[workspace.dependencies]` optional/feature-gated with the
  full transitive `deny.toml` re-vet (the ADR 0015 graduation discipline; the
  `[graph].targets` wasm-exclusion precedent). Roles config-toggled: `[relay]`
  and `[coordinator]` sections in agora's own config file; either may be off.
  The coordinator half binds an iroh endpoint (via the `proxenos-mesh`
  supervisor machinery — mandatory `AdmissionHook`, ONE shared
  `Arc<RwLock<AuthorizedSet>>` with the relay half's access control) on
  **`proxenos/coord/1`** — the ALPN registry (append-only, in
  `proxenos-mesh/src/lib.rs`) grows its fourth entry, BOUND. Transport key:
  injected (the keyfile provisioned-seed adoption path), never generated
  server-side by default.
- **The coord protocol** (prost messages in `proxenos-mesh`, shared; message
  semantics are a two-way door behind the ALPN version — shapes indicative,
  tags append-only from birth): fetch{authority_claim, installed_epoch} →
  {newer snapshot | not-newer | send-me-yours (the reconciliation arm)};
  publish{snapshot} → {installed | refused(reason)}; notify{authority, epoch}
  (server-initiated on install — the push); directory publish{node_addr} /
  query → listing. Agora ingest = verify against the pinned anchor (its OWN
  `VerifierPolicy` config; absent = `Production`, the proxd rule — agora is a
  product binary, not dev infra) + caller-owned install-iff-greater + sweep
  (both halves).
- **RAM-only enforcement**: the agora store has NO persistence API — boot
  state comes from the read-only configured snapshot path (re-read on
  SIGHUP), runtime state from publish/reconciliation. A hermetic test asserts
  the state directory is byte-unchanged after ingest traffic.
- **The daemon consumer** (`proxenos-mesh` + `proxenos-daemon` wiring):
  `[[mesh.coordinators]]` (PLURAL; entries `{endpoint_id, relay_url?}`;
  file-only, as all `[mesh]` keys); the coordinator source feeds the ONE
  existing install gate alongside the file source (highest valid epoch wins;
  no precedence machinery); poll at `snapshot_poll_secs` + push-notify
  handling on the same fetch path; client-side reconciliation (answer
  send-me-yours). NodeAddr self-publish (`"presence"` only) on connect and on
  change. **Derived dialing**: the supervisor dials members present in
  `AuthorizedSet` ∩ directory (the static `[[mesh.peers]]` list survives as
  the manual override — its recorded phase-2 trigger, discharged); presence
  topology is full-mesh this phase (recorded trigger for smarter topology:
  fleet-scale pain / byzantion/phase-4 routing). **mDNS**: default-enabled
  when `[mesh]` is present, `lan_discovery = false` to disable; verify the
  iroh 1.0.1 API first. NOTE the seam: `register()`'s
  `debug_assert_eq!(conn.alpn(), PRESENCE_ALPN)` — daemon-side coord streams
  ride the CLIENT side of existing supervised connections; if inbound coord
  streams ever land on the daemon endpoint, that assert is the tripwire that
  routing must grow deliberately.

  **Update (2026-12-29, #1172):** `proxd join` now writes a settings file of
  its own, `join.toml`, which stands under `config.toml` and turns the mesh on
  as a `[mesh]` table does.
- **The three audit kinds** (`proxenos-audit`; count 43 → 46; the CI-checked
  doc counts move IN THE SAME COMMIT as the code — `docs_cite_current_*` is
  lockstep-enforced, unlike the narrative annotations staged at close):
  `mesh.snapshot_installed{epoch, members, authority, source}` (source ∈
  {file, coordinator} — append-only discriminants),
  `mesh.snapshot_rejected{reason, source}`,
  `mesh.peer_removed{peer_endpoint_id, epoch}` (once per peer per epoch,
  never per connection). (2026-10-21, release-readiness T8.3: once per
  DEPARTURE — a same-epoch ceiling heal can re-admit then later remove a
  peer within one epoch; see proto/audit_events.proto.) Kernel-initiated (all-`None` actors) until
  byzantion/phase-3 threads FleetPeer; payload fields append-only so
  requestor enrichment is additive. `// AUDITED:` markers ↔ registered
  payloads (the standing test).
- **ee/ scaffolding**: `ee/` own workspace; `README.md` (the tier boundary:
  the AGPL zero-knowledge floor below, entitlement-gated features above;
  ADR 0010); `COMMERCIAL-LICENSE.md` (source-available commercial pattern —
  **operator sign-off on the text before merge**; the ADR-0009 legal
  checklist item). NO crates. CI `license` job enforces BOTH directions (no
  AGPL headers under `ee/`; no commercial headers outside it). Root
  `deny.toml` untouched until the first `ee/` crate.

*Test matrix (hermetic — the grown CI mesh lane; the macOS test-binary budget:
consolidate into as few `tests/*.rs` binaries as the crate conventions allow;
proptest + table pairs for the non-trivial invariants):*

- `proxenos-agora`: ingest verify/refusal (outer-tamper, authority-mismatch,
  alien version, equal/lower epoch → refused, installed set kept); the
  RAM-only state-dir-unchanged assertion; fetch not-newer/newer arms;
  **reconciliation both directions** (client ahead → server pulls, installs,
  sweeps; server ahead → client installs); push-notify → client fetch on the
  same path; any-member publish accepted, non-member publish refused at
  admission; directory publish/query, about-self enforcement, prune on epoch
  advance; relay-half tests migrated from the spike (access control,
  install_and_sweep, proactive disconnect).
- `proxenos-mesh`: the coordinator source feeding the install gate beside the
  file source (highest-epoch-wins table); derived dialing (member in
  set+directory dialed; static override honored; non-member never dialed);
  NodeAddr publish-on-change; presence matrix untouched.
- `proxenos-daemon`: `[[mesh.coordinators]]` + `lan_discovery` parse/defaults
  in the DEFAULT gate (unconditional serde types, the M1.3 pattern).
- `proxenos-audit`: the three kinds registered; marker/count tests green with
  the doc citations updated in the same commit.
- mDNS: hermetic where CI runners allow; else a live-gated test (the
  established env-gate idiom) — never a silently-skipped default-gate pass
  presented as coverage.
- CI: agora joins the mesh lane (nextest + per-crate mesh clippy + mesh doc);
  the `license` job's ee/ boundary checks.

*Milestone non-goals:* no fsn1 deployment (2.2); no phone changes (2.3); no
sibling-sync implementation; no relay protocol changes beyond the migration.

*Exit (the executor verifies):* default `--workspace` gate green WITHOUT iroh;
the grown mesh lane green; the hermetic matrix above green incl. the
proptest/table pairs; kinds = 46 with doc lockstep; the spike builds green
minus its deleted relay bin (its own workspace, run manually); ee/ boundary
checks green; the ALPN registry doc updated (coord/1 BOUND); staged 2.1
annotations applied at milestone close.

**byzantion/2.2 — fsn1 cutover + the automated-distribution live run (m22,
recorded; `AllowDevSoftware` stated — software roots).**

> **Status: CLOSED 2026-07-05** (parts 1–2 on `feat/byzantion-2.2-fsn1-cutover`).
> The cutover executed 19:41:33Z: fsn1 runs `proxenos-agora` (release x86_64)
> as `proxenos-agora.service` — new `/etc/proxenos-agora` +
> `/var/lib/proxenos-agora` layout beside the old (ACME cache carried over, no
> re-issuance), the spike relay disabled-but-intact + a dated tarball as the
> on-box archive/rollback; boot `members=6 epoch=1` (the fresh m22 provision —
> agora + the publisher `pub` are members; the m14 identities are dead at the
> relay); cutover probe recorded (`fetch newer epoch=1 verified=true` through
> the relay). `results/M2.2.jsonl` PASS on all nine criteria (push 0.33–0.59 s
> vs the 15 s gate at a 60 s poll; relay lockstep 0.25 s; re-feed 31.7 s;
> both rejection flavors on mac's chain). Recorded deviations + findings, all
> operator-visible: `mesh.snapshot_rejected` is structurally unproducible on a
> seat over the healthy pipeline (file-tick dedup on last-read bytes; agora's
> hygiene gate + the epoch-compared fetch), so the run carries a STAMPED
> post-ZDR fault-inject phase on mac (garbage → decode reject; restore →
> rollback reject; file ends byte-identical; named in the JSONL, no-touch
> computed over the distribution+ZDR windows); live-vs-hermetic finding — the
> survivors' code-2 sweep close did not surface on the omitted side
> (best-effort CONNECTION_CLOSE; keepalive death instead), while its refused
> redials name the enforcing component explicitly (`peer_closed(code=1,
> "unauthorized: endpoint not in mesh membership")` — criterion 4's evidence
> model keys on those); cross-LAN mDNS lookup did not resolve in the pre-run
> smoke (derived dialing rode the directory relay path; non-load-bearing).
>
> **Note (2026-11-26):** From release-readiness t8/11 (PR #880), a seat leaves a relay-carried dial from a non-member unanswered, before the handshake. What a removed seat now sees is owed release-readiness t8/14. The byzantion/2.2 and 2.4 records here are left as written.

*Operational (never a test dependency):* fsn1 redeploys `proxenos-agora`
replacing the spike-built `relay-server` (the M1.2 atomic rollout recipe:
stop → binary + config + root-pub + read-only boot snapshot → start; the
relay-server's `/etc/proxenos-relay` layout migrates; the old binary+config
archived on-box). A Mac-side publisher command lands in the spike workspace
(the m2x runner family) — the ceremony's distribution leg.

*The recorded run (`results/M2.2.jsonl`; the m13 attribution discipline on
the new channel — every install must attribute to the COORDINATOR source, so
consumer `snapshot_path` files are deliberately left stale/absent):* real
mesh-built proxd seats (composition fixed at milestone start — the
stale-inventory lesson) + fsn1 agora. Sequence: fresh provision (software
root, epoch 1, agora a member) → fleet up through fsn1 (relay + coord halves)
→ publish epoch 2 (a member omitted) from the Mac → observe: push-notify +
poll installs on every seat with `source=coordinator` (files untouched); the
omitted member's connections torn down fleet-wide (the sweep, the existing
audit-bearing enforcement) and its redial refused; relay admission in
lockstep (agora's own sweep disconnects it at the relay). Then the ZDR
criterion: restart agora against the STALE epoch-1 boot file → the first
member poll's reconciliation re-feeds epoch 2 (`send-me-yours` exercised
live) → a probe fetch confirms agora serves epoch 2. Falsifiable criteria
(runtime-computed): `coordinator_source_install` (per seat),
`push_latency_within_poll_bound`, `omitted_member_torn_down`,
`omitted_redial_refused`, `relay_lockstep_disconnect`,
`stale_restart_reconciled`, `audit_kinds_recorded` (the three kinds present
on a seat's chain with correct payloads), `policy_named`, `no_consumer_file_touches`.

*Milestone non-goals:* no SE root (2.4 — this run is software-root, stated);
no phone involvement.

*Exit:* the cutover recorded (fsn1 journal: agora serving relay + coord);
`results/M2.2.jsonl` PASS on every gating criterion; the staged 2.2
annotations applied; phase acceptance criteria 1–3 dischargeable.

**byzantion/2.3 — Proxenos Root: the epoch>1 ceremony + root-pub QR-display
(hardware-gated, discrete).**

> **Status: CLOSED 2026-07-05** (parts 1–5 on `feat/byzantion-2.3-root-ceremony`).
> Layer 1: `snapshot-2.bin` pinned — the ceremony re-mint shape (cert A
> retained, B omitted); regeneration left every pre-existing vector
> byte-identical. App: the versioned ceremony request (v1,
> reject-unknown-versions from birth; `ceremony_id` — see the recorded
> deviation), the keychain baseline (the SE root blob's service +
> accessibility class, one lifecycle), the diff screen vs the phone's OWN
> baseline, sign at exactly `last_signed + 1` under one presence evaluation,
> `snapshot-<epoch>.bin` export, the baseline-loss loud-warning +
> manual-confirmation path, and the output-only root-pub QR + short
> fingerprint. Layer 2: `swift-snapshot-2.bin` — the snapshot payload rebuilt
> from the COMMITTED cert bytes, byte-compared, and `Production`-verified at
> epoch 2 in the DEFAULT gate. Swift suite green on the simulator (26 cases,
> software P-256; operator accepted the runs as the record); the full gate
> PASSED. Device: deployed to the operator's iPhone 17 Pro (iOS 26.5.2) —
> the loss path rendered as designed (the M1.5 root predates the baseline
> store), the QR-sheet fingerprint matched the archived M1.5 root-pub by the
> runbook recipe (`9ed0 16be c53d f028`), and NO signature was completed:
> the real baseline stays unset, so 2.4's ceremony takes the one-time loss
> path (confirm last-signed = 1) and its epoch-2 numbering holds.
> RECORDED DEVIATION (operator-reviewed): the request carries a required
> fresh `ceremony_id` folded into the replay digest — without it a
> validity-refresh re-mint (identical membership, fresh validity windows)
> would be indistinguishable from a replay and refused; the staged
> annotation was applied with the matching one-line amendment. ZERO wire
> change held: no proto/format/API/FFI change — Rust-side, tests + committed
> vectors only. Workspace stays 0.13.0; kinds stay 46.

*App scope (Swift, `ios/ProxenosRoot`; ZERO wire change — the external-mint
API already builds arbitrary-epoch snapshots; if any step appears to force a
wire change, STOP: format_version/ADR event):* load the existing SE root
(the M1.5 keychain blob); the versioned ceremony-request JSON (reject-unknown
versions — versioned from birth); the on-device baseline (last-signed epoch +
member list); the diff screen (vs the phone's OWN baseline, never
request-supplied context); sign at exactly `last_signed + 1` under one
presence evaluation (batch re-mint, the shared-`LAContext` design); export
`root-pub.sec1` + `snapshot-<epoch>.bin`; baseline-loss = loud warning +
manual epoch confirmation, never a guess. Root-pub QR-display + short
fingerprint (output-only; no camera/scanning code enters the app).

*Test matrix:* Swift suite (operator-run, software P-256 keys — the simulator
has no SE): monotonic-guard table (replayed lower request refused;
baseline-loss path warns), diff computation, epoch>1 snapshot bytes verified
by the production crate via the fixture pipeline; the committed Swift fixture
extended to an epoch-2 snapshot, byte-compared + `Production`-verified by the
DEFAULT-gate Rust test (the layer-2 vector discipline). Rust-side: an epoch>1
external-snapshot golden vector (layer 1) if not already pinned.

*Milestone non-goals:* no revocation UI/builder (deferred, trigger intact);
no QR scanning; no app-store/packaging work (`future/0041` §1 unchanged).

*Exit:* app deploys to the operator's iPhone; Swift suite green
(operator-run); the extended fixtures green in the default gate; the ceremony
runbook (in the PRD's runbook section at close) carries the independent
fingerprint-comparison step.

**byzantion/2.4 — the CAPSTONE: the durable-root graduation run (m24,
recorded; hardware-gated; its close IS the phase close, `0.14.0`).**

> **Status: CLOSED 2026-07-06** (= the phase close). The recorded run
> (`results/M2.4.jsonl` PASS — every gating criterion evaluated, zero
> deferrals; window 01:30–02:07Z): the SAME M1.5 SE root (Loki iPhone 17
> Pro; fingerprint `9ed0 16be c53d f028`, byte-equal issuer, both exports
> `Production`-verified against the archived M1.5 root-pub) signed
> **epoch 2** via the ONE-TIME loss path (operator confirmed last-signed=1;
> 6 members incl. agora + pub; 0.7 s under one Face ID) and **epoch 3** via
> the normal diff path (exactly "−hetz"; 0.5 s). Fleet mac/odin/frigg/hetz
> (frigg the ratified deck replacement, operator input 2026-07-05) came up
> through fsn1 with `verifier_policy` ABSENT everywhere; epoch 3 installed
> `source=coordinator` on every survivor in 0.5–1.0 s against a 60 s poll,
> seat files untouched, zero rejections; hetz torn down fleet-wide
> (`reason=revoked`), its redials refused `code=1` naming the admission,
> agora's relay sweep in lockstep at 328 ms. The replayed epoch-2 request
> was refused ON-DEVICE naming epoch 2. fsn1 GRADUATED PERMANENTLY: boot
> snapshot = the epoch-3 export; a restart re-served epoch 3 under
> `Production` (`fetch newer epoch=3 verified=true`, re-probed at close);
> the software-posture archive RETIRED on-box (spike-relay unit + binary +
> config + state + tgz removed; `/root/m15-se-artifacts` preserved;
> off-box copy in `~/m24-artifacts/fsn1-retired/`) — NO restore path
> remains. RUN-SURFACED, fixed on-branch (`ddc2af3`, with tests; Swift
> suite 34/34 green in-session): the app's alert path rendered
> `String(describing:)`, so every designed `LocalizedError` message was
> unreachable — the live refusal alerted the bare enum case
> ("alreadySigned(epoch: 2)", verbatim in the JSONL). RUN-SURFACED,
> recorded for the operator-led UX pass: post-sign the button re-arms as
> "Approve & sign epoch N+1" — mechanically guarded by the replay ledger,
> but a modal/dismiss flow is warranted. FINDING: the omitted side saw the
> survivors' code-1 closes DIRECTLY this run (2.2 recorded keepalive
> death) — both shapes are valid evidence. Honest-close (carried): NO
> revocation ceremony ran (omission only — the epoch-3 re-mint simply
> omits the cert; the revocation-list ceremony trigger stays intact);
> single-instance agora (multi-region identity stays the recorded OPEN
> question); `Requestor::FleetPeer` attribution stays byzantion/phase-3.
> ZERO wire change held: no proto/format/API change; kinds stay 46.
>
> **Note (2026-11-27):** From release-readiness t8/11 (PR #880), a seat leaves a relay-carried dial from a non-member unanswered, before the handshake. What a removed seat now sees is owed release-readiness t8/14. The byzantion/2.2 and 2.4 records here are left as written.

*What it proves — three phase-1 leftovers in one recorded run:* the
durable-root gap (the SAME M1.5 SE root signs epochs 2 and 3), automated
distribution under `Production` (the phone signs, agora distributes), and the
graduation trigger (fsn1 permanently on SE + `Production`).

*Sequence:* (0) prep — fleet composition fixed (real seats + agora as a
member); device transport keys Mac-side; the ceremony request composed.
(1) The phone ceremony: Proxenos Root, holding the M1.5 root (gating
criterion: issuer public key byte-equal to the archived M1.5
`root-pub.sec1`), signs **epoch 2** — the re-root of the real fleet; the QR
fingerprint comparison performed and recorded. (2) Re-root deployment: join
packets out-of-band to every seat + agora's read-only boot state +
`verifier_policy` ABSENT everywhere (the `Production` default, live);
fleet Up through fsn1. (3) **Epoch 3 — the automated loop:** a live
membership change (one member added or omitted) signed on the phone →
published from the Mac → agora distributes → every seat installs
`source=coordinator` with NO consumer file touches; teardown observed if an
omission (attribution to the daemon, the M1.3 discipline). (4) The monotonic
guard, live: the epoch-2 request replayed to the app → refused ON-DEVICE.
(5) fsn1 STAYS SE + `Production` — no restore; the SE artifacts become the
standing posture; the software-posture archive retired on-box.

*Falsifiable criteria (gating):* `same_root_as_m15` (byte-equal issuer),
`epoch2_fleet_rerooted`, `production_policy_named` (every `mesh_started`
line, key absent), `epoch3_coordinator_distributed` (per seat, files
untouched), `phone_monotonic_guard_refused`, `qr_fingerprint_compared`,
`graduation_persisted` (post-run: fsn1 serving the SE root under
`Production` — checked again at close). Recorded non-gating: hardware
identity (the honest-close naming), ceremony timing/UX notes, artifact
archive paths.

*Milestone non-goals:* no revocation-list ceremony (omission only — stated in
the close text); no multi-instance agora.

*Exit = the PHASE close:* `results/M2.4.jsonl` PASS on every gating
criterion; the staged close annotations applied; **the closing merge bumps
the workspace to `0.14.0`** (CLAUDE.md citation in the same commit,
CI-enforced; `cargo clean` before the bump rebuild — the recorded
convention); the versioning.md `0.14.0` row drops its PLANNED marker; the
honest-close list carries: no revocation ceremony, single-instance agora,
multi-region identity open, and anything the runs surfaced.

## The ceremony runbook (byzantion/2.3)

The operator procedure for every epoch ceremony — 2.4's capstone runs
exactly this against the real fleet. The transfer channel (AirDrop) is
UNAUTHENTICATED by design; the ceremony's trust comes from the phone's own
baseline (the diff + monotonic guard) and from step 5 — never from the
channel.

1. **Compose the request (Mac).** A v1 ceremony-request JSON: the FULL
   desired membership, a fresh `ceremony_id` (`uuidgen`), no epoch, no
   prior-snapshot context:

   ```json
   {
     "version": 1,
     "ceremony_id": "<uuidgen>",
     "members": [
       { "name": "mac",  "endpoint_id": "<64 lowercase hex>" },
       { "name": "odin", "endpoint_id": "<64 lowercase hex>" }
     ]
   }
   ```

   Reusing an old request file is refused on-device (the replay ledger
   names the epoch it signed); an unchanged fleet re-mints under a fresh
   `ceremony_id` (the validity refresh).

2. **Transfer.** AirDrop the JSON to the phone; open in Proxenos Root
   (Import ceremony request).

3. **Review the diff — against the phone's records, not the request's
   claims.** The baseline line names the epoch it will sign
   (`last_signed + 1`). Verify every `+`/`−`/`~` row against intent: an
   unexpected re-addition is a membership rollback attempt; an unexpected
   `~` is a key substitution. Decline by not signing.
   *Baseline loss* (red warning): the app cannot show removals or
   changes — confirm the last-signed epoch from operator records
   (independent of the request), toggle the confirmation, and treat the
   diff as untrustworthy: verify the full member list manually.

4. **Approve & sign.** One presence evaluation (Face ID) authorizes the
   whole batch re-mint. Export `root-pub.sec1` + `snapshot-<epoch>.bin`
   via the share sheet back to the Mac.

5. **The independent fingerprint comparison (MANDATORY — never skip).**
   On the Mac, over the RECEIVED file:

   ```
   shasum -a 256 root-pub.sec1 | cut -c1-16
   ```

   On the phone: Root → "Show root key QR + fingerprint". The 16 hex
   characters must match, compared by reading the phone screen — a
   channel that is not the file transfer. For a byte-level check, scan
   the QR with any external reader (the app only displays; scanning
   stays out of the trust-critical app) and compare against
   `xxd -p root-pub.sec1 | tr -d '\n'`. On any mismatch the artifacts
   are discarded — the transfer channel was tampered with.

6. **Distribute.** The exported snapshot feeds `coord-publish publish`
   unchanged (the 2.2 leg); consumers install iff-greater after their own
   verification. The phone's part ended at step 5.

## Staged annotations (applied at the named close, verbatim; nothing lands
before the code/run it describes — EXCEPT the audit-kind counts, which are
CI-lockstep with the 2.1 code commit)

*At byzantion/2.1 close — invariants.md "Mesh coordinator & device identity"
ADDs:*

> **The base coordinator is distribution + naming — never enforcement, never
> a signer (byzantion/2.1, `proxenos-agora`).** Agora joins each mesh as an
> ORDINARY member (its own transport key + phone-signed cert; no root key, no
> other device's key) and serves the authority-keyed latest `SignedSnapshot`
> over `proxenos/coord/1`. It verifies on ingest against its pinned anchor
> and applies the caller-owned install-iff-greater — hygiene, not trust:
> consumers ALWAYS re-verify against their own pinned root under their own
> explicit policy (H9). Any member may publish (the artifact is
> self-authenticating). Push-on-change is a latency optimization, NEVER the
> only path — the poll is the reconcile backstop, and fetch reconciles BOTH
> directions (a server behind a client's claimed epoch pulls from that
> member). **Agora never persists received membership or directory state**:
> RAM-only; boot state is deployment-injected and read-only to the service;
> the event-log destination is deployment-configurable. The freshness
> limitation is stated: withholding or a stale restart delays updates within
> the poll/reconciliation bound; it can never forge, roll back, or re-admit
> past consumers' own verification.

> **The NodeAddr directory is advisory — never authorization, never
> identity.** Entries are self-published about-self by members —
> `{endpoint_id, services (ALPN-segment strings; the service-string registry
> is append-only), relay_url, published_at}` — and NEVER carry member IPs
> (`direct_hints` lives only in the operator's `[[mesh.peers]]` config).
> Agora prunes non-members on every epoch advance. Names derive from the
> VERIFIED snapshot (device_uuid→EndpointId is phone-signed in the cert) —
> the published map is a view of signed membership, never a coordinator
> assertion. Consumers MUST NOT gate authorization, admission, or identity on
> directory content.

*At 2.1 close — invariants.md mesh-supervisor bullet gains:* "byzantion/2.1
added the coordinator source (`[[mesh.coordinators]]`, plural, file-only)
beside the file source — both feed the ONE caller-owned install gate; derived
dialing from membership ∩ directory (the static list is the manual override);
mDNS LAN discovery default-on when mesh is on (`lan_discovery = false` to
disable) — a stated local-segment broadcast concession, admission-gated; the
ALPN registry grew `proxenos/coord/1` (BOUND)."

*At 2.1 close — invariants.md Audit section:* the kinds line moves 43 → 46
naming the three `mesh.*` kinds and their append-only discriminant sets
(`source` ∈ {file, coordinator}); "mesh audit events are kernel-initiated
(all-`None` actors) until `Requestor::FleetPeer` (byzantion/phase-3);
payload growth is append-only." *(Count lines land with the code commit —
CI-enforced; the narrative lands at close.)*

*At 2.1 close — invariants.md "Licensing & contribution" + CLAUDE.md:* the
"`ee/` does not exist yet" sentences become "`ee/` exists as of byzantion/2.1
as scaffolding in its OWN workspace (structural one-way edge; no crates yet;
`COMMERCIAL-LICENSE.md` governs; the CI license job enforces the boundary
both directions; root `deny.toml` learns the `LicenseRef` when the first
`ee/` crate lands)."

*At 2.1 close — CLAUDE.md mesh block gains ONE line:* "the base coordinator
`proxenos-agora` (byzantion/2.1) is distribution + naming, never
enforcement/signing — ordinary-member admission, RAM-only ZDR state,
verify-on-ingest + caller-owned install-iff-greater, push never the only
path, the directory advisory-only (no member IPs) — full text in
invariants.md"; the ALPN line marks coord/1 bound; the kind-count citations
(already moved with the code commit) stand.

*At 2.2 close — ADR 0012 (after the Status header):* "✅ **Implemented at
byzantion/2.1–2.2 (`proxenos-agora`):** the base coordinator is built against
this enumeration — the data inventory + retention posture in the
byzantion/phase-2 PRD is the per-component realization; the recorded
automated-distribution run is `results/M2.2.jsonl`." *ADR 0010 (Status
header):* "ee/ scaffolding created at byzantion/2.1 (own workspace, no
crates); the base coordinator shipped AGPL in-workspace at byzantion/2.1–2.2
as decided."

*At 2.3 close — invariants.md mesh section ADDs:*

> **The signer owns epoch monotonicity (byzantion/2.3).** Proxenos Root signs
> exactly `last_signed + 1` against its own on-device baseline (epoch +
> member list); a ceremony request carries desired membership plus a fresh
> ceremony id (replay identity, nothing more) — never an epoch, never
> prior-snapshot context — so the authority cannot be replayed into signing a
> rollback, and the operator-approved diff is computed against the phone's
> OWN records. A replayed request artifact is refused mechanically (the
> on-device ledger names the epoch it signed); an unchanged membership under
> a fresh ceremony id is the validity-refresh re-mint, not a replay. On
> baseline loss the app warns loudly and requires manual epoch confirmation;
> it never guesses. Root-pub QR-DISPLAY is the ceremony channel
> authentication (output-only; QR-scanning stays out of the trust-critical
> app).
>
> *(As applied at the 2.3 close: the staged text's "desired membership only"
> gained the ceremony-id clause — the recorded 2.3 deviation.)*

*At 2.4 close (= the phase close):* CLAUDE.md: the byzantion status entry
replaced by the short CLOSED form (2–6 lines; the maintenance rule) +
workspace version citation → `0.14.0` in the same commit; the mesh block
gains ONE line — "fsn1 is GRADUATED (byzantion/2.4): the standing relay runs
the durable SE root under `Production`, membership distributed by agora — the
M1.2/M1.5 graduation trigger discharged (`results/M2.4.jsonl`)".
versioning.md: the `0.14.0` row drops PLANNED. This PRD: Status → CLOSED;
the byzantion README marks phase-2 closed.

## Testing strategy

Hermetic: the default gate stays iroh-free; the CI mesh lane grows the agora
lanes (nextest + per-crate mesh clippy + mesh doc) beside the existing
ipc/mesh/daemon lanes; proptest + table pairs for the reconciliation and
install-gate invariants; the audit lockstep tests. Operator-run: the Swift
suite (2.3). Recorded-live: m22 + m24 in the spike workspace (the m1x
runner machinery reused; JSONL, runtime-computed pass,
deferred-never-masks-pass; policy and hardware named per run; attribution
designed per run so every claim names its enforcing component).

## Acceptance criteria

1. **Automated distribution end-to-end:** one publish reaches every
   configured consumer (daemons via the coordinator source, the relay
   in-process) with zero per-consumer file operations — hermetic + recorded
   (`results/M2.2.jsonl`).
2. **The graduated base coordinator:** `proxenos-agora` (relay + distribution
   + directory) in the workspace behind the feature gate; the default gate
   iroh-free; the deny-vet done; the spike relay bin deleted; fsn1 running
   the graduated binary.
3. **The ZDR posture holds:** no service-authored persistence of received
   membership/directory state (code-inspectable: no persistence API; the
   hermetic state-dir assertion) and the stale-restart reconciliation
   recorded live.
4. **Audit kinds 46:** the three `mesh.*` kinds registered, marker-matched,
   doc-lockstep, and observed on a seat's chain in the m22 run.
5. **The phone signs epoch > 1** with the on-device monotonic guard and
   QR-display, Swift-suite-covered and exercised live (the replayed-request
   refusal recorded).
6. **The graduation:** the SAME M1.5 SE root's epochs 2 and 3 distributed by
   agora fleet-wide under `Production`; fsn1 permanently SE + `Production`
   (`results/M2.4.jsonl`; hardware named).
7. **ee/ scaffolding** exists with the CI boundary enforced both directions
   and the operator-signed license text.
8. The gate stays green throughout; NO version bump before close; the close
   bumps to **`0.14.0`**.

## Risks and open questions

- **iroh-relay's transitive tree in the workspace** — the deny-vet may
  surface new license/duplicate findings beyond the spike's lockfile
  (invisible to root cargo-deny until now); budget the vet at 2.1 start; the
  `[graph].targets` precedent handles wasm-only stragglers.
- **iroh 1.0.1 mDNS API** — unverified against docs; the first-hour-verify
  rule applies at 2.1 start. If the API can't scope to the local segment
  cleanly, the default-on call reopens as an operator decision.
- **The register() ALPN assert** — daemon-side coord traffic is designed
  client-side precisely so the presence-endpoint routing doesn't grow; if
  implementation finds a need for inbound coord streams on the daemon, stop
  and re-ratify (the assert is the tripwire).
- **`COMMERCIAL-LICENSE.md` text** — a legal artifact; operator sign-off is a
  merge gate for the ee/ scaffold; the deeper legal pass stays on the
  ADR-0009 go-public checklist.
- **Multi-region identity** (recorded above) — out of phase; do not let 2.1
  implementation half-decide it (no shared-key convenience hacks).
- **The freshness window** — stated in the inventory section; the m22
  stale-restart criterion is its measured realization. If the recorded bound
  materially exceeds one poll interval, the push/poll knobs get revisited
  before close.
- **fsn1 capacity** — agora adds the coord half to the cx23; the M1.1 H3c
  numbers say headroom is ample (44% CPU at synthetic load); the m22 run
  records the co-hosted posture.

## What this phase does NOT cover

Cross-machine identity/attribution (`future/0022`/`0040` —
byzantion/phase-3); fleet-aware routing + inference-over-mesh + the model
namespace ADR (byzantion/phase-4); the fleet UI (byzantion/phase-5); billing
(byzantion/phase-6); the phone-driven revocation ceremony (trigger recorded);
seed-escrow recovery (`future/0035`, ADR 0014 — the coordinator-cache
counter/epoch reservation was discharged at snapshot scope by byzantion/1.2
⑤; nothing further lands here); org key authority (`future/0038`); any
cert/snapshot wire change.
