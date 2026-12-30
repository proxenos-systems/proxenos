# ADR 0028 — Relay entitlement & subscription tiering: the voucher trust model (subscription-or-nothing, IAP-first, the AGPL gate / `ee/` source split)

> **Status:** Accepted
> **Date:** 2026-07-22
> **Ratified:** 2026-07-22 — Ratified-by: Dustin Douglas (the ADR-0023/0026
> pattern: operator sign-off on the phase-10 PRD's resolved-decisions ledger
> WAS the ratification act, recorded at byzantion/10.0).
> **Amended:** 2026-12-27 — selling relay access does not gate the first public
> release (decision 21); 2026-10-30 — the tier identifiers BASIC (value 2) and PREMIUM
> (value 1, formerly PAID, bytes unchanged), as ruled 2026-10-15
> (§Amendment); 2026-10-21 — decision 20 names its clock-skew allowance (one
> day; N23) and that the hosted relay enforces the ceiling too; 2026-10-15 —
> a free relay tier, and the price (§Amendment). Decision 1 is reversed;
> decisions 2, 3, 4, 5 and 7 change as that section states. Ratified-by:
> Dustin Douglas.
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

*Reversed 2026-10-15 by the Amendment below: managed relays now serve a free
tier and a paid tier.*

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

*Amended 2026-10-15 by the Amendment below: $9.99 a year, yearly only at
launch. The unit stays the mesh, and the 14-day trial stays.*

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
65-byte key), tier (closed enum, PREMIUM = 1 (named PAID until 2026-10-15);
BASIC = 2 under the Amendment; unknown ⇒ invalid, fail closed),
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
>
> *(2026-12-27, release-readiness T8.5):* once a BASIC issuer key is
> configured, the service also has five routes under `/v1/basic/`: `nonce`,
> `register`, `renew`, `delete` and `voucher`. Without that key they do not
> exist. Two daily totals can be read on a separate metrics address, which is
> off unless one is given. There is still no admin route.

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

*Note 2026-12-28: until the phone holds a root, the app also asks Apple
through the system whether an age check is required, and then for the
person's age range (owed/release-readiness/t13/69). It opens no app-level
socket and adds no origin of the app's own.*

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

## Amendment (2026-10-15): a free relay tier, and the price

