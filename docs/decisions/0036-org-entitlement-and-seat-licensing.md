# ADR 0036 — Org entitlement and seat licensing: billing an organization without learning who its seats are

> **Status:** Draft
> **Date:** 2026-08-18
> **Extends:** [ADR 0028](0028-relay-entitlement-and-subscription-tiering.md)
> — the voucher trust model, the rail-agnostic subscription store, and the
> gate/source licensing split are carried intact; this changes only the
> *billing unit* and adds the seat dimension 0028 deliberately refused
> ("tier never keys on seat count").
> **Depends on:** ADR 0035 (the organization root of trust — an org entitlement
> is meaningless without an org signer);
> [`future/0038`](../future/0038-org-key-authority-and-keystore-backends.md)
> (organizational key authority — this promotes it from a demand-triggered stub
> to a hard dependency).
> **Amends:** [ADR 0012](0012-zero-knowledge-boundary.md) §2 — one
> new conceded entry, and it is the largest concession the project has made:
> the commercial rail puts **customer identity** (name, email, billing address)
> at Proxenos for the first time. See consequence 1.
> **Related:** [`future/0039`](../future/0039-ee-entitlement-gate.md) (the
> activation-gate half, whose stated re-entry is "the SECOND `ee/` crate (the
> first customer-deployed `ee/` feature)"; decision 6 addresses whether this is
> it), [ADR 0010](0010-coordinator-open-closed.md) (the
> zero-knowledge floor that may never move into `ee/`),
> [`future/0034`](../future/0034-ee-tier-and-scale-storage.md) (the `ee/`
> storage regime a multi-tenant subscription store would land in), ADR 0031 (the
> agent principal — an org that governs "classes of capabilities" needs to name
> what it governs them *on*), `future/0098` (device vs human identity —
> decision 1 is bounded by that gap).

## Context

ADR 0028 shipped a revenue model with an unusually clean privacy story: the
subscription unit is the **mesh**, keyed by `root_pub_hash`; one subscription
unlocks all seats; **tier never keys on seat count**; the entitlement service
holds one linkage (`root_pub_hash ↔ rail_subscription_id`) and no account,
email, or PII; relays validate vouchers offline against pinned issuer keys with
no customer database; and customer identity exists only at Apple.

The stated primary revenue model is a different shape: **authorize an
organization to manage a defined number of users for a defined period**, with
businesses as the primary customer. Three properties of ADR 0028 do not survive
that change unmodified.

- The billing unit moves from *mesh* to *org × seats × time*. Seat count is
  precisely the quantity 0028 avoided keying on.
- Businesses require invoicing, purchase orders, and a named commercial
  counterparty. Apple IAP provides none of these, and 0028 already recorded the
  reservation: *"Stripe returns later, deliberately: consumer yearly … and the
  commercial multi-user tier's invoicing."*
- Counting seats appears to require knowing who the seats are, which the
  zero-knowledge boundary forbids the coordinator and relay from learning and
  which the project has so far declined to learn anywhere.

Two things in the tree already anticipate this and should be read before any
build. ADR 0012 §3 (the pluggable-allocator rule) explicitly reserves the org
tier and warns against foreclosing it: *"Do not hard-code phone-allocation as
the only path in the v2 implementation — that is the trap that would foreclose
the org tier."* And ADR 0012 §4 (the authorization-vs-policy split) already puts
mutable operational policy — *"enable/disable, scoping, limits"* — in the
coordinator/`ee/` layer, changing without cert re-issue; `invariants.md` states
the consequence as *"so business reconfiguration never generates cert churn."*
An org entitlement is exactly that kind of policy, and belongs on that side of
the split.

