# PRD: byzantion/phase-3 — Cross-machine identity and audit (Requestor::FleetPeer + the signed capability envelope)

> **Status: CLOSED 2026-07-07 at `0.15.0`** (the byzantion/3.4 close IS the
> phase close — the close text is the 3.4 milestone section's blockquote).
> Spec was ratified in the phase-planning session (operator sign-off on all
> six forks, 2026-07-05 — the resolved-decisions ledger below); four
> milestones, the executable-spec pattern (each milestone section IS the
> spec the implementation session executes; the `0556d93` precedent).
> **Read first (verify against the tree — don't trust this PRD's summaries):**
> `future/0022` (the envelope seam, decided-on-paper), `future/0040` (the typed
> requestor — this phase is its named trigger 1), `future/0042` (domain
> separation — the pattern the NEW signed artifact adopts from birth),
> `future/0043` §7 (coordinator-in-proxd — phase-4, NOT here; the boundary),
> [Amendment 03](../../architecture/amendments/03-fleet-product-v1.md)
> Principle 14 (the Requestor design + the audit-aggregation co-spec),
> [ADR 0011](../../decisions/0011-device-cert-format-and-trust-chain.md)
> (keys are rotatable attributes; device-scoped identity),
> [ADR 0012](../../decisions/0012-zero-knowledge-boundary.md) (the
> data-inventory pattern — a new ingress writes its inventory rows),
> [ADR 0015](../../decisions/0015-mesh-transport-iroh.md) /
> [ADR 0016](../../decisions/0016-cert-format-multi-authority-reservations.md)
> (three keys distinct; the FROZEN cert format — the capability slot is
> consumed, never re-fielded), `invariants.md` "seat boundary", "requestor
> threading", and the mesh-supervisor block (the "no dispatch, no session
> mint, no attribution over the mesh until `future/0022`" sentence this phase
> discharges), `crates/proxenos-mesh` (supervisor + keepalive — the ALPN
> tripwire), `crates/proxenos-mesh-cert` (the frozen format; `capability_pubkey`
> tag 9; the golden-vector machinery), `crates/proxenos-capabilities`
> (`codec::encode_grant`; the a2a grant variants — in code, unseeded),
> `crates/proxenos-kernel/src/dispatch/mod.rs` (the QueryAudit arm + the
> "thread `Requestor`" contract comment), `ios/ProxenosRoot` (CeremonyRequest —
> the v1 schema this phase supersedes).
> **Sequencing:** byzantion/3.1 → 3.2 are the serialized trunk (3.2 consumes
> 3.1's envelope primitive); 3.3 is hardware-gated, discrete (depends on 3.1's
> artifact formats, not on 3.2); 3.4 is the capstone (depends on 3.2 + 3.3) and
> its close IS the phase close.
> **Version:** NO bump during the phase (bump-at-close only). Close version:
> **`0.15.0`** — the next `0.x` minor (`docs/versioning.md`; the row is
> pre-written marked PLANNED; the close drops the marker). Audit kinds move
> 46 → **49** at the byzantion/3.2 code commit (CI-lockstep counts), never
> before.
>
> **Note (2026-11-26):** the fleet operations this phase built on
> `proxenos/a2a/1` (and its `a2a` service string and `mesh.a2a_*` audit kinds)
> moved to `proxenos/stoa/1`, `stoa` and `mesh.stoa_*` at release-readiness
> t13/104. This record is left as written.

## Phase summary

byzantion/phase-2 automated membership distribution but deliberately kept the
mesh mute above the transport: supervised connections carry presence and
nothing else — no dispatch, no session mint, no attribution — and every mesh
audit event is kernel-initiated (all-`None` actors). Three standing design
commitments define this phase:

1. **The seat boundary is the mesh ingress** (v1.0/8r, Finding A): per-principal
   authentication for shared/multi-seat deployments lives at the mesh ingress —
   a verified `Requestor::FleetPeer` carried by the signed envelope of
   `future/0022` — never at the host listener. The boundary exists on paper;
   nothing enforces it because no mesh ingress exists.
2. **The envelope seam is decided-on-paper** (`future/0022`): the grant already
   has a stable protobuf wire form (`codec::encode_grant`); the gap is the
   Ed25519-signed wrapper (issuer + audience + validity) that makes a remote
   principal's authority non-forgeable. The signing key already has a fielded,
   attested, distinct cert slot (`capability_pubkey`, frozen at byzantion/1.2)
   — empty in every fielded cert today.
3. **The typed requestor's trigger fires** (`future/0040` trigger 1): the mesh
   ingress is the first requestor kind that is behaviorally distinct at
   dispatch. v1 correctly declined the enum (one live variant); this phase is
   the recorded moment it becomes real.

This phase builds the **signed capability envelope** (a new domain-separated
signed artifact in `proxenos-mesh-cert`, golden-vectored like the cert format),
lands the **typed `Requestor`** and threads it through dispatch, routing entry,
and the audit envelope, binds **`proxenos/a2a/1`** (reserved since
byzantion/1.3) with the first cross-node operation — a **cross-node audit
read** (`QueryAuditLog`, the existing `SystemMetadata`-gated RPC, served over
the mesh under envelope authority) — re-keys the fleet at **epoch 4** so every
DeviceCert carries a capability key (ceremony request v2), and closes with the
recorded m34 capstone: a real cross-node call on the graduated fleet under
`Production` and the SE root, with `Requestor::FleetPeer` attribution on the
serving seat's tamper-evident chain and every refusal arm exercised.

The first operation is chosen for its purity: the envelope wraps the SAME
grant the local gate demands (`SystemMetadata`), so the mesh ingress differs
from the local path in exactly two ways — how the grant arrives (signed
envelope vs session capability) and how the requestor is attributed
(`FleetPeer` vs `Session`). It is read-only, moves no credentials and no
inference bytes, and discharges Amendment 03's requirement that the
cross-node attribution shape and the audit-aggregation rule land as one spec.

## Goals

1. **The envelope primitive, frozen with vectors**: a new signed wrapper
   artifact (own `format_version`, reject-unknown, domain-separated from
   birth) in `proxenos-mesh-cert`, byte-pinned by golden vectors in the
   default gate — the `future/0022` seam made real.
2. **The typed `Requestor` lands** (`future/0040` trigger 1): `Session` /
   `Kernel` / `FleetPeer`, `#[non_exhaustive]`; the existing threading seam
   wrapped additively — actor columns stay, enrichment is append-only payload
   fields, zero schema migration.
3. **The mesh ingress into dispatch**: `proxenos/a2a/1` bound (the byzantion/1.3
   reservation consumed — a deliberate, ratified routing growth); the
   envelope-gated cross-node audit read served end-to-end; the three
   `mesh.a2a_*`/`mesh.envelope_*` audit kinds (46 → 49); the v1.0/8r seat
   boundary discharged from paper to enforcement.
4. **The fleet re-keyed at epoch 4**: ceremony request v2 (capability keys
   required per member, stale composers refused loudly), Proxenos Root support,
   and the epoch-4 re-mint on the normal diff path (the phone baseline is 3).
5. **Recorded-live proof (m34)**: the cross-node call on the real fleet under
   `Production` + the M1.5 SE root, with FleetPeer attribution on the serving
   seat's chain and the refusal arms (audience-mismatch, expired,
   revoked-issuer) exercised live.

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

## Non-goals (each with its recorded trigger)

- **Coordinator-half-into-proxd** (`future/0043` §7 — the ratified plan of
  record) — byzantion/phase-4, landed alongside the §2 discovery work; the
  phase-4 kickoff reads 0043 §1–§4 first. The daemon accepts NO inbound
  `proxenos/coord/1` streams in this phase; binding a2a/1 does not touch that
  prohibition.