**Ratified 2026-10-15** (proposed 2026-10-01, PR #485). Where this section and
decisions 1–7 disagree, this section governs. The free tier is built in its
own PRD phase (release-readiness T8).

It is a dated amendment rather than a new ADR, so the relay-entitlement story
stays in one place (the ADR 0037 precedent).

**Decision 1's revisit trigger is met, under the PBC charter.** Decision 1
named its trigger: "a deliberate product decision to add a funnel tier". The
operator made that decision on 2026-10-01, but not as a funnel:
- Proxenos Systems is a public benefit corporation. Free surfacing and free,
  testing-grade relays serve its public-benefit purpose and grow the network.
- Paid relays exist because people want better relays.
- Relay revenue is bootstrap funding, chiefly for third-party security audits
  (an estimated $50k–$100k), alongside donations. It is not a moat (operator,
  2026-10-13).

The free-tier machinery decision 1 descoped is preserved in
[`future/0046`](../future/0046-hosted-relay-tiering-and-free-tier-gate.md)
§2–§4, with §5's `tier=free` voucher.

This section holds the decisions and the rules that bind the build. Everything
else is design input in
[`future/0190`](../future/0190-a-free-relay-tier-design-input.md):
- the platform facts;
- the bounds;
- the data inventory;
- the approval surface;
- custody;
- the disclosure copy;
- evidence;
- the risks;
- the open findings and open questions for the PRD phase.

### The operator's decisions

Recorded as the operator stated them. Decisions 1–11 were made on 2026-10-01,
12–14 on 2026-10-02, and 15–20 between 2026-10-12 and the ratification
(2026-10-15). Where a later decision settles an earlier one, the earlier one
carries a note.

1. **Surfacing the endpoint is free:** the phone app and the local endpoint.
   The reasons are the PBC charter and driving the network. There is no
   per-app metering and no developer revenue share, so
   [`future/0041`](../future/0041-phone-app-packaging-and-third-party-surfacing.md)
   §3's one-token-per-device contract stands as written.
2. **Revenue comes from paid relays.** People should want to buy access
   because the paid relays are better, faster and more reliable.
3. **Free relays exist.** They are testing-grade, with a hard bandwidth budget
   and a lower SLA.
4. **Price lean: $9.99/yr per mesh** as the main monetization option. This is
   a lean, not a final price. *Settled by decision 15.*
5. **The free budget is a per-relay-box limit.** Throttling each box is the
   knob that controls spend.
6. **The operator may block-list free meshes suspected of abuse**, for example
   constant large scp transfers. Evading a block means spinning up a fresh
   mesh, and the operator accepts that.
7. **Paid relays have budgets too**, with significantly higher limits.
8. **A free mesh is admitted by presenting its root key**, meaning the root
   PUBLIC key. The private key never leaves the phone.
9. **Tracking net traffic per mesh, per relay, is acceptable to the
   operator.** The operator asked for a second take on this one; a privacy
   review of this amendment is it.
10. **Free-tier registration is keyed per device, not per Apple Account.**
    - iOS uses DeviceCheck: per-device bits held at Apple, plus a last-update
      time.
    - Android uses Play Integrity device recall (beta). Google stores three
      custom bits per device. They survive app reinstall and factory reset,
      are kept for three years after the last read or write, and each write
      records a date. The server writes them with an integrity token, and the
      integrity verdict also rejects emulators and compromised devices.
    - The rule: one free mesh per device. The bit's write date bounds how
      often a device can re-register (re-rooting after loss).
    - The record lives at Apple or Google. entitlementd stores nothing per
      device.
    - An Android Root app does not exist yet, so the Android path is design
      input.

    *Not built for the test period. Decision 17 rules on it before the
    public release.*

    *Settled for the first public release by decision 21: neither a device
    registration nor a purchase is required.*
11. **Avoid a $0.99 purchase unless it is strictly necessary.** If it ever
    becomes necessary, it applies to both iOS and Android, as a one-time
    purchase that permanently unlocks free-relay access for that device. It
    is not an Android-only fallback. The default free registration on both
    platforms is per-device keying, with no purchase. *Not built for the test
    period. Decision 17 rules on it before the public release.*

    *Settled for the first public release by decision 21: neither a device
    registration nor a purchase is required.*
12. **Free admission is stateless, and free boxes are relay-only.**
    - At connect, a seat presents its BASIC voucher plus its DeviceCert.
    - The relay checks four things:
      - the voucher's issuer signature;
      - the cert's root signature;
      - that the cert's root equals the voucher's root;
      - that the cert's endpoint id equals the handshake-proven `EndpointId`.
    - Free boxes hold no snapshot, no slot membership and no warming. They
      never act as coordinator for free meshes, which coordinate through their
      own embedded coordinator (ADR 0020) or by members re-feeding each other.
    - Accepted residual: a removed device loses mesh access as soon as the
      seats install the epoch that removes it: they refuse its new
      connections and tear down its live ones, SSH sessions included, because
      the seat's admission is the security boundary. The free relay keeps no
      membership and checks admission only at connect, so until its cert's
      `not_after` (at most 90 days under decision 20, less if the phone chose
      a shorter lifetime) the device can still hold a relay connection. Over
      it, the device can push datagrams that its former seats drop, and it
      can exchange traffic with a willing endpoint on the same relay. That
      traffic counts against the mesh's free allowance and could get the mesh
      blocked. The sweep ends the connection at expiry. Same-root
      forwarding, an open design item (`future/0190` §12 a), would stop the
      device relaying to anyone outside the mesh, but not to endpoints that
      still hold the mesh's root. A root-signed revocation note that the
      mesh's seats deliver to the relay, also an open design item, would
      close the rest without the relay keeping membership.

    *Annotation (S2 round 2):* "until its cert's `not_after`" holds
    only because binding rule 2a's sweep enforces it. A live iroh connection
    never re-presents its token. Without the sweep, a removed device would
    stay connected past `not_after`, for as long as its home-relay connection
    lasts.
13. **Sequencing.**
    - The free relay tier is built as its own PRD-scoped phase, generated in a
      later session. It comes alongside or just before the phone app
      (`future/0041` Track B), which it mainly serves.
    - The $9.99/yr price change (decision 2) may move separately, ahead of the
      free tier. The App Store Connect change is the operator's.
14. **Deleting and renewing a free registration both require root
    proof-of-possession.**
    - The proof is a signature by the mesh root over a single-use server
      nonce, under a new domain label in `proxenos-mesh-cert`.
    - It follows the subscribe-bind precedent
      (`ee/crates/proxenos-entitlementd/src/pop.rs`, byzantion/10.4 H5(b)).
      That module's comment names the attack class: knowing a root key "would
      be enough to … rebind a paying mesh's transaction away from it".
    - The label's exact bytes are a build detail; the operator ruled the
      approach.
15. **The price (2026-10-12; trial and promotions 2026-10-15).**
    - $9.99 a year per mesh, yearly only at launch. That's the target; the
      testing period may move it.
    - A monthly plan only if demand shows. No monthly product id is
      registered.
    - The 14-day free trial stays. Early promotional pricing uses offer
      codes.
    - Beta testers are never charged: the beta app runs on Apple's sandbox
      only.
    - A released app with in-app purchase launches only once the managed
      relays are ready.

    *Decision 21: the first public release does not wait for it; it can be
    offered at any time.*
16. **Free relays carry traffic, not just connection setup (2026-10-15).**
    Free relays relay sustained traffic at a capped per-connection rate. They
    are not limited to the connection-establishment window.
17. **No device or purchase gate during the test period (2026-10-15).**
    - The test period runs from the first free relay to the public release.
    - During it, free registration needs the root's proof-of-possession
      only, plus the structural limits and the deny-list (binding rules 4
      and 7).
    - Bad-faith mesh usage during the test period is the trigger to add a
      gate earlier.
    - **The public release's gate is undecided.** The operator rules on it
      before the free tier ships publicly (release-readiness REL-6). The
      options are:
      - no gate;
      - decision 10's device registration (design: `future/0190` §4);
      - decision 11's one-time purchase.

    *Settled by decision 21: no gate.*
18. **Both proof-of-possession proposals are ratified (2026-10-15).**
    Registration and renewal each carry a root proof-of-possession. Renewal
    carries no platform proof (binding rule 6).
19. **No logging widening on free relays (2026-10-15).** The bounded
    exception proposed in binding rule 9 is dropped.
20. **A ceiling on member-cert validity (2026-10-14, `future/0130`).**
    - Seats enforce a ceiling of 90 days on a member cert's remaining
      life, at `verify_cert`: they refuse a cert whose `not_after` is more
      than 90 days, plus a one-day clock-skew allowance, past their own
      clock. Root mints certs with `not_before = 0`, so the validity window
      itself can't be checked.
    - 90 days is also the default lifetime. The phone may choose a shorter
      one, but never a longer one.
    - Free relays enforce the same ceiling, through binding rule 2's
      `verify_cert` call.
    - The hosted relay enforces the same ceiling, through the same
      `verify_cert` (2026-10-21). Since release-readiness T8 D2(b) it
      re-verifies when its clock corrects, as a seat does (a clock that was
      behind; an expired drop stays sticky).
    - The ceiling lands before free admission.
21. **Selling relay access does not gate the first public release
    (2026-12-27).**
    - Free relays stay free for as long as Proxenos can sustain them. The test
      period measures what they cost. Their limits can change with actual
      usage, but the speed per connection is never set below 125 kB/s. Free
      access ends in favor of BASIC only if it cannot be sustained, and with a
      notice period.
    - The release does not wait for paid access, BASIC or PREMIUM. The
      operator can add it at any time, before the release or as part of it
      too, if there is demand or the free relays cost too much. What testers
      say weighs in that decision. The conditions for selling in decisions 5
      and 15 stay; one of them is that beta testers are never charged. A paid
      tier beside the free one needs no notice period; ending free access
      does, and its length is set then.
    - Beside the conditions above and every owed item that blocks a first paid
      release (among them release-readiness t13/73, a backup of the production
      subscriptions and a restore drill, and t14/04, a check by hand of the
      free-period words), a first sale takes these steps, in this order: the
      rehearsal in Apple's sandbox (release-readiness BETA-3;
      if the sandbox cannot refund, its expired variant counts); the production
      rail is switched on; the operator makes one real purchase that is
      charged, not the free trial, and has it refunded before the first bind,
      and the service must refuse that bind with `403 subscription_not_live`
      (T12). Only then do customers get the offer. How the operator can buy
      before customers can, and keep the purchase from binding until the
      refund, is settled when the sale is planned. If Apple allows that only
      after a release, the offer opens after the release.
    - Until customers get the offer, no product is on sale to them, and no
      released app offers one or tells them to subscribe. When they get
      it, the desktop app's Fleet pane says again where to subscribe.
    - The tiers build on each other. Free has the lowest speed and the
      tightest limits, set against abuse and to bound the cost. BASIC, if it
      is sold, is a one-time purchase with somewhat higher limits. PREMIUM is
      the yearly plan: relays in more locations, with much higher limits. If
      demand is the reason for a paid tier, it comes beside the free one and
      does not replace it. The limits of BASIC and PREMIUM are set when they
      are offered.
    - Until BASIC is sold, a free mesh's voucher carries the BASIC identifier.
      If free and a bought BASIC are ever offered side by side with different
      limits, relays must be able to tell them apart: by a new tier value,
      which changes a signed format (binding rule 14), or by separate relays
      with an issuer key of their own. That is decided then.
    - Self-hosted relays stand outside the tiers. Whoever runs their own relay
      needs no registration and no voucher from Proxenos, and Proxenos sets no
      limits on it and charges nothing for it. A change to the free tier, or
      its end, does not touch them.
    - The public release has no device or purchase gate, which settles
      decision 17: free registration needs the root's proof-of-possession,
      plus the structural limits and the deny-list. Bad-faith usage is the
      trigger to add a gate.

