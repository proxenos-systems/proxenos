# future/0043 — The authorized-relay set, relay entitlement, and the LAN-only posture

> **Status:** Open
> **Kind:** design-input
> **Blocking:** §1–§4 + §6 (coordinator-only) + §7 RESOLVED at
> byzantion/phase-5 (`0.17.0`); §2 selection UX RESOLVED at byzantion/phase-6
> (`0.18.0`); §5 entitlement RESOLVED at the byzantion/phase-10 kickoff
> (2026-07-22 — promoted to ADR 0028 + the phase-10 PRD; billing landed as
> phase-10 after the fourth shift). Remaining triggers: the second agora
> region (§3 identity); §6 packaging's first external deployment need.
> **Note:** (Original Status:) Recorded design direction — operator-stated,
> byzantion/2.4 close-adjacent (2026-07-06); feeds byzantion phases 4–6.
> Nothing here is implemented; nothing here is a defect. (Original Severity:)
> none — design input (product/architecture direction). The index row's full
> resolution ledger is migrated to "Index-row ledger (migrated 2026-07-19)"
> at the end of this file.
> **Date:** 2026-07-06.
> **Related:** `0042-mesh-cert-signature-domain-separation.md` (candidate
> co-trigger — see §4), `0039-ee-entitlement-gate.md`, ADR 0010 (the
> zero-knowledge licensing line), ADR 0012 (the data inventory this extends),
> ADR 0016 (format reservations), the byzantion/phase-2 PRD "Risks" +
> §2.4 honest-close (the multi-region agora identity open question this note
> SUBSUMES), invariants.md "Mesh coordinator & device identity"
> (authorization-vs-policy; the graduation invariant).

## Context

At the byzantion/2.4 close the operator examined how agora-as-member
interacts with multiple relays/regions and with separate meshes, and set a
product direction for relay infrastructure. The load-bearing requirement and
the design shape are recorded here so the phase-4/5/6 sessions inherit them
instead of rediscovering them.

## 1. The transparency requirement (operator-stated, normative for this design)

**Adding a relay or relay region must never require per-seat config
changes.** Today a seat uses a new home relay or feeds a new coordinator
instance only if its `[mesh]` file config says so (`relay_urls`,
`[[mesh.coordinators]]`) — edit-N-files-and-restart does not scale and is
rejected. Peer-to-peer reachability is already transparent (members
self-publish their `relay_url` in the advisory directory; derived dialing
consumes it); the gap is the seat's own relay/coordinator knowledge. Static
config gets demoted to **bootstrap + manual override** (the existing derived
-dialing pattern), with everything past the first connection learned live.

## 2. The signed authorized-relay set (the ceiling) + selection policy (beneath it)

The relay set becomes a **phone-signed authorization bucket** — "the relays
this mesh is authorized to use" (the operator's own, and any
Proxenos-operated ones). Changing the ceiling is an explicit ceremony
action. Per-seat/per-fleet *selection* (which authorized regions/providers
to actually enable — a nested UX in the app) is **mutable policy under the
ceiling**, changing without re-issue. This is a direct application of the
recorded authorization-vs-policy invariant (certs/signed artifacts bind
authorization, rare and signed; operational policy mutates freely below).

Rationale for signing rather than advisory-only: relays never see payload
(E2E QUIC/TLS) but do see the ADR 0012 §2 conceded metadata envelope —
*whose infrastructure may observe that* is a genuine authorization decision.

Constraint: relay entries are **authorization + service metadata, never
mesh peers** — relays stay outside the symmetric-admission machinery (no
mesh EndpointId requirement for pure relays; the relay data plane stays
web-PKI). Do not re-open peering for endpoints that never dial anyone.

## 3. Subsumes the multi-region agora identity question

The phase-2 open question (shared service key vs per-region certs for
multi-region agora) should be decided INSIDE this design, not alone: infra
entries carrying role/service flags (relay, coordinator, or both) generalize
it. The trade stands as recorded — per-instance identity gives
ceremony-scoped revocation (the property that let 2.4 cut hetz); a shared
key makes region adds ceremony-free but revocation all-or-nothing and
instances unattributable. With §1 solved by discovery (config never
changes), the residual per-region cost is one ceremony tap — cheap, rare,
and semantically right for a trust-root system — which weakens the case for
the shared key. Decide when the second region is real.

