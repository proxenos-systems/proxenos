# ADR 0028 — Relay entitlement & subscription tiering: the voucher trust model (subscription-or-nothing, IAP-first, the AGPL gate / `ee/` source split)

> **Status:** Accepted
> **Date:** 2026-07-22
> **Ratified:** 2026-07-22 — Ratified-by: Dustin Douglas (the ADR-0023/0026
> pattern: operator sign-off on the phase-10 PRD's resolved-decisions ledger
> WAS the ratification act, recorded at byzantion/10.0).
> **Promotes:** [`future/0046`](../future/0046-hosted-relay-tiering-and-free-tier-gate.md)
> (its §11 named the billing kickoff as the promotion trigger — this is it;
> the §2–§4 free-tier gate machinery is DESCOPED by decision 1 and preserved
> there as the recorded fallback) and
> [`future/0043`](../future/0043-authorized-relay-set-and-relay-entitlement.md)
> §5 (the voucher plumbing, carried essentially intact — one field recast in
> decision 3).
> **Supersedes (partially):** [ADR 0004](0004-v1-product-pivot-fleet-orchestration.md)'s
> revenue-model price sketch (free two-machine tier; $5–10/mo individual;
> $15–50/mo household/team — a rationale bullet, never ratified as a SKU).
> The ratified consumer SKU is decision 2. ADR 0004's product pivot itself
> stands untouched.
> **Amends:** [ADR 0012](0012-zero-knowledge-boundary.md) §2 — the
> conceded-metadata inventory gains the *"root X is paid"* entry (the
> addendum lands in 0012 itself, same commit; pre-flagged there by
> `future/0043` §5 and `future/0046` §8).
> **Related:** [ADR 0005](0005-defer-mesh-to-v2.md) (the pricing
> precondition: paid ⇔ genuine infrastructure cost),
> [ADR 0010](0010-coordinator-open-closed.md) (the zero-knowledge licensing
> line the gate/source split enforces),
> [ADR 0019](0019-mesh-cert-format-v2-relay-set-and-domain-separation.md)
> decision 2 (the voucher never reads the snapshot — upheld),
> [ADR 0020](0020-embedded-coordinator-serving-in-proxd.md) (the ZDR guard +
> the relay-as-separate-persona posture the gate lives inside),
> [`future/0038`](../future/0038-org-key-authority-and-keystore-backends.md)
> (the issuer-key hardware-custody reservation decision 6 defers into),
> [`future/0039`](../future/0039-ee-entitlement-gate.md) (the `ee/`
> entitlement-gate stub — boundary apparatus discharged this phase,
> activation-gate machinery deliberately NOT),
> [`future/0041`](../future/0041-phone-app-packaging-and-third-party-surfacing.md)
> §1 (the one-app-or-two question decision 5 partially resolves),
> Amendment 03 / Principle 15 (hosted layer metadata-only + self-hostable).

## Context

Billing is the first Proxenos feature whose economic point — knowing a mesh
is entitled — sits in tension with the ADR-0012 hard floor: the
coordinator/relay never sees plaintext, holds no keys, makes no
authoritative bindings, makes no trust decisions. The recorded design
(`future/0043` §5, built out and implementability-verified against
iroh-relay 1.0.1 in `future/0046`) answers the tension with a **signed
voucher**: a receipt reaches a Proxenos entitlement service; the service
mints a voucher binding the mesh root to a tier and expiry — no account, no
email, no PII; relays validate vouchers offline against a pinned issuer key,
stateless, with no customer database.

What remained open were the product forks: the tier model (free-P2P/paid-
fallback vs subscription-or-nothing), the payment rail (StoreKit vs
web/Stripe), issuer-key custody, and how much of the `ee/` tier lands. The
byzantion/phase-10 planning session (2026-07-22) resolved all of them; this
ADR is the durable record. Billing had slipped four times (6→7→8→9→10);
phase-10 builds it.

