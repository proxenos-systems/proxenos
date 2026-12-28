# ADR 0012 — The zero-knowledge boundary

> **Status:** Accepted
>
> ✅ **Implemented at byzantion/2.1–2.2 (`proxenos-agora`):** the base
> coordinator is built against this enumeration — the data inventory +
> retention posture in the byzantion/phase-2 PRD is the per-component
> realization; the recorded automated-distribution run is `results/M2.2.jsonl`.
>
> **Date:** 2026-06-24
> **Resolves:** [ADR 0011](0011-device-cert-format-and-trust-chain.md) deferred
> `mesh_ip` bind-vs-assign decision → **bind (N)**, via the addressing invariant
> below.
> **Amends:** [ADR 0011](0011-device-cert-format-and-trust-chain.md) decision 3
> (`mesh_ip` is now specified IPv6-first, generously ranged, version-tagged) — see
> Consequences.
> **Related:** [ADR 0010](0010-coordinator-open-closed.md) (the open/closed line is
> drawn *at* this boundary; the AGPL base coordinator being auditable is what makes
> this enumeration *verifiable*), the mesh architecture threads (the zero-knowledge
> coordinator design + the Fable 5 review's untrusted-signed-state-cache),
> `future/0022` (cross-host capability token).
>
> **See also:** [ADR 0014](0014-trust-posture-and-recovery-reservation.md) — the v2
> coordinator cache reserves schema room for a future recovery counter/epoch
> (`future/0035`'s resume-on-recovery), so adding it later is additive, not a migration.
> This decision is **not** changed.
>
> **Amended by:** [ADR 0015](0015-mesh-transport-iroh.md) (2026-07-01) — the mesh
> data plane is iroh (QUIC/TLS 1.3), not WireGuard, and addressing is
> dial-by-`EndpointId` (`mesh_ip` removed). The boundary enumeration itself survives
> transport-neutrally; inline ⚠ notes restate the affected bullets. The DERP-relay
> bullet stays literally true (iroh-relay is a DERP descendant). Also by
> [ADR 0028](0028-relay-entitlement-and-subscription-tiering.md) (2026-07-22) —
> §2 gains the billing conceded entry (*"root X is paid"*, held only at the
> `ee/` entitlement service, never at the relay/coordinator); inline ⚠ note in
> §2. The hard boundary (§1) is untouched.

## Context

The "zero-knowledge coordinator" is the load-bearing differentiator: compromise the
coordinator and you get denial-of-service and metadata, **never** plaintext or
forged trust. For that claim to be *enforceable rather than asserted*, the boundary
must be written down **by construction, before any coordinator code** — an explicit
enumeration of what the coordinator must never see or do, against which all
coordinator code is checked. This is the third of the three gating documents (after
`0010` open/closed and `0011` cert format), and the one both now lean on: `0010`
point 3 made "the zero-knowledge floor" the rule for what stays open, and `0011`
deferred its `mesh_ip` decision *to this doc* because the bind-vs-assign choice is
adjudicated by the boundary, not decided inside the cert format in isolation.

This ADR (a) enumerates the boundary, (b) resolves the one place two prior
directions conflicted — the `mesh_ip` bind-vs-assign — and (c) records the
operational invariants that keep the boundary from being eroded by scale, business
features, or a hurried self-host.

## Decision

### 1. The hard boundary — what the coordinator MUST NEVER do or see

- **Never sees plaintext inference data.** Prompts, completions, and all
  application traffic are WireGuard-encrypted end to end; the coordinator handles
  only opaque-encrypted bytes, and only when relaying.

  > ⚠ **ADR 0015:** "WireGuard-encrypted" → QUIC/TLS-1.3-encrypted between
  > `EndpointId`s. The property — E2E encryption; coordinator/relay hold no session
  > key — is unchanged.
- **Never holds the mesh root key.** The phone is the only CA; the coordinator
  cannot forge a cert.
- **Never holds any device private key.** It sees only public keys, inside signed
  certs.
- **Never can decrypt relay traffic.** DERP-style relay forwards opaque encrypted
  UDP; the coordinator has no key for it.
- **Never makes the addressing binding authoritative** — the **addressing
  invariant**: a mesh IP→device binding is authoritative *only* via a signature
  from the phone-rooted certificate chain. The coordinator never *signs, holds, or
  alters* that binding. It *may* propose a candidate address (the org-tier hybrid,
  decision 3) and *may* publish a name→address mapping (the naming authority); it
  may never make the binding real — only the chain's signature does. (This resolves
  `0011`'s deferred `mesh_ip` decision in favor of **bind / N**: the IP is
  phone-signed into the cert.)

  > ⚠ **ADR 0015:** there is no mesh IP: the invariant re-homes onto
  > `DeviceCert-signs-EndpointId` — only the phone-rooted chain makes an
  > identity↔address binding authoritative; the coordinator may publish a
  > `name→EndpointId` map but never signs it. Bind/N's *never-signs* rule carries
  > over; the allocator question dissolves (a device generates its own transport
  > keypair; there is no address to allocate — decision 3's org-tier flexibility
  > survives in 0011's chain-depth ≥ 2 issuance).
- **Never makes trust decisions.** It distributes signed certs and signed state;
  trust validation is client-side against the phone-rooted chain.

### 2. What the coordinator MAY see and do (stated honestly)

The boundary is about *data, key material, trust forgery, and authoritative
addressing* — not about hiding all metadata, which a coordination service
necessarily handles. The coordinator legitimately sees and does: device public keys
and signed certs (cannot forge); the **name→IP map** (the naming authority);
**signaling / NAT-traversal connection metadata** — who connects to whom, and when
(the unavoidable metadata of coordination; the claim is no *data*, not no
*metadata*); **opaque-encrypted relay bytes**; and it serves as the **untrusted
signed-state cache** — the revocation list *and*, under N, the allocation table,
both as signed certs it cannot forge. Choosing N makes this cache load-bearing for
**two** recoveries (revocation *and* allocation), so its design must hold both, not
revocation alone.

> ⚠ **ADR 0015:** under iroh, two concessions sharpen: the **relay operator** (the
> hosted tier included) sees connection metadata by construction, and a QUIC endpoint
> discloses **liveness** to any prober (the TLS handshake completes before rejection),
> where WireGuard was silent. Both within this section's conceded envelope; the
> go-with-mitigations posture is coordinator-mediated private discovery by default.

> ⚠ **ADR 0028 (billing, 2026-07-22):** one conceded entry is added — the linkage
> **"root X is paid"** (`root_pub_hash ↔ rail_subscription_id`), the minimum
> metadatum for paid infrastructure, held ONLY at the `ee/` entitlement service,
> never at the relay/coordinator. The voucher-refresh path additionally shows that
> service per-root fetch timing (liveness metadata — recorded in the phase-10 PRD's
> data-inventory contract). The relay itself learns only the presented voucher's
> `{root, tier, expiry}` — RAM-only, gone at RESTART (an idle slot lingers until its
> entitlement horizon plus a prune slack, ~14 days worst case; not "gone at
> disconnect"); customer identity (name/email/payment) exists only at Apple, never
> at Proxenos. Slot-existence (≈ which roots are paying) stays an operator-only
> concession — the hosted relay must not expose it to other customers as an
> enumeration oracle (ADR 0028 build item).

> ⚠ **QUIC address discovery (release-readiness t8/09, 2026-11-24):** a paid or
> hosted relay that serves QUIC address discovery (UDP 7842, whenever
> `[relay.tls]` is set; it needs no voucher) sees any prober's source IP and UDP
> port, returns them to that prober, and keeps them only for the connection's
> life; it could join that port to a device's relay connection by IP and timing.

> ⚠ **ADR 0028 amendment (free relay tier, ratified 2026-10-15):** the
> conceded entries, all outside §1:
> - **A per-root free-registration row**, at the `ee/` entitlement service
>   only. It is `root_pub_hash` and an expiry rounded up to at least a week,
>   with no row id, no timestamps and no device field. It is the same class
>   as *"root X is paid"*. Registration, renewal and delete each need root
>   proof-of-possession (decisions 14 and 18), so only the root's holder can
>   create, extend or remove its row.
> - **An expiring deny-list of root fingerprints**, at free relays only. It is
>   durable and operator-authored. Each entry is a fingerprint and an expiry,
>   nothing else.
> - **What a free relay sees.** A free relay is relay-only and stateless.
>   - At connect, it sees:
>     - the BASIC voucher, including its `issued_at`;
>     - the whole device cert: the mesh's public key, the root's custody
>       class (`key_provenance`), the device's keys and device ID, its user
>       id, role and allowed routes (fixed values today), and when the cert
>       was signed;
>     - the device's IP.
>   - On its QUIC address discovery listener (UDP 7842), which needs no
>     voucher, it sees any prober's source IP and UDP port, returns them to
>     that prober, and keeps them only for the connection's life; it could
>     join that port to a device's relay connection by IP and timing.
>   - While the device is connected, it holds one RAM record (root
>     fingerprint, endpoint id, connection id, expiry), plus iroh-relay's
>     note of which devices talk through it.
>   - It holds no snapshot.
>   - A removed device loses mesh access as soon as the seats install the
>     epoch that removes it: they refuse its new connections and tear down
>     its live ones, SSH sessions included, because the seat's admission is
>     the security boundary. The free relay keeps no membership and checks
>     admission only at connect, so until its cert's `not_after` (at most 90
>     days under decision 20, less if the phone chose a shorter lifetime) the
>     device can still hold a relay connection. Over it, the device can push
>     datagrams that its former seats drop, and it can exchange traffic with
>     a willing endpoint on the same relay. That traffic counts against the
>     mesh's free allowance and could get the mesh blocked. The sweep ends
>     the connection at expiry. Same-root forwarding, an open design item
>     (`future/0190` §12 a), would stop the device relaying to anyone
>     outside the mesh, but not to endpoints that still hold the mesh's
>     root. A root-signed revocation note that the mesh's seats deliver to
>     the relay, also an open design item, would close the rest without the
>     relay keeping membership.
> - **No device marks in the test period.** Free registration calls neither
>   Apple nor Google (decision 17). If decision 17's release ruling adds a
>   device gate, its marks at Apple and Google, and the timing-join residual
>   (`future/0190` §7), join this list first. *(2026-12-27: that ruling was no
>   gate. This holds for any device gate added later; ADR 0028 decision 21.)*
> - **A tier oracle.** The paid voucher route, `/v1/voucher`, answers a
>   BASIC-only root exactly as an unknown root. The BASIC route reveals whether
>   a root is registered free to anyone holding its public key. Members,
>   relays and former members all hold root public keys.
> - **Per-mesh traffic counters at free relays: DEFERRED, not built.**
>
> Full inventory: [`future/0190`](../future/0190-a-free-relay-tier-design-input.md)
> §7.

### 3. The pluggable-allocator rule

The mesh IP is phone-signed into the cert; the **allocator is a separate, pluggable
concern**, not fixed by the format. Prosumer tier → the phone allocates and signs.
Org tier → the coordinator *proposes* a non-colliding IP and the appropriate chain
cert *signs it in* (the hybrid). This is exactly why the addressing invariant
forbids the coordinator *signing* the binding but permits it *proposing*: proposing
leaks nothing (the IP is metadata the coordinator already sees in the cert), while
signing would be forgery. The rule preserves the org-scale path and avoids
phone-as-IPAM collisions and onboarding friction, without surrendering the
signed-into-the-cert integrity. **Do not hard-code phone-allocation as the only
path** in the v2 implementation — that is the trap that would foreclose the org
tier.

### 4. The authorization-vs-policy split

The cert binds **authorization** — what a device *may* do (`role`,
`allowed_routes`, chain position) — which changes rarely and is signed. Mutable
operational **policy** — what a device is allowed to do *right now*
(enable/disable, scoping, limits) — lives in the coordinator / `ee/` layer and
changes **without re-issue**. This keeps business reconfiguration off the re-issue
path, so multi-user/observability/policy features never generate cert churn.

*Note (2026-12-27, future/0102):* a factor-signed grant is not this policy layer.
Grant records are a plane of their own (ADR 0029, decision 8), and no
coordinator carries, judges or sees them.

### 5. Self-host security commitments (the secure config is the default)

- **The coordinator control channel is authenticated by the mesh trust root and has
  no plaintext mode.** Its transport security bootstraps from its own phone-rooted
  cert; there is no "configure TLS yourself" step a hurried self-hoster skips by
  running it in the clear.
- **The data path is WireGuard, encrypted by definition** — safe to expose;
  exposing mesh ports is never the unencrypted-port mistake.
- **Backends stay localhost-only, reached *through* the encrypted mesh** (the
  "through the mesh, not direct" principle). Cross-host access is daemon-to-daemon
  over WireGuard proxying to a *localhost* backend, so the self-hoster never has a
  reason to expose a plain-HTTP backend port. This *is* the unencrypted-port
  mitigation: the raw cross-host HTTP path that would invite open plaintext ports
  is the path the mesh deletes.

  > ⚠ **ADR 0015:** "WireGuard" → the iroh QUIC/TLS-1.3 mesh transport in both
  > bullets above; the commitments stand verbatim (the data path is encrypted by
  > definition; backends stay localhost-only, reached through the encrypted mesh,
  > daemon-to-daemon).

- **The secure configuration is the path of least resistance** — coordinator
  defaults to mesh-authenticated transport; the daemon defaults to localhost
  backends + mesh federation; no supported configuration exposes a plaintext port.
  The easy thing is the secure thing.

> ⚠ **Addendum (2026-07-16): the localhost-only line is now ENFORCED at backend
> registration.** Until now nothing checked it, and an expedient plaintext-LAN
> registration (a dogfood daemon consuming another box's vLLM directly) slid
> through on exactly that gap. The daemon now REFUSES (`bad_request`) a
> registration whose `endpoint_url` host is not loopback (`localhost`,
> 127.0.0.0/8, `::1`) when the backend is local by EITHER signal — a
> local-engine `BackendKind` (proto tags 1–99) or
> `sovereignty_default = Local` — since either signal alone is evadable by
> mis-declaring the other. Hosted providers are exempt (remote endpoints are
> their nature; the hosted gate already keeps them off the mesh). Dev escape
> hatch: `PROXENOS_ALLOW_NONLOCAL_BACKENDS` on the daemon (bring-up flows
> only, never a shipped posture — the `PROXENOS_SKIP_BACKEND_DOCTOR` idiom).
> The check is registration-time only; previously stored rows keep probing.
> Enforcement site: `handle_register_backend` /
> `BackendConfig::violates_loopback_rule`.
>
> Context recorded with the same decision: the dogfood selfhost daemons became
> ordinary members of the operator's production fleet (membership ≠ authority;
> the capability envelope stays the containment). The explicit trigger to
> revisit that co-mingling is when a dedicated root-of-trust device is
> available for a separate dev fleet (a second ceremony domain) or dev pools
> start polluting production routing in practice.

## Consequences

- **Resolves `0011`'s `mesh_ip` bind-vs-assign (→ bind / N) and tightens `0011`
  decision 3:** `mesh_ip` is specified **IPv6-first, generously ranged (a large ULA
  space), and version-tagged**, so future addressing evolution is a field-value
  change rather than a format break, and there is no address exhaustion at scale.
  (`0011` keeps its number; add an `Amended by: 0012` pointer at its decision 3.)
- **`0010` exists to protect this boundary.** The ZK-critical base coordinator
  being AGPL/auditable is precisely what makes this enumeration verifiable; a closed
  coordinator would have made "zero-knowledge" an assertion, not a checkable
  property.
- **Enforce structurally where feasible, not by policy alone.** The strongest form
  of each "never" is architectural — the coordinator simply never possesses a key
  that could decrypt data or forge a cert, and the binding path simply has no
  coordinator-signing branch — so the boundary holds even against coordinator
  compromise, which is the threat model.
- **The N-over-T security delta is marginal — recorded so it is not oversold.**
  WireGuard authenticates by static key, so a malicious coordinator cannot
  impersonate or intercept via address manipulation in *either* model; at most it
  could misdirect a flow (a targeted DoS it can already achieve via discovery /
  signaling / relay). N is chosen for the **clean invariant, autonomy, and the
  one-sentence pitch** ("our coordinator can't even assign your addresses"), not a
  large cryptographic win.
- **Downstream:** the coordinator phase implements against this enumeration (it is
  the contract); `architecture/invariants.md` gains the addressing invariant, the
  pluggable-allocator rule, the authorization-vs-policy split, and the self-host
  commitments as named invariants; the coordinator-as-signed-state-cache design
  must hold revocation *and* allocation — and, per ADR 0014 decision 2, **reserve a
  schema field for a future recovery counter/epoch** so `future/0035`'s
  resume-on-recovery is an additive value rather than a schema migration. The resume
  logic itself defers to `future/0035`.

## Alternatives considered

- **Assert zero-knowledge without enumerating it.** Rejected — an un-enumerated
  boundary is unenforceable; the claim becomes marketing rather than architecture,
  and there is no contract to check coordinator code against. The entire point is
  "by construction, before code."
- **Coordinator-assigned addressing (T).** Rejected — it puts the coordinator in
  the addressing path, trading a clean invariant for a mitigating-factors argument
  ("it assigns, but key-auth makes that safe"). The adversarial pass found the
  security delta marginal but the clean-invariant / autonomy / narrative cost real;
  for a maximal-ZK product the clean invariant wins. The pluggable-allocator hybrid
  (decision 3) recovers T's at-scale allocation benefit without surrendering the
  signed binding.
- **Pure-N with no allocator flexibility (the phone always allocates).** Rejected —
  phone-as-IPAM collides at org scale and adds phone-availability friction to
  onboarding; the pluggable-allocator rule preserves the org path while keeping the
  binding phone-signed.
- **Fixed IPv4 `mesh_ip`.** Rejected — a 32-bit address space risks exhaustion at
  scale and makes addressing-scheme evolution a format break; IPv6-first with a
  generous range and a version tag keeps evolution inside the reserved field.
