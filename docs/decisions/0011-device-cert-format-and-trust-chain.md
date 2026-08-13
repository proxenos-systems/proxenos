# ADR 0011 — Device certificate format and trust chain

> **Status:** Accepted
> **Date:** 2026-06-24
> **Related:** [ADR 0010](0010-coordinator-open-closed.md) (the cert format +
> validation are AGPL/zero-knowledge-critical; issuing multi-level chains is the
> commercial `ee/` tier), [ADR 0012](0012-zero-knowledge-boundary.md) (resolves
> this ADR's `mesh_ip` addressing decision as bind/N and defines the boundary the
> cert chain enforces), [ADR 0005](0005-defer-mesh-to-v2.md) (mesh is v2), the mesh
> architecture threads (the three-plane E2EE sketch — the phone-rooted CA; the
> Fable 5 review — the four reserved fields + device-identity-≠-keys),
> `future/0022` (cross-host capability token — the runtime grant that rides on the
> cert's identity).
>
> **See also:** [ADR 0014](0014-trust-posture-and-recovery-reservation.md) — builds on
> this decision's reserved chain-depth ≥ 2 (decision 2) and software-root case (decision
> 4): v2 launches hardware-rooted (the depth-1 prosumer default specified here), and the
> reserved depth ≥ 2 is the hook for the deferred seed-escrow recovery mode
> (`future/0035`). This decision is **not** changed.
>
> **Amended by:** [ADR 0015](0015-mesh-transport-iroh.md) (2026-07-01) — the mesh
> transport is iroh (QUIC/TLS 1.3, dial-by-`EndpointId`), not WireGuard: the
> transport-key slot holds a type-tagged Ed25519 iroh `EndpointId`, `mesh_ip` is
> removed (addressing = `DeviceCert-signs-EndpointId`), and the X25519/boringtun
> consequence is void. The P-256 root, Nebula field model, `format_version`
> discipline, and reserved authorization fields are unchanged. Inline ⚠ notes mark
> the amended passages; the original text is preserved as the decision record.
>
> **Tightened by:** the byzantion/1.2 cert-format freeze (2026-07-03) — the frozen
> v1 verifier accepts **depth-1 chains only**; depth ≥ 2 requires a future
> `format_version` that defines the intermediate shape (see the inline ⚠ at
> decision 2; [ADR 0016](0016-cert-format-multi-authority-reservations.md) item ⑦).
>
> **Reaffirmed by:** [ADR 0030](0030-device-identity-returns-to-uuid.md)
> (2026-08-09) — the byzantion implementation drifted from decision 1's opaque
> UUID to operator-typed member names in the `device_uuid` slot; no ADR ever
> overrode the decision. ADR 0030 ratifies the return to phone-minted UUIDs at
> cert/snapshot format v3 and adds the allocation, entropy, and rendering rules
> decision 1 left open. See the inline ⚠ at decision 1.

## Context

The device certificate is the mesh's identity artifact: the phone's mesh root key
signs a cert binding a device's keys to the mesh, and every authenticated mesh
action (the WireGuard handshake, cross-host capability grants) chains back to it.
The coordinator distributes certs but cannot forge them — the phone is the only CA
— so under ADR 0010 the cert format and its validation are **AGPL, in the open
base**: their auditability is what makes the unforgeable-trust / zero-knowledge
claim *checkable* rather than asserted.

Two properties make the format a one-way door:

1. **Re-issuing certs to fielded devices is a brutal, brand-damaging migration**
   (every device must re-pair). The format must therefore be **versioned from
   birth** and **reserve forward fields it does not yet use**, so that v2/v3
   capabilities (gateways, multi-user, post-quantum keys) do not force a re-pair.
2. **v1.0.0 ships no device cert** (verified — the v1 trust artifact is the
   capability lattice). So "cert-format v1" is **born in the mesh epic (product
   v2)**, not retrofitted into the shipped product. The Fable 5 review's "reserve
   these fields in v1" is realized as "reserve them in the *first* cert-format
   version," which this ADR defines. There is no pre-existing cert to migrate; the
   obligation is to get version 1 right because version 2 is the expensive one.