- **Relay-set ceiling / discovery** (0043 §1–§2) — byzantion/phase-4;
  **relay entitlement** (0043 §5) — byzantion/phase-6.
- **Binding `proxenos/inference/1`**, routing generalization off
  `host = local`, `CrossNodeBackendView`, presence as a routing input —
  byzantion/phase-4. `Requestor::FleetPeer` reaches the routing entry point's
  TYPE this phase (the widened parameter) but no mesh request routes.
- **Issue authority over the mesh**: envelopes never wrap `CapabilityIssue`
  (hard-refused at mint AND verify); a remote peer cannot mint, issue, or
  delegate onward. Trigger: the first genuine remote-issuance need →
  `future/0006` (issuance-authority bounding) is designed first, never bolted
  on. **Cross-host re-delegation is default-deny** (`future/0033`): no
  `delegatable` scope exists in this phase.
- **Envelope renewal machinery / long-lived delegation** — byzantion/phase-4
  (the data plane is where `future/0033`'s longer-lifetime-with-background-
  renewal lean gets re-pinned against measured session lengths).
- **Foreign-audit persistence / the aggregation store**: fetched entries are
  surfaced tagged with origin and NEVER written to the local chain or any
  local table. Trigger: the fleet UI's audit surface (byzantion/phase-5).
- **Seeding `a2a_task` / `a2a_peer_manage`**: the grant variants stay in code,
  unseeded. Trigger: a multi-op a2a catalog / resident orchestrators
  (`future/0017`-era).
- **A raw mint-envelope RPC**: no wire surface hands a caller a detached
  envelope in this phase; minting is daemon-internal at the point of the
  outbound call. Trigger: the first consumer that must hold an envelope across
  a daemon restart (phase-4 data plane at the earliest).
- **A Windows mesh seat** — unchanged from byzantion/phase-1 (`future/0036`
  custody gates it).