### What changes in decisions 1–5 and 7

- **Decision 1 is reversed.**
  - Proxenos-managed relays serve two tiers, free and paid. An unpaid mesh
    gets the free relays, hole-punch assist included. BYO relays and LAN-only
    meshes are unaffected.
  - The copy rule "relay-assisted connectivity is the paid feature, full stop"
    no longer holds. Paid relays are sold as the better relays. Free relays
    are described as testing-grade, with a hard budget and a lower SLA.
  - Free relays carry sustained traffic at a capped rate (decision 16).
- **Decision 2 changes its price, not its unit.**
  - The unit stays the mesh, keyed by `root_pub_hash`.
  - The price is $9.99/yr, yearly only at launch, replacing $2.99/mo ·
    $29.99/yr. The 14-day trial stays. Decision 15 has the rest.
  - Re-checked on decision 2's own cost basis, the heavy mesh no longer pays
    its own way at $9.99/yr. The paid per-box budget (operator decision 7) is
    what bounds that worst case now. The figures are in `future/0190`.
- **Decision 3 gains a BASIC tier value (binding rule 14).**
  - Ruled 2026-10-15: BASIC = 2 under the existing v1 label. The build makes
    it robust with fuzzing and cross-tier tests.
  - The tier gate stays in the library (binding rule 13). `future/0190` §5
    has the impact.