This ADR fixes the identity model, trust-chain semantics, the forward-reserved
fields, and the versioning discipline — the parts costly to change once certs are
fielded — while deferring the choices that remain genuinely open (where the org
chain roots).

## Decision

1. **Device identity ≠ device keys.** The principal is a **stable, opaque device
   ID (a UUID)**, minted at first pairing and never reused; it is what the data
   model, the audit log, and ACLs reference. Cryptographic keys — the X25519
   (WireGuard) key, the **P-256/ECDSA signing key** (hardware-resident in each
   platform's secure element — phone Secure Enclave, Android StrongBox, or a TPM
   on a self-hosted root), and any future post-quantum key — are **rotatable
   attributes** the cert binds to that identity, not the identity itself. Key rotation re-issues a cert for the *same* device ID; it is not a new
   device. (The cheap-now / six-month-migration-if-wrong decision from the
   architecture review.)

   > ⚠ **Amended by ADR 0015:** the transport-identity key is the Ed25519 iroh
   > `EndpointId` (type-tagged in the cert as `transport_key_kind`), not an X25519
   > WireGuard key. The device-identity-≠-keys model and key rotation semantics are
   > unchanged.

   > ⚠ **Reaffirmed by ADR 0030 (2026-08-09):** the shipped byzantion
   > implementation drifted to operator-typed member names in the `device_uuid`
   > slot — documented in code comments and one invariants bullet, never decided
   > in an ADR. ADR 0030 returns the field to this decision's phone-minted,
   > never-reused UUID at cert/snapshot format v3 (a fresh ceremony re-enrolls
   > every seat; human-friendly names become phone-side petnames rather than
   > wire values). This decision's text needed no change — that is the point.

2. **Trust chain: phone-rooted, depth-1 for prosumers, chain-depth ≥ 2 reserved.**
   The prosumer/self-host model is **mesh-root (phone) → device**, a single
   signature. The format reserves a **chain-depth field and the issuer-chain
   structure for depth ≥ 2** (`org → user → device`) so the multi-user/enterprise
   hierarchy can be added without a format break. Per ADR 0010, **validating** any
   valid chain (depth 1 or N) is AGPL/open; **issuing** the intermediate org/user
   certs (depth ≥ 2) is the commercial `ee/` tier. A prosumer validator accepts and
   verifies a multi-level chain it encounters — it simply has no commercial path to
   *mint* one.

   > ⚠ **Tightened at byzantion/1.2 (the cert-format freeze):** the frozen v1
   > verifier enforces `chain_depth == 1` and fails closed on anything deeper —
   > v1 defines no intermediate shape, so "accepts and verifies a multi-level
   > chain" does not hold under format-v1. The *reservation* stands (the
   > `chain_depth` field + issuer-chain structure are frozen in); depth-≥2
   > verification arrives via a future `format_version` (ADR 0016 item ⑦,
   > `future/0038`), an additive verifier upgrade — fielded depth-1 certs stay
   > valid, never re-paired.

3. **Four forward-reserved fields, present in cert-format v1, unpopulated/at
   defaults in the prosumer MVP:**
   - **`mesh_ip`** — the device's mesh-internal address, **phone-signed into the
     cert (bind / N)**, specified **IPv6-first, generously ranged (a large ULA
     space), and version-tagged** so addressing-scheme evolution is a field-value
     change rather than a format break and there is no address exhaustion at scale.
     The *allocator* is a separate, pluggable concern — prosumer: the phone
     allocates and signs; org tier: the coordinator *proposes* a non-colliding IP
     and the appropriate chain cert *signs it in* — but the binding is authoritative
     only via the phone-rooted-chain signature. See ADR 0012 for the addressing
     invariant and the reasoning behind bind/N.

     > ⚠ **Amended by ADR 0015:** `mesh_ip` is **removed**, not reserved-inert — iroh
     > has no overlay IP; the address *is* the `EndpointId`, and the addressing
     > invariant re-homes onto `DeviceCert-signs-EndpointId`. The other three reserved
     > fields stand, with one re-semantication: `allowed_routes` shifts from "CIDRs
     > this node may *route for*" (subnet-router — no packet routing exists under
     > dial-by-`EndpointId`) to "CIDRs this node may **proxy egress to**" (an
     > application-layer gateway role).

   - **`allowed_routes`** — CIDR(s) a device may route for, for the
     gateway / subnet-router role.
   - **`role`** — role claims (plain node, relay, gateway, and headroom for
     org-tier roles), so version-gated behavior keys off a *signed* field rather
     than out-of-band config.
   - **`chain_depth` / issuer-chain structure** — per decision 2.