## 4. Format shapes (and the 0042 pairing)

A signed relay bucket is one of:
- a `SNAPSHOT_FORMAT_VERSION` bump (the snapshot payload grows a relay set);
- a SECOND phone-signed artifact type (own replay/monotonicity ledger — app
  + cert-crate + ceremony-engine work);
- role/service-tagged member-cert entries for infra (relay+coordinator
  instances already hold a member cert; pure relays would need a minted
  identity keypair used for authorization only).

Whichever shape wins: **if it forces a format bump, `future/0042`'s
signature domain separation rides the SAME bump** (and vice versa — a new
signed payload type makes domain separation more pressing, not less). No
format bump happens on a routine workspace-version bump; this is an
ADR-level event.

## 5. Relay entitlement without customer identity (byzantion/phase-9; billing shifted 7 → 8 at the 2026-07-13 phase-7 "Windows seat" kickoff, then 8 → 9 at the 2026-07-16 phase-8 "Firecracker micro-VM" kickoff)

The subscription gate for Proxenos-operated relays, preserving the
zero-knowledge posture: the phone app (it holds BOTH the mesh root and the
StoreKit transaction) sends Apple's signed receipt to a Proxenos entitlement
service; the service validates with Apple and mints a **signed voucher
binding `{root_pub_hash, tier, expiry}`** — no account, no email, no PII.
Relays hold the entitlement service's public key and validate vouchers
**offline** (stateless; ZDR-friendly; no customer DB at the relay). Renewal
rides App Store auto-renew (the app refreshes the voucher; short expiries
bound refund/cancellation windows). Enforcement direction split: the signed
relay set (§2) is FLEET policy enforced seat-side; entitlement is enforced
RELAY-side in the existing access-control hook. Licensing seam (ADR 0010):
the gate *mechanism* stays in the AGPL zero-knowledge floor; the entitlement
*source* (validation service, subscription state) is managed/`ee/` tier.
The conceded row for the ADR 0012 inventory when phase-6 opens: the linkage
"root X is paid" — the minimum for paid infrastructure.

> **Build-out (2026-07-10):**
> [`future/0046`](0046-hosted-relay-tiering-and-free-tier-gate.md) records the
> product split this plumbing enforces (free connection establishment / paid
> sustained fallback), the gate mechanism verified against iroh-relay 1.0.1,
> hosted multi-tenancy, and the UI signal.

> **Promoted (2026-07-22, the byzantion/phase-10 kickoff):**
> [ADR 0028](../decisions/0028-relay-entitlement-and-subscription-tiering.md)
> + the phase-10 PRD carry this design forward, with two recorded recasts:
> the voucher carries the FULL 65-byte SEC1 root key (the hash derived, the
> external identifier unchanged), and the tier model is
> subscription-or-nothing — 0046's free-establishment split is descoped,
> so the rail is StoreKit-in-Root under a bounded-egress exception. The
> phase-9 label in this section's heading is the era's; billing landed as
> phase-10.

## 6. The LAN-only posture (a supported product shape)

A relay-less customer runs LAN seats only: mDNS discovery + direct dialing;
admission still gates everything (admission-beats-discovery). Caveats,
stated: mDNS is broadcast-segment-scoped (multi-VLAN sites use the static
`[[mesh.peers]]` override); membership distribution still needs a path —
either a LAN-local agora or plain file-distributed snapshots (the file
source is first-class; agora is an optimization, not a correctness
requirement); and "nothing leaves the LAN" also means nothing joins from
outside (no cellular/remote seats) — the trade IS the product.

Work items this implies:
- **Coordinator-only agora mode**: verify/enable running agora with the
  relay half disabled (pointless on a flat LAN); config-level switch.
- **Standalone agora packaging** (e.g. an OCI image): fine — agora is an
  ordinary network service; the "never inside a sandboxed package" rule is
  about `proxd` (it hosts sandboxes), not agora.

## 7. Coordinator-in-proxd — RATIFIED plan of record (operator, 2026-07-06)

> **Placement update (2026-07-07, the byzantion/phase-4 kickoff):** §1–§4
> were read at the phase-4 kickoff as the trigger below instructs; the
> landing home for §1–§4 + §7 is now **byzantion/phase-5 "fleet discovery &
> the embedded coordinator"** (the phase-4 PRD's resolved-decisions ledger,
> entry 1 — the routing phase's scope tripwire fired; the plan of record
> itself is unchanged). The byzantion README carries the restructured phase
> plan.