- **Tier identifiers (ruled 2026-10-15).** BASIC (value 2) is the new tier.
  PREMIUM is value 1, named PAID before this ruling, with its bytes
  unchanged. Lowercase "free" and "paid" describe the offer, not an
  identifier. Branding sits above the format and never enters this ADR or
  code names. *Decision 21 says how the free offer and a bought BASIC
  relate.*
- **Decision 4's comp paragraph** said the anonymous self-serve machinery
  "stays dead". On free boxes it returns, bounded by the rules below.
  entitlementd gains free registration, renewal and delete routes.
- **Decision 5's bounds.**
  - "No root-derived value is sent to Apple" stands. Free registration in
    the test period calls neither Apple nor Google (decision 17).
  - Root's egress bound stands: exactly two origins, the entitlement service
    and StoreKit.
  - Root's rule "nothing root-signed leaves except the subscribe-bind proof"
    gains the free tier's root proofs: registration, renewal and delete
    (decisions 14 and 18). Each is scoped to one single-use server nonce.
  - The trial is no longer "the only free relay path".
  - If decision 17's ruling adds a device gate, the gate restates these
    bounds first. Binding rule 5 is that restatement's floor. *Decision 21:
    this holds for any device gate added later.*
- **Decision 7 applies to paid boxes only.**
  - Free boxes have no slot registry, no warming, no slot creation and no
    coordinator role. Admission there is decision 12's stateless check.
  - Decision 7's other half, re-checking live connections, carries over as
    binding rule 2a.

### The binding rules

These bind the build of free relays. Each one carries forward into the
invariants at the build.

1. **Separate tiers, separate boxes.**
   - **Disjoint suffixes.** Free relays run on separate boxes, under a managed
     suffix that is DISJOINT from every paid suffix under label-suffix
     matching: sibling names, never nested. Seats match on label suffix
     (`crates/proxenos-mesh/src/endpoint.rs:139`), and deployed seats default
     to `relay.proxenos.systems`. So a free suffix nested under it would
     receive every PREMIUM voucher.
   - **One tier per box.** A free box admits BASIC vouchers only, and a paid
     box refuses them.
   - **One tier per voucher.** A seat presents a voucher only to relays of its
     own tier.
   - **A BASIC-only route.** BASIC vouchers are served only on a route or
     request flag that pre-free-tier seats never call. An old seat doesn't
     verify the voucher it caches, so it would attach a BASIC voucher to paid
     relays.
   - **`/v1/voucher` hides BASIC status.** A request without the BASIC flag
     answers a BASIC-only root exactly as an unknown root
     (`404 unknown_root`). BASIC status can be learned only on the BASIC route
     or flag.
   - **One generic refusal.** A tier mismatch is refused with the same string
     as any invalid voucher, and is never logged with the tier.
   - **Paid boxes change first.** Before the first BASIC mint, paid boxes
     return that generic refusal and log slot-less lines at `debug`
     ([`future/0188`](../future/0188-the-relays-default-journal-records-client-addresses.md)).