4. **Format basis: a compact, versioned, P-256/ECDSA-signed structure modeled on
   the Nebula certificate field set — not X.509 — with exactly one signature
   algorithm per format version.** Encode in the project's existing protobuf (or
   CBOR/COSE), carry an explicit **`format_version`**, and sign with the phone's
   (or self-hosted root's) **P-256 key**. P-256 is chosen because it is the
   **universal secure-element curve**: phone Secure Enclave, Android StrongBox,
   TPM 2.0, HSMs, and smartcards all implement non-extractable P-256/ECDSA, while
   **none reliably implement Ed25519** (iOS Secure Enclave: none; Android
   StrongBox: explicitly not implemented — only the weaker TEE tier; TPM:
   sparse/optional) — so P-256 is the only curve that keeps the root key
   hardware-resident across *every* root scenario (phone, Mac, Linux-with-TPM).
   Software signing (a root with no secure element) uses **RFC 6979 deterministic
   ECDSA**, which removes the nonce-reuse risk that is ECDSA's only material
   weakness; hardware-resident signing relies on the secure element's TRNG. Borrow
   the *field model* (identity, keys, validity, IP, groups→roles, issuer chain)
   from Nebula/SPIFFE rather than inventing semantics; reject X.509/ASN.1 as the
   wrong weight and a parser-footgun surface. **No runtime signature-algorithm
   agility** — exactly one algorithm per `format_version`, following the WireGuard
   "cryptographic versioning, not agility" principle (runtime negotiation is what
   gave TLS its downgrade attacks). The validator does explicit version
   negotiation; an unknown forward-optional field is ignorable by an older
   validator **only where doing so cannot change a trust decision** — fields that
   would change a trust decision gate on `format_version`, never silent-ignore.
   **`format_version` is the single algorithm-migration hook**: when a
   post-quantum signature is standardized and supported by the secure elements,
   that is a new format version — likely a **P-256 + PQC hybrid** so the cert is
   safe if either algorithm holds — rolled out via the version negotiation already
   specified, never two live algorithms in one version.

5. **The cert format and validation live in the AGPL base; issuance of multi-level
   chains is `ee/`.** (Restating the ADR 0010 line for this artifact so it is not
   re-litigated.)

## Consequences

- **The reserved fields foreclose nothing and cost little now.** v1 certs carry
  the fields at defaults (`mesh_ip` excepted — it is populated and signed from the
  start under bind/N); v2 features (gateways, org hierarchy, PQ keys) populate the
  rest with no re-pair. This is the entire point of fixing the format before
  fielding certs.
- **Addressing is resolved, not deferred.** `mesh_ip` is phone-signed into the cert
  (bind/N) with a pluggable allocator; the coordinator may propose and name an
  address but never signs or alters the binding. The full reasoning and the
  boundary it enforces live in ADR 0012; this ADR carries only the field spec.

  > ⚠ **Amended by ADR 0015:** resolved differently — the field is removed; the
  > invariant (only the chain makes the binding authoritative) survives on
  > `EndpointId`.
- **One semantic decision remains genuinely open — flagged so it is not lost:**
  **where the depth-≥2 chain roots.** The prosumer root is the phone. The
  `org → user → device` chain needs a root: an **admin's phone** (preserves the
  phone-rooted differentiator at the org tier) versus an **org CA / managed key**
  (breaks phone-rooting for orgs). The `role`/issuer-chain fields are specified to
  support *either*, so the multi-user-tier design is not foreclosed — but the
  phone-rooted thesis argues for admin-phone-rooting, and the commercial-tier ADR
  must close it.
