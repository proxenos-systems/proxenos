# PRD: byzantion/phase-10 — Billing & subscription (relay entitlement with zero customer identity: the voucher, the AGPL gate, the multi-tenant slot registry, the first `ee/` crate)

> **Status: CLOSED** (2026-08-07, `0.22.0`) — scope authored + ratified 2026-07-22. [ADR
> 0028](../../decisions/0028-relay-entitlement-and-subscription-tiering.md)
> is **Accepted** (ratified at byzantion/10.0 — the ADR-0023/0026 pattern:
> operator sign-off on the resolved-decisions ledger below WAS the PRD
> greenlight AND the ratification act). Billing arrives after four shifts
> (6→7→8→9→10, the README records the lineage); this is its first
> structured artifact. Milestones follow the executable-spec pattern (each
> milestone section is the spec the implementation session executes; close
> texts append inline).
> **Read first (verify against the tree — don't trust this PRD's
> summaries):** ADR 0028 (the durable decisions this phase implements) +
> ADR 0012 §2 (the conceded-metadata inventory, amended this phase), ADR
> 0019 decision 2 (the voucher never reads the snapshot), ADR 0020 (the
> ZDR guard + the relay persona the gate lives inside),
> [`future/0046`](../../future/0046-hosted-relay-tiering-and-free-tier-gate.md)
> (Resolved at this kickoff — its §5/§6 shapes and iroh-relay 1.0.1
> appendix verdicts are this phase's build inputs; its §2–§4 are the
> descoped fallback), [`future/0043`](../../future/0043-authorized-relay-set-and-relay-entitlement.md)
> §5, `crates/proxenos-agora/src/access.rs` (the gate site) + `store.rs`
> (the single installed slot the registry re-expands — the pre-5.4
> per-authority map, collapsed with a recorded return note),
> `crates/proxenos-mesh-cert/src/lib.rs` + `envelope.rs` (the two signed-
> artifact idioms; the voucher clones the root-signed P-256 one),
> `crates/proxenos-mesh/src/supervisor.rs` (`RelayOp` + the ordered
> executor the refresh cycle rides), `crates/proxenos-daemon/src/config.rs`
> (`MeshFileConfig` — the `[mesh.entitlement]` keys land there),
> `proto/ipc.proto` `QueryMeshStatusResponse` (the tag-98 append's
> carrier), the phase-2 PRD's "agora data inventory" section (the template
> the data-inventory contract below follows).
> **Sequencing:** 10.0 (ratify + amend) gates everything. 10.1 (the
> voucher artifact) is the trunk. 10.2 (the relay gate) and 10.3 (the
> `ee/` bring-up) parallelize after 10.1; 10.4 needs 10.3 plus the App
> Store Connect ops; 10.5a needs 10.1 (fixtures) and meets 10.2 in the
> local-twin e2e; 10.6a (the deploy half) supplies 10.5b's public-HTTPS
> prerequisite; 10.6b (flip + capstone) is last and needs everything.
> Live validation serializes on operator presence: the phone
> (sandbox purchases) and fsn1 (the production relay).
> **Version:** NO bump during the phase (bump-at-close only). Close
> version: **`0.22.0`**. **Audit kinds STAY 51 — this phase adds ZERO
> kinds, deliberately** (agora's JSONL event stream is operational
> telemetry, not the audit chain; entitlement transitions as durable audit
> entries would record subscription posture per tick, against the ADR-0020
> retention-minimization grain).

## Phase summary

Standing commitments this phase inherits:

1. **The voucher design is recorded, not invented here.** `future/0043` §5
   fixed the shape (a signed voucher binding the mesh root to
   `{tier, expiry}`; offline, stateless relay-side validation against a
   pinned issuer key; no account, no email, no PII) and `future/0046`
   verified the mechanism against the pinned iroh-relay 1.0.1: connect-time
   Bearer carriage end-to-end (`ClientRequest::auth_token()` /
   `RelayConfig::with_auth_token`), typed connect-time deny reaching the
   seat (`ServerDeniesAuth { reason }` via `home_relay_status()`), refresh
   without rebind (`insert_relay` replace semantics riding the supervisor's
   existing `RelayOp` reconcile), and the per-root slot registry with
   voucher-as-registration. Those verdicts are inherited as
   implementability facts.
2. **The operator's subscription-or-nothing model supersedes the free-tier
   framing** (ADR 0028 decision 1): no free/throttled Proxenos-relay tier,
   so `future/0046` §2–§4 — the grace windows, token buckets, and CGNAT
   policy, the hardest third of the recorded design — collapse to a binary
   admission check needing zero upstream iroh work. The grace design is
   preserved in 0046 as the recorded fallback; any work toward it in this
   phase is a scope-creep tripwire.
3. **The `ee/` boundary is scaffolded and waiting** (byzantion/phase-2,
   ledger 6): `ee/` exists with `COMMERCIAL-LICENSE.md` + `README.md` and
   NO crates; the CI license job already polices the SPDX boundary both
   directions; `deny.toml` deliberately carries no `LicenseRef` until the
   first crate. This phase lands that crate and the full apparatus.
4. **The multi-tenant seam is anticipated**: agora's per-authority
   snapshots map was collapsed to the single installed slot at
   byzantion/5.4 with the recorded note "the map returns when a second
   authority is real." Hosted multi-tenancy is that return.
5. **The zero-knowledge floor is non-negotiable** (ADRs 0010/0012/0020):
   the gate mechanism stays AGPL in the relay persona; the relay holds
   nothing durable per-mesh; the phase introduces exactly ONE new conceded
   metadatum — *"root X is paid"* — held only at the `ee/` entitlement
   service, never at the relay.

The phase lands billing in eight moves: **(10.0)** ratify ADR 0028 + amend
the standing docs; **(10.1)** the voucher artifact in `proxenos-mesh-cert`
— the trust primitive, golden-vectored from birth; **(10.2)** the relay-side
admission gate + the multi-tenant slot registry in `proxenos-agora`;
**(10.3)** the `ee/` workspace bring-up + the entitlement service core +
the boundary apparatus; **(10.4)** the App Store rail + Proxenos Root's
bounded StoreKit pane + the deployable artifact; **(10.5a)** the seat's
voucher fetch/attach/refresh + the desktop app's tier signal; **(10.6a)**
the production entitlement service + the vouchered fleet; **(10.6b)**
the production fsn1 flip + the recorded capstone. Close at `0.22.0`.

## Goals

1. **The voucher trust primitive** (10.1): a new root-signed-family
   artifact in `proxenos-mesh-cert` — P-256/RFC 6979 over the
   domain-separated payload `{format_version, root_pub_sec1, tier,
   issued_at, expires_at, issuer_key_id}`, offline verification against a
   plural pinned issuer-key set, golden vectors + freeze rows + tamper
   proptests from birth, the external-custody signing seam included.
2. **The binary admission gate + hosted multi-tenancy** (10.2):
   `[relay.entitlement]` flips agora from one installed slot to a
   `root_pub_hash → MeshSlot` registry; admission = voucher AND
   membership — the SINGULAR predicate, no exempt path (the house slot
   recast to boot-seeded membership bootstrap); the entitlement-horizon
   ratchet + sweep; entitlement-absent behavior byte-identical to today,
   proven by the unchanged pre-existing test corpus.
3. **The first `ee/` crate + the boundary apparatus** (10.3):
   `proxenos-entitlementd` in its own workspace — rail-agnostic
   subscription store, the software `VoucherSigner`, the voucher endpoint
   — plus the `LicenseRef` headers, `ee/deny.toml`, the root `deny.toml`
   entry, and the CI split; the one-way edge proven by building the root
   workspace with `ee/` deleted.
4. **The IAP rail with zero customer identity at Proxenos** (10.4): Apple
   JWS transaction verification + App Store Server Notifications V2 fold;
   Proxenos Root's StoreKit pane under the bounded-egress exception;
   sandbox-environment support end-to-end; the self-hostable container.
5. **The seat + desktop surface** (10.5a): daemon-side voucher
   fetch/cache/attach scoped to managed-suffix relays; the refresh cycle
   that ratchets the slot horizon; the tag-98 four-field proto3 append +
   the Fleet pane's tier badge and honest gated-relay copy.
6. **The recorded capstone on real infrastructure** (10.6a+10.6b): a
   sandbox-purchase-backed paying mesh relaying through fsn1 under
   `Production` + the SE root; a voucherless seat denied typed; the
   multi-tenant, expiry, BYO, and LAN-only arms — `results/M10.6.jsonl`,
   runtime-computed PASS. **Merge gate.**

## Non-goals (each with its recorded trigger)

- **A free/throttled Proxenos-relay tier** — descoped by ADR 0028
  decision 1; `future/0046` §2–§4 is the preserved fallback design.
  Trigger: a deliberate product decision to add a funnel tier (then the
  grace/token-bucket machinery + the named upstream iroh asks fire).
  Operator-granted access is NOT this — the `comp` rail (named,
  per-mesh, time-boxed, operator-signed-off) is the one granting
  mechanism.
- **A relay-side exemption/allowlist (`exempt_roots`) or ANY second
  admission flavor** — rejected with the voucher-exempt house slot (the
  ledger rider records why: cross-box drift, a second path to test
  forever, seat UX incoherence, the "universal key" posture). Trigger:
  entitlementd proving operationally fragile enough that a
  bootstrap-independent grant path is worth a second admission flavor.
- **Stripe** — both the consumer yearly rail (trigger: the yearly mix at
  scale, where 3.9% vs 15% bites) and commercial-tier invoicing (trigger:
  the `ee/` multi-user/auditing launch). The rail-agnostic store (10.3) is
  the ready seam; no Stripe module, key, or webhook lands this phase.
- **Play Billing / Android** — trigger: the Android root app (StrongBox),
  which is its own phase.