2. **Stateless admission (decision 12).**
   - **No voucher-only admission.** The four checks must all pass.
   - **Checks 2 and 3 are ONE call:**
     `verify_cert(cert, voucher.root_pub_sec1, now, VerifierPolicy::Production)`.
     It byte-compares the cert's issuer claim to that anchor, and refuses any
     `chain_depth` other than 1. A deeper chain is a format event.
   - **The token's length is capped before decode.** The cap is the operator's
     number.
   - **The paid voucher is capped the same way.** `decode_token` refuses a
     voucher token longer than `VOUCHER_TOKEN_MAX_LEN` (4096 characters,
     about 18 times today's widest) before decoding it, on paid relays and
     installed seats alike. A longer voucher within the cap needs no
     redeploy; one past it waits until relays and seats carry a higher cap.
   - **Nothing held per mesh.** A free box holds no snapshot, no slot and no
     warming window, and never coordinates for a free mesh.
   - **Framing is closed against strangers.** A stranger can't hold a
     DeviceCert under the victim's root that binds its own endpoint. Three
     parties can, until that cert's `not_after`, which decision 20's
     ceiling keeps within 90 days (plus a clock-skew allowance) of any
     check:
     - a removed device. It loses mesh access as soon as the seats install
       the epoch that removes it: they refuse its new connections and tear
       down its live ones, SSH sessions included, because the seat's
       admission is the security boundary. The free relay keeps no
       membership and checks admission only at connect, so until its cert's
       `not_after` (at most 90 days under decision 20, less if the phone
       chose a shorter lifetime) the device can still hold a relay
       connection. Over it, the device can push datagrams that its former
       seats drop, and it can exchange traffic with a willing endpoint on the
       same relay. That traffic counts against the mesh's free allowance and
       could get the mesh blocked. The sweep (rule 2a) ends the connection at
       expiry. Same-root forwarding, an open design item (`future/0190`
       §12 a), would stop the device relaying to anyone outside the mesh,
       but not to endpoints that still hold the mesh's root. A root-signed
       revocation note that the mesh's seats deliver to the relay, also an
       open design item, would close the rest without the relay keeping
       membership;
     - an older cert of a current device;
     - a thief of a seat's transport key.

   2a. **Live connections are re-checked.**
   - **The record.** Each live connection's RAM record carries
     `expires = min(cert.not_after, voucher.expires_at)`.
   - **The sweep.** A periodic sweep, the decision 7 sibling, runs on each
     deny-list reload and each tick. It targets:
     - every connection past `expires`;
     - every live connection whose root is on the deny-list.
   - **How it targets.** It always calls `Clients::disconnect(endpoint_id,
     Some(connection_id))`, never `None`.
   - **It re-targets every tick** until `on_disconnect` clears the record.
     iroh admits a connection before it registers it, so an early disconnect
     can miss.
   - **One exit.** A record leaves ONLY through `on_disconnect`. The per-root
     count changes only at `on_connect` and `on_disconnect`.
3. **One refusal before the proof.**
   - **One string.** Every refusal before the voucher-and-cert proof passes
     uses ONE identical string. That string does NOT carry the `entitlement:`
     prefix, so the seat's forced voucher refresh doesn't fire on the free
     path.
   - **Order.** The deny-list is read only after the proof.
   - **Specific refusals come after the proof.** "Blocked", "mesh at its cap"
     and "box full" are visible only then.
   - **Fetch cadence.** The seat bounds its free-route voucher fetches to the
     daily cadence. entitlementd keeps no per-root fetch record to enforce
     it.
   - **Local diagnosis.** The seat diagnoses its own cert and voucher expiry
     locally.
4. **Registration in the test period: the root's proof only (decision 17).**
   - **What it takes.** A single-use server nonce, and the root's
     proof-of-possession over it. There is no device or platform proof, and
     no purchase.
   - **Order.** The nonce and a per-source RAM rate limit come before the
     proof's signature verification. The free routes are rate-limited apart
     from paid voucher refresh.
   - **What it bounds.** Nothing per device. Any root holder can register,
     and a blocked mesh can re-root. The structural limits (rule 7) and the
     deny-list (rule 11) are the abuse bound.
   - **After the test period.** Whether this rule holds past the public
     release is decision 17's open ruling. *Settled by decision 21: it
     holds.*
5. **The registration binding — for a device gate only.** Nothing in this
   rule is built for the test period. It binds a device gate if decision
   17's ruling adds one. *Decision 21: that ruling was no gate. This rule
   binds any device gate added later.*
   - **No linkable value.** No value reaches Apple or Google that they could
     link to the root without entitlementd's discarded nonce.
   - **What each proof carries.** The App Attest attestation challenge is the
     bare nonce. Only the assertion carries H(root ‖ nonce). On Android, the
     Play Integrity request hash is H(root ‖ nonce).
   - **App Attest is required on Apple platforms.** There is no Apple-platform
     registration without a verified App Attest attestation. DeviceCheck works
     on a Mac; App Attest doesn't.
   - **Nothing per device.** entitlementd keeps nothing per device, App Attest
     keys included.
6. **The per-root free-registration row.**
   - **Its shape.** It is a `WITHOUT ROWID` table keyed only by
     `root_pub_hash`, with no surrogate id and no `created_at` or
     `updated_at`. Its expiry rounds up to at least a week, preferably a
     month.
   - **Its class.** It is the same class of record as "root X is paid", held
     only at `ee/`.
   - **Registration, renewal and delete each need root proof-of-possession**
     (decisions 14 and 18). So only the root's holder can create, extend or
     remove its row (S2 round 2, L9).
   - **Renewal only extends.** It extends an existing, unexpired row, and
     never creates one. For an absent or expired root, it answers exactly as
     for an unregistered root. A seat's voucher refresh never extends the
     expiry.
   - **Renewal needs no platform proof** (decision 18).
   - **Paid activation.** A free row SURVIVES paid activation and lapses at
     its own expiry. A free registration for a root with an active paid row
     is a no-op; a paid row counts as active where the server gives it a paid
     voucher.
7. **Structural limits are the main control.** Free boxes bound each mesh
   with:
   - **A per-connection rate.**
   - **A per-mesh live-connection cap:** a RAM-only count of live connections
     per root, held in our `AccessControl` with no slot.
   - **A per-endpoint cap inside it:** at most one active and one inactive
     connection per `EndpointId`. iroh-relay keeps older same-endpoint
     connections open as inactive, so older duplicates are disconnected.
   - **A per-box hard cap.**

   In v1 the per-connection rate, not a block, is the control for bulk
   transfer. A block is for blatant cases, and rests only on cert-proven
   connections.

   In the test period, these limits and the deny-list are the only abuse
   bound (decision 17). The evidence plan shows they hold before free relays
   ship.
8. **No durable per-mesh usage record.**
   - **Counters deferred.** Per-mesh traffic counters wait until an upstream
     iroh-relay feature request lands.
   - **The fallback.** A patched pin, only on real abuse; it is a security
     review (CLAUDE.md).
   - **If counters are ever built:** RAM-only, keyed by the root fingerprint
     only, and never joined with the `ee/` linkage.
   - **Decision 7's rule stands:** a durable per-mesh usage record "is an
     explicit ADR-0020 reopening event, never a slide".
9. **Logging and retention on free boxes.**
   - **Identifying lines at `debug`.** Every line that names a root, an
     endpoint or a connection emits at `debug`: access, sweep, deny-list and
     cap-eviction lines alike. Summary lines at info carry counts only.
   - **An INFO ceiling in code.** Free mode applies a global INFO ceiling in
     code, whatever `RUST_LOG` says. `iroh_relay` stays at `error`, and the
     subscriber prints no span fields.
   - **`events_jsonl` is unset.**
   - **The journal** is volatile, or has a stated `MaxRetentionSec`.
   - **Per-IP accounting is forbidden.** That covers packet capture, per-socket
     counters (`ss -ti`), conntrack accounting, flow export and nftables `log`
     statements. The one exception is an nftables rate meter with a timeout
     and no `log`.
   - **No widening on a serving free box** (decision 19). The INFO ceiling
     has no runtime, config or environment bypass.
   - **Rig-only diagnosis.** Identifying lines above `debug` may appear only
     in a process that has no production BASIC issuer key pinned. Such a
     process admits no real free mesh, so it is a test rig run against the
     operator's own seats, not a free relay. The lift is tied to the key,
     never to an environment variable.
   - **Diagnosing a serving free box is counts-only.** The tools are:
     - the info summary lines;
     - the relay-wide byte totals;
     - the on-box read surface;
     - the seats' own journals.

   The same exposure is live on fsn1 today (`future/0188`).
10. **Logging at entitlementd.**
    - **No logs on the free routes.** The registration, renewal and delete
      routes keep no log, and neither do their proxies.
    - **No per-root identifier at any level** on the free routes: no root, no
      row id, and no hash prefix. On every other route, none at info or above.
    - **Retention.** Log retention is named in days and configured.

    The same exposure is live for paid today ([`future/0189`](../future/0189-the-entitlement-service-logs-each-roots-voucher-fetches.md)).
11. **The deny-list.**
    - **What it is.** An operator-authored enforcement record with no usage
      value.
    - **What an entry holds.** A root fingerprint and an expiry. Nothing else.
    - **No other evidence.** A block records nothing outside its entry.
    - **Its source of truth** is not version-controlled.
    - **Expiry.** Entries expire (the number is the operator's).
    - **Who prunes.** The relay only reads the file, and ignores expired
      entries in RAM on each reload and each tick. Only the on-box authoring
      CLI rewrites the file and prunes it.
    - **No snapshots.** Free boxes are kept out of provider snapshots.
    - **No automatic blocks.** Any automatic, threshold-triggered block is a
      durable usage-derived record, and so an ADR 0020 reopening event.
12. **Disclosure obligations.** Before free relays ship, the following are
    disclosed in Root, the desktop Fleet pane, the pricing page and the
    release note:
    - **What Proxenos stores:** the root fingerprint and when the registration
      ends. No device ID.
    - **The voucher-fetch timing.**
    - **What a free relay sees:**
      - the mesh's public key and its custody class;
      - each device's keys and device ID;
      - the rest of the cert: its user id, role and allowed routes (fixed
        values today);
      - when the device's certificate was last signed;
      - its IP;
      - which devices talk to each other through it.
    - **The per-connection and per-mesh limits.**
    - **Cross-mesh liveness,** including to former members.
    - **The tier oracle,** on the BASIC route.
    - **A removed device** loses mesh access as soon as the seats install
      the epoch that removes it: they refuse its new connections and tear
      down its live ones, SSH sessions included, because the seat's admission
      is the security boundary. The free relay keeps no membership and checks
      admission only at connect, so until its cert's `not_after` (at most 90
      days under decision 20, less if the phone chose a shorter lifetime) the
      device can still hold a relay connection. Over it, the device can push
      datagrams that its former seats drop, and it can exchange traffic with
      a willing endpoint on the same relay. That traffic counts against the
      mesh's free allowance and could get the mesh blocked. The sweep (rule
      2a) ends the connection at expiry. Same-root forwarding, an open design
      item (`future/0190` §12 a), would stop the device relaying to anyone
      outside the mesh, but not to endpoints that still hold the mesh's
      root. A root-signed revocation note that the mesh's seats deliver to
      the relay, also an open design item, would close the rest without the
      relay keeping membership.
    - **Blocks and their expiry.**
    - If decision 17's ruling adds a device or purchase gate, what Apple or
      Google keep and see is disclosed before the gate ships. *Decision 21:
      this holds for any gate added later.*

    The copy is drafted in `future/0190` §10.