## Decision

### 1. Subscription-or-nothing — no free Proxenos-relay tier

Proxenos-managed relays serve **paying meshes only**. A mesh either
subscribes (decision 2), brings its own relay (any provider, authorized by
phone ceremony — unaffected, ungated), or runs LAN-only. There is no
free/throttled Proxenos-relay tier, which deliberately descopes
`future/0046` §2–§4 — the grace windows, per-mesh token buckets, and the
CGNAT gating policy — down to a **binary admission check** at the relay's
existing access-control hook, fully supported on stock iroh-relay 1.0.1
(0046 appendix, finding d: connect-time `Access::Deny { reason }` reaches
the seat typed).

The consequence is recorded honestly, not hidden: in iroh the relay is also
the hole-punch signaling channel, so an unpaid mesh gets **nothing** from
managed relays — not even connection-establishment assist. 0046 §1's
"free establishment / paid fallback" split dies with the free tier. Pricing
and app copy must state "relay-assisted connectivity is the paid feature,
full stop." CGNAT-only meshes that won't subscribe have LAN-only or
BYO-relay — the accepted, honest answer, stated in the app. Rationale for
the model: abuse-proof (every Proxenos-relay byte is paid for), dramatically
simpler (no grace tuning, no upstream iroh asks on the critical path),
cost-aligned (ADR 0005: the COGS is sustained relay egress), and the
reversible direction — a free tier can be *added* later (the preserved 0046
§2–§4 design is the fallback), whereas walking back a free allowance is a
taking-away. Revisit trigger: a deliberate product decision to add a funnel
tier.

### 2. The SKU: $2.99/mo · $29.99/yr, per-mesh, 14-day trial

The subscription unit is the **mesh** — keyed by `root_pub_hash` (SHA-256
of the 65-byte uncompressed SEC1 root public key, the fingerprint recipe the
app already uses). One subscription unlocks all seats of that mesh; tier
never keys on seat count. A 14-day introductory-offer free trial keeps the
funnel; the per-Apple-ID introductory-offer machinery (decision 5) is the
abuse bound — no free product tier is created by the trial. ADR 0005's
precondition holds: phase-1's H3c measurement (relay at 44% CPU / 1.13 GB
egress under a 32-stream 10.6 MB/s synthetic burst; the 2.09 MB/s
home-uplink datapoint) against fsn1-class pricing (~€4/mo including 20 TB
egress) shows even a mesh saturating a home uplink 24/7 (~5.4 TB/mo) is
covered with margin at $2.99 — the price charges for genuine infrastructure
cost, not rent.

### 3. The voucher artifact

A new root-signed-family trust artifact in `proxenos-mesh-cert`
(`voucher.rs`), cloning the lib.rs idiom: **P-256/ECDSA, RFC 6979
deterministic**, signature over `labeled(VOUCHER_DOMAIN_LABEL, payload)`
with the per-type, per-version, NUL-terminated label
`b"proxenos-relay-voucher-v1\0"` — a v2 is a new label constant, never an
edit. Payload (prost): `{format_version = 1, root_pub_sec1 (the FULL
65-byte key), tier (closed enum, PAID = 1; unknown ⇒ invalid, fail closed),
issued_at_unix, expires_at_unix, issuer_key_id (8-byte SHA-256 prefix of
the issuer pubkey — a selector into pinned keys, never a key)}`. Presented
connect-time as a Bearer token (base64url, ~220 chars) via the auth-token
carriage iroh-relay 1.0.1 already has end-to-end; validated **offline,
stateless** against a *plural* pinned issuer-key set (rotation = pin both,
rotate mint, unpin old). Golden-vectored from birth; max validity and
forward-skew guards enforced at mint AND verify; `VerifiedVoucher` has no
public constructor.