- **App Store go-live + public selling** — everything in-phase runs
  Apple's sandbox; the App Store release is public selling and gates on
  the ADR-0009 legal checklist ("nothing sells until the CLA is in
  force") plus App Review. Trigger: the go-public checklist clearing.
- **Hardware issuer-key custody (KMS/HSM)** — the seam ships (10.1/10.3);
  the backend does not. Trigger: the first external customer or the
  public launch (ADR 0028 decision 6; `future/0038`).
- **`future/0039`'s activation-gate machinery** — self-gating the
  entitlement source is circular; 0039 stays Open. Trigger: the second
  `ee/` crate (the first customer-deployed `ee/` feature).
- **Durable per-mesh usage records at the relay** — forbidden by the
  ADR-0020 ZDR posture; needing one is an explicit ADR-0020 reopening
  event, never a detail to absorb. Trigger: that reopening, deliberately.
- **Per-connection byte metering / upstream iroh-relay changes** — the
  binary gate needs none of the 0046-named asks (counters, typed
  mid-session status, per-connection limits). Trigger: the free-tier
  fallback firing, or observed abuse the binary gate can't answer.
- **Voucher-fetch member-cert authentication** (0046 §11 Q3) — the fetch
  presents the full root key (the hash preimage), so a leaked hash alone
  cannot fetch; stronger auth is deliberately deferred. Trigger: evidence
  that paid-status disclosure to root-key holders matters in practice.
- **WASM-tier anything** — tags 46–49 stay reserved; nothing here touches
  them. Trigger: `future/0017`'s own.

## The resolved decisions ledger (operator sign-off 2026-07-22)

Eight forks were resolved in the planning session (three exploration
passes verified the kickoff brief against the tree first; the fork-3
reversal was argued live). Recorded here with rationale so the
implementation sessions never re-derive them. ADR 0028 carries 1–8 as the
durable record; the riders are PRD-local.

**1 — META: build the full phase now** (not mechanism-only, not a fifth
deferral). Rejected: mechanism-only (fork 1b — the voucher round-trip
without a payment rail; kept as the structured fallback if the rail
stalls); another deferral (the descope makes the phase cheap; the
`ee/`-boundary structural cost is one-time and context is fresh). The
payment leg of the capstone runs Apple's **sandbox** — real Apple-signed
JWS through the full pipeline, zero dollars — because live IAP requires an
App-Review-approved store build, which is public selling, which the
ADR-0009 CLA gate blocks regardless. Revisit: none; the go-public
checklist owns the live flip.

**2 — Tier model: subscription-or-nothing** (ADR 0028 decision 1). Paid
sub for Proxenos-managed relays; else BYO relay; else LAN-only. The
sharpened consequence is recorded in the ADR and repeated in the app copy
requirement (10.5a): no free establishment assist — an unpaid mesh gets
nothing from managed relays. Rejected: 0046's free-P2P/paid-fallback split
(the grace machinery is the hardest third of the build and every
free-relay byte is unpaid COGS; preserved as the fallback). Revisit
trigger: the funnel-tier product decision.

**3 — Payment rail: IAP-first, StoreKit in Proxenos Root, bounded**
(ADR 0028 decision 5 — reverses the kickoff brief's web/Stripe lean;
restores `future/0043` §5's recorded shape; resolves `future/0046` §7
option A and the purchase-surface half of `future/0041` §1). The operator's
call on the air-gap trade: the FFI shim is well-quarantined, two apps is
awkward, and the purchase belongs in the app that owns the root — Root
computes `root_pub_hash` locally and binds in one call. Normative bounds:
egress ONLY to StoreKit + the entitlement origin; signing/ceremony paths
untouched, still offline. Why IAP beats Stripe here: the SE root makes an
iPhone a mesh prerequisite already; Apple holds ALL customer identity
(the entitlement service sees a pseudonymous `originalTransactionId` —
strictly better for the zero-customer-identity thesis than a
Proxenos-owned Stripe customer record); per-Apple-ID introductory offers
are the trial-abuse bound, free; the monthly cut is a wash (SBP 15% vs
~13%). Stripe returns for consumer yearly + commercial invoicing over the
rail-agnostic store. Rejected: web/Stripe now (loses the Apple-held
identity + the trial bound; adds a payment-identity surface at Proxenos);
a companion purchase app (preserves the air-gap but doubles distribution
and splits UX — the operator declined the trade).

**4 — Issuer custody: software P-256 + the seam from birth** (ADR 0028
decision 6). `VoucherSigner` trait, signing-bytes/assemble split, plural
relay-side pinning. Today's leak blast radius is free egress on one box,
rotation-recoverable. Rejected: cloud KMS now (a cloud dependency on the
mint path before any external customer); YubiHSM now (hardware + ops for
the same pre-revenue posture). Revisit trigger: first external customer /
public launch ⇒ KMS/HSM.

**5 — The first `ee/` crate lands, thin** (ADR 0028 decision 4).
`proxenos-entitlementd` + the full boundary apparatus; the deployed
service stays a self-hostable container (Amendment 03 / Principle 15).
The rail-agnostic store ships with TWO rails from birth: `app_store` and
**`comp`** — operator-granted, time-limited $0 subscriptions
(friends/family and the beta program; before App Store go-live the ONLY
external access path), administered by an on-box CLI writing the store
directly (NO admin HTTP endpoint — the public surface stays the three
routes). A comp mints ordinary `tier=paid` vouchers, so the relay cannot
distinguish a granted mesh from a paying one — it learns strictly
nothing new. This does not reopen fork 2: a comp is named, per-mesh,
operator-signed-off, time-boxed — "every Proxenos-relay byte is paid"
generalizes to "every byte is operator-authorized"; the anonymous
self-serve machinery stays dead.
`future/0039`'s activation gate deliberately NOT built (circular); its
boundary apparatus IS discharged. Rejected: keeping the service fully
out-of-repo (forfeits the one-time boundary cost while context is fresh;
ADR 0010 permits either). Revisit: the second `ee/` crate re-triggers
0039.

**6 — Zero new wire surface.** No new IPC tag (99 stays free), no new
grant (27 stays free), no root-workspace migration (0007 stays free),
**audit kinds stay 51**. The UI signal is a proto3 tail-append of FOUR
fields `{gated, gate_reason, tier, tier_expiry}` (0046 §6's actual set)
on the tag-98 reply's per-relay message. *(AS-BUILT, 10.5a verification —
operator-ratified: the enumeration grew by ONE more append-only element,
`MeshRelayBootstrapProto` + `MeshRelaysProto.bootstrap = 7`, so the
subscribe banner can reach an epoch-0 seat — the activation moment. The
hard items are untouched: tag 99 free, grant 27 free, migrations end at
0006, kinds 51. Full rationale in the §10.5a as-built note below.)* The `ee/` workspace's own
SQLite migrations are its own store, outside the root count. Rejected: a
`MeshEvent`/audit-kind for entitlement transitions (durably records
subscription posture per tick — against ADR 0020's grain; 0046 §6 already
ruled it out).

**7 — Failure posture: the {7 d / daily / 24 h} triple + the slot-horizon
ratchet** (ADR 0028 decision 7). Voucher validity 7 days (bounds the
post-cancel free ride to ~8 days worst case); seat refresh daily with
hourly retry (≈6 days of entitlement-service-outage headroom before a
paying mesh blips); relay sweep slack 24 h past the slot horizon (absorbs
one missed refresh cycle). Expiry is enforced per-SLOT, not
per-connection: a live iroh connection never re-presents its token, so
the slot ratchets its horizon on every admitted connect and the seat's
refresh deliberately cycles managed-relay connections (Remove+Insert) to
feed the ratchet — a correctness dependency, named as a deterministic
test in 10.5a. The fetch failure posture SPLITS typed-refusal from
transport failure: a typed refusal ("no active subscription for this
root") backs off to the daily cadence, quiet — right for every
non-subscriber whose ceiling contains a managed relay; a transport
failure retries hourly (a paying mesh needs the headroom). Typed deny
grammar is parsing-stable: `entitlement: missing
voucher` · `entitlement: invalid voucher (<why>)` · `entitlement: voucher
expired`, beside the existing `unauthorized: endpoint not in mesh
membership`. Rejected: per-connection expiry kills (sweeps healthy paying
customers whose token record aged); shorter vouchers (thinner outage
headroom for marginal refund-exposure gain); the 0039-style offline-grace
window on an activation gate (no activation gate exists — decision 5).

**8 — Capstone: the real traversal** (ADR 0028 consequences; arms below).
On fsn1 under `Production` + the SE root, sandbox payment leg, denial and
isolation arms, `results/M10.6.jsonl` runtime-computed. Rejected: the
mechanism-only round-trip capstone (fork 1b's fallback — fires only if
the rail stalls).

**Riders (PRD-local, operator-ratified):**
- **Price**: **$2.99/mo · $29.99/yr, 14-day introductory-offer trial**;
  the unit is the mesh (`root_pub_hash`); one sub unlocks all seats; tier
  never keys on seat count. ADR 0028 supersedes ADR 0004's price sketch.
- **The voucher carries the full 65-byte SEC1 root key** (as-built recast
  of the recorded `{root_pub_hash,…}` field shape): slots self-bootstrap
  from the voucher alone; the hash stays the external identifier and is
  derived by the one recorded recipe (SHA-256 over the SEC1 bytes — the
  app's fingerprint recipe).
- **NO voucher-exempt admission path — the house slot is membership
  bootstrap only** (operator call, in-session: no "universal key" flavor
  associated with the operator's mesh; fewer admission flavors). The
  configured `{root_pub, boot_snapshot}` pair pre-creates and pre-fills
  that root's slot at startup (the standing SIGHUP ops contract; the
  slot never needs warming) but its admission is voucher-gated like
  every slot; the operator's own fleet rides an open-ended `comp` row —
  visible, revocable, and the production canary for the whole
  fetch→mint→present→ratchet pipeline. Rejected: the voucher-exempt
  house slot (a second admission flavor, and the one-entry precedent
  for a relay-side allowlist) and an `exempt_roots` config list
  (cross-box drift; a second path to test forever; seat-side UX
  incoherence — a traversing mesh whose app renders tierless). The
  exemption's one job — surviving an entitlementd outage — is answered
  without it: 7-day cached vouchers make the degradation window
  >7–8 days (and only to direct-P2P/LAN, relay being fallback), and the
  escape hatch is the config revert (`[relay.entitlement]` off ⇒
  byte-identical single-mesh mode, the 10.2 guarantee).
- **Fetch gating**: the seat's voucher-refresh task runs ONLY when the
  effective relay ceiling contains a managed-suffix relay — LAN-only and
  pure-BYO seats never contact the entitlement service, which is what
  makes the baked-in default service URL defensible.
- **The refresh-liveness concession**: the entitlement service observes
  per-root fetch timing (liveness metadata) via the refresh path —
  recorded in the data-inventory contract below, bounded to the `ee/`
  service, never at the relay.
- **`COMMERCIAL-LICENSE.md` text is untouched this phase**; any change is
  a legal artifact needing explicit operator sign-off as a merge gate
  (the phase-2 ledger-6 precedent).

## Architecture

```
 iPhone — Proxenos Root (SE root; the bounded StoreKit pane)
   │  purchase: StoreKit sheet ───────────► Apple
   │                                        (holds ALL customer identity;
   │                                         never sees the mesh root)
   │  bind: POST /v1/subscribe
   │        {JWS transaction, root_pub_sec1}
   ▼
 proxenos-entitlementd (ee/ — the ONE holder of
   root_pub_hash ↔ rail_subscription_id; rail-agnostic store;
   VoucherSigner: software P-256, seam for KMS/HSM)
   ▲
   │  POST /v1/voucher {root_pub_sec1} ──► 7-day signed voucher
   │
 seat proxd (daemon fetch task: daily, gated on a managed-suffix
   relay in the ceiling; cache <state_dir>/mesh/voucher.b64;
   per-URL RelayConfig::with_auth_token on managed suffixes only;
   refresh = Remove+Insert cycle via the RelayOp executor)
   │  connect-time Bearer voucher
   ▼
 proxenos-agora relay (AGPL gate, [relay.entitlement] mode:
   offline verify vs pinned issuer keys → slot get-or-create →
   membership → Allow — the SINGULAR predicate, no exempt path
   (the boot-seeded house slot is membership bootstrap only);
   horizon ratchet + entitlement sweep; RAM-only, nothing durable
   per-mesh)
   │
   ▼  fleet traffic (opaque E2E QUIC/TLS — unchanged)
```

Trust posture: the relay can deny service and observe the conceded
connection metadata — it cannot mint vouchers (no issuer key), forge
membership (no root key), or read traffic (no session keys). The
entitlement service can mint vouchers (free egress until rotation) and
knows which roots pay and when they fetch — it cannot join a mesh, forge
membership, or identify a customer (Apple holds the identity). Apple knows
an Apple ID subscribed to Proxenos relay service — it never sees a
root-derived value. The seat holds the voucher (non-secret by
membership-binding) and its own keys, as today.

## The voucher/entitlement contract (normative for the phase claim; seeds the invariants text)

1. **The voucher is a parallel connect-time artifact.** It never reads —
   or rides — the membership snapshot (ADR 0019 decision 2); presentation
   is the Bearer token on the relay connection, nothing else.
2. **Verification is offline, stateless, fail-closed.** Pinned plural
   issuer keys; unknown `issuer_key_id`, unknown `tier`, unknown
   `format_version`, expired, not-yet-valid, over-max-validity, or any
   byte tamper ⇒ invalid, typed. The domain label is per-type,
   per-version, NUL-terminated (`proxenos-relay-voucher-v1\0`); a v2 is a
   new label constant, never an edit.
3. **Admission = voucher AND membership — the singular predicate.** No
   endpoint is admitted to a hosted relay without a valid `tier=paid`
   voucher naming a phone-rooted mesh AND (outside the bounded warming
   window) membership in that mesh's verified snapshot. There is NO
   voucher-exempt admission path: the configured `{root_pub,
   boot_snapshot}` pair pre-creates and pre-fills that root's slot
   (membership bootstrap, the standing SIGHUP ops contract — the slot
   never warms) but its admission is voucher-gated like every slot; the
   operator's own mesh rides a `comp` rail row.
   `[relay.entitlement]` absent ⇒ byte-identical single-mesh behavior.
4. **The relay retains nothing durable across a restart.** Per-slot state
   (root pub, verified membership, horizon, live-connection attribution)
   is RAM-only and **gone at RESTART**; no durable per-mesh usage record
   exists — needing one is an explicit ADR-0020 reopening event. (Correction,
   post-review 2026-07-23: NOT "gone at disconnect" — the entitlement horizon
   by design outlives the connection that set it, and `prune` retains an idle
   slot until `horizon + PRUNE_SLACK_SECS` (~14 days worst case), so a departed
   mesh's root pub + membership linger in RAM until pruned. The mechanism is
   correct; the earlier phrasing was not.) Served traffic is never audited; the
   new agora JSONL kinds are operational telemetry, not audit kinds.
5. **The durable linkage lives ONLY at the entitlement service** — the
   ADR-0012 §2 conceded row (`root_pub_hash ↔ rail_subscription_id`),
   plus the recorded refresh-liveness metadata. Neither exists at the
   relay, in any AGPL crate, or at Apple.
6. **The gate mechanism is AGPL forever; the entitlement source is
   `ee/`-only.** One-way edge: the open core builds, tests, and runs with
   `ee/` absent; voucher verification is structurally self-contained.
7. **The deny-reason grammar is parsing-stable** (the seat classifies by
   prefix): `entitlement:` and `unauthorized:` prefixes are append-only.
8. **BYO and LAN-only are untouched.** A self-hosted agora (no
   `[relay.entitlement]`) behaves byte-identically to today; the voucher
   attaches only to managed-suffix relay URLs (BYO relays never learn
   paid status); a seat with no managed relay in its ceiling makes zero
   entitlement HTTP calls.
9. **Zero new wire surface** (ledger 6): kinds stay 51; no new IPC tag,
   grant, or root-workspace migration; the tag-98 append is proto3
   tail-only and old writers decode cleanly.
10. **Root's StoreKit exception is bounded**: network egress only to
    StoreKit and the entitlement origin; the signing/ceremony paths are
    untouched and remain fully offline; no root-derived value is sent to
    Apple.
    *Note 2026-12-28: until the phone holds a root, the app also asks Apple
    through the system whether an age check is required, and then for the
    person's age range (owed/release-readiness/t13/69). It opens no
    app-level socket and adds no origin of the app's own.*

### The data inventory (per party; the phase-2 template, extended to prove zero customer identity)

1. **The hosted relay (agora, `[relay.entitlement]` mode).** *Holds
   (RAM-only):* per-slot root public key + verified membership (via the
   existing Publish ingest, per-slot), the entitlement horizon, live-
   connection slot attribution; the pinned issuer PUBLIC keys. *Enables:*
   admission, the sweeps. *Compromise impact:* the paying-roster metadata
   (which roots, when connected — inside ADR 0012 §2's conceded
   envelope), denial of service. It cannot mint (no issuer private key),
   forge membership, or decrypt. Restart ⇒ empty; seats re-present and
   re-publish (the phase-2 restart posture, per slot).
2. **The entitlement service (`ee/`, the ONE durable holder).** *Holds:*
   the subscriptions table — `{root_pub_hash, rail,
   rail_subscription_id, plan, status, current_period_end, updated_at}` —
   THE conceded row (rails `app_store` | `comp`; a comp row is the same
   conceded class — "root X is operator-granted"); the issuer private
   key; per-root fetch timing (the recorded liveness concession). *Enables:* minting, renewal fold.
   *Compromise impact:* mints free-egress vouchers (bounded by rotation:
   plural pinning); reveals which roots pay. **Structurally absent:**
   names, emails, cards, Apple IDs — Apple never sends them and the
   service never asks.
3. **Apple.** *Holds:* the customer identity, payment instrument, and
   subscription state for the product. *Never sees:* any root-derived
   value — the transaction↔root binding happens at the entitlement
   service; no `appAccountToken` or metadata carries mesh identity.
   *Note 2026-12-29: until the phone holds a root, the app also asks Apple
   through the system whether an age check is required, and then for the
   person's age range (owed/release-readiness/t13/69). LLM Root stores no
   answer, and no root-derived value goes to Apple with it.*
4. **The seat.** *Holds:* its voucher (cached durably — seat-side custody
   is the seat's own; the voucher is non-secret by membership-binding)
   and everything it held before.

**Structurally absent everywhere at Proxenos:** customer names, emails,
payment instruments; the voucher in any snapshot; durable relay-side
usage; any entitlement audit kind.

> **Final as-built pass (10.6b close — acceptance criterion 4).** Verified
> against the live capstone: the relay's per-mesh state is RAM-only (the
> restart posture stands; epoch floors survive prune, not restart), and the
> one durable relay-side artifact is the pre-existing operational access
> stream `events.jsonl`, whose complete row key set —
> `[connection_id, detail, endpoint_id, event, slot, ts_unix_ms]` — was
> enumerated in `results/transcripts/M10.6-flip-fsn1-window.log`: access
> events, not usage metering, and no identity field of any kind. The
> voucher-never-in-a-snapshot claim moved from structural to BYTE-PROVEN
> (`M10.6-voucher-never-rides-snapshot.log` — zero credential windows; the
> one shared value is the public root key, by design). The conceded row
> exists only at entitlementd (10.5b/10.6a as recorded); no customer
> name/email/card exists anywhere at Proxenos; Apple received no
> root-derived value through the whole live arc (purchase → bind → mint →
> lapse, twice).

## Security hardening (normative; post-review 2026-07-23)

An adversarial security review after 10.1/10.2 confirmed the trust primitive
and the admission isolation are sound — the voucher's domain separation,
fail-closed unknown tier/version, verify-over-stored-bytes, and the per-slot
`admits` binding (a member of slot A cannot read slot B) all held under
attack — but surfaced the hardening items below. Each is normative for the
milestone named; the kickoff addresses the 10.2 items against the existing
code, and the 10.3–10.5 items land with those milestones.

**H1 — No paid-status enumeration oracle (10.2).** The hosted coord router
must NOT let a non-member distinguish "this root has a slot" (= is a
customer) from "no slot": in `serve_conn_routed` Phase 1, a Fetch that
resolves to a real slot but whose peer fails `admits` must return
`fetch_unknown_authority()` and CONTINUE — byte-identical to the unknown-
authority arm — never `CLOSE_REVOKED`. `CLOSE_REVOKED` is reserved for the
Phase-2 revocation of an already-bound member. (Slot-existence
is an ADR-0012 §2 operator-only concession; leaking it to other customers is
out of envelope.) Test: a non-member Fetch of an existing foreign slot is
indistinguishable from an unknown authority.

> **AS-BUILT (byzantion/10 audit P13).** The property holds for a FILLED
> slot and NOT while a slot is warming — and cannot be made to. Warming
> means membership is empty, which is what admits any voucher-holder, so
> the server holds no bit distinguishing a bootstrapping member from a
> prober. The audit's proposed fix (answer `fetch_unknown_authority()` for
> a warming slot too) is not implementable: `coordinator.rs` sends
> `Publish` only inside the `SendMeYours` response arm, so a seat that
> never receives a fetch answer never publishes — the slot stays empty
> forever. The residual is bounded by a filled slot behaving correctly, by
> the warming window itself (H4's, `warming_secs + 30 s`, with an unbound
> prober capped at the 30 s Phase-1 bind deadline — P14), and by the bar
> being possession of `root_pub_sec1`, which is where `future/0046` §11
> Q3 already accepts the same split. Pinned by
> `foreign_slot_fetch_is_withheld_when_filled_and_leaks_while_warming`.

**H2 — The relay's own colocated coordinator is self-admitted (10.2; gates
10.6b).** In hosted mode the coordinator endpoint opens a relay-client
connection to its own relay (`coord.relay_urls`), which hits `on_connect`
and — having no voucher — is denied `entitlement: missing voucher`, killing
fleet-wide membership distribution at the flip. `run_hosted` knows its own
`endpoint_id`; pass it to `with_entitlement` and short-circuit
`admit_entitlement` to `Allow` for exactly that id — the relay admitting its
OWN coordinator, structurally distinct from an operator allowlist (doc-comment
it inside decision 7, no exempt ROOT). Local-twin arm
`colocated_coordinator_survives_the_flip`, run BEFORE the fsn1 flip in the
10.6 order.

**H3 — A (re)created slot gets an epoch floor that survives prune (10.2).** A
lazily-created slot starts at epoch 0 with an empty set, so a revoked
ex-member holding a retained stale (self-including) snapshot + a free voucher
can seed it during warming and re-admit itself until a fresher epoch is
published on that relay. Keep a process-lifetime `root_pub_hash →
max_epoch_ever_installed` map that OUTLIVES prune and floors a re-created
slot; additionally require the publishing peer to be self-included when
filling an EMPTY slot. Record honestly (invariants text): a hosted relay's
revocation view is best-effort and resets at process restart (the ZDR cost) —
the SEAT's own admission, not the relay's, remains the security boundary.

> **AS-BUILT (byzantion/10.5.0).** The epoch floor landed at 10.2; the
> **self-inclusion clause did not**, and could not — `CoordInstallSink::publish`
> took only bytes, so no persona could learn who published. Recorded here
> rather than left as an H3 that reads as fully shipped. Now implemented: the
> trait threads the authenticated publisher, and a hosted slot with EMPTY
> membership refuses a candidate that omits them (`Invalid`, reusing the
> existing disposition — this phase adds no wire surface). Scoped to the empty
> case deliberately: a filled slot no longer warms, so the router's `is_member`
> bind check has already established membership, and a member publishing a
> snapshot that retires THEMSELVES stays legitimate. The two personas that gate
> membership before reading a request (proxd's embedded coordinator, agora's
> single-mesh half) ignore the parameter and say so. Tests:
> `an_empty_slot_refuses_a_publisher_the_snapshot_omits` (verified to install
> the stranger's snapshot with the clause disabled) and
> `a_filled_slot_lets_a_member_publish_their_own_removal`.

**H4 — Warming is per-connection-bounded; the free-transit residual is
recorded (10.2).** `/v1/voucher` is unauthenticated and root keys are
semi-public, so a voucher-holder is not the same as a member — "purchase-
gated" bounds slot CREATION, not who holds a valid voucher. Cap concurrent
warming admits per slot (K ≈ 2) alongside the per-connection TTL, so a
squatter can occupy a warming seat but cannot monopolize the window against a
bootstrapping (CGNAT) member. Record the residual truthfully: an attacker can
harvest ~`warming_secs` of relay transit per prune→recreate cycle on a
MEMBERLESS slot under a victim's root (bounded, not theft of a paying mesh's
service); optionally rate-limit `/v1/voucher` per source at 10.3.

> **AS-BUILT (byzantion/10 audit P2).** The cap shipped; the property claimed
> for it does not follow from it. `WARMING_MAX_CONCURRENT` is a
> bounded-concurrency ceiling and nothing more. It cannot "monopolize the
> window against a bootstrapping (CGNAT) member" in the member's favour,
> because during warming membership is EMPTY by construction — that emptiness
> is exactly what admits any voucher-holder in the first place — so the relay
> holds no bit by which it could prefer a real member over a prober. And any
> cap K is simply filled by K minted keys: the voucher is not endpoint-bound
> and iroh keypairs are free. The as-built cap counts DISTINCT ENDPOINTS
> rather than connections, which raises a squatter's cost from K connections
> to K keypairs and keeps an honest member's own NAT rebind off its own second
> seat — cheap defence in depth, explicitly NOT protection for the member.
>
> **Corrected in the same tranche, by its own review.** The first as-built text
> here said the endpoint count "drops the per-CONNECTION ceiling in exchange:
> one endpoint may hold several live warming connections", and justified that
> on iroh-relay retiring the connections a re-registering endpoint replaces. It
> does not: `Clients::register` parks the replaced connection on an unbounded
> `inactive` list and reaps it only cooperatively (keepalive timeout, or the
> active connection ending), so a peer that keeps them open is unbounded — and
> pre-fix, `live.len() >= cap` had bounded it. What ships is BOTH ceilings:
> `WARMING_MAX_LIVE_CONNS = WARMING_MAX_CONCURRENT * 2`, one active connection
> plus one replaced-but-not-yet-unregistered one per seated endpoint.
>
> **A SECOND residual is recorded beside the free-transit one: denial of
> bootstrap.** A squatter holding both warming seats under a victim's root
> denies the victim's real seat the only path by which an empty slot can be
> filled (`unauthorized: warming window at capacity`), and re-takes them on
> its own reconnect timing when the window lapses. It is bounded by the
> window, bounded to a MEMBERLESS slot (a paying mesh whose slot is filled no
> longer warms), and it costs possession of `root_pub_sec1` — the same actor
> bar `future/0046` §11 Q3 already accepts, though for a different property
> class (that one accepts a disclosure, this one a bounded denial). The
> honest-actor version of the same contention self-heals well inside the
> window, via iroh-relay's server keepalive retiring the NAT-replaced
> connection. Not eliminated: eliminating it needs a member signal that
> warming, by definition, does not have.

**H5 — Bind uniqueness + proof-of-possession (10.3/10.4).** One Apple
transaction must bind at most one mesh, and only the mesh's own root may bind
it. (a) 10.3 birth migration: `UNIQUE(rail, rail_subscription_id)` (nullable
for `comp`); `/v1/subscribe` treats a second bind of an existing
`rail_subscription_id` as an explicit REBIND — deactivate the prior row in the
same transaction, record `rebind_count`/`rebound_at`, refuse past a small rate
(≈3/period). (b) 10.4: `/v1/subscribe` requires a root-signed proof-of-
possession over a server nonce —
`labeled(b"proxenos-subscribe-bind-v1\0", nonce || sha256(jws) ||
root_pub_sec1)`, verified with the supplied `root_pub_sec1` before any row is
written (Root signs it in the same tap as the purchase; the `labeled` +
per-type NUL-label discipline already exists in `proxenos-mesh-cert`). Without
both, one $0 trial replays across N meshes (revenue defeated) and any mesh
whose semi-public root key is known is hijackable. Capstone arm
`one_transaction_binds_one_mesh`.

**H6 — The Apple JWS predicate is complete and enforced (10.4).** "Chains to
the Apple Root CA" is insufficient. Specify and test negatively: pin root AND
intermediate; require the leaf App-Store-server signing OID
`1.2.840.113635.100.6.11.1`; enforce `notBefore`/`notAfter` on every cert
against the transaction `signedDate`; hard-code `alg = ES256` (never read the
JWS header's choice) and reject any header carrying `jwk`/`jku`/`x5u`; and
ENFORCE `environment == Production` in production (not merely record it) —
the local-StoreKit dev-cert path is compile-gated and mutually exclusive with
the production root. Negative fixtures: wrong-Apple-leaf, expired chain,
`alg:none`, `jwk`-header, and a Sandbox transaction rejected in prod.

**H7 — An entitlement deny forces one refresh; no silent 24 h stall (10.5a).**
The typed-refusal daily backoff must not swallow the paid-activation / deploy /
rotation transitions. When the seat's classifier observes an
`entitlement:`-prefixed deny on a managed relay, it clears the backoff and
schedules ONE immediate refetch, rate-limited (≤ 1 forced fetch / 10 min /
relay) so a permanently-unpaid mesh cannot hot-loop. (No new IPC tag — this is
seat-local, honoring ledger 6.) Test
`entitlement_deny_forces_refresh_once_then_rate_limits`.

**H8 — `gate_reason` is untrusted relay-supplied text (10.5a). MEDIUM.**
`gate_reason` is filled by whichever relay answers, and a BYO/third-party
relay authorized into the ceiling is a semi-trusted operator (threat 3), so
the Fleet pane must treat it as untrusted DATA, not authoritative copy:
length-bound it (truncate, e.g. ~200 chars — an unbounded reason otherwise
reflows the pane and buries the app's only write surface), render it as text
(never markup — the pinned CSP + Svelte auto-escape already stop script, so
the residual is text-level social engineering), and prefer classifying the
deny into a closed enum with project-authored copy (reuse the existing
`goneReasonLabel` precedent for the structurally-identical peer-controlled
`gone_reason`) over printing the raw bytes as the banner. (Scope note:
adversarial verification MAJORITY-REFUTED the adjacent 10.5 leads against the
as-built/spec — the unverified-decode tier badge, the home-relay-only health
read, and the tail-append presence marker — so this untrusted-string handling
is the one confirmed 10.5 display-hardening item, not a broader UI overhaul.)

> **CONTRACT RESOLUTION 3 — where each deny class surfaces (10.5.0).** The
> classifier recognizes two prefixes but only one of them is a billing fact, so
> the pane must not render them through one path:
>
> - **`entitlement:` ⇒ `gated = true`.** The relay-gated banner, with the
>   subscribe copy. This is the only class that may suggest subscribing.
>   *2026-12-27 (`owed/release-readiness/t14/06`):* until customers get the
>   offer, the banner no longer suggests a subscription (ADR 0028, decision
>   21). Which class raises it does not change.
> - **`unauthorized:` ⇒ `gated = false`**, and it is NOT a billing problem:
>   `endpoint not in mesh membership` means a stale or unpublished snapshot,
>   `warming window at capacity` means the empty slot's bootstrap seats are
>   full — usually transient contention, possibly a squatter (H4 as-built,
>   byzantion/10 audit P2: an attacker chooses its own reconnect timing, so
>   "transient" is an honest-actor reading, not a guarantee). These
>   surface in the **relay row's status cell** (the classified label, raw text
>   in `title=`), never in the subscribe banner — telling an operator whose
>   real problem is a stale snapshot to go buy a subscription is a wrong
>   answer, not merely an unhelpful one. Leaving them invisible would be the
>   other failure: `gated = false` must not mean "render nothing".
> - **Transient local failure** (the entitlement service unreachable, or a
>   429) is a THIRD state, and the seat knows it because it saw the response.
>   It renders causally and neutrally — what happened and that a retry is
>   scheduled — and never as an unsubscribed claim the seat has no evidence
>   for. A paying customer shown "subscribe on your phone" because of a
>   rate-limit blip is the specific failure this clause exists to prevent.

## Implementation plan (milestones — each section is the executable spec)

**byzantion/10.0 — ratify + amend (gate; no code).** ADR 0028 lands
Accepted (operator ratification recorded in the header; the ledger above
signed off as the same act). Same commit: the ADR 0012 §2 conceded-row
addendum; `future/0046` → Resolved (promoted; descope + fallback note;
stale phase-8/-9 references fixed); `future/0043` Blocking updated (§5
resolved here; §3/§6 remain); `future/0041` §1 note (purchase-surface half
resolved); `future/0039` note (boundary apparatus discharges at 10.3;
activation gate stays Open); the byzantion README phase-10 row → OPEN +
PRD link; the versioning `0.22.0` PLANNED row; CLAUDE.md's track-table row
(`10 billing (open)`); `tracker.mjs index` regenerated. *Exit:* ADR
Accepted; tracker lint green; docs coherent; zero code; no
status-snapshot entry until the close bump (the CI version lockstep).

**byzantion/10.1 — the voucher artifact (AGPL trunk).** *What lands
where:* `crates/proxenos-mesh-cert/src/voucher.rs` — `RelayVoucherPayload`
(prost: `format_version = 1` / `root_pub_sec1` / `tier` / `issued_at_unix`
/ `expires_at_unix` / `issuer_key_id`, tags 1–6) + `RelayVoucher
{ payload, signature }`; consts `VOUCHER_FORMAT_VERSION = 1`,
`VOUCHER_DOMAIN_LABEL = b"proxenos-relay-voucher-v1\0"`,
`VOUCHER_TIER_PAID = 1`, `VOUCHER_MAX_VALIDITY_SECS` (30 d),
`VOUCHER_FORWARD_SKEW_SECS = 300`; `mint_voucher` (stamps the version;
enforces max validity), `verify_voucher(bytes, issuers, now_unix) ->
VerifiedVoucher` (no public constructor; accessors `root_pub_sec1()`,
`root_pub_hash()` computed, `tier()`, `expires_at_unix()`), the custody
seam `voucher_signing_bytes` / `assemble_voucher` (the external-cert
idiom), base64url-no-pad token encode/decode. Golden vectors
(`tests/vectors/voucher{,-payload,-sig}.bin` + `voucher-issuer-pub.sec1`)
regenerated by the `--ignored` test; freeze-table rows; a tamper proptest
(flip any byte ⇒ refuse). *Resolved shapes:* P-256/RFC 6979 over
`labeled(VOUCHER_DOMAIN_LABEL, payload_bytes)` — the lib.rs root-artifact
idiom, NOT the envelope's Ed25519 (custody compatibility, ADR 0028
decision 3); signature over stored payload bytes, never a re-encode.
*Test matrix:* the full refusal matrix (expired / not-yet / future
version / unknown tier / unknown key_id / payload tamper / sig tamper /
foreign issuer / over-max-validity at mint AND verify), token round-trip,
vector determinism. *Milestone non-goals:* agora, `ee/`, seat. *Exit:*
freeze suite green incl. vectors committed; the refusal matrix total;
zero new root-workspace deps (base64url handling reuses a
workspace-registered dep if present, else lives minimal in-crate —
executor flags either way in the PR).

*Reading note (2026-10-30, release-readiness T8.4):* the text above is as of
the byzantion/10.1 close. Since then `VOUCHER_TIER_PAID` is
`VOUCHER_TIER_PREMIUM` (the same value, 1), and tier 2 is BASIC: `mint_voucher`
builds it, `verify_basic_voucher` admits it, and `verify_voucher` still refuses
it (ADR 0028 as amended). The "unknown tier" rows now use values no tier
names: 3 at mint, and 3 and `u32::MAX` at verify (`verify_refusal_matrix`).

**byzantion/10.2 — the relay gate + the slot registry
(`proxenos-agora` + the ipc admission seam).** *What lands where:*
`config.rs` — `EntitlementSection { issuer_pubs: Vec<PathBuf>,
warming_secs (default 120), sweep_slack_secs (default 86400) }` as
`Option` on `RelaySection` (`deny_unknown_fields`; startup error if set
without `[coordinator]` — a gate with no slot-fill channel strands every
slot empty). **`issuer_pubs` pins WHATEVER issuer the operator trusts,
never a Proxenos-hardcoded one** — the property that makes a
self-hosted multi-tenant relay (own issuer, own entitlement service, no
Proxenos involvement) the sovereign twin of the managed tier; the field's
docs must carry the corresponding footgun in one line: *pinning the
Proxenos issuer key makes your box free infrastructure for every paying
Proxenos mesh — pin your own.* `slots.rs` — `MeshSlot { root_pub_sec1, shared
AuthorizedSet, installed, per-slot coord state, entitlement_expiry
ratchet, created_at }` + `SlotRegistry` keyed by `root_pub_hash` (the
recorded pre-5.4 map, returned); `access.rs` — the entitlement path in
`on_connect` (token → offline verify → get-or-create slot, THE
registration → ratchet → membership → warming → typed deny), live-record
slot attribution, the entitlement sweep (sibling of the revocation sweep,
same tick: disconnect slots past horizon + slack) + sweep-on-fill for
warming admits + slot prune (no live conns AND horizon + 7 d past); the
boot-seeded slot: the config pair pre-creates + pre-fills that root's
slot at startup (SIGHUP re-read preserved; never warms) — voucher-gated
like every slot, NO exempt branch in `on_connect`;
the coordinator serving half resolves slots per-session (the
fetch-first `authority_key_sec1` claim routes the subsequent Publish —
zero coord wire changes; Publish-before-Fetch refused); the
`AdmissionHook` membership check generalizes behind a small
`MembershipView` seam ("member of any slot ∪ any-endpoint-while-a-slot-
warms" in hosted mode) — the ONE recast, named in ADR 0028 decision 7.
New JSONL kinds: `entitlement_deny`, `entitlement_disconnect`,
`slot_created`, `slot_filled`, `warming_expired`, `slot_pruned`. The deny
grammar doc-commented parsing-stable. *Test matrix:* the admission unit
matrix (voucher × membership 2×2; warming lifecycle incl. sweep-on-fill
and lapse; ratchet monotonicity; slack sweep; the boot-seeded slot —
pre-filled, never warms, and **the no-exempt arm: a voucher-less connect
from a boot-seeded member DENIES typed**; poisoned-lock fail-closed); slot isolation (mesh-A's snapshot never installs into slot
B; per-slot install-iff-greater; cross-slot fetch/directory scoping); the
two-mesh integration arms over one hosted agora (tokens presented via
iroh-relay's client auth API); the config parse matrix; **the
byte-identical arm: the ENTIRE pre-existing agora test corpus runs
unchanged with entitlement absent.** *Milestone non-goals:* seat
plumbing; any grace/throttle machinery (tripwire). *Exit:* a local twin
admits two vouchered meshes with correct isolation; the entitlement-
absent proof; ZDR deny-step still green (no store/audit edge grew).

**byzantion/10.3 — the `ee/` bring-up + the service core (no rail).**
*What lands where:* `ee/Cargo.toml` (its own workspace, own committed
lock) + `ee/deny.toml` (root allow-list + `LicenseRef-Proxenos-
Commercial`); `ee/crates/proxenos-entitlementd/` — axum service skeleton
(`/healthz`; `POST /v1/voucher` — body carries the FULL SEC1 root key,
never the bare hash: sha256 match → active subscription → mint via the
10.1 path; hash-preimage mismatch and inactive-subscription refusals),
`SubscriptionRepo` trait + SQLite impl + the rail-agnostic
`subscriptions` migration (the `ee/` workspace's own store — the root
migration count is untouched) with BOTH rail discriminants from birth
(`app_store` | `comp`) + the on-box `comp add <root_pub_hash>
--until <date|never> | list | remove` CLI (writes the store directly —
NO admin HTTP endpoint), `VoucherSigner` trait + the software
P-256 signer (key file 0600, zeroized), config + env-provided secrets;
`LicenseRef-Proxenos-Commercial` SPDX headers on every `ee/` source; the
root `deny.toml` gains the LicenseRef allow entry (commented: `ee/`
workspace's); CI — the new `ee` job (fmt/clippy/test/`cargo deny`,
`--manifest-path ee/Cargo.toml`, ubuntu-only) + the license job's new
POSITIVE check (every `ee/**.rs` carries the commercial header); the
`ee/README.md` update. *Resolved shapes:* Cargo `license =
"LicenseRef-Proxenos-Commercial"` preferred; `license-file` fallback if
cargo validation balks (mechanical, resolve at build). *Test matrix:*
repo unit tests; the cross-workspace round-trip (seeded active row →
minted token → the 10.1 verifier accepts); refusal arms; the comp arms
(a comp row mints an ordinary `tier=paid` voucher, byte-indistinguishable
from a paid rail's; a dated comp stops minting past `current_period_end`;
the CLI round-trip). *Milestone
non-goals:* any rail; any activation gate (0039 stays Open, per the
ledger); Docker (10.4). *Exit:* the root gate green with `ee/` untouched
AND with `ee/` deleted (the one-way edge proven); the `ee` job green; a
seeded subscription yields a verifying voucher; a comp'd root mints one
byte-indistinguishable from it.

**byzantion/10.4 — the App Store rail + Root's purchase pane + the
deployable.** *What lands where:* entitlementd — `POST /v1/subscribe`
(StoreKit 2 `jwsRepresentation` + `root_pub_sec1`: verify the x5c chain
to the pinned Apple Root CA, check bundle id / product id / environment,
bind `originalTransactionId ↔ root_pub_hash`), `POST
/v1/appstore/notifications` (Server Notifications V2, JWS-verified; fold
SUBSCRIBED / DID_RENEW / EXPIRED / DID_CHANGE_RENEWAL_STATUS / REFUND
into the repo), the App Store Server API client for status re-check
(ES256 `.p8`, env-provided), sandbox-environment support (the
`environment` claim recorded per row; a dev mode pins the exported
local-StoreKit test certificate for hermetic fixtures); the Dockerfile +
compose example (self-hostable, Amendment 03); the issuer-key generation
ceremony runbook + the relay pinning format. `ios/` — Proxenos Root's
subscription pane: StoreKit 2, ONE subscription group (monthly $2.99 +
yearly $29.99, 14-day introductory offer), purchase → POST
`/v1/subscribe` with the locally-computed root key; **the bounded-egress
exception implemented and asserted** (the pane adds exactly two origins;
signing/ceremony code paths untouched — the diff proves it). *Test
matrix:* JWS verification vectors (recorded sandbox artifacts as
committed fixtures + the local test-chain dev mode); notification
event-fold table tests; the scripted sandbox rehearsal (purchase →
notification → active row → voucher; cancel → refusal at next mint).
*Milestone non-goals:* Stripe; App Review; go-live. *Exit:* the rail
lands complete and hermetically proven; the ASC runbook is written. The
device leg (a real sandbox purchase reaching an active row and a minted
voucher; cancellation stopping the mint) is **DESCOPED to 10.5b as its
hard gate** — see the close text.

> **CLOSED** (commits `8f84701`, `361d4ab`, `8a79c19`, `05b046d`,
> `6e78ccc`, `6caea8e`, + this one). Version stays `0.21.0` (milestone,
> not phase close); audit kinds stay **51**; no root-workspace dep, IPC
> tag, grant, proto, or root migration.
>
> **What landed.** The fifth root-signed label family
> (`proxenos-subscribe-bind-v1\0`) with golden vectors in the AGPL trunk,
> the verify half staying in `ee/`. The complete H6 Apple JWS predicate —
> pinned root AND intermediate, the App-Store-server OID, `alg` compared
> never dispatched on, `jwk`/`jku`/`x5u` refused, validity checked against
> the artifact's own `signedDate` — driven by an Apple-SHAPED chain minted
> in-process (P-384 CAs signing a P-256 leaf, because a single-curve
> fixture would pass a verifier that is wrong about Apple). `/v1/subscribe`
> behind four ordered gates (live nonce → proof-of-possession → the JWS
> predicate → deployment policy), the H5(a) bind rules with rebind history
> retained, and ee migration `0002`. The notification fold as a PURE
> decision table, `/v1/appstore/notifications` verifying the envelope and
> the nested transaction as two independent JWS, and the App Store Server
> API client as CLI subcommands. The deployable — digest-pinned image,
> compose, and three runbooks. Root's subscription pane behind the
> bounded-egress assertion.
>
> **AS-BUILT recasts.** (1) The `.p8` is a permission-checked FILE path
> rather than raw env-provided material — it reuses the issuer key's
> custody rule (`signer::read_private_file`, mode 0600 refused not warned),
> since both are secrets whose leak compromises billing. (2) Environment
> enforcement is strict-equality RUNTIME config while only the local
> StoreKit chain is compile-gated: H6's "mutually exclusive" is about the
> dev cert (a `storekit-dev` build compiles no Apple anchor at all), and
> Production-vs-Sandbox are both Apple-signed over the same chain, which is
> what lets one binary serve the rehearsal and production. (3) The
> committed sandbox JWS fixtures move to 10.5b with the rehearsal that
> records them; the in-process chain carries the matrix meanwhile. (4) The
> subscribe-bind message is assembled in native Swift, a bounded exception
> to byzantion/1.5's FFI-assembly discipline, argued in `invariants.md` and
> pinned by the committed vector — artifact assembly stays FFI-only.
>
> **DESCOPED, honestly (the house rule: named, never masked).** No Apple
> Developer Program membership, app record, or agreement exists, and the
> rehearsal additionally needs a publicly-reachable HTTPS deployment (Apple
> will not deliver Server Notifications to plain HTTP; iOS ATS will not let
> Root call one) — infrastructure this phase only schedules at 10.6. So the
> device leg did not run. **The rail is NOT proven against Apple.** What is
> proven is that the predicate, the bind rules, and the fold are correct
> against an Apple-shaped chain, that the service deploys and mints from a
> container, and that the phone's proof bytes match the Rust vector. The
> hermetic dev-chain proof must not be read as the Apple-signed one. The
> device leg becomes **10.5b**, its own milestone and hard gate.
>
> *Later (2026-12-22, PR #1011, owed release-readiness/t13/196): "the bind
> rules, and the fold are correct" no longer holds as written. A row kept one
> signing time for words on all of its purchases, so a refunded subscription's
> row could become active again. A row now holds the newest word on its latest
> purchase: a word is compared first by the end of the purchase it names, then
> by the time Apple signed it. So a late renewal of a later period switches a
> row on, and an expiry or a refund of a later period counts although it was
> signed before the row's last word. A copy of an earlier purchase changes
> nothing; from another mesh it is refused with the existing 409
> `rebind_stale_artifact`. The order was changed under rr-entitlement-refund-1
> and rr-op-answers-1221-5, the refusal under rr-entitlement-earlier-copy-1.
> Pins: `the_order_of_arrival_does_not_decide_who_is_entitled`,
> `a_late_renewal_revives_a_row_only_for_a_later_period`,
> `an_older_event_counts_only_for_a_later_period` and
> `an_earlier_periods_copy_never_moves_a_row_to_another_mesh`; their runs are in
> t13/196.*
>
> **Evidence.** `ee` gate green in BOTH build shapes — fmt, clippy
> `-D warnings`, tests (83 default / 82 under `--features storekit-dev`,
> the difference being the production-anchor test the dev build does not
> compile), and `cargo deny check licenses`; the root gate green and still green
> with `ee/` deleted; a real container refusing a 0444 key with the exact
> message the runbook quotes, then serving and minting a voucher carrying
> the expected issuer selector; `BUILD SUCCEEDED` / `TEST SUCCEEDED` on
> iPhone 17 simulator with both vector-parity arms passing; the
> bounded-egress script passing all three assertions with an empty
> `.xcodeproj` diff.

> **RENAMED at byzantion/10.5.0.** What was one 10.5 milestone is now
> **10.5a** (the hermetic implementation, closeable on its own acceptance) and
> **10.5b** (the App Store device proof, the hard gate below). The split exists
> so "10.5 does not close until the device leg runs" stays literally true
> without blocking hermetic work behind an external dependency — the previous
> single entry had to claim both "10.5 does not close" and "the implementation
> is done", which cannot both be recorded against one milestone. 10.5b stays
> **Open** until the device leg is recorded; no capstone arm may stand in for
> it. Also landed at 10.5.0: the two contract resolutions below (the bootstrap
> dormancy clause and the reconnect plan of record).

**byzantion/10.5a — the seat + the desktop app.** *What lands where:*
`crates/proxenos-daemon/src/config.rs` — `[mesh.entitlement] { url
(default `https://entitlement.proxenos.systems`), managed_suffixes
(default `["relay.proxenos.systems"]`), refresh_secs (default 86400) }`
on `MeshFileConfig` (file-only); the daemon's `voucher_refresh_task`
(daily; the failure posture split — transport failure retries hourly, a
TYPED refusal backs off to the daily cadence, quiet; **gated on a
managed-suffix relay in the effective ceiling, OR — while
`bootstrap_active` — one in config `relay_urls`** (see the dormancy
resolution below) — otherwise fully dormant, zero HTTP; POSTs the root
key; atomic temp+rename cache write to `<state_dir>/mesh/voucher.b64`);
`crates/proxenos-mesh` — `bind_endpoint`/`relay_mode` grow the optional
relay-auth (per-URL `RelayConfig::with_auth_token` on suffix-matched URLs
only), `IrohTransport::insert_relay` carries the token, the supervisor
core gains `set_relay_auth` (on change: enqueue the Remove+Insert cycle
for live managed relays through the ordered `RelayOp` executor — **the
ratchet feed, correctness-relevant**; see the reconnect resolution below),
the RAM-only per-relay `RelayHealth` (fed by the cached voucher
— decoded WITHOUT verification, display-only, the seat pins no issuer key
— and an `on_tick` sample of `home_relay_status()` classified by the
`entitlement:`/`unauthorized:` prefixes); `proto/ipc.proto` — the
four-field proto3 tail-append on the per-relay message of the tag-98
reply; `app/src-tauri/src/fleet.rs` + regenerated bindings; the Fleet
pane — relay tier badge, the gated banner rendering `gate_reason`, and
the honest copy (in substance: *"Proxenos relays serve subscribed meshes.
Subscribe on your phone, use your own relay, or run LAN-only."*).
*Test matrix:* deterministic supervisor-core tests (suffix-scoped attach;
the cycle ordering exactly Remove-then-Insert per managed URL; **the
named ratchet-cycle test**; health fold from injected reasons); the
daemon config matrix (absent table = all defaults = dormant) + the
backoff split (typed refusal ⇒ daily quiet; unreachable ⇒ hourly); cache
round-trip; proto old-writer decode; `svelte-check` + the Bun-runner
reason-matrix tests + bindings drift.
*Milestone non-goals:* any new root-workspace dep (none needed — the
Subscribe affordance is copy + the phone, not a browser open).
*Exit:* the local-twin e2e — a fixture-vouchered seat relays through a
gated local agora; a voucherless seat renders the typed `entitlement:`
reason in the Fleet pane.

> **CLOSED** (verification commits `8f27a37`, `ab7f478`, `1f62ca4`,
> `6165b21`, + the two closing this record). Version stays `0.21.0`
> (milestone, not phase close); audit kinds stay **51**; no new IPC tag,
> grant, or root migration; the phase's wire footprint is now exactly TWO
> append-only elements on the tag-98 body (the four-field effective tail +
> the `bootstrap` list at field 7 — see the decision-6 as-built rider).
>
> **What verification found and shipped.** The local twin
> (`crates/proxenos-agora/tests/coord/local_twin.rs` — the first test in
> the tree to spawn an iroh-relay server) caught, on its first run, that
> the seat flattened every relay refusal to its outermost error frame:
> `classify_deny` never saw the typed grammar and the subscribe banner was
> structurally unreachable (fixed: alternate rendering in
> `home_relay_status`). It then measured that iroh resolves a relay's
> `auth_token` once, at actor creation — the ratchet cycle and relay-side
> disconnects are both no-ops for a LIVE actor (two standing tripwire arms
> assert this and fail loudly when iroh changes it) — which made the
> gated-and-differing endpoint REBIND the shipped cure (see the
> resolution-2 as-built note). The pane half then found `mesh_status`
> rendered relay rows only from the installed ceiling, so the
> activation-moment seat (epoch 0) could never see the banner — cured by
> the bootstrap relay list (the resolution-2 sibling note;
> operator-ratified against a fold on correct-by-construction grounds).
>
> **The exit, recorded** (`results/M10.5a.jsonl`, PASS on both arms;
> transcripts + the Fleet-pane screenshot beside it; stand-up scripts in
> `tools/m105a/`): a seat that started VOUCHERLESS activated live against
> a hermetic-local entitlementd — fetched, was admitted on its first relay
> connect through the gated agora (one `allow`, zero denies), and reported
> `tier=1` on its own tag-98 — while the voucherless seat's pane rendered
> the subscribe banner and the `not subscribed` bootstrap row, the raw
> typed reason riding tooltip-only per H8. Both activation mechanisms hold
> live evidence: the map-cycle path here (the fetch beat actor creation),
> the rebind path in `voucher_refresh_rebinds_and_admits_live`. The
> Bun-runner test recast recorded at `161796d` stands; the wire→pane
> chain closes with links 1–2 live and link 3 deterministic + this
> observation.
>
> *2026-12-27 (`owed/release-readiness/t14/06`):* the banner and the label "not
> subscribed" that this exit records have new words since; the label reads "no
> access". The record stays as it is.

> **CONTRACT RESOLUTION 1 — the dormancy gate carries a bootstrap clause
> (10.5.0).** The gate as first written ("a managed-suffix relay in the
> effective ceiling") leaves a bootstrap seat dormant forever: at installed
> epoch 0 the ceiling is inactive and `effective` is empty, because the seat
> binds from config `relay_urls` until its first snapshot installs. The gate is
> therefore *"…OR, while `bootstrap_active`, a managed-suffix relay in config
> `relay_urls`"*. Recorded here rather than as an as-built note in a commit
> body, because it widens a normative sentence. Contract 8 is unaffected: a
> LAN-only or pure-BYO seat still names no managed relay in either place and
> still makes zero entitlement HTTP calls.

> **CONTRACT RESOLUTION 2 — Remove-then-Insert is the plan of record (10.5.0).**
> The milestone text previously said the Remove half "drops iff" a probe shows
> `insert_relay` replacement alone re-dials, while the risk register called
> Remove+Insert the plan of record — two normative readings of the same
> mechanism. Resolved in favour of the risk register: **the cycle is always
> Remove-then-Insert per managed URL**, and the build-time probe is
> INFORMATIONAL, its answer recorded in a code comment. Dropping the Remove
> half would be a separate, deliberate change with its own test, not a silent
> consequence of a probe result — the cycle is what feeds the slot horizon, and
> a regression there is swept-connection-shaped, not error-shaped.

> **AS-BUILT (10.5a verification) — the cycle cannot reach a LIVE relay
> actor; the endpoint rebind is the missing half.** The local twin measured
> what resolution 2 left informational, and the answer is sharper than the
> question: iroh resolves a relay's `auth_token` ONCE, at `ActiveRelayActor`
> creation — neither the Remove-then-Insert cycle nor a relay-side disconnect
> ever re-reads it, and a denied home-relay actor never exits (standing
> tripwires: the agora twin's
> `a_live_relay_auth_swap_never_re_authenticates` and its disconnect
> sibling). Without more, a first activation stalls until a daemon restart —
> and any seat whose uptime exceeds the voucher validity re-presents its
> expired birth token on the next reconnect, same stall. The as-built cure is
> seat-side: `IrohTransport::rebind` swaps the inner endpoint beneath the
> shared handle (identity, ALPNs, admission hook, and discovery posture
> preserved; ONLY the relay posture changes; in-flight accepts follow the
> successor by generation), and the supervisor enqueues one rebind — through
> the same ordered relay-op executor, so an install can never interleave —
> iff a managed relay is GATED and the stored credential differs from the one
> the endpoint was bound with, rate-limited to the H7 cadence. A healthy
> daily refresh never rebinds (nothing is refusing the seat; dropping live
> connections for an unrequested credential would be pure damage). Proven
> live, no restart: `local_twin::voucher_refresh_rebinds_and_admits_live`
> (deny → H7 nudge → fresh voucher → rebind → admitted). The cycle stands as
> written — it feeds relay actors created later and, via every fresh
> admission, the slot horizon.

> **AS-BUILT (10.5a verification) — the bootstrap relay list: the banner
> could not reach the activation moment.** Verification's pane half found
> that `mesh_status()` rendered relay rows ONLY from the installed ceiling —
> so an epoch-0 seat, denied `entitlement: missing voucher` by the managed
> relay it is homed on, showed an EMPTY relay list and the subscribe banner
> could never render. That seat is contract resolution 3's primary audience:
> the fresh install whose operator has not yet subscribed. The fix is a
> SEPARATE append-only message, `MeshRelayBootstrapProto` (url + the four
> health fields, deliberately NO name — a bootstrap relay has no ceremony
> name) at `MeshRelaysProto.bootstrap = 7`, populated iff the ceiling is
> inactive, from the seat's live relay-map posture. Deliberately NOT a fold
> into `effective` (the operator weighed and rejected that on
> correct-by-construction grounds): every effective row stays signed-derived
> structurally, no consumer ever needs a flag to know a row's provenance,
> and version skew cannot mislabel (an old app renders nothing at bootstrap
> rather than config rows dressed as ceremony rows). `bootstrap_active`
> stays — a LAN-only bootstrap seat is `active` with an EMPTY list. The pane
> unions both lists into the banner filter and renders bootstrap rows as
> their own labeled table. Tests:
> `bootstrap_relays_reach_the_wire_as_their_own_list` (deterministic),
> `local_twin::bootstrap_gate_reaches_the_wire_live` (the typed gate read
> out of the REAL tag-98 body — link 2 of the wire→pane chain, now live),
> `a_bootstrap_row_classifies_like_an_effective_row` (the pane classifier).

> **HARD GATE, inherited from 10.4 (the house honest-descope rule) — now
> byzantion/10.5b.** It does not close until the **App Store device leg** runs
> and is recorded:
> the ASC prerequisites executed per the runbook in
> `ee/crates/proxenos-entitlementd/README.md` (throwaway bundle id + ASC app
> name, scratch SE root, Paid Applications agreement ACTIVE,
> `request-test-notification` BEFORE any purchase), a publicly-reachable
> HTTPS sandbox deployment, then: purchase → notification → active row →
> minted voucher, and cancel → `EXPIRED` (≈5 min under accelerated sandbox
> renewals) → the next mint refused. The recorded sandbox JWS artifacts land
> as committed fixtures under
> `ee/crates/proxenos-entitlementd/tests/fixtures/appstore/` with that run.
> Deferring it again requires the same explicit naming — it may not quietly
> become 10.6's problem, and no capstone arm may stand in for it.

> **DISCHARGED — byzantion/10.5b CLOSED** (2026-08-05/06; commits `c7647eb`
> [the capture surface] + `11c8c34` [fixtures + arms] + this record's commit;
> `results/M10.5b.jsonl` **PASS on all eight arms, zero deferrals**;
> transcripts beside it). Version stays `0.21.0` (milestone, not phase
> close); kinds stay **51**; no IPC tag, grant, proto, root migration, or
> dependency; the deployed service/image/proxy/fsn1/issuer byte-untouched
> (the 10.5.1 pin held to the end). Per-item, against the clause above:
>
> - **ASC prerequisites per the runbook** — executed: agreement ACTIVE
>   (bank + W-9 Active, screenshots 2026-08-05), the sandbox
>   Server-Notifications URL set (production empty),
>   `test-notification` run BEFORE any purchase — the first-ever outbound
>   App Store Server API call, and the live proof that the byte-pinned
>   G3+G6 anchors match Apple's REAL chain while nothing depended on it
>   (`SUCCESS` + `delivered and verified`). The DSA trader declaration
>   stays outstanding — a named pre-go-live item, not a sandbox gate.
> - **Purchase → notification → active row → minted voucher** — recorded:
>   scratch root FIRST (P7's ordering), SUBSCRIBED beat the bind and folded
>   `ignored/unknown_transaction` (the rail-never-creates invariant doing
>   its job, live), the bind `created` the row for exactly the QR-exported
>   scratch root hash, the mint answered 200 + a token embedding that root.
>   P6 observed live: the Sandbox row redeems because the deployment's
>   redemption policy is Sandbox. Pinned by
>   `the_recorded_lifecycle_replays_through_the_fold` +
>   `the_captured_artifacts_belong_to_the_rehearsal_app` over the real
>   bytes.
> - **Cancel → `EXPIRED` → the next mint refused** — recorded: a real
>   renewal was deliberately waited for (`DID_RENEW`, trial→paid), the
>   cancel folded `touched` (cancelling is not expiring), `EXPIRED/VOLUNTARY`
>   folded `deactivated`, the next mint answered 403
>   `subscription_inactive`. Same two arms pin it; the fold's per-type
>   outcomes are asserted over Apple's artifacts, not synthetic ones.
> - **The committed fixtures** — 7 real Apple-signed sandbox JWS + a
>   provenance README under `ee/crates/proxenos-entitlementd/tests/fixtures/
>   appstore/`, captured POST-HOC via the App Store Server API from a local
>   binary (the pin discipline forbade instrumenting the deployed service;
>   the client's call list grew three→FOUR, consciously). Consumed by six
>   default-build arms, headline
>   `every_committed_fixture_verifies_against_apples_production_anchors`.
>   **The instrument is proven to discriminate three ways:** a tampered
>   payload byte fails `bad_signature`; a real fixture is refused by the
>   hermetic chain's anchors (`unpinned_root`); and the lifecycle arm
>   hard-failed mid-session while `DID_RENEW` was still behind Apple's
>   history-index lag, passing only once captured.
>
> **AS-BUILT recasts.** (1) Fixture capture is a fourth App Store Server
> API call (`POST /inApps/v1/notifications/history`) + `--dump-dir` on the
> CLI, run locally — not a service flag and not a proxy tee, both rejected
> for touching pinned deployed state. (2) The TEST notification proved to
> appear in notification history (Apple's docs are silent) AND documents
> `data` PRESENT-but-transactionless — the hermetic model had assumed
> `data` absent; behavior was already correct, the shape is now
> evidence-pinned. (3) The scratch SE root cost zero code: the rehearsal
> bundle id's keychain access group partitions by construction. (4) The
> planned client/CLI commit split collapsed into one commit (both halves
> touch `main.rs`; one logical unit). (5) Sandbox ops numbers for the
> capstone: history lags delivery ~5–10 min, sandbox retention 30 days,
> the intro trial compresses proportionally (14 days ≈ 4.5 min at
> "monthly = 5 minutes").

> **RENAMED at byzantion/10.6a.** What was one 10.6 milestone is now
> **10.6a** (the production entitlement service + the vouchered fleet:
> the issuer ceremony, the deploy at `entitlement.proxenos.systems`, the
> house comp row, the fleet roll, per-seat voucher verification —
> closeable on its own recorded acceptance) and **10.6b** (the fsn1 flip
> + the recorded capstone + the close). The split exists so the deploy
> half can close on verified fleet vouchers without claiming the flip,
> and so 10.5b's hard gate gains its prerequisite (a publicly-reachable
> HTTPS deployment) without the flip riding along. "10.6" unqualified
> continues to name the pair; `results/M10.6.jsonl` stays the single
> capstone record, written at 10.6b; the 10.6a exit records to
> `results/M10.6a.jsonl`. `colocated_coordinator_survives_the_flip` (H2)
> stays 10.6b's opening arm, run live BEFORE the flip.

**byzantion/10.5.1 — the post-audit fleet refresh (gate; no new code).**
*Why this exists:* the pre-close audit rewrote the surfaces the two remaining
milestones take their evidence from, and **every deployed artifact in the
fleet predates it**. `entitlement.proxenos.systems` was deployed at 10.6a from
`7b258ce`; since then `store.rs` (+470), `subscribe.rs` (+317),
`appstore/fold.rs` (+256) and `routes.rs` (+86) changed — `9525d30` (P6)
alters `/v1/subscribe` behaviour that 10.5b's rehearsal exercises *directly*.
fsn1 has never run an entitlement-capable `proxenos-agora` at all: it predates
10.2, and `config.rs`'s `deny_unknown_fields` means the flip cannot even parse
`[relay.entitlement]` without a new binary. mac-dev, odin-dev and Mjolnir were
verified on `7b258ce`, before `entitlement.rs` (+443), `supervisor.rs` (+291)
and `coord_server.rs` (+462) changed — and the capstone arms read exactly
those behaviours. **Recorded evidence taken against a stale host proves the
wrong build**, so this gate precedes both 10.5b and 10.6b.

*Scope:* a rollout and a hardware test pass, not a code change. The code is
already verified — 22 local lanes green at `0c6ba56` (the default gate, the
eleven mesh-feature lanes the default gate does not reach, the `ee/`
workspace, the ZDR guard, and the app lane). This milestone moves that code
onto the machines and proves each one runs it.

*Exit (each host records its build sha):*
1. `entitlementd` redeployed to post-audit HEAD on the deploy box; `/healthz`,
   the startup `app store rail enabled environment=Sandbox` line,
   `trust_forwarded_for=true`, the loopback+public mint controls and the
   `404 unknown_root` negative all re-verified.
2. fsn1 running a post-audit `proxenos-agora` binary — **installed, not
   flipped.** The flip stays 10.6b. New binary first, config second.
3. mac-dev, odin-dev and Mjolnir re-rolled to post-audit `proxd` and
   re-verified as seats.
4. frigg probed → rolled → voucher-verified — discharging the 10.6a deferral
   (`results/M10.6a.jsonl` arm `seat_frigg_vouchered`) rather than re-naming
   it. **Back online 2026-08-05** with an operator-applied BIOS change
   targeting the periodic processor hang; `frigg-1` is registered and online
   and `LINUX_RUNNER=frigg-ci` was already set, so the `linux` CI job — the
   only job that executes the mesh-feature lanes, and which cancelled while
   the box was down — routes to it again with no config change. The BIOS fix
   is a NEW arm and unvalidated (`future/0009`): the prior livelocks took
   roughly an hour of uptime to appear, so a green gate run is a data point,
   not a discharge. If the box regresses, the fallback is unchanged — re-name
   the deferral with the explicitness the house rule requires (`:1044`) and
   unset `LINUX_RUNNER` so the mesh lanes run hosted.
5. Proxenos Root rebuilt from post-audit `ios/` and
   `ios/tools/assert-bounded-egress.sh` re-run against **that build** —
   criterion 8's evidence must sit on the artifact the device leg uses. (The
   script passes 4/4 on the post-audit *tree* as of 2026-08-04, including the
   self-test `80db582` added; the build-artifact half is what remains.)
6. The hardware test pass across the refreshed fleet — this is the natural
   moment for it, and with frigg back it runs the REAL Linux gate rather than
   the hosted lane (on a non-Linux host the privileged sandbox tests cfg-out
   and false-pass; `tools/fleet/README.md`). It doubles as the first sustained
   load on frigg since the BIOS change, so record uptime alongside the result.

*Recorded to `results/M10.5.1.jsonl`* — every other recorded exit in this
phase produced one, and `results/M10.6.jsonl` stays reserved for the capstone.

> **CLOSED** (2026-08-05; `results/M10.5.1.jsonl` **PASS on all eight
> criteria, zero deferrals**; transcripts beside it). The pin: `728de4a` —
> CI fully green at that sha, the `linux` job's return to `frigg-1` being
> the run's own first BIOS-arm evidence. Per-exit:
> 1. entitlementd redeployed — image `m1051-728de4a` (ID recorded in the
>    jsonl), the five-item verify list green on both the loopback and
>    public paths; issuer/`.p8` custody untouched (`keygen` never re-run);
>    rollback staged and unused (the `m106a` image + compose backup,
>    DB-safe — zero ee migrations in `7b258ce..728de4a`).
> 2. fsn1 installed-not-flipped — the pinned agora (odin-built,
>    `--features mesh`) under the byte-untouched config + epoch-17 boot
>    file; `members=8 epoch=17 policy=Production` at startup, access
>    control on from first accept, all three live seats redialed in
>    ~400 ms; no `[relay.entitlement]` activity; the pre-m1051 binary
>    preserved on-box as the exact rollback.
> 3. mac-dev + odin-dev rolled → verified → PROMOTED at clean `728de4a`
>    (as-built rider: selfhost's `git_stamp` counts *untracked* files, so
>    the repo-root working docs were parked for the re-roll); Mjolnir
>    window-verified and returned to stopped — two recorded Windows
>    as-builts held exactly: `Start-Process` proxd dies with its key-ssh
>    parent (the schtasks `/IT` vehicle is the survivor), and the backend
>    doctor's DPAPI probe fails in a key-ssh logon (the byzantion/7.2
>    matrix; the zero-credential window ran the documented skip). Every
>    seat re-fetched `tier=1 gated=false` through the NEW service and the
>    NEW relay binary — the P20/P21 classifier surface exercised live.
> 4. frigg probed → rolled (tmux; git-bundle fast-forward; the one
>    missing env on BOTH Linux boxes was brew's `dbus-1.pc` for
>    `libdbus-sys`) → FIRST-EVER voucher → promoted:
>    `seat_frigg_vouchered` DISCHARGED. Uptime recorded at every step;
>    the BIOS arm stays an unvalidated hypothesis — the data points and
>    the 7-day soak criterion are recorded in `future/0009`.
> 5. Root rebuilt at the pin and installed OVER on the device (SE-root
>    continuity preserved); `assert-bounded-egress.sh` 4/4 at the same
>    checkout, self-test included — criterion 8's evidence now sits on a
>    built artifact, and the 10.5b rehearsal build repeats the run.
> 6. The hardware pass = the green CI matrix at the pin: the REAL Linux
>    gate + the mesh-feature lanes + the FC live tier on `frigg-1` at
>    ~1.5 h uptime, with the macos job's three `--features desktop` steps
>    covering the local gate's known blind spot.
>
> Version stays `0.21.0` (milestone, not close); kinds stay **51**; zero
> code, wire, or migration changes — ops + docs by construction. 10.5b
> and 10.6b now proceed against machines that match the code.

**byzantion/10.6a — the production entitlement service + the vouchered
fleet.** *What lands where:* the LOAD-BEARING deploy order, flip excluded:
the production issuer ceremony (key minted per the 10.4 runbook ON the
deploy box, no backup by design — pre-pin loss is a five-minute re-key,
and nothing pins the key until 10.6b) → entitlementd deployed behind
public HTTPS (the hosting call RESOLVED at planning, operator-ratified: a
separate small instance — Hetzner cx23, fsn1 — at
`entitlement.proxenos.systems`, keeping the issuer key off the relay box;
Caddy-terminated TLS with a grey-cloud DNS record, so voucher bearer
tokens never transit a third-party terminator; the SANDBOX App-Store rail
configured from deploy so 10.5b needs zero redeploy — `serve` never dials
Apple) → `comp add` the house root (open-ended), ordered BEFORE the DNS
record exists (any 404 reads as the TYPED `unknown_root` refusal and a
quiet daily backoff — pre-DNS comp-add makes that race structurally
impossible) → the fleet's seats rolled to ≥10.5a binaries → VERIFY the
seats hold fetched vouchers (`voucher.b64` + the tag-98 effective row
`tier=1`, `gated=false` pre-flip; named deferrals recorded,
deferred-never-masks-pass). Explicitly NOT here: the fsn1 flip (fsn1 is
not touched at all this milestone) and ANY Apple/ASC call — the deploy
UNBLOCKS Runbook 3 steps 6–7, which open 10.5b, operator-driven. *Exit:*
`results/M10.6a.jsonl` PASS runtime-computed — the split recorded, the
issuer ceremony recorded (public values only), `healthz` over valid
public TLS, the house comp row live, mint controls (loopback + public
positive, fixture-root negative typed), per-seat voucher verification,
fsn1 untouched.

> **CLOSED** (2026-07-31/08-01; split commit `6c69806`, execution merge
> `7b258ce` — origin/main folded in, zero conflicts, full gates + mesh
> lanes green on both hosts; this record's commit closes it). Version
> stays `0.21.0` (milestone, not phase close); audit kinds stay **51**;
> no new IPC tag, grant, proto field, or migration — the milestone is
> ops + docs by construction.
>
> **The exit, recorded** (`results/M10.6a.jsonl`, PASS on all nine
> evaluated arms + ONE named deferral; transcripts beside it —
> deploy/controls/three seat-status captures): the production
> entitlement service is LIVE at `https://entitlement.proxenos.systems`
> — `proxenos-entitlement-1` (Hetzner cx23, fsn1), Caddy + Let's
> Encrypt on a grey-cloud record, the SANDBOX App-Store rail mounted
> from deploy (`serve` never dials Apple), issuer
> `b5e587ff4a25ec65` minted on-box (seed 0600 uid-10001, no backup by
> design), the house root comp'd open-ended BEFORE the DNS record
> existed (the typed-404 quiet-backoff race structurally closed).
> mac-dev, odin-dev, and Mjolnir hold fetched vouchers on PURE seat
> defaults — zero config edits, zero fsn1 changes: standing up DNS +
> service flipped the fleet from hourly transport-retry to live fetch,
> and the fleet's daily fetch is the production pipeline canary from
> this point on.
>
> **DESCOPED, honestly (the house rule: named, never masked).** frigg
> was NOT rolled: the box is down (operator-reported at plan approval;
> unresolved livelock history) and was not even ssh'd. Its probe → roll
> (onto the merged branch — plain pre-merge phase-10 would fail its
> whole `list_backends` on the kind-5 rows) → voucher verification is a
> named **10.6b PRE-FLIP gate**: a post-flip fsn1 denies a voucherless
> frigg at reconnect, so the flip may not run until frigg verifies (or
> its absence is re-named at 10.6b with the same explicitness).
>
> **10.5b is UNBLOCKED.** Runbook 3 steps 6–7 (the ASC sandbox
> Server-Notifications URL — public HTTPS now exists — then
> `request-test-notification` before any purchase) are actionable,
> operator-driven Apple calls. Zero Apple/ASC calls were made in
> 10.6a; the `.p8`'s move to its durable home + the box is a
> credential move, not a call.
>
> **AS-BUILT riders** (full chains in
> `transcripts/M10.6a-deploy.log`): trixie's Docker needs
> `docker-buildx` (the Dockerfile's cache mounts require BuildKit) AND
> `docker-cli` (split out of `docker.io`); the issuer key lands
> `0600 uid 10001` by construction when `keygen` runs in-container
> through the bind mount (group renders as the image's internal gid —
> mode 600 nullifies it); the seat-roll failure class of the day was
> environment, not code — the empty-guest-image hatch fires when a
> selfhost rebuild runs without `PROXENOS_PREBUILT_*` set (macOS twin
> of the recorded Linux `SELFHOST_BASE_IMAGE` rule; the daemon then
> hangs at the boot-time guest-image step, and the isolated smoke does
> NOT catch it — the auto-rollback did, twice), and odin's backend
> doctor surfaced a rotted Secret-Service D-Bus context at restart
> (the frigg-recipe `PROXENOS_SKIP_BACKEND_DOCTOR=1` drop-in now
> stands on odin too); on Windows, proxd selects its state dir by the
> `--state-dir` FLAG (the selfhost ExecStart idiom), never
> `PROXENOS_STATE_DIR`.

**byzantion/10.6b — the production flip + the recorded capstone
(+ close).** *What lands where:* the flip order: the production issuer
pubkey pinned on fsn1 (production pins ONLY the production issuer) →
`colocated_coordinator_survives_the_flip` (H2) run live → fsn1 flipped to
`[relay.entitlement]` (rollback = config revert, safe by 10.2's
byte-identical guarantee); house-mesh continuity watched across the flip
— the fleet's own daily fetch is the production pipeline canary from this
point on. Then the recorded capstone (arms below) → `results/M10.6.jsonl`;
then the close: version `0.22.0` + CLAUDE.md status snapshot + phase-table
row + versioning PLANNED-marker drop + README phase-10 CLOSED + the staged
invariants text applied as-built. *Exit:* capstone PASS runtime-computed;
the close commit green on all lanes.

> **CLOSED** (2026-08-06/07; the flip 2026-08-06T05:25:34Z, the record + this
> close on 08-07 after the canary tick — the phase's closing commit bumps
> `0.22.0`). `results/M10.6.jsonl` **PASS on all 27 arms, ZERO deferrals**,
> verdict mechanically computed (the jq line is in the record's notes); 40
> transcripts beside it.
>
> **The exit, recorded.** fsn1 enforces entitlement: `[relay.entitlement]`
> `issuer_pubs = ["/etc/proxenos-agora/issuer.pub"]` (issuer
> `b5e587ff4a25ec65`, byte-verified on both boxes; pins read ONCE at startup
> ⇒ the flip verb is `restart`), journal `boot-seeded slot loaded (hosted)
> members=8 epoch=17 policy=Production` — admission = valid `tier=paid`
> voucher AND membership, the singular predicate, live under `Production` +
> the durable M1.5 SE root. The flagship `paid_voucher_admitted` ran on a
> REAL sandbox purchase: scratch SE root `13043389…bdcc`, purchase →
> mint → warming admit → epoch-2 publish → `slot_filled` → membership-bound,
> `gated=false tier=1` — two slots coexisting on production. The house mesh
> rode through on comp-backed vouchers (9 denies, ALL frigg's, cured in 8 s
> unattended by H7 + the A1a rebind; zero house denies since 05:25:41Z), and
> the next-day unattended daily refresh advancing tag-98 `tier_expiry`
> through the production pipeline is the recorded canary
> (`canary_cycle_rides_the_flipped_relay`) — the restart-driven roll
> refreshes were distinguished from the timer tick and NOT counted.
>
> **The one code defect (74e9c47 — and `future/0059` had already filed it).**
> `coordinator::session` self-published its NodeAddr as the session's first
> frame; the hosted router refuses directory ops until a fetch binds the
> slot, and the publish never retried — a hosted coordinator's directory
> stayed permanently EMPTY, derived dialing had no candidates, and the flip
> took fleet presence dark ~45 min. Fixed by moving the publish behind the
> first successful fetch; discrimination proved by splicing the pre-fix
> order back (`the_real_client_publishes_its_node_addr_to_a_hosted_directory`
> fails, `the_real_client_still_publishes_to_a_single_mesh_directory` still
> passes). `future/0059` — filed 2026-08-03 as P31, prescribing exactly this
> fix — is Resolved this phase with its severity corrected upward from live
> evidence. The generalizable lesson is recorded in invariants.md: 10.2
> widened only the SERVER side; seat-side state had no hosted end-to-end
> coverage. Grep `docs/future/` before diagnosing anything.
>
> **Two non-defects, named so they are never "fixed".** (1) frigg's 9
> post-flip denies were real (it bound voucherless) and self-cured in 8 s —
> `relay_auth_bound` is the bind-time token, not the cache file; the
> "permanently stranded" hypothesis was wrong and is retracted. (2) The
> scratch mesh's hour of failed coordinator dials was RIG error: a tenant
> snapshot must name the coordinator as an ordinary member (symmetric
> admission — the seat's own hook must admit agora;
> `two_meshes_fill_isolated_slots_and_cross_slot_is_refused` states it).
> Framed as ADMISSION, NOT CAPABILITY: membership grants transport admission
> only — a2a still needs the byzantion/3.2 envelope, inference the tag-25
> grant.
>
> *2026-11-15 (a pointer, not a change to the close): narrowed by
> `owed/release-readiness/t13/85` and `t13/89` (the sentence above framed as
> admission, not capability).*
>
> **As-built corrections folded at this close.** H2
> (`colocated_coordinator_survives_the_flip`) is a gate-level UNIT test
> (access.rs), not the local-twin arm the staged text assumed — the m105a rig
> was fixed (`08f834e`) to self-dial its own gated relay and now exercises
> the real thing live; invariants.md's H2 text recast accordingly. The
> capstone's deny accounting splits BY ENDPOINT (9 house vs 21 scratch
> bring-up — a bare `grep -c entitlement_deny` conflates a tenant's normal
> startup with a fleet fault). The canary's fsn1-side window is EMPTY by
> design (live QUIC connections are deliberately untouched on refresh; the
> fresh credential presents at the next bind — tag-98 `tier_expiry` is
> signed-derived from the held voucher, and the relay-side ratchet-on-rebind
> is `voucher_refresh_ratchet_takes_effect_on_rebind`). `future/0061` filed:
> a lapsed subscription queues one transaction per missed renewal and each
> costs a Face ID prompt on next launch (11 in one burst) — the
> bind-then-finish ordering is correct and must not change.
>
> **One defect found at the close, named not fixed here.** The automated
> review on PR #168 surfaced a refund-BEFORE-first-bind gap in
> `bind_app_store_transaction`'s `None` arm (it inserts `active`
> unconditionally; every liveness guard lives in the rebind arm, where it
> compares against a prior row — so the audit's P3 fix is structurally
> inapplicable when no row exists). Confirmed link-by-link against the tree,
> and **distinct from every arm this capstone records**: it needs a real
> non-sandbox purchase to be reachable, and the only live rail is Apple's
> SANDBOX environment with no external customers. It is therefore an App Store
> **go-live gate**, recorded in full — chain, two candidate fixes, and the
> failure-posture decision each carries — in
> [`docs/release-engineering-followups.md`](../../release-engineering-followups.md),
> not a phase-10 close blocker. *(2026-12-27: that gate is now the first sale
> of relay access; ADR 0028 decision 21.)* Acceptance criterion 7 stands as
> recorded (the purchase → fold → mint → cancel → 403 sequence was proven live
> twice); this is a different sequence that no arm claimed.
>
> **Consciously skipped, named (operator-agreed at planning).** The live
> expired-voucher sweep on fsn1 (twin-by-design — `expired_voucher_swept` is
> the accelerated twin); the rebind rate-limiter live; a Mjolnir post-flip
> window (admission is not platform-gated); a live rollback rehearsal
> (rollback stays STAGED: remove the `[relay.entitlement]` block + restart,
> backup `/root/agora.toml.pre-m106b`, binary
> `/root/proxenos-agora-pre-m1051`); live H4/warming-cap arms; the live
> cross-slot fetch probe (twin-covered; probe surgery not warranted).

## Runbook (the load-bearing ops facts)

- **App Store Connect (10.4 prerequisite):** Root needs an app record +
  bundle id (`systems.proxenos.ProxenosRoot` anchors the keychain — the
  record publishes nothing); the subscription group + both products + the
  14-day introductory offer; **the Paid Applications agreement + tax/
  banking must be ACTIVE or sandbox products silently return empty** (the
  classic blocker); a Sandbox Tester Apple ID (ASC → Users and Access);
  the SEPARATE sandbox Server-Notifications URL; verify webhook wiring
  with the request-a-test-notification endpoint before any purchase.
  Sandbox renewals accelerate (a month ≈ 5 minutes, a year ≈ 1 hour;
  rate/count configurable) — the cancel/lapse arms use this.
- **Local StoreKit testing (dev loop):** `Proxenos.storekit` describes the
  group and the introductory offer; local transactions sign with the Xcode
  test chain — entitlementd accepts them ONLY in the dev mode pinning the
  exported test cert. **AMENDED at byzantion/10.4b: the committed
  configuration is MANUAL-ONLY.** The file is not referenced by the Xcode
  project, there is no shared scheme, and no `SKTestSession` automation
  exists — the original wording ("+ `SKTestSession` for automated
  purchase/refund/expiry") described an intent, not a deliverable, and is
  corrected rather than quietly inherited. Selecting the configuration is a
  per-developer scheme setting (Run → Options → StoreKit Configuration).
  Automating it is deferred on purpose: the arm that gates this phase is the
  10.5b sandbox rehearsal against Apple's real chain, and a green
  `SKTestSession` run proves nothing about it. Trigger to revisit: a second
  consumer for a shared iOS scheme.
- **The issuer ceremony (10.4 runbook, executed at 10.6a):** generate
  P-256 (file, 0600), derive `issuer_key_id` (8-byte SHA-256 prefix),
  record the pubkey in the fsn1 pinning config; rotation = pin both,
  rotate mint, unpin old. The key never enters the repo.
- **fsn1 (the production flip):** the 10.6a→10.6b order is load-bearing
  (10.6a: issuer ceremony → entitlementd → `comp add` the house root →
  verify the fleet's seats hold vouchers; 10.6b: pin the issuer pub → H2
  live → flip); `chown proxenos:proxenos` any root-installed snapshot per
  the standing ops note; rollback is the config revert.
- **The capstone drive:** one session; the phone (sandbox purchase) → the
  paying-mesh seat → fsn1 arms; the local twin runs the accelerated
  expiry/isolation arms; every arm lands in `results/M10.6.jsonl` with
  PASS computed at runtime, deferred-never-masks-pass.

## Testing strategy

- **Hermetic (hosted CI, all lanes):** the 10.1 freeze suite (vectors,
  refusal matrix, tamper proptest); the 10.2 admission/slot/config
  matrices + the byte-identical corpus arm; the proto old-writer decode;
  the deterministic supervisor-core tests (attach scoping, the ratchet
  cycle, health fold); bindings drift + `svelte-check`; the ZDR
  `cargo tree` deny-step and the `ee/` boundary checks (both directions,
  now with a real crate on the far side).
- **The `ee` lane (new CI job):** fmt/clippy/test/`cargo deny` over the
  `ee/` workspace; the cross-workspace voucher round-trip.
- **Local twin (env-gated live):** the two-mesh hosted agora isolation
  arms; the accelerated expiry/warming/sweep arms (seconds-scale
  validity/slack via config).
- **The phone (operator-driven):** the sandbox purchase → notification →
  mint pipeline; the bounded-egress assertion.
- **fsn1 (operator-driven):** the traversal + denial arms under
  `Production` + the SE root; house-mesh continuity across the flip.
- **Recorded-live:** `results/M10.6.jsonl`; transcript blocks in the
  close texts.

## Acceptance criteria

1. The recorded capstone PASS on all arms, runtime-computed
   (`results/M10.6.jsonl`) — **merge gate**: `paid_voucher_admitted`
   (fsn1, a sandbox-purchase-backed subscription),
   `no_voucher_denied_at_connect` (typed reason surfaced in the app),
   `expired_voucher_swept` + `voucher_refresh_ratchet` (accelerated,
   twin), `slot_warming_admits_then_membership_binds`,
   `multi_tenant_isolation`, `comped_mesh_admitted_and_lapses` (the
   second-rail lapse proof), `no_exempt_admission_path` (a voucher-less
   connect from a boot-seeded member denies typed),
   `byo_relay_ungated`, `lan_only_unaffected`
   (zero entitlement HTTP calls), `relay_learns_only_root_tier_expiry`,
   `voucher_never_rides_snapshot`, `ee_absent_builds_green`,
   `audit_kinds_stay_51` / `no_new_ipc_tag` / `no_new_migration`,
   `sandbox_purchase_to_voucher`, `sandbox_cancel_stops_minting`,
   `production_policy_and_se_root_named`, `house_mesh_unaffected_by_flip`,
   `typed_reason_prefix_stable`; plus the post-review hardening arms
   `colocated_coordinator_survives_the_flip` (H2 — run BEFORE the flip),
   `foreign_slot_fetch_is_withheld_when_filled_and_leaks_while_warming`
   (H1 — renamed from `nonmember_fetch_indistinguishable_from_unknown_authority`,
   which overclaimed: see H1's as-built note),
   `stale_snapshot_replay_refused_by_epoch_floor` (H3),
   `one_transaction_binds_one_mesh` (H5), and
   `entitlement_deny_forces_refresh_once` (H7).
2. The entitlement-absent configuration is byte-identical to pre-phase
   behavior, proven by the unchanged agora corpus (10.2); BYO and
   LAN-only postures untouched (contract 8).
3. The one-way `ee/` edge holds with a real crate behind it: the root
   workspace builds/tests green with `ee/` deleted; the boundary CI
   checks (both directions) and the new `ee` job are live and green
   (10.3).
4. The data-inventory contract holds as written: the relay retains
   nothing durable per-mesh; the conceded row exists only at
   entitlementd; no customer name/email/card exists anywhere at Proxenos;
   Apple never receives a root-derived value (10.4).
5. The voucher artifact is golden-vectored, freeze-tabled, and
   tamper-propertied from birth; the refusal matrix is total (10.1).
6. The expiry design is proven end-to-end: the ratchet cycle feeds the
   slot horizon (the named deterministic test) and the accelerated
   twin arms show sweep + typed reconnect denial (10.2/10.5a).
7. The sandbox rail is proven end-to-end on real Apple-signed artifacts:
   purchase → notification fold → mint; cancellation stops minting
   (10.4).
8. Root's StoreKit pane respects the bounded-egress exception — exactly
   two origins added, signing/ceremony paths untouched by diff (10.4).
   *Note 2026-11-04 (the operator's ruling, #813): the purchase screen now
   also lets the user open a third host, `www.proxenos.systems` (the Terms
   of Service and Privacy Policy, App Review 3.1.2), in Safari. The two
   origins this criterion counts are the app's own network origins; the
   app opens no socket to the third host. invariants.md's bounded-egress
   bullet and `assert-bounded-egress.sh` check 6 pin the two URLs. This
   criterion's close is not re-opened.*
   *Note 2026-12-28: until the phone holds a root, the app also asks Apple
   through the system whether an age check is required, and then for the
   person's age range (owed/release-readiness/t13/69). It opens no
   app-level socket and adds no origin of the app's own. This criterion's
   close is not re-opened.*
9. Zero new wire surface: audit kinds 51 (CI-checked citations
   unchanged until close), IPC tag 99 free, grant 27 free, root
   migrations end at 0006; the tag-98 append decodes old-writer (10.5a).
10. The docs are coherent at every milestone: ADR 0028 Accepted; the
    ADR 0012 §2 addendum; futures 0046/0043/0041/0039 updated; tracker
    lint + index green (10.0, re-verified at close).
11. Gates green on all lanes every commit; the version bumps ONCE at
    close to `0.22.0` with the CLAUDE.md citation moving in the same
    commit.

## Risks and open questions

- **Bootstrap entanglement (the honesty item):** binary deny means unpaid
  meshes get no establishment assist from managed relays — pairs that
  would have gone direct after relay-assisted hole-punching may fail to
  establish at all. Accepted by ledger 2; the mitigation is honest copy
  (10.5a) + the genuinely-usable free modes (LAN-only, BYO). Watch for
  funnel evidence; the fallback design is preserved.
- **The ratchet-by-reconnect dependency:** a healthy single-seat paying
  mesh is swept at validity + slack if the refresh cycle regresses.
  Mitigated by the named deterministic test + generous slack; the one
  moving part worth watching.
- **The `insert_relay` re-dial unknown:** whether live replacement
  re-presents the token without the Remove half — neutralized by the
  Remove+Insert plan of record, RATIFIED as such at 10.5.0 (contract
  resolution 2), with the probe informational.
- **Post-lapse reconnect churn:** a swept mesh's seats retry and collect
  per-attempt denies. Deny is cheap (one ECDSA verify + lookup) and iroh
  backs off; watched, no machinery built.
- **Warming is a bounded paid-voucher-shaped hole:** a stranger replaying
  a valid voucher can squat an EMPTY slot for ≤ warming_secs around
  relay restarts. Bounded by sweep-on-fill + purchase-gated vouchers;
  recorded in ADR 0028 — and, at the cap, it DENIES the mesh's own seat
  the warming path (`unauthorized: warming window at capacity`); bounded
  to a MEMBERLESS slot and to the window, not eliminated (H4 as-built,
  byzantion/10 audit P2).
- **Wall-clock admission at the relay:** expiry checks make relay NTP
  hygiene admission-affecting; the forward-skew allowance absorbs the
  rest.
- **Apple-side externalities:** the Paid Apps agreement + ASC setup are
  in-phase ops (runbook'd); App Review is deliberately OUT of phase
  (go-live rides the go-public checklist); Small Business Program
  enrollment is an ops item before live pricing math holds.
- **JWS fixture sourcing:** hermetic rail tests need committed
  Apple-signed sandbox artifacts (recorded during 10.4) + the local
  test-chain dev mode; a fixture-drift on Apple chain rotation is a
  known, cheap re-record.
- **entitlementd hosting:** RESOLVED at 10.6a planning (operator-ratified):
  a separate small instance (Hetzner cx23, fsn1) at
  `entitlement.proxenos.systems`, Caddy-terminated TLS on a grey-cloud
  record, the sandbox App-Store rail configured from deploy — the issuer
  key stays off the relay box, honoring the recorded custody caveat
  (fsn1-colocated was the fallback; the caveat is why it lost).
- **The own-fleet outage tail (accepted, ledger rider):** with no exempt
  admission path, an entitlementd outage longer than ~7–8 days (cached
  voucher validity + slack) degrades the operator's own fleet to
  direct-P2P/LAN — relay is fallback, and recovery is service restore
  or the config revert. The fleet's daily fetch is the pipeline canary
  that makes a quiet breakage visible long before the tail.
- **Scope-creep tripwire:** ANY work toward grace windows, token buckets,
  trickle throttles, Stripe, durable relay-side usage records, a
  relay-side exemption/allowlist or any second admission flavor, a new
  audit kind, or a new IPC tag ⇒ stop and record; those are the named
  non-goals and descopes. **Specifically at 10.2**, with `auth_token`
  carriage newly in hand, a static shared-secret token for self-hosted
  relay "privacy" is the shaped temptation to refuse: it is a second
  admission flavor, and a bearer secret is strictly weaker than the
  membership gate it would sit beside (a BYO relay is ALREADY private —
  `access.rs`'s never-an-open-relay membership admission, unchanged
  since byzantion/1.1; the voucher gates who PAYS, membership gates who
  gets IN).

## The pre-close audit (2026-07-23 → 2026-08-04) — calibration and the killed list

The per-item diagnosis, fix and evidence live in `git log` (the fix commits name
their `P<N>` in the subject and are verbose by design); `phase-10-audit-findings.md`
is the working list and is deleted with this close. Two things do NOT survive in
the log, because nothing is committed for a finding that was killed and nothing
is committed for a measurement — so they are distilled here.

**Calibration, so the next audit can size itself against something.**

| Pass | Shape | Raised | Survived |
|---|---|---|---|
| Bucket 1 (the phase delta) | 15 finder lenses, one adversarial refuter per finding; 154/154 agents | 121 | **29** (P1–P30, no P16) |
| Tranche-B self-review | 5 lenses + a skeptic per finding | 7 | **3** (P31, P32, and a real defect in tranche B's OWN fix) |
| Tranche-C design vetting | 8 scouts + 16 skeptics, BEFORE implementation | — | **3 faulty designs caught** |
| Tranche-C self-review | 5 lenses + a refuter per finding | 9 | **1 confirmed, 1 plausible** |

The shape of the numbers is the lesson: a ~4:1 refutation rate on the first
sweep, and the reviews of our own fixes each found something real. **Reviewing
the fix is worth as much as reviewing the code** — tranche B's review found a
`select!` arm whose body could never be polled, and tranche C's found that P2's
fix had removed a connection bound while recording the removal as safe on a
false claim about iroh-relay. Neither was reachable by reviewing the original
code.

**Refuted and killed — do not re-raise.** Recorded so a future audit does not
spend budget rediscovering them:

- **The warming cap is not a code defect.** Five independent refuters agreed: no
  per-slot *or* per-endpoint cap can reserve a bootstrap seat against an attacker
  who mints free endpoint keys, and membership is empty during warming so no
  signal can prefer a real member. The CGNAT case self-heals in ~25 s via
  iroh-relay keepalive, inside the 120 s window. What survived was the prose
  overclaim, folded into **P2** — see H4's as-built rider above.
- **The hosted boot slot key needs no length gate.** `AuthorizedSet::from_snapshot`
  byte-compares the snapshot's authority claim against the pinned bytes *before*
  any signature check, so a compressed, newline-suffixed or truncated `root_pub`
  fails `SnapshotAuthorityMismatch` and the process bails before anything binds.
  Reproduced empirically. Only the error *message* could be friendlier.
- **The bootstrap relay table is not a no-CLS violation.** The controls the
  scenario named live inside the `authorized.length === 0` `{:else}` arm and do
  not exist during the bootstrap window; `bootstrap` and `authorized` are
  mutually exclusive at the wire; `relay_map_belief` is frozen while the ceiling
  is inactive, so no poll-driven flap is possible.
- **The agora JSONL sink does not breach the ZDR contract.** It is opt-in, and
  `tracing`-level serving telemetry is sanctioned. The real defect ran the other
  way and is **P30**.
- **The rate limiter is not a fleet-wide lockout.** The arithmetic does not
  support it and the ceiling is a documented deliberate 10.4a choice — **P8**.

**One method lesson, recorded because it cost real rework.** Three fix sketches
were followed and were wrong (`P9`'s `.last()` fails the clippy gate; `P10`'s
watermark sweep degenerates under exactly the load it targets; `P11`'s length
check is a provable no-op). In every case the DIAGNOSIS held and only the
PRESCRIPTION failed. The errata in the findings doc say so per-item; the durable
rule is that a design naming a specific API call, number or strategy is a
hypothesis until executed or measured, and the tranche-C scouts/skeptics caught
all three before a line was implemented.

One item found during the audit was OUT of phase scope and is recorded
separately rather than fixed here:
[`future/0060`](../../future/0060-attenuation-empty-ports-are-read-two-ways.md)
— `AllowedDestination`'s empty `ports` is read as "the default port" by
`admits` and as "every port" by the attenuation lattice, which is the unsound
direction. Foundation scope (`proxenos-capabilities`).

## Staged annotations (applied at the named close; recast as-built per the standing rule)

- **10.0:** ADR 0028 → Accepted; the ADR 0012 §2 addendum; futures
  0046 (Resolved) / 0043 / 0041 / 0039 updated; README phase-10 row →
  OPEN; versioning `0.22.0` PLANNED row; CLAUDE.md track-table row —
  all land with the authoring commit; 10.0 verifies them coherent.
- **10.1:** `invariants.md` mesh-cert bullet gains the voucher artifact
  family (the fourth root-signed label; the append-only-versioned rule
  restated to cover it).
- **10.2:** `invariants.md` "Mesh coordinator & device identity" gains
  the entitlement-gate block (the slot registry; admission = voucher AND
  membership, the singular predicate — NO exempt path; the boot-seeded
  slot as membership bootstrap only; RAM-only + the ADR-0020 reopening
  rule; the warming bound; the deny grammar; the never-an-open-relay
  recast) — **including the BYO-privacy sentence, written as-built**: a
  self-hosted relay's privacy is the MEMBERSHIP gate, not the voucher
  (phone-signed endpoint identity; no shared secret to leak), so
  entitlement mode changes nothing about it; the honest limit is that a
  relay's EXISTENCE stays discoverable (public DNS/TLS + ADR 0015's
  liveness-to-any-prober concession) — discovery is possible, use is
  not. CLAUDE.md checklist one-liner.
- **10.3:** `invariants.md` "Licensing & contribution" recast from
  future-tense to live (`deny.toml` carries the LicenseRef; the `ee`
  CI job + the positive header check named; the one-way-edge proof
  restated as CI fact).
- **10.4:** `invariants.md` gains Root's bounded-egress line (the scoped
  StoreKit exception; egress allow-list; signing/ceremony offline —
  beside the mesh phone-app lines); the `future/0039` note re-verified
  (activation gate still Open, deliberately).
- **10.5a:** the tag-98 appends recorded beside the byzantion/6.1
  mesh-status invariant (the four-field effective tail AND the separate
  `bootstrap` list at field 7 — proto3 tail-only, advisory; effective
  rows stay signed-derived by construction, bootstrap rows are the
  epoch-0 config posture). APPLIED at byzantion/10 audit P27, which also
  records what the append costs: `gate_reason` is relay-authored, so the
  reply is no longer purely seat-observed, and H8's two-layer bound is
  named there rather than left implied.
- **Close (10.6b):** CLAUDE.md status snapshot + phase table;
  `versioning.md` PLANNED marker dropped; byzantion README phase-10
  CLOSED; the data-inventory contract's final as-built pass. APPLIED at
  the 0.22.0 close commit — plus the two as-built recasts the staged text
  could not know: invariants.md's H2 text (a unit arm + the m105a live
  stand-up, not a local twin) and the new hosted-directory ordering rule
  (`74e9c47` / `future/0059`).

## What this phase does NOT cover

A free/throttled Proxenos-relay tier (the preserved `future/0046` §2–§4
fallback — its own product decision), Stripe in any form (consumer yearly
+ commercial invoicing ride the rail-agnostic seam later), Play
Billing/Android (the Android root's phase), App Store go-live + public
selling (the ADR-0009 go-public checklist), hardware issuer custody
(`future/0038`'s trigger), `future/0039`'s activation-gate machinery (the
second `ee/` crate's trigger), durable relay-side usage records (an
explicit ADR-0020 reopening event), per-connection byte metering + the
named upstream iroh-relay asks (the free-tier fallback's toolbox), and
multi-region entitlement replication (the `future/0043` §3 second-region
trigger owns agora identity at scale; entitlementd is single-instance
this phase).