13. **The tier gate stays in the library.**
    - **`verify_voucher` is unchanged**
      (in `crates/proxenos-mesh-cert/src/voucher.rs`): PREMIUM-only, with the
      same signature and behaviour.
    - **A distinct `verify_basic_voucher`** returns a distinct
      `VerifiedBasicVoucher`, so the PREMIUM gate cannot compile against a
      BASIC voucher.
    - **A SEPARATE BASIC issuer key,** trusted only on free boxes. Pinning a key
      is not a wire-format change.
14. **The wire formats.**
    - **The BASIC tier value** (ruled 2026-10-15: BASIC = 2 under the
      existing v1 label). It changes a golden-vectored signed format.
      - It ships with a fuzz target on decode and on both verify functions,
        plus cross-tier property tests: a BASIC voucher never passes
        `verify_voucher`, and a PREMIUM one never passes
        `verify_basic_voucher`, under any key pairing.
    - **The connect token** (voucher plus DeviceCert) is a new UNSIGNED wire
      shape, built from two already-signed artifacts.
    - **The root proofs-of-possession** (decisions 14 and 18: registration,
      renewal and delete) are new signed artifacts, under their own domain
      label. The approach is ruled. The label bytes, the golden vectors and
      the approval-surface answers (`future/0190` §8) are build detail.