- **Any trust-affecting wire change to the cert/snapshot format.** The format
  is FROZEN; populating `capability_pubkey` is a format-neutral consumer of an
  already-fielded slot. If any step in this phase appears to force a cert or
  snapshot `format_version` bump, STOP — that is an ADR event (and
  `future/0042`'s root-key domain separation rides the same bump), never a
  phase detail.

## The resolved decisions ledger (operator sign-off 2026-07-05)

Six forks were resolved in the planning session; the milestone specs below
apply them. Recorded here with rationale so the implementation sessions never
re-derive them.

**1 — The typed `Requestor` enum lands now.** This phase is `future/0040`'s
named trigger 1, verbatim. A fleet peer structurally cannot be a `SessionId`
(`open_session` requires a `local_os` auth-method row derived from the OS peer
uid — there is no session-mint path for a remote principal, by design);
threading-only would shoehorn a foreign principal into a session parameter or
a side channel, corrupting the seam byzantion/phase-4 then has to undo. With
`FleetPeer` the enum has two behaviorally distinct live variants, dissolving
the no-premature-abstraction objection that correctly killed it in v1. Shape:
Amendment 03 Principle 14 — `Requestor { Session(SessionId), Kernel { reason },
FleetPeer { node, on_behalf_of } }`, `#[non_exhaustive]`; `Task`/`Sandbox`
stay v3+. It WRAPS the existing threading seam additively: the four actor
columns stay, FleetPeer enrichment is append-only payload fields, and the
superseded `requestor_kind`/`requestor_id` columns are NOT resurrected
(`future/0040` non-goals).

**2 — Capability-key custody: per-device file; ceremony request v2, keys
required per member.** Custody follows the transport-key precedent:
`<state_dir>/mesh/capability.key` (0600 enforced at startup, hex-seed
provisioner artifact format, never logged; the at-rest wrap rides
`future/0036`). OS-keystore custody was rejected: it diverges per platform,
the headless Linux seats have no usable keystore, and the Secure Enclave
cannot hold Ed25519 regardless. The ceremony request bumps to **version 2**
because the v1 decoder ignores unknown FIELDS silently (an additive
`capability_pubkey` on v1 would let a stale composer produce capability-less
certs with no error anywhere) while rejecting unknown VERSIONS loudly — the
guard exists for exactly this moment. `capability_pubkey` is REQUIRED per
member in v2 (uniform fleet posture; "this seat may not issue" is mutable
policy in the capability layer, never key absence). Proxenos Root accepts v2
ONLY (a v1 request → `unsupportedVersion`, the same loud refusal). The fleet
re-mint is epoch 4 on the normal diff path (the phone baseline is 3; the loss
path is spent).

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

**3 — Envelope shape: domain-separated wrapper, device-UUID identities, no
replay ledger, epoch-scoped revocation.** The envelope is a NEW wrapper proto
— never a re-encoding of `CapabilityGrantProto` (`grant_payload` is opaque
bytes; `proxenos-mesh-cert` gains no dependency on the capabilities crate) —
with its own `format_version` (reject-unknown) and a **domain-separation
label from birth** (`future/0042`'s pattern; the new artifact does not inherit
the root-key gap). It is signed by the **capability key** — never the root,
never the transport key (ADR 0015's forbidden unification). Issuer and
audience are **device UUIDs** (ADR 0011: keys are rotatable attributes;
revocation is device-scoped), resolved against the verifier's INSTALLED
`AuthorizedSet` — never the agora directory (which never gates authorization).
Validity is five clauses: (i) signature verifies under the issuer cert's
`capability_pubkey` from the CURRENT installed set; (ii) audience == the
presenting peer (TLS-verified `EndpointId` → cert → device UUID); (iii)
`now ∈ [issued_at, expires_at]` (120 s forward skew tolerance);
(iv) the validity window ≤ the hard max; (v) the issuer is still in the
current set. **No replay nonce or ledger**: an envelope is a multi-use
authorization within its validity window, not a one-shot command;
third-party replay is structurally dead because presentation happens over
mutually-authenticated QUIC where the presenter IS the audience the envelope
names. **Revocation = membership epoch** — clause (v) rides the existing
sweep; zero new revocation machinery. `on_behalf_of` (the originating
`SessionId` on the issuer, a foreign UUID everywhere else — an attribution
datum, never resolved locally) is INSIDE the signed payload, making the full
FleetPeer attribution non-forgeable end-to-end. Lifetime: issuer-set expiry,
**default 24 h**, **hard max 7 d** (verifier-enforced); `future/0033`'s
longer-lived-with-renewal lean is recorded as the byzantion/phase-4 re-pin
trigger.

**4 — Bind `proxenos/a2a/1`; the first operation is the cross-node audit
read.** `QueryAuditLog` exists on the wire (foundation-era tag 13), locally
gated by `CapabilityGrant::SystemMetadata`. Served over the mesh it is the
purest demonstration of the phase thesis: the envelope wraps the SAME grant
the local gate demands, so the ingress differs only in how the grant arrives
and how the requestor is attributed. It is read-only, credential-free,
stream-free — and it discharges Amendment 03's co-spec: the cross-node
attribution shape and the audit-aggregation rule (origin identity added at
aggregation time, NEVER stamped into the hash) land as one spec. Outbound:
minting is daemon-internal at the point of the call (new IPC oneof tag **96**,
`query_peer_audit`), gated by the caller HOLDING the wrapped grant — the
attenuation principle: you cannot delegate what you do not hold. Alternatives
recorded: `route_dry_run` (read-only but routing is phase-4's theme); a real
a2a task op (heavyweight; the tunneling semantics stay a deliberate two-way
door for the orchestrator era).

**5 — Scope riders.** 0043 §7 stays out (its own text places it in
byzantion/phase-4 "alongside the §2 discovery work"); §1–§2 phase-4, §5
phase-6. No issue authority over the mesh; re-delegation default-deny (ledger
entry 3 / the non-goals). The host inference listener and the egress proxy
are untouched (a structural expectation: this phase's diff to
`proxenos-endpoint`'s listener surface and the egress proxy is empty).
`proxenos/inference/1` stays reserved.

**6 — Milestones: trunk (3.1 → 3.2), phone leg (3.3), capstone (3.4).**
Envelope primitive first (hermetic, iroh-free), then the ingress (hermetic +
the CI mesh lane), then the hardware-gated ceremony evolution, then the
recorded live run whose close is the phase close — the platform-milestone
convention, the byzantion/phase-2 shape.

**Rider — the three audit kinds (46 → 49).** `mesh.a2a_requested` (issuer
side: real local actors, payload carries audience + op),
`mesh.a2a_served` (serving side: FleetPeer attribution via append-only
payload fields — issuer device UUID, issuer endpoint id, `on_behalf_of`, op),
`mesh.envelope_denied` (reason strings append-only from birth). The
`mesh.snapshot_*` pump events legitimately STAY kernel-initiated (they ARE
kernel work); the discharge of "all-`None` until `Requestor::FleetPeer`" is
the a2a operations carrying attribution. Count citations move IN THE SAME
COMMIT as the byzantion/3.2 code (`docs_cite_current_*` lockstep).

**Rider — capability-key startup posture.** The seat capability key is
OPTIONAL at daemon startup: missing ⇒ outbound a2a refused loudly (the
`query_peer_audit` arm errors naming the keyfile); inbound serving and
envelope verification are unaffected (verification needs only the ISSUER's
cert slot). An issuer cert with an EMPTY capability slot fails envelope
verification closed (`issuer_has_no_capability_key`) — which is every fielded
cert until the epoch-4 re-mint, making the live sequencing honest by
construction.

**Rider — the one new always-built dependency.** Envelope signing/verify
needs Ed25519 in `proxenos-mesh-cert` (which stays iroh-free and
always-built): `ed25519-dalek` (or the workspace-established equivalent —
executor verifies what the tree already carries and flags the addition per
the dep rule). This is a security-review dependency addition, named here so
the implementation session doesn't treat it as routine.

## Architecture

```
      NODE A (caller side)                      NODE B (serving side)
┌───────────────────────────────┐      ┌────────────────────────────────────┐
│ client session (local_os)     │      │ mesh supervisor                    │
│   │ query_peer_audit (tag 96) │      │   ├─ presence conns (unchanged)    │
│   ▼                           │      │   └─ a2a/1 conns ──► a2a handler   │
│ dispatch: caller HOLDS        │      │         │  (new supervisor→daemon  │
│  SystemMetadata? ──deny──►err │      │         │   handle; none existed)  │
│   │ yes                       │      │         ▼                          │
│ mint envelope (daemon-internal│      │ envelope verify (5 clauses) vs     │
│  capability.key; audience=B;  │      │  INSTALLED AuthorizedSet ◄── pinned│
│  on_behalf_of=caller session; │      │  root + snapshot (never directory) │
│  TTL default 24h)             │      │         │ pass          │ fail     │
│   │  AUDITED: mesh.a2a_       │      │         ▼               ▼          │
│   │  requested (real actors)  │      │ grant ⊇ SystemMetadata  AUDITED:   │
│   ▼                           │      │         │               mesh.      │
│ dial B, ALPN proxenos/a2a/1 ──┼──────┼──►      ▼               envelope_  │
│ (admission: both ends already │      │ kernel.audit.query      denied     │
│  membership-gated + swept)    │      │ (server cap)                       │
│   ▲                           │      │         │  AUDITED: mesh.a2a_served│
│   └── entries, origin-tagged ◄┼──────┼─────────┘  (FleetPeer payload      │
│  NEVER persisted, NEVER hashed│      │             attribution)           │
└───────────────────────────────┘      └────────────────────────────────────┘
```

Both connections pass the standing admission gate (membership, symmetric) and
the standing epoch sweep; the envelope layers WHAT a peer may do on top of
the transport's WHO may connect.

## The FleetPeer envelope + attribution contract (normative for the seat-boundary claim)

This section is the checkable contract the v1.0/8r seat-boundary invariant
graduates into — ADR 0012's inventory pattern applied to the daemon's new
ingress. It is normative; the milestone specs implement it.

**Envelope validity (all five, in order, fail-closed):**

1. `format_version` known (v1), payload decodes; else `unsupported_version` /
   `malformed`.
2. Issuer device UUID resolves to a cert in the verifier's INSTALLED
   `AuthorizedSet` (`unknown_issuer`), and that cert's `capability_pubkey` is
   non-empty (`issuer_has_no_capability_key`).
3. The Ed25519 signature verifies over `domain_label || payload_bytes` under
   that capability key (`bad_signature`). The domain label is the constant
   `proxenos-capability-envelope-v1` followed by a zero byte — per-type,
   per-version, the `future/0042` pattern from birth.
4. The audience device UUID equals the PRESENTING peer's device UUID — resolved
   from the TLS-verified `EndpointId` through the installed set
   (`audience_mismatch`). Time: `issued_at ≤ now + 120 s` (`not_yet_valid`),
   `now < expires_at` (`expired`), `expires_at − issued_at ≤ 7 d`
   (`validity_window_exceeds_max`).
5. The wrapped grant decodes, is NOT `CapabilityIssue` (`refused_grant_kind`),
   and the operation's required grant is `≤` the wrapped grant under the
   canonical `Attenuable` order (`insufficient_grant`).

The refusal reason strings above are **append-only from birth** (they are the
`mesh.envelope_denied` payload vocabulary — the `NETWORK_DENIAL_REASONS`
parity rule).

**Attribution threading:** every consequential record on the a2a path carries
the requestor. On the issuer seat, `mesh.a2a_requested` rides REAL local
actors (`actor_user`, `actor_session`) — the caller who authorized the
delegation. On the serving seat, `Requestor::FleetPeer` rides append-only
payload fields (`issuer_device_uuid`, `issuer_endpoint_id`, `on_behalf_of`,
`op`) — the actor columns stay reserved for LOCAL principals and are `None`
on foreign-principal records BY DESIGN, not by omission (the `future/0040`
shape; the columns are not resurrected as requestor slots). No session is
minted for a fleet peer, ever — `open_session` stays `local_os`-bound and the
mesh ingress attributes without one.

**The aggregation rule (Amendment 03, discharged):** origin node identity is
added at AGGREGATION time — the `query_peer_audit` response carries the
serving seat's device UUID beside the entries — and is NEVER stamped into any
entry hash. Foreign entries are never written to the local chain or any local
table; the local chain's hash sequence is byte-unaffected by any volume of
cross-node reads (a hermetic test asserts this).

**What the ingress holds / structurally never holds:** the serving daemon
holds, per request, the envelope bytes and the decoded request — RAM-only,
request-scoped, dropped at response. It never holds the issuer's keys, never
persists an envelope, never caches authority across requests (every request
re-verifies against the CURRENT installed set — this is what makes revocation
= epoch true), and never learns credentials or inference content from the a2a
path (the first op is audit metadata by construction; any future op that
would carry credential bytes is a STOP-and-ratify event). The agora
coordinator sees NOTHING new: envelopes travel peer-to-peer over a2a/1;
nothing envelope-shaped enters the coord protocol or the directory.

## Implementation plan (milestones — each section is the executable spec)

**byzantion/3.1 — the capability envelope primitive + key custody (the trunk,
hermetic, iroh-free).**

> **Status: CLOSED 2026-07-05** (two commits on
> `feat/byzantion-3.1-envelope`; exit criteria verified in the closing commit
> bodies). The envelope module landed in `proxenos-mesh-cert` exactly as
> specced (clauses 1–4 fail-closed; `EnvelopeError::reason()` carries the
> append-only vocabulary from birth; `VerifiedEnvelope` has no public
> constructor); vectors `envelope{,-payload,-sig}.bin` + `capability-pub.bin`
> byte-pinned in the default gate beside the untouched cert vectors; the dep
> is `ed25519-dalek 2.2.0` (stable — deliberately NOT iroh's vendored 3.0-rc;
> deny-vetted). Recorded refinements within the indicative shapes, all
> operator-visible: `verify_envelope` takes the presenting peer's
> TLS-verified `EndpointId` and runs the clause-4 audience resolution
> INSIDE the verifier (a caller cannot miscarry it); an unparseable issuer
> capability slot maps to `bad_signature` and an empty/inverted window to
> `malformed` (no new reason strings); `AuthorizedSet` retains crate-internal
> per-member records (zero wire/API change); `KeyfileError` messages
> generalized "transport key" → "mesh key" (shared loader, text only); the
> provisioner emits `<name>.capability.{key,pub}` for every device AND
> stamps member certs' tag-9 slot — a hair beyond the letter, recorded: the
> dev artifact set is self-consistent (the real fleet gets populated slots
> at the epoch-4 ceremony). Kinds stay 46; no version bump; the supervisor
> holds `Option<CapabilityKey>` behind `capability_key()` (3.2's mint
> source).

> **Errata (`docs/future/0081`).** The refinement sentence above says
> `verify_envelope` "takes the presenting peer's TLS-verified `EndpointId`".
> It does not, and never did: the parameter is `local_endpoint_id` — the
> **verifying seat's OWN** TLS-bound id, which clause 4 resolves the payload's
> audience device against. This document states it correctly further down
> ("the serving gate passes its OWN endpoint id to `verify_envelope`"), and
> both production call sites (`daemon/src/a2a.rs`, `daemon/src/inference.rs`)
> pass `self.local_endpoint_id`. Passing the peer's id instead would collapse
> audience-binding into "the audience is whoever presents it" — cross-seat
> replay. Only the parameter name and prose were ever inverted; the code has
> always implemented this contract. Corrected at the function's doc comment by
> repo-correctness hardening R42; left in place here because editing a closed
> phase's PRD body rewrites the record of what that phase believed.

> **Errata (2026-11-30, `docs/future/0120`).** The envelope validity clauses
> above (2 and 4) read membership with no clock. Since 91809efd they are
> judged at the verifier's clock: an issuer whose certificate has lapsed is
> refused `unknown_issuer`, and a verifier whose own certificate has lapsed
> refuses every envelope that reaches clause 4 `audience_mismatch`, as if the lapsed certificate had
> never entered the set. The rule is stated in
> `docs/architecture/invariants.md`'s mesh-dispatch bullet. Clause 4's
> wording, "the PRESENTING peer's device UUID", is the inversion the 0081
> errata above already corrects: the audience is resolved against the
> verifier's own endpoint. No reason string, wire field or envelope format
> version changed. Left beside the unedited clauses because editing a closed
> phase's PRD body rewrites the record of what that phase believed.

> **Errata (2026-12-16, coordinator-roles part 1,
> `rr-coord-roles-refusal-log-1`).** The envelope clauses above stand. The
> serving seat now checks the peer that carries a request before it reads the
> envelope's authority. A peer that has been removed, whose certificate has
> lapsed, or that holds no capability key gets no answer and no
> `mesh.envelope_denied`, with one WARN per connection in the daemon's log.
> `unknown_issuer` and `issuer_has_no_capability_key` are still the answers
> for an envelope that names such an issuer and is carried by a peer the set
> admits.

*What lands where:* `proxenos-mesh-cert` gains the envelope module (payload +
wrapper protos, mint/verify, the Ed25519 dep — the crate stays always-built and
iroh-free); `crates/proxenos-mesh-cert/tests/vectors/` gains the envelope
golden vectors; `proxenos-mesh` gains the capability keyfile machinery
(`<state_dir>/mesh/capability.key`, the transport-key idiom: 0600 enforced,
hex-seed format, never logged); the spike provisioner (`mesh-root provision`)
gains capability-keypair generation + the per-device `capability.key`
artifact. NO daemon dispatch change, NO ALPN change, NO audit kinds (3.2's).

*Resolved shapes (the executor refines into a step plan, verifying seams
against the tree first):*

- **The wire form** (new messages beside the cert protos; tags append-only
  from birth; shapes indicative, semantics normative):
  `CapabilityEnvelopePayload { format_version=1, grant_payload (opaque bytes),
  issuer_device_uuid, audience_device_uuid, issued_at_unix, expires_at_unix,
  on_behalf_of_session }` and `CapabilityEnvelope { payload, sig }` — the
  byte-identical `{payload, sig}` container idiom, but the SIGNED BYTES are
  `b"proxenos-capability-envelope-v1\0" || payload_bytes` (the first
  domain-separated signature in the codebase; the label constant is public and
  documented as append-only-versioned).
- **Mint** (`mint_envelope`-shaped, capability signing key + payload →
  envelope): refuses a grant that decodes to `CapabilityIssue`
  (mint-side half of the double refusal — but WITHOUT importing the
  capabilities crate: the mint takes a caller-asserted, pre-checked opaque
  payload and the daemon-side caller performs the grant-kind check; the
  mesh-cert-side mint validates shape only. The executor records which side
  carries which check in rustdoc), refuses `expires_at ≤ issued_at` and
  windows over the hard max, zeroizes the seed on drop (the keyfile loader
  idiom).
- **Verify** (`verify_envelope(envelope, presenting_device, set, now)` →
  `Result<VerifiedEnvelope, EnvelopeError>`): clauses 1–4 of the contract in
  order (clause 5's grant-kind/sufficiency check is the daemon's — mesh-cert
  never decodes grants); error enum variants map 1:1 onto the append-only
  reason strings. `VerifiedEnvelope` exposes the grant bytes + issuer +
  `on_behalf_of` read-only.
- **Golden vectors**: `envelope-payload.bin`, `envelope-sig.bin`,
  `envelope.bin` (+ a capability keypair fixture), regenerated by the same
  `--ignored` regeneration test pattern, byte-pinned in the DEFAULT gate
  beside the cert vectors — the envelope format is frozen the way the cert
  format was: from its first commit.
- **Keyfile**: `capability_key_path` config default
  `<state_dir>/mesh/capability.key`; startup loads-if-present (0600 enforced,
  the transport-key code path generalized or mirrored — no premature
  abstraction: mirror if generalizing contorts), absent = the outbound-refusal
  posture (the rider). The provisioner emits `capability.key` +
  `capability.endpoint-pub` per device alongside the transport artifacts.

*Test matrix (hermetic, default gate):* mint/verify round-trip; each refusal
clause as a table test (tampered payload, wrong signer, wrong audience,
expired, not-yet-valid, over-max window, unknown issuer, empty capability
slot, unknown version); a proptest sibling (arbitrary payload perturbations
never verify; `PROPTEST_CASES` honored); golden-vector byte-identity; keyfile
permission enforcement (the transport-key test idiom); domain-label
immutability (a test pins the exact bytes).

*Milestone non-goals:* no dispatch, no ALPN, no ingress, no audit kinds, no
app/ceremony work.

*Exit (the executor verifies):* default `--workspace` gate green (the envelope
tests run WITHOUT the mesh feature — mesh-cert is always-built); vectors
committed + pinned; the dep addition recorded in the commit body; kinds still
46 everywhere.

**byzantion/3.2 — the typed Requestor + the mesh ingress (the trunk close;
hermetic + the CI mesh lane; kinds 46 → 49 in THIS commit).**

> **Status: CLOSED 2026-07-06** (three commits on
> `feat/byzantion-3.2-ingress`: the typed `Requestor` + the routing
> widening; the fail-closed a2a substrate; tag 96 + the serving gate +
> kinds 46 → 49 with doc lockstep in the same commit). Exit verified:
> default gate green WITHOUT iroh; the grown mesh lane green — the
> hermetic two-seat e2e (two full in-process seats: Store + audit chain +
> kernel + supervisor + handler + dialer, software certs WITH capability
> keys, `AllowDevSoftware` stated) covers the happy path with BOTH kinds
> on the right chains + the local-chain-byte-unaffected assertion, every
> refusal arm (audience-mismatch, expired, keyless-issuer, bad-signature,
> `insufficient_grant`, `refused_grant_kind`, `unexpected_op`,
> `malformed`, revoked-issuer-after-install) each producing
> `mesh.envelope_denied` with the named reason, and the non-member
> admission refusal; sweep-kills-in-flight-a2a and
> a2a-never-moves-presence are proven at the mesh layer. The
> endpoint-listener/egress-proxy diff is EMPTY (the sole
> `proxenos-endpoint` change is the PRD-specced 2-line requestor wrap at
> the routing entry). Recorded refinements within the resolved shapes:
> `Requestor::FleetPeer` carries `{ device_uuid, endpoint_id,
> on_behalf_of }` rather than Amendment 03's `node_id: NodeId` sketch
> (the amendment predates ADR 0015's addressing dissolution; `NodeId`
> stays the pool-registry name type); the `A2aHandler` signature carries
> a per-request `AuthorizedSet` snapshot, so the daemon-side handler runs
> clauses 1–5 AND owns all auditing while `proxenos-mesh` stays
> audit-free; outbound minting runs INSIDE the supervisor loop (the
> capability key never leaves it — the `A2aClient` handle over
> `Event::A2aCall`; the kernel reaches it through the `PeerAuditDialer`
> seam behind `Kernel.peer_audit: OnceLock`, set post-mesh-start); the
> serving gate passes its OWN endpoint id to `verify_envelope` (the
> clause-4 audience resolution exactly as the 3.1 vectors pin it — the
> connection peer's endpoint is the `issuer_endpoint_id` audit datum,
> never an enforcement input); `mesh.a2a_requested` fires after the gate
> + a key-presence pre-check and before the dial (a keyless seat refuses
> naming the keyfile with NO phantom audit; a dial failure still leaves
> the true delegation record; the append is fail-closed);
> `AuthorizedSet` gained the two narrow public accessors the outbound
> mint genuinely forces (`device_uuid_of`/`endpoint_of` — public cert
> claims only, per-member records stay crate-internal); the wire-level
> `A2aRefused.reason` union adds `unexpected_op` (audited) and
> `internal` (wire-only — an internal fault is NOT an envelope denial
> and never audits `mesh.envelope_denied`); a non-UUID
> `on_behalf_of_session` refuses as `malformed`. No new external
> dependencies (workspace wiring only: `proxenos-proto` + `async-trait`
> into the mesh features; `async-trait` promoted dev→main in the
> kernel); no version bump (the 3.4 close's).

*What lands where:* the `Requestor` enum in the types layer (`proxenos-types`;
executor verifies the seam — it must be visible to kernel, routing, and audit
without new dependency edges); `proxenos-kernel` dispatch threads it +
gains the `query_peer_audit` arm (IPC oneof tag **96** — append-only; request
`{peer_device_uuid, since_sequence, limit, event_kind_filter}`, response
`{origin_device_uuid, entries}`) + the serving-side a2a handler;
`proxenos-routing`'s `RouteRequest.requestor` widens `SessionId` → `Requestor`
(existing callers wrap `Requestor::Session(...)`; the nil-UUID HTTP
convenience becomes `Requestor::Session(SessionId(nil))` — same documented
posture, now typed); `proxenos-mesh` binds `proxenos/a2a/1` (registry row
BOUND; the bound-ALPN vec grows; `register()`'s
`debug_assert_eq!(conn.alpn(), PRESENCE_ALPN)` is replaced by real ALPN
routing — THE deliberate, ratified growth this PRD authorizes; inbound
coord/1 remains prohibited) + gains the supervisor→daemon a2a handle;
`proxenos-audit` gains the three kinds (46 → 49; doc count citations move in
this same commit); `proxenos-daemon` wires the handler + the client
subcommand surface.

*Resolved shapes:*

- **The supervisor→kernel handle** (none exists today — `MeshConfig.events`
  is one-way telemetry): a small `A2aHandler` trait in `proxenos-mesh`
  (`async fn handle(&self, peer: EndpointId, request: A2aRequest) ->
  A2aResponse`), injected via `MeshConfig` by the daemon (which wraps
  `Arc<Kernel>`); dependency direction preserved (mesh never depends on
  kernel). **Fail-closed binding**: the supervisor binds a2a/1 IFF a handler
  is configured; no handler ⇒ the ALPN is not offered. a2a connections
  register in the same registry (the sweep covers them — a revoked peer's
  in-flight a2a connection dies on epoch advance like any other).
- **The a2a stream protocol** (two-way door behind the ALPN version; frames =
  the coord.rs length-prefixed prost idiom, `MAX_FRAME_LEN`-capped; tags
  append-only from birth): request `{envelope, op oneof { query_audit(
  QueryAuditLogRequest) }}` → response `{oneof { query_audit(
  QueryAuditLogResponse + origin_device_uuid) | refused { reason } }}`. One
  request per stream; the connection may carry sequential streams; unexpected
  ops → `refused`.
- **The serving gate** (the daemon-side handler): contract clauses 1–5 in
  order — mesh-cert verifies 1–4, the handler decodes the grant and performs
  clause 5 (`CapabilityIssue` refusal + `required.is_at_most_as_permissive_as
  (wrapped)` via the canonical `Attenuable` order — the same helper the
  session gate uses); on pass, runs the EXISTING query internals verbatim
  (the `MAX_QUERY_LIMIT` server cap included — the async-jobs "submit doors
  run the sync internals" precedent); audits `mesh.a2a_served` (FleetPeer
  payload attribution) or `mesh.envelope_denied` (reason). The handler builds
  `Requestor::FleetPeer { node: issuer device UUID + endpoint id,
  on_behalf_of }` and threads it — the enum's first real construction site.
- **The outbound arm** (`query_peer_audit`, tag 96): session-gated exactly
  like the local `QueryAudit` arm (`require_session_grant(...,
  &CapabilityGrant::SystemMetadata, "query_peer_audit")` — holding the grant
  you delegate), then daemon-internal mint (issuer = self, audience = the
  target from the request, `on_behalf_of` = the calling session, TTL = the
  24 h default), `mesh.a2a_requested` audited with REAL actors, dial via the
  supervisor's existing derived-dialing machinery, one stream, response
  surfaced origin-tagged. Missing capability key ⇒ a loud wire error naming
  the keyfile (the rider). No new wire error codes — the eight strings map
  everything (`permission_denied` for refusals, `unavailable` for
  unreachable peers, `internal` for handler faults).
- **The three audit kinds** (payloads append-only; `// AUDITED:` markers ↔
  registered payloads, the standing test): `mesh.a2a_requested { audience_
  device_uuid, op }` (real local actors); `mesh.a2a_served { issuer_device_
  uuid, issuer_endpoint_id, on_behalf_of_session, op, entries_returned }`
  (actor columns `None` by design — FleetPeer rides the payload);
  `mesh.envelope_denied { reason, presenting_endpoint_id, issuer_device_uuid?
  }`. Doc count citations (CLAUDE.md `kinds total`, invariants.md `→ N`) move
  in this commit — CI-lockstep.
- **NodeAddr `a2a` service flag**: seats with a configured handler publish
  `"a2a"` in their directory services — advisory reachability only (the
  standing directory invariant: never authorization).
- **The client surface**: a `proxenos`-CLI subcommand driving tag 96 (the
  executor verifies the client binary's subcommand conventions against the
  tree); output tags every entry with the origin device.

*Test matrix (hermetic default gate where iroh-free; the CI mesh lane for the
wire):* `Requestor` threading compiles the workspace (the widened
`RouteRequest` — every caller site updated, no behavior change asserted by the
existing routing tests); dispatch: tag-96 gate refusals (no grant, missing
keyfile); the serving gate's clause-5 table (CapabilityIssue refused,
insufficient grant refused, sufficient passes); kinds registered + marker/count
tests green with docs in the same commit. Mesh lane: the hermetic two-daemon
pair (the M1.3/coord.rs full-loop idiom) with software certs CARRYING
capability keys (`AllowDevSoftware` stated) — happy path end-to-end (entries
+ origin + both audit kinds on the right chains + local-chain-unaffected
assertion), every live refusal arm hermetically first (audience-mismatch,
expired, revoked-issuer-after-install, keyless-issuer, non-member dial
refused at admission), sweep kills in-flight a2a conns on epoch advance.

*Milestone non-goals:* no phone/app change; no live fleet run; no routing of
mesh requests (the widened type is threading, not traffic); no envelope
surface beyond the internal mint.

*Exit:* default gate green WITHOUT iroh; the grown mesh lane green; kinds =
49 with doc lockstep IN THIS COMMIT; the staged 3.2 annotations applied at
milestone close; the endpoint-listener/egress-proxy diff is EMPTY (checked).

**byzantion/3.3 — ceremony request v2 + the epoch-4 re-key (hardware-gated,
discrete; depends on 3.1, not 3.2).**

> **Status: CLOSED 2026-07-06** (four commits on
> `feat/byzantion-3.3-ceremony-v2`: the epoch-4-shaped snapshot vector; the
> v2 app + capability fixture; the spike v2 composer; this close). Exit
> verified: the full simulator scheme green (the v2 decode/validate table —
> 17 refusal rows incl. v1 → `unsupportedVersion(1)` naming version 2 —
> the diff presentation cases incl. the epoch-4 shape, the replay-ledger
> re-pin, the legacy-baseline additive decode); the fixture regen committed
> (all six swift-* files from one `produceSwiftFixture` run; the
> capability-cert case verified in the DEFAULT Rust gate); the REAL epoch-4
> export produced on-device from a v2 request (Loki, the M1.5 SE root;
> runbook steps 1–5 executed: the diff presented the five standing seats as
> capability-key ADDITIONS beside one membership addition, zero removals;
> the phone signed exactly `last_signed + 1 = 4`; the replay re-import
> refused naming epoch 4; the step-5 fingerprint `9ed016bec53df028`, the
> export byte-identical to the archived M1.5 root; additionally
> tool-verified — Production admission at epoch 4, all six tag-9 slots
> matching the provisioned keypairs, and an envelope minted under EACH
> seat's provisioned capability secret verifying against the installed
> set). The export stays local (`~/m24-artifacts/{request-epoch4.json,
> snapshot-4.bin}`) — distribution is the m34 run's first act. Recorded
> reconciliation (operator-ratified at kickoff): the epoch-4 request
> carries SIX members — the five standing seats plus the `stray` throwaway
> the 3.4 sequencing adds in epoch 4 and omits in epoch 5 — so the
> on-device diff shows one membership addition beside the five key
> additions (this section's "zero membership change" phrase described the
> standing five; the two categories render distinctly, which is exactly
> what the diff UX must make unmistakable). Also recorded:
> `ios/mesh-cert-ffi` needed ZERO growth — the shim has marshaled the
> capability slot since byzantion/1.5, so "marshaling growth only" resolved
> to an empty diff; and the external-assembly verification found
> `external_cert_payload_bytes` already passes tag 9 through untouched (no
> src change anywhere in `proxenos-mesh-cert` — the milestone's Rust half
> is tests + committed vectors only). No new deps, kinds stay 49, no
> version bump (the 3.4 close's).

*What lands where:* `ios/ProxenosRoot` — `CeremonyRequest` v2 (v2 ONLY;
`capability_pubkey` required per member; the diff UX presents key
addition/change per member distinctly from membership change; the on-phone
baseline schema grows additively to carry capability keys);
`ios/mesh-cert-ffi` — marshaling growth only (the shim stays marshaling-only);
`proxenos-mesh-cert` — external assembly already format-supports the slot
(verify: `external_cert_payload_bytes` carries `capability_pubkey` through);
the Swift fixture suite gains a capability-key-bearing cert case (byte-identity
vs Rust, the `produceSwiftFixture` one-run regen); the spike provisioner
composes v2 requests.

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

*Resolved shapes:* the v2 schema is
`{"version": 2, "ceremony_id": "<uuid>", "members": [{name, endpoint_id hex,
capability_pubkey hex}]}` — same envelope rules as v1 (fresh `ceremony_id`
per ceremony, folded into the replay digest; NO epoch, NO prior context in
the request), `capability_pubkey` 32-byte hex REQUIRED and distinct from
`endpoint_id` per member (the phone pre-validates what mint enforces —
`UnifiedKeySlots` never reaches the signing step); a v1 request refuses as
`unsupportedVersion` naming the required version. The epoch-4 ceremony is the
NORMAL diff path (baseline 3): the diff shows zero membership change + five
key additions; the phone signs exactly `last_signed + 1 = 4`. The runbook
(below) is the operator's script; step 5 (independent fingerprint comparison)
stays MANDATORY.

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

*Test matrix:* Swift suite — v2 decode/validate table (v1 refused, unversioned
refused, missing/duplicate/malformed capability keys refused, key == endpoint
refused), diff presentation cases, replay-ledger interaction (same-id
re-import refused naming the epoch); fixture byte-identity in the DEFAULT
gate; Rust-side: external assembly with a populated slot round-trips + the
epoch-4-shaped snapshot vector case.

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

*Milestone non-goals:* no revocation ceremony (trigger unchanged); no app UX
pass beyond the diff presentation (operator-led, later); no Android.

*Exit:* the simulator suite green; the fixture regen committed; a REAL
epoch-4 export produced on-device from a v2 request (the ceremony runbook
executed through step 5; the export is 3.4's input, not yet distributed).

**byzantion/3.4 — the m34 capstone: the recorded cross-node call
(recorded-live; the close IS the phase close at `0.15.0`).**

> **Status: CLOSED 2026-07-07** (three commits on
> `feat/byzantion-3.4-capstone`: the m34 runner; the recorded run; this
> close — the phase close at `0.15.0`). Exit verified: `results/M3.4.jsonl`
> PASS on every gating criterion, zero deferrals (policy + hardware named
> per run; proxd `55f0b13` on all four seats): epoch 4 distributed
> coordinator-source to EVERY seat incl. the throwaway (0.52–0.73 s push
> on the durable seats under the 60 s poll; join files byte-untouched;
> zero rejections); the tag-96 reads origin-tagged end-to-end (mac → odin
> AND frigg); FleetPeer attribution on the serving chains (all-None actor
> columns, payload-borne issuer + `on_behalf_of`) beside REAL actors on
> the issuer's `mesh.a2a_requested`; the reading chain's hash sequence a
> byte-identical prefix before/after the reads (nothing foreign appended —
> origin tags never hashed); the refusal arms live on the serving chain
> (`audience_mismatch` minted-for-odin-presented-to-frigg · `expired` ·
> `insufficient_grant` — the same-grant probe: a TaskManage-wrapped
> envelope refused where the SystemMetadata-wrapped ones served, beside
> the local tag-13 read · `unknown_issuer` — the stray issuer SERVED under
> epoch 4 then refused after the epoch-5 install, with the sweep half
> recorded: survivor teardowns 0.5–0.7 s `reason=revoked`, 16 code-1
> refused redials, relay `revocation_disconnect`, no re-registration,
> 300 s span); the phone's monotonic guard held (the byte-identical
> epoch-4 request refused on-device naming epoch 4; epoch 5 signed exactly
> `last_signed + 1 = 5`). The keyless arm recorded as the named
> hermetic-only descope. Run notes: the stray seat ran as a SECOND proxd
> co-located on the Mac (isolated `XDG_RUNTIME_DIR` — seats are
> daemon-scoped, not host-scoped); the raw arms presented as `pub` (a
> member every epoch that never runs a daemon — the clause-4 audit-datum
> semantics made visible); agora's boot file was refreshed to the epoch-5
> export (deployment-authored, the graduated posture's sanctioned refresh)
> and restart-probed (`fetch newer epoch=5 verified=true`). End state: the
> durable five-member fleet at epoch 5, capability slots live. The one new
> spike-only dep: `proxenos-capabilities` (the raw arms wrap the
> PRODUCTION grant encoding). No workspace code change; kinds stay 49.

> Sequencing within the run: distribute epoch 4 (phone → `coord-publish` →
> agora → fleet, the m24 pipeline) → the positive arm → the refusal arms →
> the epoch-5 revocation arm (a THROWAWAY seat is added in epoch 4 and
> omitted in epoch 5 so the revoked-issuer arm is live-provable without
> touching the durable five-member world; end state = the real fleet at
> epoch 5).

*What lands where:* the `m34` runner in the spike workspace (the m1x/m2x
machinery reused; JSONL, runtime-computed pass, deferred-never-masks-pass;
strip-ANSI before key=value matching — the retained aggregator lesson);
`results/M3.4.jsonl`; the close annotations.

*Resolved shapes — falsifiable criteria (gating, runtime-computed):*

- `epoch4_distributed` — every seat installs epoch 4 via the coordinator
  source, zero consumer file touches; `production_policy_named` on every
  `mesh_started` line (key absent = `Production`); `same_root_as_m15`
  (byte-equal issuer; the fingerprint recipe `9ed016bec53df028`).
- `cross_node_audit_read` — mac queries odin (LAN) AND frigg (the third
  seat) over `proxenos/a2a/1`; entries returned origin-tagged; the wrapped
  grant is `SystemMetadata` (`same_grant_as_local_gate` — the criterion
  asserts the serving gate named the same grant the local arm names).
- `fleetpeer_attribution_on_chain` — the serving seat's chain carries
  `mesh.a2a_served` with the issuer's device UUID + `on_behalf_of`; the
  issuer seat's chain carries `mesh.a2a_requested` with REAL actors;
  `aggregation_origin_never_hashed` — the reading seat's chain hash sequence
  is byte-identical before/after the reads.
- Refusal arms, each producing `mesh.envelope_denied` with the named reason
  on the serving seat: `audience_mismatch_refused` (an envelope minted for
  odin presented to frigg), `expired_refused` (a min-TTL envelope presented
  after expiry), `revoked_issuer_refused` (the throwaway seat's envelope
  verified BEFORE epoch 5, refused AFTER the epoch-5 install tears it down —
  the sweep + clause (v) both exercised). The keyless-issuer arm is
  HERMETIC-ONLY (named descope: v2's required-per-member makes a keyless
  cert unrepresentable on the live path — the negative proof lives in the
  3.2 matrix).
- `phone_monotonic_guard_held` — the epoch-4 request replay is refused
  on-device (the digest ledger); epoch 5 signs exactly `last_signed + 1`.

*Milestone non-goals:* no inference over a2a; no persistent foreign-audit
store; no new seats beyond the throwaway.

*Exit:* `results/M3.4.jsonl` PASS on every gating criterion; the staged 3.4
close annotations applied verbatim; the close commit bumps `0.15.0` +
CLAUDE.md citation in the same commit (after `cargo clean`, the version-bump
rebuild rule); the byzantion README marks phase-3 closed.

## The epoch-4 re-key ceremony runbook (byzantion/3.3 → 3.4)

The byzantion/2.3 runbook shape, amended for v2 — the operator executes;
step 5 is MANDATORY:

1. Provision capability keypairs for every member (mac/odin/frigg/agora/pub
   + the m34 throwaway seat) — `capability.key` distributed beside each
   seat's `transport.key` (agora's and pub's are provisioned even though
   unused this phase: v2 requires every member carry a slot).
2. Compose the v2 request (`{"version": 2, "ceremony_id": "<uuidgen>",
   "members": [{name, endpoint_id, capability_pubkey}]}`) — fresh
   `ceremony_id`; NO epoch in the request.
3. Import on Proxenos Root; the diff presents key additions per member (zero
   membership change at epoch 4); approve under Face ID presence; the phone
   signs `last_signed + 1 = 4` and exports `snapshot-4.bin`.
4. Replay check: re-import the SAME request file → mechanical on-device
   refusal naming epoch 4.
5. Independent fingerprint comparison: `shasum -a 256 root-pub.sec1 | cut
   -c1-16` vs the phone's QR sheet — `9ed016bec53df028` or STOP.
6. Distribute: `coord-publish publish` → agora → fleet (the m24 pipeline);
   seats install with `mesh.snapshot_installed { source: coordinator }`.
7. (3.4, the revocation arm) Repeat 2–6 as epoch 5 omitting the throwaway
   seat.

## Staged annotations (applied at the named close, verbatim; nothing lands before the code/run it describes — EXCEPT the audit-kind counts, which are CI-lockstep with the 3.2 code commit)

*At byzantion/3.2 close — invariants.md, the mesh-supervisor block: the
sentence "M1.3 mesh connections carry the presence protocol and NOTHING else —
no dispatch, no session mint, no attribution over the mesh until
`future/0022`; unexpected streams are closed unread" is REPLACED by:*

> **Mesh dispatch exists and is envelope-gated (byzantion/3.2,
> `future/0022` discharged).** Supervised connections carry presence, and —
> on `proxenos/a2a/1` only — envelope-gated dispatch: every a2a operation
> presents a signed capability envelope verified against the seat's OWN
> installed `AuthorizedSet` under the five-clause contract (the phase-3 PRD's
> normative section), wrapping the SAME grant the local gate demands. NO
> session is ever minted for a fleet peer (`open_session` stays
> `local_os`-bound; the mesh ingress attributes via `Requestor::FleetPeer`
> without one); envelopes never wrap `CapabilityIssue`; cross-host
> re-delegation is default-deny (`future/0006`/`0033` triggers recorded).
> The a2a ALPN is bound IFF a handler is configured (fail-closed); presence
> connections still close unexpected streams unread; inbound
> `proxenos/coord/1` remains prohibited (`future/0043` §7 — byzantion/phase-4).
> The a2a stream semantics are a two-way door behind the ALPN version; the
> envelope wire format is FROZEN from birth (domain-separated signature,
> golden-vectored; a trust-affecting change is a new envelope
> `format_version`).

*At byzantion/3.2 close — invariants.md, the audit-kinds block: "kernel-
initiated all-`None` actors until `Requestor::FleetPeer`, byzantion/phase-3"
becomes:*

> ...the `mesh.snapshot_*` pump events are kernel-initiated (all-`None`
> actors — they ARE kernel work); the byzantion/3.2 a2a kinds carry the
> requestor: `mesh.a2a_requested` rides real local actors,
> `mesh.a2a_served` carries `Requestor::FleetPeer` via append-only payload
> fields (actor columns stay reserved for local principals),
> `mesh.envelope_denied` reasons are append-only.

*At byzantion/3.2 close — invariants.md, the requestor-threading block: "it
is not yet a type in the code" becomes:*

> The `Requestor` enum IS a type in the code as of byzantion/3.2
> (`Session`/`Kernel`/`FleetPeer`, `#[non_exhaustive]`; `Task`/`Sandbox`
> stay v3+); it wraps the threading seam — the actor tuple stays first-class,
> FleetPeer enrichment is append-only payload fields, and the routing entry
> point's requestor parameter is the enum. The invariant is unchanged: no
> consequential audit event without a threaded requestor.

*At byzantion/3.3 close — invariants.md "Mesh coordinator & device identity"
ADDs:*

> **The ceremony request schema is version 2 (byzantion/3.3): capability keys
> are required per member.** Proxenos Root accepts v2 ONLY (v1 →
> `unsupportedVersion`, loudly — the additive-field-on-v1 path was rejected
> because the v1 decoder drops unknown fields silently); `capability_pubkey`
> is 32-byte hex, required, and ≠ `endpoint_id` per member (pre-validated
> on-phone; enforced at mint). The request stays epoch-free; the replay
> digest folds the fresh `ceremony_id` as before. Capability-key custody is
> the transport-key idiom: `<state_dir>/mesh/capability.key`, 0600, hex-seed,
> never logged, at-rest wrap rides `future/0036`.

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

*At byzantion/3.4 close (= the phase close):* CLAUDE.md — the phase-3 status
entry (SHORT closed form), `workspace version **0.15.0**` and `kinds total
**49**` citations in the same commit as the bump; `docs/versioning.md` — the
`0.15.0` row drops PLANNED; this PRD's Status → CLOSED with the close text in
the 3.4 milestone section; the byzantion README marks phase-3 closed (Status
line + heading); invariants.md ADDs the graduation line:

> **The seat boundary is ENFORCED at the mesh ingress as of byzantion/3.4**
> (v1.0/8r discharged from paper): the recorded m34 run
> (`results/M3.4.jsonl`) proved envelope-gated cross-node dispatch with
> `Requestor::FleetPeer` attribution on the serving seat's chain under
> `Production` and the durable SE root, refusal arms live. The host listener
> gained nothing (the standing invariant); per-principal authority crosses
> nodes ONLY as a signed envelope.

## Testing strategy

- **Hermetic (the default gate — stays iroh-free):** the envelope primitive
  lives in always-built `proxenos-mesh-cert` (vectors, table + proptest
  pairs, domain-label pin); `Requestor` threading + the dispatch arms +
  clause-5 gating test iroh-free in the kernel/capabilities crates; the
  keyfile machinery under the mesh crate's default (non-iroh) surface.
- **The CI mesh lane (grows):** the hermetic two-daemon a2a pair (happy path,
  every refusal arm, sweep-kills-a2a, admission symmetry) — software certs
  WITH capability keys, `AllowDevSoftware` stated per run.
- **Operator-run:** the Swift suite (v2 request table, diff presentation,
  replay ledger, fixture byte-identity — the fixture case in the DEFAULT
  gate).
- **Recorded-live:** m34 (JSONL, runtime-computed pass, deferred-never-masks-
  pass; policy and hardware named per run; every claim names its enforcing
  component — the criterion list in 3.4).

## Acceptance criteria

1. The envelope primitive is frozen with committed golden vectors in the
   default gate; the signature is domain-separated; the format rejects
   unknown versions. (3.1; evidence: the vector files + the pin tests.)
2. The typed `Requestor` exists and is threaded: the routing entry point and
   the audit-consequential dispatch paths take it as a parameter; the actor
   tuple is unchanged; zero schema migration. (3.2; evidence: the widened
   signatures + green existing suites.)
3. `proxenos/a2a/1` is BOUND fail-closed behind a configured handler; the
   registry documents it; presence behavior is unchanged; inbound coord/1
   remains prohibited. (3.2; evidence: registry + supervisor tests.)
4. The cross-node audit read works end-to-end hermetically with every
   contract clause enforced and every refusal reason producible. (3.2;
   evidence: the mesh-lane matrix.)
5. Kinds are 49 with doc citations moved in the same commit; the three new
   payloads' discriminants/reasons are append-only from birth. (3.2;
   evidence: the lockstep tests.)
6. Ceremony request v2 ships phone-side, v2-only, keys-required; the fleet
   holds epoch-4 certs with populated capability slots, minted on the normal
   diff path. (3.3 + the 3.4 run; evidence: the Swift suite + the runbook
   record.)
7. `results/M3.4.jsonl` PASS on every gating criterion, `Production` + the
   SE root named, refusal arms live, the keyless arm named as
   hermetic-covered. (3.4.)
8. The host listener, the egress proxy, and the cert/snapshot wire format are
   byte-untouched by this phase (the structural expectations). (Evidence:
   the diff + the standing freeze tests.)
9. The gate stays green throughout; NO version bump before close; the close
   bumps to **`0.15.0`** with the CLAUDE.md citation in the same commit.

## Risks and open questions

- **The iroh ~30 s idle timeout vs a2a conversations** (the M1.3 lesson): a2a
  connections are request-scoped and short-lived by design here, but the
  runner and tests must not assume a held-open a2a conn survives idle —
  redial is the posture; criteria accept either close shape (the m22/m24
  precedent).
- **The ceremony diff UX for key addition** is real app work: an epoch-4 diff
  showing "zero members changed, five keys added" must be unmistakably
  distinct from a membership change. Mitigation: the 3.3 table tests pin the
  presentation cases; the broader UX pass stays operator-led (recorded, not
  this phase).
- **The Ed25519 dependency in `proxenos-mesh-cert`** is a security-review
  addition to an always-built trust crate. Mitigation: pinned version,
  `deny.toml` vet, the review recorded in the 3.1 commit body.
- **Scope-creep tripwire:** any pull toward discovery, relay policy, routing
  off presence, inference-over-mesh, or coordinator-in-proxd is
  byzantion/phase-4+ material — STOP and defer (the non-goals name the
  triggers). Any apparent need to change the cert/snapshot format is an ADR
  event (`future/0042` rides it).
- **Two live ceremonies in one run (epochs 4 and 5)** doubles the phone
  choreography of m24. Mitigation: the runbook is two passes of the same
  seven steps; the throwaway seat keeps the durable world clean; the m24
  pipeline is proven.
- **Open (deliberately deferred, recorded):** the local-row interpretation
  rule for pre-envelope capabilities (`future/0022`'s mid-v2 note) — nothing
  in this phase reads or writes `capabilities` rows for foreign principals,
  so the backfill question stays open until a phase persists envelope-derived
  state; the envelope TTL default (24 h) is re-pinned in byzantion/phase-4
  against measured session lengths (`future/0033`).

## What this phase does NOT cover

Fleet-aware routing and cross-node inference (byzantion/phase-4:
`proxenos/inference/1`, `CrossNodeBackendView`, presence as a routing input,
0043 §1–§4 + §7); the fleet UI incl. the foreign-audit surface
(byzantion/phase-5); billing/entitlement (byzantion/phase-6, 0043 §5);
remote issuance + delegation bounding (`future/0006`); re-delegation
(`future/0033`); the aggregation store; a2a task semantics (the two-way door
stays open); Windows seats (`future/0036`); multi-authority roots
(`future/0038`); the revocation ceremony (trigger unchanged — omission still
expresses retirement).