Two recorded recasts of the `future/0043` §5 shape: (a) the voucher carries
the **full root key**, not the hash — the hash is derived, so the
multi-tenant slot is self-bootstrapping from the voucher alone and there is
no ambiguity about what is hashed; `root_pub_hash` remains the external
identifier. (b) P-256 rather than the envelope's Ed25519 — the custody-
compatible choice (cloud KMS and TPM 2.0 sign P-256, not Ed25519), matching
the root-artifact idiom and decision 6's hardware path. ADR 0019 decision 2
is upheld: the voucher is a parallel artifact that never reads — or rides —
the membership snapshot. Mint and verify are co-located in the AGPL crate
(the `MeshRoot::mint`/`verify_cert` precedent; the commercial asset is the
issuer *private key* + the payment linkage, never the mint function), with
the external-custody signing-bytes/assemble seam from birth.

### 4. The gate/source licensing split, and the `ee/` bring-up

The **gate mechanism is AGPL, in-workspace, forever** — it lives in
`proxenos-agora` on the zero-knowledge floor ADR 0010 rules may never move
into `ee/`. The **entitlement source** — the payment-rail linkage,
subscription state, and the one durable record `root_pub_hash ↔
rail_subscription_id` — lives ONLY in the first real `ee/` crate
(`proxenos-entitlementd`: its own cargo workspace, commercial `LicenseRef`
SPDX headers, its own deny config plus the root `deny.toml` LicenseRef
entry, a CI job of its own, and a self-hostable container image per
Amendment 03 — the operated instance is a convenience, not the only way).
The one-way license edge stands: the open core builds, tests, and runs with
`ee/` absent, so voucher *verification* is structurally forced
self-contained.