### Alternative considered

**Membership-based admission was rejected on 2026-10-02 (decision 12).** Under
it, free boxes would have coordinated for free meshes, with warming off. It
had three costs:
- it needed [`future/0058`](../future/0058-coordinator-publish-requires-an-admitted-fetch.md)'s
  milestone-sized closure;
- it needed a coordinator role on every free box;
- it would have shown every free mesh's full snapshot to the box.

The details are in `future/0190` §15.

### What this amendment does not change

- **ADR 0012 §1, the hard boundary.** A block refuses service. It never
  changes what a seat trusts, never touches a cert or a binding, and never
  reaches a seat as trust state.
- **Paid relays, as built under decisions 4–7.** The one exception is rule 1:
  a tier mismatch gets the generic refusal string, and slot-less lines move
  to `debug`. `verify_voucher`, every PREMIUM voucher and its golden vectors
  stay byte for byte.
- **ADR 0019 decision 2.** Nothing rides the snapshot. The DeviceCert
  presented at connect is the seat's own cert, not the snapshot.
- **BYO relays and LAN-only meshes.**

## Amendment: a snapshot door on relays that keep a member list

Where this section and decision 7 disagree, this section governs. Decision 7's admission
rule does not change.

1. **What it is.** In hosted mode a relay box may run a snapshot door: a second endpoint,
   under a key of its own, whose one service takes a paid voucher and a signed snapshot
   for that voucher's root, and offers the snapshot to that root's slot through the
   slot's standing install gate. The door is off unless configured. Existing
   configuration files remain valid without its table; the per-source cap of rule 7 is
   set by its own key, independently of that table, and covers the box's coordinator
   endpoint too.
2. **It admits nobody.** Admission stays voucher AND membership, with the warming window
   and the entitlement horizon as its only relaxations. A submission grants no relay
   transit and binds no coordinator session; the submitter connects afterwards in the
   ordinary way and is admitted, or not, by the standing rule. This is not the second
   admission branch decision 7 declined: no endpoint is admitted that the slot's verified
   snapshot does not name, and none without a paid voucher.
3. **Who may submit.** An endpoint that the SUBMITTED snapshot, verified under the slot's
   root, names as a member, proven by the door's own handshake. The gate checks inclusion in
   the exact verified candidate it commits, under one policy and clock sample; a separate
   precheck followed by a different verification is insufficient. A publisher on the
   coordinator path must be a member of the INSTALLED snapshot; the door asks the same of
   the candidate (`future/0058`'s guard). A relay that has not seen a later snapshot cannot
   tell an endpoint a snapshot adds from one that a later snapshot revokes: such an endpoint
   can bring the relay forward to the snapshot that names it, and that relay admits it until
   a current member's snapshot arrives, which evicts it and raises the floor against a
   repeat. Seats refuse it throughout. [OPEN, its delivery to the relay:
   owed/release-readiness/t9/99.]
4. **What installs.** Only what the standing gate installs: verified against the slot's
   own root, at a strictly greater epoch and not below the standing epoch floor. For
   EVERY intake of that gate (the boot seed, re-evaluation, a member's publish and the
   door) the final decision is ONE step at the slot's one entrance, serialized with
   installs, same-epoch re-evaluation and slot pruning: "still registered" is decided,
   and the floor is read and raised, inside it, and pruning detaches a slot only under
   the same lock. A member's publish commits only into a slot still registered at that
   step; it may still fill an empty one during its warming window, as before. The door
   commits only into a slot still registered AND FILLED, through that same decision.
   Early checks do not establish that final state. The door never creates a slot and
   never fills an empty one.
5. **What it never does.** Serve a read (no fetch, no directory, no epoch a submitter does
   not already hold); extend an entitlement horizon; relay; dial; keep anything durable.
   This rule is about the door's own code. At the pinned version of the QUIC library two
   transport behaviours cannot be turned off: a peer that has completed the handshake can
   make the endpoint send path probes to addresses that peer names, and is told the
   machine's interface addresses. [OPEN, both behaviours on every endpoint:
   owed/release-readiness/t9/100.]