"Should agora fold into proxd as a mode, since proxd runs everywhere?" —
**decided: yes, for the coordinator half.** The operator ratified merging
the coordinator SERVING half into proxd (or splitting `proxenos-agora` into
serving-crate + binary, whichever is easier) as the pending plan of record —
the inbound-coord-streams re-ratification is satisfied at the direction
level; the design session that lands it writes the ADR/mechanics and grows
the endpoint routing deliberately WITHOUT re-litigating whether to (open to
reconsideration only if the design surfaces something real). The shape:

- **Split agora's two halves.** The COORDINATOR half (verify-on-ingest,
  serve-latest, push, directory — mesh-internal, RAM-only) embeds:
  `proxenos-agora`'s serving logic consumed by proxd behind a config flag
  (`proxd --coordinator`-style), which answers the LAN-only customer with
  zero extra deployables and composes with §2's services flags
  (coordination becomes a ROLE any member may advertise — resilience via
  the existing consistency-through-members property). The RELAY half
  (iroh-relay embed, ACME/web-PKI, public 80/443, §5 entitlement) does NOT
  enter proxd: it is internet-facing infrastructure, and today's split
  means the public box runs a component with no credentials, no sandboxes,
  no capability engine — a minimal-blast-radius posture kept deliberately.
  The standalone agora binary stays the infrastructure persona regardless.
- **The tripwire, pre-ratified in direction**: the byzantion/phase-2 PRD
  risks pinned that the daemon accepts NO inbound `proxenos/coord/1`
  streams ("stop and re-ratify — the assert is the tripwire"; the doc
  comment in `crates/proxenos-mesh/src/coord.rs` now points here). The
  landing design session executes the deliberate routing growth: the ADR,
  the endpoint-routing change, and the tripwire's removal.
- **ZDR inside a persistent daemon** (the one design gate that could reopen
  the decision): agora's never-persist-received-state invariant is easy to
  hold in a process with no database; embedded in proxd (durable store +
  audit chain by nature) it needs an explicit structural guard. Design the
  guard FIRST; if no clean guard exists, that is the "something
  encountered" that reopens the call.

Land it alongside the §2 discovery work (an embedded coordinator you
cannot discover transparently isn't worth embedding).

## Triggers

- byzantion/phase-4 kickoff (transport/routing design touches relay
  selection) — read §1–§4 first.
- byzantion/phase-5 (the relay-selection UX is the §2 policy layer).
- byzantion/phase-6 (entitlement — §5).
- The second relay region (the §3 identity decision opens).
- Any `format_version`/`SNAPSHOT_FORMAT_VERSION` bump (pair with 0042).

## Index-row ledger (migrated 2026-07-19)

Clauses carried on the `docs/future/README.md` index row that the body above
predates, migrated here verbatim when the row was condensed into the
`Blocking:` header field:

- Feeding phases 4–7, as restructured at the phase-4 kickoff: discovery =
  phase-5, fleet UI = phase-6, billing = phase-7 (billing since shifted
  7 → 8 → 9; see the §5 heading).
- **§1–§4 + §6(coordinator-only) + §7 SHIPPED at byzantion/phase-5** (PRD +
  ADR 0019/0020; the ceiling + domain-separation + embedded coordinator,
  recorded-live at the m55 capstone `results/M5.5.jsonl`: a region authorized
  then de-authorized by phone alone, the embedded coordinator distributing
  with the standing agora stopped).
- ~~The phase-6 kickoff trigger (§2 selection UX)~~ **DISCHARGED — the §2
  selection UX RESOLVED at byzantion/phase-6 (`0.18.0`; the PRD + ADR 0021:
  the key-scoped `config.toml` write + the app's restart affordance,
  recorded-live at the m65 capstone `results/M6.5.jsonl` on macOS AND Linux;
  the live-reload upgrade stays recorded as `future/0045`)**.
- §3 + §5 + §6(packaging) deferred with triggers. Remaining triggers,
  superseding the "Triggers" list above where they conflict: the
  byzantion/phase-9 (billing) kickoff (§5 entitlement), the second AGORA
  region (§3 identity), §6 packaging's first external deployment need.
