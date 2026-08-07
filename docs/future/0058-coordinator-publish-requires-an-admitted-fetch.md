# future/0058 — the coordinator's publish path requires an admitted fetch

> **Status:** Open
> **Kind:** design-input
> **Blocking:** Not blocking any release. It becomes worth scheduling when the
> hosted relay carries meshes whose membership churns while their seats are
> offline, or when H1's warming caveat has to be defended to someone other than
> us. Both accepted residuals recover with SIGHUP or a restart today.

Two byzantion/10 audit findings — **P13** (H1's non-enumeration property fails
for a warming slot) and **P32** (the H3 epoch floor's at-floor admit is safe only
while the floor tracks the mesh) — are the same structural fact seen from two
sides, and neither has a good local fix. This note records the fact, both
residuals as shipped, and the one change that closes both.

The normative statements of the residuals live in
[`invariants.md`](../architecture/invariants.md) under H1 and H3; this is the
design record behind them.

## The structural fact

**A coordinator session can only publish after a fetch has bound it to a slot,
and a fetch is only admitted for a peer the slot already recognizes.** So a seat
whose membership the relay does not yet know cannot tell the relay about it —
which is precisely the seat that needs to.

Every workaround in the hosted gate exists to route around that:

| Mechanism | Exists because | Costs |
|---|---|---|
| the warming relaxation (`is_warming`, no peer argument) | an empty slot recognizes nobody, so nobody could bind to fill it | **P13**: for the window, the slot answers, so its existence shows |
| the at-floor admit (`candidate < floor`, not `<=`) | a returning mesh republishes its own current epoch into a recreated slot | **P32**: a relay whose floor lags a revocation can be refilled at that floor by the revoked device |
| H3's self-inclusion clause (byzantion/10.5.0) | the warming relaxation lets a stranger fill an empty slot | partial — it only binds the EMPTY case |

The audit's filed fix for P13 — answer the withheld frame for a warming slot
too, since it has nothing to serve — is **not implementable** for the same
reason. `coordinator.rs::poll_once` sends `Publish` only inside the
`SendMeYours` response arm, so a seat that never receives a fetch answer never
publishes: the slot stays empty, the window lapses, prune drops it, forever.
Routing `Publish` in Phase 1 to compensate would itself create an oracle, since
Phase 1 refuses every publish identically today.

## The residuals as shipped

**P13 — slot existence leaks while warming.** A peer holding `root_pub_sec1`
can distinguish "R has an empty slot" from "no slot" during R's warming window
(≤ `warming_secs`, plus at most `PHASE1_BIND_DEADLINE` for a prober that never
binds). Bounded three ways: a FILLED slot — every working paying mesh — still
withholds; the window is exactly H4's already-accepted one; and the bar is
possession of the root key, which is the same bar at which
[`future/0046`](0046-hosted-relay-tiering-and-free-tier-gate.md) §11 Q3 already
accepts the entitlement service splitting 404-never-subscribed from 403-lapsed.

Non-incremental against anyone who can *force* the window: only the
voucher-verified path creates a slot, and `/v1/voucher` mints only against an
active subscription — so an attacker able to force R's warming window has
already learned R is subscribed from the voucher endpoint.

Pinned by `foreign_slot_fetch_is_withheld_when_filled_and_leaks_while_warming`.

**P32 — an at-floor refill can be a replay when the floor lags.** `floor` is the
max epoch THIS RELAY ever installed, not the mesh's signed epoch. A revocation
run while the tenant's seats are offline — exactly the idle window `prune`
requires — leaves the floor low, and the revoked device, which is inside its own
retained snapshot at that epoch, can be warming-admitted to the recreated slot
and refill it. Filling ends warming, so seats added at the revoking epoch or
later are then refused on both planes and cannot publish the newer snapshot.

Narrower than it first reads:

- **A pure revocation self-heals.** A revoking snapshot is the old member set
  minus the revoked device, so every member of the new set is also in the old
  one — any surviving seat can still connect, publish the newer epoch, and the
  sweep evicts the stale device. The lockout needs the ceremony to have ALSO
  ADDED a device at the newer epoch **and** no pre-revocation member to ever
  reconnect.
- **The economic harm is the tenant's, not ours.** The revoked device's voucher
  requires the tenant's subscription to be active; it rides capacity that is
  already paid for.
- **The confidentiality harm is bounded by the seat boundary.** The relay is
  content-blind and membership is enforced at each seat's own `AuthorizedSet`,
  symmetrically, dial-side included — a seat holding the newer snapshot refuses
  the revoked device. This is H3's own recorded position: the SEAT's admission,
  not the relay's, is the security boundary.
- **Recovery is SIGHUP** (byzantion/10, `SlotRegistry::clear_epoch_floors`), or
  the restart that already cleared the floors.

The alternative was worse, which is why the ruling stands: the folded `<=`
refused this publish, but it also refused every honest refill, so it fired on
every ordinary customer idle past ~14 days while this fires only on a
conjunction. Both failure modes have the same recovery; one is a certainty and
the other is a conjunction.

## The closure

**Decouple publish from the fetch bind.** Let a seat offer its
self-authenticating snapshot without first being recognized, with the wire
answer held constant so nothing is learned. Three coordinated pieces:

1. **Client** (`proxenos-mesh/src/coordinator.rs`): on `FetchRefused`, publish
   the held snapshot anyway. The artifact is self-authenticating and the server
   verifies it; today the client debug-logs the refusal and gives up.
2. **Server** (`coord_server.rs`, Phase 1): remember the resolved-but-withheld
   slot for the connection *without* binding it, route a subsequent `Publish` to
   that slot's install gate, and answer with today's **byte-identical**
   `refused_before_fetch(false)`. Because the response is literally unchanged,
   there is provably no new oracle. Cap publish attempts per Phase-1 session
   (each costs a signature verify) and keep the bind deadline.
3. **Per-slot predicate**: drop the warming disjunct from
   `MeshSlot::admits_session`. Keep it in `SlotRegistry::any_admits` — the
   coarse transport gate, which leaks nothing about a specific root and is still
   how a bootstrapping seat gets through the door at all.

What it buys:

- **P13 closed unconditionally.** A non-member's fetch is withheld whether the
  slot is filled, warming, or absent; H1 stops needing an as-built caveat.
- **P32's lockout closed.** A stranded seat holding a newer snapshot can always
  correct the relay, so the at-floor admit's worst case degrades to "the stale
  view survives until any honest seat reconnects" — with no seat that cannot.
- **P14 narrowed** (the per-slot gate stops admitting strangers) and **H4's
  coord-plane surface shrunk** to the transport gate.
- One workaround deleted rather than another added.

**Required alongside it:** generalize H3's self-inclusion clause from "while the
slot is EMPTY" to "whenever the publisher is not already a member". That is the
natural statement of *a seat correcting the relay's view must be in the view it
is proposing*, and it is the guard that stops piece 2 from becoming a way to
push arbitrary root-signed history into a filled slot.

**Cost:** client + server + a generalized invariant + an H1 re-review + tests.
Milestone-sized, and it touches the one property the phase treats as normative —
so it does not ride an audit-fix tranche.

## Related

- [`future/0046`](0046-hosted-relay-tiering-and-free-tier-gate.md) §11 Q3 — the same
  bit already conceded at the same authentication bar.
- `invariants.md`, the 10.2 hosted-gate hardening block — H1's and H3's
  normative text, both carrying as-built residual notes that point here.
- `future/0059` — a sibling defect in the same Phase-1 refusal surface (the
  hosted coordinator directory is never populated), independent of this design.