6. **Two answers, one refusal.** "Installed" answers only a successful commit. "Already
   current" requires a coherent read of identical installed bytes and the current verified
   set naming the submitter, while the slot remains registered and filled; the same check
   handles a concurrent install of those bytes. Every other outcome is ONE identical
   refusal: a bad voucher, no slot, an empty slot, a signature that fails, an equal or older
   epoch, a submitter the snapshot does not name, or a final gate refusal after a concurrent
   change. An answer the submitter does not take within the answer's deadline closes as the
   same refusal, and the decision behind it stands: a refusal does not always mean nothing
   was installed. No internal gate reason or epoch is returned. So the door is no oracle for
   a slot's existence or its epoch, to a stranger or to a removed member holding an older
   snapshot.
7. **Order and bounds.** Before any handshake, the box's door and coordinator endpoints
   refuse a new connection from a validated source address that already holds its share
   of live connections; the cap counts live connections, and a handshake for 3 seconds
   after its end unless it finished under a member's key; it keeps nothing after that,
   and does not count a relayed connection. A share turned on by a re-read counts
   only the connections accepted after it; a source's connections accepted while it was
   off are never counted, so until they close that source can hold them in addition to
   its share. The share is a relay configuration
   value of its own, independent of the door's table, with its own off, and changeable
   without a new build; this section records its default and the default's basis. The
   door's default is a share of 4 (`DOOR_CAP_WHEN_ABSENT` in
   `crates/proxenos-agora/src/config.rs`): a quarter of the door's box-wide bound of 16
   live connections, computed, not measured. The coordinator's default is off
   (`COORDINATOR_CAP_WHEN_ABSENT`, the same file) because a hosted box admits no inbound
   UDP to it (`crates/proxenos-agora/README.md`, "Keep the coordinator's port closed"); the
   starvation run of owed/release-readiness/t9/43 is done, and it did not support a share.
   After the handshake: the request's
   size is capped before any parse; one request per connection, under a read deadline,
   and the answer under a deadline; one bound on concurrent door connections for the
   box. The root's signature alone, and then the epoch, are checked before any
   certificate, so only a root-signed snapshot strictly newer at that early check costs
   the per-certificate pass, and bytes the root did not sign never reach the epoch
   comparison; a concurrent install may still make a candidate stale before the final
   decision. There is NO per-root charge, before or after the signature. Before it, any
   holder of the public root can exhaust a charge; after it, any holder of a genuine old
   snapshot can do so. The door's own numbers are `DoorBounds::PROVISIONAL` in
   `crates/proxenos-agora/src/door.rs`, and none was measured:
   - the request cap, 16 KiB: chosen, with no measured basis; by its doc comment it
     holds a 67-member snapshot, or 59 members with capability keys;
   - the read deadline, 10 s: chosen, with no measured basis;
   - the answer deadline, 5 s: chosen, with no measured basis;
   - the answer linger, 2 s, the wait for a submitter's close after a delivered answer,
     with its connection's permit held through it: chosen, with no measured basis;
   - the bound on live door connections for the box, 16: chosen, with no measured basis.
   [OPEN, their measured basis: owed/release-readiness/t9/96.]
8. **Logging and state.** A line that names an endpoint, a slot or a source address is
   `debug` only. Debug is off by default; turning it on is the relay operator's
   deliberate act, for a diagnosis, and while it is on each such line is a record of that
   machine in the log. At `info`, counts only. The JSONL sink stays opt-in. The relay's
   own refusal state keeps reason counts only, and no submitter or address record. With
   the JSONL sink on, a refusal's event names the endpoint and the slot, never an
   address: a record of that machine, like a debug line. No door line names a source
   address, at any level: whoever runs the relay watches the door's port on the box
   instead, on the screen only (rr-door-watch-port-1, 2026-12-22).
   This is not a claim about transport state: per-endpoint
   state remains in RAM for a time after a refusal, further state per handshake
   accumulates beyond it, and a live-connection bound bounds neither. The coordinator's
   is bounded by replacing its endpoint after a count of arrivals (invariants.md). The
   door's is to be bounded by a rebuild of its endpoint, which will drain the
   submissions in flight, each getting the one refusal; that rebuild is not built and is
   owed before a door is switched on. [OPEN, rule 8: the door's rebuild, its trigger and
   its size; owed/release-readiness/t9/182.] Installs also
   advance the existing root-keyed epoch floor, which survives pruning until restart or
   SIGHUP. No new durable state is introduced, except debug lines while debug is on,
   and the door's events in the JSONL file while that sink is on.
9. **Wire.** The door's endpoint has a key of its own, is a member of no mesh, and offers
   one protocol name, append-only, with one request and one reply; a joining machine is
   told its id, which is unsigned. This revises "zero new wire surface" for hosted
   relays; audit kinds, IPC tags, grants and migrations are untouched.
10. **Free boxes** hold no slot and so have no door. Decision 12 stands.