`future/0038` reserves the organizational key authority itself (org-custodied
root, depth ≥ 2 chains, k-of-n operator quorum) over *"non-phone keystore
backends (TPM 2.0, PKCS#11/HSM, FIDO2/PIV)"*. This ADR does not restate it; it
depends on it and on ADR 0035.

**Nothing here is being built.** gortyn/2 is next, enforcement is off
everywhere, and there is no org signer today. This records the model so that
when the org root ships, the commercial layer above it is not designed under
deadline.

## Decision

### 1. The billing quantity is *admitted device certs in the org-scoped snapshot*, not humans

A "seat" for billing is a **member device certificate admitted by the org root**
in the org-scoped membership snapshot. It is deliberately *not* `UserId`, which
is a daemon-local seat abstraction with no cross-machine identity and which the
entitlement service can neither see nor verify. It is deliberately not a human,
because Proxenos has no human principal — `UserId` fuses the seat and the human,
which `future/0098` records as an open gap.

The org root already signs membership; device certs are the only population the
org signer demonstrably knows. Billing anything else would require the
entitlement service to learn something the trust plane does not carry.

**State the consequence honestly rather than hiding it:** one human with a
laptop, a desktop, and a phone counts as three seats. That is the wrong product
shape for a business buyer and it is a known, bounded cost of not having a human
principal. The correct fix is `future/0098`'s device↔human split, at which point
the billing quantity moves to humans with no change to the mechanism below —
only to what the count counts. Until then, per-device pricing must be set with
the multiplier in mind, and the app must be explicit that a seat is a machine.

### 2. Count by org-signed assertion, and make the billed number the enforced number

This is the load-bearing decision and the one that keeps zero-knowledge intact.

The org root signs a **seat-count assertion** — a small artifact carrying
`{org_id, seat_count, epoch, issued_at, expires_at}` — in the root-signed family
idiom already used for the voucher (P-256/ECDSA, RFC 6979 deterministic,
signature over a per-type per-version NUL-terminated domain label, a new label
constant for a v2 rather than an edit). The entitlement service verifies the
signature against the org's pinned root and bills the asserted count. **It learns
a number and an org identifier. It never learns which devices, which humans, or
what any of them do.**

The obvious objection is that an org can under-report. The answer is structural
rather than contractual: **the asserted count is the same number the mesh
enforces against.** The org root's snapshot admits at most `seat_count` devices;
a device beyond the count is not admitted to the org scope and gets nothing from
it. Under-reporting therefore shrinks the org's own ceiling by exactly the amount
it under-pays. There is no audit right to negotiate, no inspection to perform,
and no honesty assumption in the design — the incentive is aligned by
construction.

Two rejected counting mechanisms, recorded because they will be re-proposed:

- **Relay-side observation.** Counting distinct endpoints at the managed relay
  would produce a durable per-mesh usage record, which ADR 0028 names explicitly
  as *"an explicit ADR-0020 reopening event, never a slide."* Refused.
- **Seat enrollment at the entitlement service.** Having each seat register would
  give Proxenos a database of who works where — reintroducing exactly the
  customer-identity surface the Apple rail was chosen to avoid. Refused.

**The count assertion is a parallel artifact and never rides the membership
snapshot.** ADR 0019 decision 2 (the voucher never reads the snapshot) is upheld
by ADR 0028 and is upheld here: the entitlement plane and the trust plane stay
separable, so a compromise or outage of one cannot forge or stall the other.

### 3. An entitlement is access to Proxenos-operated infrastructure, never authority

The tension worth naming: entitlement enforcement is a *widening* control —
paying grants access — while the entire authority story says a remote party
cannot widen what a seat may do. If an entitlement were authority, the ADR 0035
ceiling rule would have to apply to it, and a lapsed invoice could silently
narrow what someone's own machine is permitted to do.

**Resolution: an entitlement is not authority and never appears in the
capability lattice.** It gates access to resources *Proxenos operates* — today
the managed relay. A seat's authority over hardware it owns is identical
whether or not anyone has paid.
No `CapabilityGrant` variant is added, no grant is issued or revoked by the
billing path, and the grant plane is untouched by entitlement state.

The distinction that must stay visible in the implementation:

| | What it is | Where it lives | Governed by |
|---|---|---|---|
| **Org entitlement** | may this org use Proxenos-operated infrastructure | `ee/` entitlement source; voucher at the relay | commercial state, ADR 0028 mechanism |
| **Org membership ceiling** | which devices the org root admits, and to what | the signed plane | authority, ADR 0035's ceiling rule |

These are separable and must stay so. A lapse in the first must never silently
exercise the second — non-payment stops relay admission; it does not evict
devices from an org's own signed membership, because that would let a billing
outage act as an authority change.

### 4. Expiry and over-subscription degrade access only, loudly

On expiry: managed-relay admission stops, exactly as ADR 0028 decision 1 already
describes for a lapsed consumer mesh (the mesh falls back to BYO-relay, direct
P2P, or LAN-only). **Nothing else changes.** No capability is revoked, no sandbox
is killed, no local or mesh inference stops between machines the org's members
own, and the grant plane is not consulted. Revoking access to a hosted relay and
revoking access to a fleet someone owns are categorically different acts, and
only the first is on the table.

On over-subscription — an org whose snapshot admits N+1 devices against an
N-seat entitlement — three options, of which the third is chosen:

1. **Refuse the voucher outright.** Whole org loses managed relay. Loud and
   unambiguous, but disproportionate as a first response to adding one laptop.
2. **Mint for the entitled count, admission first-come.** Refused on principle:
   "which N of your N+1 devices get relay" is a policy decision the entitlement
   service must not be making. It would put a commercial service in the position
   of silently choosing which of a customer's machines work, and the choice would
   be invisible and non-deterministic.
3. **Bounded grace, typed reason, then (1).** A grace window during which
   vouchers still mint, with the over-subscription surfaced as a typed reason in
   the app (the `entitlement:` prefix grammar ADR 0028 already established for
   typed relay denials), followed by refusal if unresolved. Chosen: it makes the
   condition visible before it makes it painful, and the terminal state is the
   honest one rather than the silent one.

The grace window is a product parameter, not an architectural one, and belongs
in the PRD rather than here.

### 5. The commercial rail is Stripe, and it costs the project its no-customer-identity property

Apple IAP is structurally wrong for this buyer: no invoicing, no purchase
orders, no procurement path, and a per-Apple-ID model that does not map onto an
organization. ADR 0028 reserved the alternative deliberately and built for it —
the subscription store is **rail-agnostic from birth** (`rail` discriminant +
`rail_subscription_id`, with vouchers identical regardless of rail), and the
`comp` rail already exists for operator-granted time-limited access, which is
the right vehicle for design partners before any commercial rail is live.

So the org tier lands on the Stripe rail, reusing the store and the voucher
unchanged. **The cost must be stated plainly and is consequence 1:** ADR 0028
chose Apple substantially *because* Apple holds all customer identity and
Proxenos sees only a pseudonymous `originalTransactionId`. A Stripe commercial
relationship puts a company name, a billing contact, an email, and a payment
instrument in a Proxenos-controlled processor dashboard. That is a real,
deliberate, and irreversible reduction in the project's privacy posture, and it
should be taken knowingly and disclosed, not discovered.

Two bounds that keep it as small as possible:

- The Stripe record binds to an **org identifier**, never to a `root_pub_hash`,
  a device cert, a seat, or any mesh-derived value. Proxenos learns *that a
  company pays for N seats*, never which machines or people those are.
- The entitlement service remains the only component that sees any of it. The
  relay continues to learn only `{root, tier, expiry}` from a presented voucher,
  RAM-only, exactly as today.

### 6. The gate stays AGPL; the org entitlement source extends `proxenos-entitlementd`

ADR 0028 decision 4 stands unchanged: **the gate mechanism is AGPL, in-workspace,
forever**, on the zero-knowledge floor ADR 0010 rules may never move into `ee/`.
Voucher verification stays structurally self-contained, and the root gate stays
green with `ee/` deleted.

The org entitlement source — seat-count assertions, the Stripe linkage, org
subscription state — extends the existing `ee/crates/proxenos-entitlementd`
rather than adding a second `ee/` crate. Rationale: it is the same entitlement
source with an additional billing dimension, and `future/0039` already records
why the entitlement service cannot meaningfully activation-gate itself
(*"the entitlement service IS the entitlement source, and self-gating it is
circular — its 'entitlement' is possession of the issuer key and rail
credentials"*).

**This therefore does not re-trigger `future/0039`'s activation half.** The
trigger 0039 names is the first *customer-deployed* `ee/` feature. If the org
administration application has a server side that a customer runs, that is the
0039 trigger and it is out of scope here; if administration is entirely
phone-and-app-local against the org root, 0039 stays open and untouched. Decide
that when ADR 0035's admin surface is designed, and record which way it went.

## Hard-requirement blocks

### Data inventory

| Stream | What's in it | Where it flows | Where it's stored | Retention (how long; what ends it) |
|---|---|---|---|---|
| Seat-count assertion | `{org_id, seat_count, epoch, issued_at, expires_at}` + org-root signature. No device, seat, or human identifiers. | Org admin surface → entitlement service | Entitlement service, `ee/` | Current assertion only; superseded on the next assertion; deleted with the subscription |
| Org subscription row | `{org_id, rail, rail_subscription_id, seat_entitlement, period_end}` | Rail webhook → entitlement service | Entitlement service, `ee/` | Life of the commercial relationship + the retention its jurisdiction requires; ends at closure |
| Stripe customer record | Company name, billing contact, email, payment instrument, invoices | Purchase flow → Stripe | Stripe (processor), **not** Proxenos infrastructure | Per Stripe + tax-record obligations; ends at account closure |
| Org voucher | `{format_version, root_pub_sec1, tier, issued_at_unix, expires_at_unix, issuer_key_id}` — ADR 0028 shape, unchanged | Entitlement service → seat → relay | RAM-only at the relay | Gone at relay restart; idle slot retained to entitlement horizon + prune slack |
| Per-root fetch timing | Liveness metadata from voucher refresh | Seat → entitlement service | Transient service logs | Bounded operational retention; no durable per-mesh usage record ever |

**No stream carries a device certificate, a `UserId`, a human name, or any
workload content.** The absence of a durable cross-restart per-mesh usage record
is preserved from ADR 0028 and remains an ADR-0020 reopening event if ever
needed.

### Custody table

| Step | Where it lives | Form | Who can reach it |
|---|---|---|---|
| Voucher issuer key | Entitlement service | Software P-256, file 0600, zeroized (ADR 0028 decision 6; hardware seam shipped from birth) | Service operator |
| Voucher issuer key, post-trigger | Cloud KMS / HSM | Hardware-held, non-extractable | Service operator via KMS policy |
| Org root signing key | Org-custodied (`future/0038`: TPM 2.0 / PKCS#11 / HSM / FIDO2-PIV) | Hardware-resident, non-extractable | The org's designated operators, per its own quorum policy |
| Seat-count assertion signing | Org admin surface → org root | Signed at the org root; assertion is non-secret | Anyone; it is a public signed artifact |
| Rail credentials | Entitlement service | Software secret, 0600 | Service operator |

ADR 0028 decision 6's revisit trigger — *the first external customer or the
public launch, whichever first ⇒ hardware-backed issuance* — **fires on this
ADR by definition.** An org tier means external customers. Hardware custody of
the voucher issuer key is therefore a precondition of shipping this, not a
follow-up.

### Approval surface

An org administrator changes a seat entitlement, and the org root signs the
resulting count assertion. Because a signed artifact and a human authorization
are both in scope, all four questions are answered.

| Question | Answer |
|---|---|
| What exactly does the approver see? | Field by field: the org's human-readable name as held **on the approving device**, the current seat count, the proposed seat count, the delta, the epoch, and the expiry. Never a rendered "payload" blob. |
| Can a compromised composer change what is signed without changing what the approver sees? | It must not be able to. The count assertion carries only scalar, fully-renderable fields — there is no opaque binding of the kind gortyn/1.1 froze and had to fix. This is the whole reason the assertion is a *separate, minimal* artifact rather than a field bolted onto the membership snapshot, whose diff is far harder to render honestly. |
| Is it a diff or an inventory? | A **diff**: "12 → 15 seats, +3, effective at epoch N, expiring D." An administrator approving "15 seats" as a bare inventory cannot tell an intended increase from a silent one. |
| Where does human-readable naming come from? | Approver-side. The org's display name is a petname held on the approving device, never a free-text field carried in the signed artifact. A label on the wire in a distributed signed artifact is a display-trust problem owned forever. |

Under ADR 0034's direction-of-authority rule, a seat-count *increase* widens
what the org may do and therefore requires a trusted display per ADR 0034,
never a screenless token. Whether any org-side surface ever qualifies as one
is ADR 0035's custody question, not decided here. A seat-count *decrease* is
authority-reducing and is touch-tier eligible.

### Disclosure

**Disclosure:** pricing page, in-app org pane copy, and the ADR 0012 §2
conceded-metadata inventory (amended in the same commit). Two user-visible
changes require explicit statement rather than release-note burial: (a) a seat
is a **machine**, not a person, until `future/0098` lands; and (b) the commercial
rail means Proxenos holds company billing identity, which the consumer tier
deliberately does not. Both belong in purchase-flow copy, not only in a
changelog.

## Consequences

1. **Proxenos holds customer identity for the first time.** ADR 0012 §2 gains a
   conceded entry substantially larger than ADR 0028's *"root X is paid"*: a
   company name, billing contact, and payment instrument, at a Proxenos-operated
   processor. Bounded to the org identifier and never joined to any mesh-derived
   value, but real. This is the single biggest privacy consequence in the
   document and the reason the Apple rail should remain the consumer default.
2. **Two billing units coexist.** A consumer mesh bills per-mesh (ADR 0028); an
   org bills per-seat-period. The subscription store must carry both without one
   becoming a special case of the other, and the app must make clear which a
   given root is under.
3. **Billing gains a dependency on the signed plane.** It is a weak one by
   design — a parallel signed assertion, not a snapshot read — but it is the
   first time the commercial layer verifies anything the trust plane produced.
   ADR 0019 decision 2 stays upheld; the coupling is one signature verification
   against a pinned org root.
4. **`future/0038` is promoted from stub to prerequisite.** There is no org
   entitlement without an org signer, and no org signer without the key-authority
   work. Its stated ship gate — *"quorum-loss recovery + operator-collusion
   bounds written down"* — becomes a gate on this revenue model, not on a
   hypothetical.
5. **Hardware issuer-key custody becomes a precondition.** Per ADR 0028
   decision 6's own trigger.
6. **Under-reporting is self-limiting, so no audit right is needed.** Making the
   billed number and the enforced number the same number removes an entire class
   of commercial machinery — inspection clauses, true-up processes, honesty
   assumptions — that the zero-knowledge posture could not have supported anyway.
7. **Zero new capability surface.** No `CapabilityGrant` variant, no audit kind,
   no IPC tag, no isolation-tier change. Decision 3 keeps the billing path
   entirely outside the authority plane, which is what makes that possible.

## Alternatives considered

- **Keep per-mesh pricing; an org buys many meshes.** Rejected. An organization
  is precisely the case where one trust domain spans many humans and machines;
  forcing it into many disjoint meshes forfeits the point of an org root and
  makes cross-team resource sharing impossible. It would also make the count
  Proxenos bills on *more* visible, not less.
- **Per-seat metering observed at the relay.** Rejected: a durable per-mesh usage
  record is an explicit ADR-0020 reopening event, and it would make the relay —
  the component with the strictest zero-knowledge posture — the billing oracle.
- **Seat enrollment at the entitlement service.** Rejected: rebuilds the customer
  database of individuals that the Apple rail was chosen to avoid, and would make
  Proxenos the holder of an org's staff roster.
- **Honor-system counts with contractual audit rights.** Rejected: the audit
  right is unexercisable without inspection Proxenos cannot perform without
  breaking zero-knowledge, so the clause would be decorative. Decision 2's
  incentive alignment achieves the same end structurally.
- **Bill on humans now.** Preferred product shape, rejected as unbuildable: there
  is no human principal (`future/0098`). Decision 1 is explicitly a bounded
  concession pending that.
- **Entitlement as a capability grant.** Rejected in decision 3. It would place a
  commercial relationship inside the authority lattice, meaning an unpaid invoice
  could narrow what a machine's owner may do on their own hardware — which
  contradicts the sovereignty claim the product is sold on.

## Acceptance criterion

Not a build plan; the conditions under which this ADR would be considered
correctly realized:

1. An org with `seat_count = N` mints vouchers that admit its members to managed
   relays, and the entitlement service's stored state contains **no** device
   certificate, `UserId`, human name, or workload-derived value — asserted by a
   test over the service's own schema, not by inspection.
2. Under-reporting is demonstrably self-limiting: an org asserting `N` while its
   snapshot admits `N + k` gets the entitled behaviour for `N` and a typed,
   surfaced over-subscription condition — never a silent partial admission.
3. Entitlement expiry is proven to change **nothing** in the authority plane: a
   recorded run in which an org's entitlement lapses while its members continue
   to exercise every capability they hold on hardware they own, with the grant
   plane and audit chain untouched.
4. The root gate stays green with `ee/` deleted, and voucher verification remains
   structurally self-contained.
5. The seat-count assertion round-trips through golden vectors from birth, with
   max-validity and forward-skew guards at mint and verify, matching the voucher
   discipline in ADR 0028 decision 3.
6. The approval surface renders a diff, and a test demonstrates that altering the
   asserted count without altering what the approver sees is not possible.