The subscription store carries TWO rails from birth: `app_store` and
**`comp`** — operator-granted, time-limited $0 subscriptions (friends,
family, and the beta program; before App Store go-live the ONLY external
access path), administered by an on-box CLI writing the store directly (no
admin HTTP surface — the service's public routes stay three). A comp mints
ordinary `tier=paid` vouchers: the relay cannot distinguish a granted mesh
from a paying one and so learns nothing new. This does not reopen
decision 1: a comp is named, per-mesh, operator-signed-off, and time-boxed
— "every Proxenos-relay byte is paid" generalizes to "every byte is
operator-authorized," and the anonymous self-serve machinery decision 1
descopes stays dead.

> ⚠ **As built (byzantion/10.3–10.4):** the service's routes are
> `GET /healthz` and `POST /v1/voucher` always, plus `POST /v1/subscribe/nonce`,
> `POST /v1/subscribe` and `POST /v1/appstore/notifications`, mounted only when
> the App Store rail is configured (an unconfigured deployment does not have
> them at all): two routes without the rail and five with it, against the
> three written above. The no-admin-HTTP-surface property holds: `router()` in
> `ee/crates/proxenos-entitlementd/src/routes.rs` mounts nothing else, and
> `comp` remains the on-box CLI writing the store directly.

`future/0039`'s **activation-gate machinery is deliberately NOT built
here**: the entitlement service IS the entitlement source — self-gating it
is circular (its "entitlement" is possession of the issuer key and rail
credentials). 0039 stays Open; its boundary apparatus (LicenseRef,
CI split) is discharged by this phase; the activation check re-triggers at
the second `ee/` crate — the first *customer-deployed* `ee/` feature.

### 5. Payment rail: IAP-first, in Proxenos Root, as a bounded exception

The purchase surface is **Apple In-App Purchase (StoreKit 2) inside
Proxenos Root** — restoring `future/0043` §5's original shape ("the phone
app holds BOTH the mesh root and the StoreKit transaction") and resolving
`future/0046` §7 by its option A, bounded. The operator's call on the
air-gap trade, recorded: Root's Rust FFI surface is well-quarantined
(`ios/mesh-cert-ffi` is marshaling-only) and a second purchase-companion
app is awkward product shape; the purchase belongs in the app that owns the
root identity — no QR handoff, no desktop involvement, one HTTPS call.
**Normative bounds on the exception:** Root's network egress is limited to
StoreKit (system-mediated) and the entitlement-service origin; the
signing/ceremony paths are untouched and remain fully offline; the pane is
UI-isolated from the custody surface. This partially resolves `future/0041`
§1 (the purchase-surface half; the one-app-or-two question otherwise stays
open there).

Rationale over web/Stripe, recorded: **every mesh already requires an
iPhone** (the SE root is iOS-only), so IAP's usual reach objection does not
exist; **Apple holds ALL customer identity** — the entitlement service sees
only a pseudonymous `originalTransactionId`, which fits the
zero-customer-identity thesis strictly better than a Proxenos-owned Stripe
customer record (name/email/card in the project's own processor dashboard);
per-Apple-ID **introductory offers bound trial abuse for free** (under
subscription-or-nothing the trial is the only free relay path, so this is
load-bearing); and at $2.99/mo the processor cut is a wash (Apple Small
Business Program 15% vs Stripe ~13% on small charges). The binding is
mesh-private in the other direction too: no root-derived value is sent to
Apple — Apple learns that an Apple ID subscribed, never which mesh.

**Stripe returns later, deliberately**: consumer *yearly* (where the cut
diverges hard — ~3.9% vs 15% at $29.99) and the commercial multi-user
tier's invoicing. The subscription store is therefore **rail-agnostic from
birth** (`rail` discriminant + `rail_subscription_id`; vouchers are
identical regardless of rail). Play Billing joins when the Android root
exists. In-phase, purchases run Apple's **sandbox** (real Apple-signed
JWS artifacts, accelerated renewals, zero charges); App Store go-live is
public selling and rides the ADR-0009 go-public checklist ("nothing sells
until the CLA is in force").

### 6. Issuer-key custody: software now, hardware seam from birth

The voucher issuer key is a software P-256 key (file, 0600, zeroized) held
by the entitlement service, signed RFC 6979 — with the custody seam shipped
from birth: the `VoucherSigner` trait, the signing-bytes/assemble split
(the external-cert idiom), and plural relay-side key pinning so rotation
needs no format event. Today a leaked issuer key mints free relay egress on
one box — real but bounded, and recoverable by rotation. **Revisit trigger,
recorded:** the first external customer or the public launch, whichever
first ⇒ move issuance to hardware-backed custody (cloud KMS / HSM —
`future/0038`'s territory; the P-256 choice in decision 3 keeps every such
backend viable).

### 7. Multi-tenant admission: the slot registry, and the one recast

Hosted mode (`[relay.entitlement]` present) generalizes agora's single
installed slot to a per-root registry — the recorded re-expansion of the
pre-byzantion/5.4 per-authority map ("the map returns when a second
authority is real"; this is that). **The voucher IS the registration**: a
slot is created lazily on the first valid voucher naming a new root; its
membership arrives through the existing coordinator Publish ingest, run
per-slot against that slot's root (verify-on-ingest, install-iff-greater —
unchanged rules, per slot). **Admission = voucher AND membership** —
membership-binding makes voucher theft useless to non-members, so vouchers
are non-secret. Expiry is enforced per-slot via a monotonic
**entitlement-horizon ratchet** (every admitted connect ratchets the slot's
max presented expiry; a sweep — sibling of the revocation sweep —
disconnects a slot's connections only past horizon + slack), because a live
iroh connection never re-presents its token; the seat's daily voucher
refresh deliberately cycles managed-relay connections to ratchet the
horizon. A bounded slot-warming window admits voucher-valid connections
while a slot's membership is still empty (the re-publish may ride a
connection through this very relay); sweep-on-fill evicts squatters, and
slot creation is purchase-gated. There is NO voucher-exempt admission path
(operator call: no standing "universal key" flavor associated with the
operator's mesh, and a second admission branch is the one-entry precedent
for a relay-side allowlist — both declined). The relay's configured
`{root_pub, boot_snapshot}` pair is recast as membership BOOTSTRAP only: it
pre-creates and pre-fills that root's slot at startup (the standing ops
contract; the slot never warms) while admission stays voucher-gated like
every slot — the operator's own fleet rides an open-ended `comp` row,
making its access a visible, revocable table row and its daily fetch the
production pipeline canary. The accepted tail: an entitlement-service
outage beyond ~7–8 days (cached-voucher validity + slack) degrades the
operator's own fleet to direct-P2P/LAN; recovery is service restore or the
config revert (entitlement mode off ⇒ byte-identical single-mesh
behavior).

The recast, named: symmetric membership admission at the coordinator
endpoint widens in hosted mode from "the one configured mesh" to "any
registered slot (or any endpoint while a slot warms)" — **recast, not
weakened** (0046 §5's never-an-open-relay recast, mirrored): no endpoint is
ever admitted without a valid paid voucher naming a phone-rooted mesh AND
(post-warming) proof of membership in that mesh's verified snapshot; the
stream-level checks (per-slot authority resolution, verify-on-ingest,
about-self) carry the security — the per-slot admission gate binds the
membership check to the RESOLVED slot, so a member of slot A cannot read
slot B (an adversarial review confirmed this holds as built). Entitlement-
absent config remains byte-identical to today's single-mesh behavior. The
relay learns only the voucher's contents; per-slot state is RAM-only and
gone at RESTART — but NOT "gone at disconnect": the entitlement horizon
outlives the connection by design and an idle slot is retained until its
horizon plus a prune slack (~14 days worst case), so a departed mesh's root
pub + membership linger in RAM until pruned. No DURABLE (cross-restart)
per-mesh usage record exists, and needing one is an explicit ADR-0020
reopening event, never a slide. One residual disclosure the review named,
to be closed in build: slot-existence (≈ is-a-customer) is an ADR-0012 §2
operator-only concession, so the hosted coord path must make a non-member's
probe of a foreign slot indistinguishable from an unknown authority (no
enumeration oracle to other customers).

## Consequences

- **Zero new wire surface.** Audit kinds stay 51 (agora's JSONL event
  stream is operational, not the audit chain); no new IPC tag (99 free), no
  new grant (27 free), no root-workspace migration (0007 free). The one UI
  signal is a proto3 tail-append on the tag-98 `QueryMeshStatus` reply's
  per-relay message: `{gated, gate_reason, tier, tier_expiry}`.
- **ADR 0012 §2 gains one conceded entry** (amended there, same commit):
  the linkage *"root X is paid"*, held ONLY at the `ee/` entitlement
  service; the refresh-by-root fetch path additionally shows that service
  per-root fetch timing (liveness metadata) — recorded in the phase-10
  PRD's data-inventory contract, bounded to the `ee/` service, never at the
  relay.
- **The descope is load-bearing simplification**: no grace tuning, no
  token-bucket state, no upstream iroh-relay asks on the critical path (the
  0046 appendix's named asks remain recorded, decoupled). The preserved
  fallback means adding a free tier later is a product decision, not a
  redesign.
- **Bootstrap entanglement is the honest cost** (0046 §2): unpaid meshes
  lose managed-relay hole-punch assist entirely. The app's typed-deny
  rendering (`entitlement:` prefix grammar) is product honesty, not polish.
- **Go-live is decoupled from build-out**: everything ships and is proven
  under sandbox; the App Store release and live selling gate on the
  ADR-0009 legal checklist.

The full build shape — milestones, resolved code shapes, the capstone's
falsifiable arms (`results/M10.6.jsonl`), test matrices — is the
byzantion/phase-10 PRD
([`docs/prds/byzantion/phase-10-billing-and-subscription.md`](../prds/byzantion/phase-10-billing-and-subscription.md)).