- **Versioning is the migration insurance.** `format_version` present from v1 +
  validator negotiation makes the v2 capability rollout additive, not a re-pair
  event.
- **The signing algorithm keeps the root hardware-resident everywhere, and PQC is
  a version bump not a re-pair.** P-256/ECDSA is enclave/StrongBox/TPM-resident on
  phone, Mac, and self-hosted roots — the property that matters most for a root CA
  under a mobile app/OS-compromise threat model. The WireGuard key is a *separate*
  X25519 key (`boringtun` holds it in app memory regardless of secure-element
  support — not a residency candidate, and WireGuard mandates Curve25519). The
  post-quantum future arrives as a `format_version` (likely P-256 + PQC hybrid) via
  the negotiation already specified, never a second live algorithm.

  > ⚠ **Amended by ADR 0015:** the WireGuard data plane is replaced by iroh
  > (QUIC/TLS 1.3), so there is no X25519 WireGuard key and no `boringtun`. The
  > transport key is the Ed25519 iroh `EndpointId` — software-resident, exactly as
  > the X25519 key would have been, so no residency regression — and stays distinct
  > from the `future/0022` capability key (0015 decision 4). The P-256 root-residency
  > argument and PQC-as-version-bump path are unchanged.

- **Auditability holds.** Cert format + validation being AGPL (0010) means the
  trust chain is verifiable end to end; a closed format would have made the
  unforgeable-trust claim uncheckable.
- **Downstream:** the coordinator phase implements cert distribution against this
  format; `future/0022`'s capability-token envelope references the **device ID**
  (decision 1) as its subject; the multi-user-tier ADR closes the org-rooting
  question above.

## Alternatives considered

- **Invent a bespoke cert format.** Rejected — reinventing trust-cert semantics is
  a footgun; the Nebula/SPIFFE field models already encode the hard-won shape
  (identity, validity, groups/roles, issuer chains).
- **X.509 / SPIFFE-X509-SVID as the encoding.** Standard tooling, and the
  trust-domain model fits `org → user → device`. Rejected as the *encoding* because
  X.509/ASN.1 is heavyweight and parser-risk-dense for a mesh device cert — the
  field model is borrowed, the ASN.1 bytes are not. A compact P-256/ECDSA-signed
  proto/CBOR structure gets the same semantics at far lower weight and versions
  more cleanly.
- **Ed25519 signing, or runtime signature agility.** Ed25519 is the better curve
  *in software* (deterministic nonces, simpler, Curve25519 family), and agility
  feels future-proof. Rejected: **no secure element reliably implements Ed25519**
  (iOS SE none; Android StrongBox not implemented; TPM sparse), so an Ed25519 root
  cannot be hardware-resident — the property that matters most for a root CA —
  while P-256 can be, everywhere; **RFC 6979** already gives software P-256
  Ed25519's nonce safety; and runtime sig-alg agility adds downgrade surface (the
  TLS lesson) for no benefit, since `format_version` provides clean future
  migration without two live algorithms. A hard NIST-curve-aversion *policy* is the
  only remaining Ed25519 case, and it is addressable later via the same
  `format_version` hook — not a reason to carry the surface now.
- **Identity = the public key (no separate device ID).** Simplest, but it makes key
  rotation indistinguishable from device replacement and breaks every ACL/audit
  reference on rotation — the exact migration decision 1 avoids. Rejected.
- **No reserved fields; add them when needed.** Rejected — this *is* the one-way
  door: adding a trust-affecting field after certs are fielded forces a re-pair of
  the entire mesh.
- **`mesh_ip` assigned by the coordinator (T), or fixed IPv4.** Rejected — see ADR
  0012: coordinator-assigned addressing puts the coordinator in the addressing path
  for a marginal security delta, and fixed IPv4 risks exhaustion and makes
  addressing evolution a format break. Bind/N + IPv6-first + version-tagged is the
  chosen form.
