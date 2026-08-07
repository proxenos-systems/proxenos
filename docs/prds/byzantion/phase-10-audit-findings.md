# byzantion/phase-10 — adversarial audit findings (bucket 1)

**Working list — delete at the phase close.** These are defects in phase-10's own
code, found before close; the fixes fold into `byzantion/phase-10` and this file
goes away with them. It is committed only so the worklist survives across
sessions.

Scope: the phase-10 delta only (`git diff origin/main...HEAD`, merge-base
`e285713`). Repo-general findings live in
[`docs/prds/repo-correctness-hardening.md`](../repo-correctness-hardening.md).

Method: 15 independent finder lenses over the delta, each finding then handed to
a separate adversarial refuter. Every item below carries a verdict — the run
finished at 154/154 agents, 121 findings, 121 verdicts. Verification column:

- **confirmed (read)** — I read the deciding code myself and reproduced the chain.
- **converged (N)** — N independent lenses landed on the same defect without
  seeing each other's output.
- **single** — one lens; machine refutation still in flight at the time of writing.

Baseline: `cargo clippy` clean on the mesh-feature crates and on `ee/`; all test
lanes green (ipc 20, mesh 75, agora 65, daemon 91, ee 91). Nothing here is a lint
or a broken test — it is all logic that the current tests do not cover, and in
several cases logic that the current tests actively pin in the wrong shape.

---

## The two that gate the 10.6b flip

### P1 — H3's epoch floor uses `<=`, so a pruned-then-recreated slot can never be refilled
`crates/proxenos-agora/src/store.rs:325-326` (floor read at `slots.rs:198-205`) ·
**high** · converged (3) + confirmed (read)

```rust
let current = cur.epoch().max(floor);
if candidate.epoch() <= current { /* RollbackRefused */ }
```

On a *recreated* slot the installed epoch is 0 and `floor` is the max epoch ever
seen for that root, so `current` is the mesh's own live epoch. The tenant's
current snapshot is therefore refused as a rollback: `12 <= 12`. The
byte-identical `AlreadyCurrent` escape at `store.rs:308-318` cannot rescue it
either, because a fresh slot's `installed.bytes` is `None`.

Failure path: a customer mesh goes idle past `voucher_expiry + PRUNE_SLACK_SECS`
(~14 d), `prune` drops the slot and deliberately keeps the floor. A seat returns
with a valid voucher, is warming-admitted, publishes its current snapshot — refused.
After `warming_secs` every seat gets `unauthorized: endpoint not in mesh
membership`; the tick prunes the empty slot; the cycle repeats forever. Recovery
is an agora process restart (floors are RAM-only) or a phone ceremony to bump the
epoch — neither diagnosable from the wire text.

H3's actual threat is a *revoked ex-member's retained stale* snapshot, which is
necessarily at an epoch strictly **below** the one that revoked them, so `<`
already defeats it. The `<=` buys nothing and costs the honest refill.

Fix: split the comparisons — refuse `candidate.epoch() < floor` (replay) **or**
`candidate.epoch() <= cur.epoch()` (ordinary install-iff-greater). Note the
existing test pins the wrong behaviour: `stale_snapshot_replay_refused_by_epoch_floor`
(`slots.rs:1077-1086`) asserts `RollbackRefused { current: 2, candidate: 2 }` and
its comment conflates the installed-epoch rule with the external floor. That test
has to change with the code, and an arm should be added for "a slot pruned at
epoch N is refilled by a member republishing epoch N."

Why the recorded runs missed it: the boot-seeded operator slot is never pruned
(`slots.rs:573`), so the house fleet cannot reach this state.

**Dissent, recorded.** One adversarial refuter graded this "not a code defect",
arguing the relay cannot distinguish a returning legitimate mesh from a replay
attacker at the same epoch, so refusing both is correct — and that what is missing
is only the *documentation* of that cost plus a diagnosable refusal string
(`rollback_refused: current=12 candidate=12` tells the operator nothing).

I do not find that persuasive, and the disagreement is worth your call rather than
my arbitration. The counter: a snapshot **at** the floor is by definition the
current one, not a stale one, and the H3 threat is specifically an ex-member's
*older* self-including snapshot, which `< floor` already refuses. The empty-slot
case is additionally covered by the self-inclusion clause (`store.rs:287-305`),
which refuses a publisher the snapshot omits. So the relay *can* tell them apart,
by the guard that already exists.

Either way there is work here: under my reading, fix the comparison; under the
refuter's, document the lockout as an accepted cost beside the existing "survives
prune, not restart" limit and make the wire text diagnosable. Both readings agree
the current state — an undiagnosable permanent lockout that no doc mentions — is
not acceptable.

### P2 — H4's warming cap counts connections, not endpoints
`crates/proxenos-agora/src/slots.rs:443-446` · **high** · converged (3) + confirmed (read)

```rust
let mut live = slot.live.lock()…;
if live.len() >= cap { return false; }
live.insert(cid, endpoint);
```

`live` is keyed by `ConnectionId` and `endpoint` is stored only as the value —
never consulted. With `WARMING_MAX_CONCURRENT = 2`, one endpoint holding two
connections is the whole window.

Failure path: `/v1/voucher` is unauthenticated and root keys are semi-public
(H4's own premise), so anyone can obtain a `tier=paid` voucher for a victim root.
Two connections later, the victim's real seat takes the warming path (the slot is
empty, so it is not a member), hits the cap, and is denied `unauthorized: warming
window at capacity` — locked out of the only path by which an empty slot can be
filled. When the window lapses the attacker, who controls its own reconnect
timing, re-takes both seats while the victim is on backoff.

There is an honest-actor version too: a CGNAT member whose NAT rebinds twice
occupies its own two seats, because iroh-relay's `Clients::register` moves the
replaced connection to `inactive` rather than dropping it, so `remove_live` has
not fired.

This contradicts the constant's own docstring (`slots.rs:61-69`, "leaving a
bootstrapping (CGNAT) member a seat beside one squatter") and the H4 text in both
the PRD and `invariants.md`. The code is the wrong side. The recorded H4 residual
covers only the attacker's free transit, never the victim's denial — so this is
not a recorded deferral.

**⚠️ The adversarial refuter partially overturned this one, and it is right.** A
per-endpoint cap does *not* deliver the stated property: the voucher is not
endpoint-bound (`voucher.rs:81-114`) and endpoint keys are free, so any cap K is
simply filled by K minted keys. And during warming, membership is empty *by
construction*, so there is no signal by which the relay could prefer a real member.
The honest CGNAT case also self-heals well inside the 120 s window (~25 s, via
iroh-relay's server keepalive).

So the defect is **the claim, not the cap**. `WARMING_MAX_CONCURRENT` is a
bounded-concurrency ceiling and nothing more; the docstring at `slots.rs:63-68`
and the H4 text in the PRD and `invariants.md` both assert it "leav[es] a
bootstrapping (CGNAT) member a seat beside one squatter", which no per-slot or
per-endpoint cap can guarantee against free key minting.

Fix: correct the prose in all three places to describe what the cap actually is,
and record the denial-of-bootstrap as a residual beside the existing free-transit
one. A per-endpoint check is still worth adding as cheap defence in depth (it
raises the attacker's cost from K connections to K keypairs) but must not be
described as protecting the member. This is the honest-close rule applying to an
invariant that was written more strongly than the mechanism supports.

---

## Billing correctness — money-affecting

### P3 — the rebind branch skips the `signedDate` staleness guard
`ee/crates/proxenos-entitlementd/src/store.rs:465` · **high** · converged (2) + confirmed (read)

`bind_app_store_transaction` applies its ordering guard only on the same-root
branch (`store.rs:422-426`). The rebind branch reads `prior_rebinds` and nothing
else — `prior_signed` is bound at `store.rs:415-417` and never referenced again —
and the INSERT hardcodes `'active'` with `current_period_end` taken straight from
the presented artifact.

Two consequences, both reachable:

1. **A refunded subscription re-activates.** Apple's REFUND deactivates the row
   but deliberately leaves `rail_subscription_id` in place (`store.rs:583-586`).
   The archived pre-refund JWS has no `revocationDate`, so the `subscribe.rs:248`
   gate passes; the rebind branch inserts a fresh `active` row under a new root
   carrying the refunded period. `/v1/voucher` then mints paid-tier vouchers.
2. **The rebind budget refills.** Because the rebind branch writes the stale
   artifact's (earlier) period, a subsequent same-root bind with the newer
   artifact now looks like a period *advance*, and the `advances` arm resets
   `rebind_count = 0` (`store.rs:436-446`). Alternating the two artifacts walks
   the subscription across unboundedly many roots — precisely the "one $0 trial
   replays across N meshes" outcome H5 exists to prevent.

**Both halves are proven by executable reproduction, not by reading.** Two
refuters wrote tests against the real harness (see
`phase-10-audit-repro-tests.patch` beside this file — apply it to reproduce; it is
a patch rather than a committed test because the audit was supposed to be
read-only, and two agents wrote into the tree anyway):

- `refuter_stale_rebind_refills_the_budget` — **PASSES**, which is the exploit
  working. Eight cycles, more than double `MAX_REBINDS_PER_PERIOD = 3`; each cycle
  ends with `rebind_count == 0`, an active row, and `POST /v1/voucher` returning
  **200 with a paid voucher for a fresh mesh root**. One paid subscription
  entitles unboundedly many meshes.
- `refuter2_refund_then_rebind_to_a_fresh_root` — **FAILS** at
  `assert_eq!(status, 403, "a refunded transaction must not entitle a fresh root")`
  with `left: 200, right: 403`. The test encodes the correct behaviour, so its
  failure is the proof.

Both belong in the suite as regression tests once the fix lands.

Fix: hoist the staleness guard above the root-identity branch so it covers both
arms, and never let a rebind lower the period (`max(prior, presented)`).
Additionally refuse a rebind out of a row whose status is already `inactive`
unless the presented artifact is strictly newer than the deactivating event —
which needs revocation recorded as row state, since the lookup at `store.rs:379`
does not even select `status`.

### P4 — the notification `Renew` arm resets the rebind budget without an advance check
`ee/crates/proxenos-entitlementd/src/store.rs:565-572` · **medium** · single

`rebind_count = 0` is a literal in the UPDATE, and `current_period_end` is written
verbatim. The sibling writer computes `advances` and refuses to do either
(`store.rs:428-446`); `fold.rs:94-96` asserts the two are the same, which is false
as built. A caller who burns three rebinds in the window between their
`/v1/subscribe` and Apple's asynchronous notification delivery gets the budget
refilled by an event that advanced nothing.

Fix: move the advance test into `fold` (emit `Renew` only when the incoming
expiry exceeds the row's), or apply the same `advances` computation in this arm.

### P5 — a delayed `DID_RENEW` is dropped permanently
`ee/crates/proxenos-entitlementd/src/appstore/fold.rs:159-166` · **medium** · single

The strictly-newer-`signedDate` guard runs *before* the type dispatch, so it
applies to advances too. Apple does not guarantee delivery order and retries for
days: if a `DID_CHANGE_RENEWAL_STATUS` (Touch) at S2 lands before the `DID_RENEW`
at S1 it followed, the Touch stamps the row and the renewal is then discarded as
`stale_event`. The row keeps the old period, `active_at` flips it inactive a full
period early, and there is no self-healing path — the next event is the `EXPIRED`,
which only deactivates. A paying subscriber loses relay transit.

Fix: separate ordering from period arithmetic the way `bind_app_store_transaction`
already does — keep the strict guard for `Deactivate`/`Touch`, but let
`SUBSCRIBED`/`DID_RENEW` through whenever the incoming expiry strictly exceeds the
stored period, writing `max` for both period and stamp. A stale-but-advancing
renewal is safe to apply; a stale deactivation is not.

### P6 — the per-row Apple `environment` is recorded but never read at redemption
`ee/crates/proxenos-entitlementd/src/routes.rs:392` · **medium** · single

`active_at` (`store.rs:126-129`) is the entire redemption predicate: status and
period, no `rail`, no `environment`. `AppStorePolicy::admits` enforces strict
environment equality at *admission* only. Flip a deployment from sandbox to
production without wiping the volume and every sandbox-born row keeps minting
full paid-tier vouchers — sandbox purchases being free and renewing every ~5
minutes. This is exactly the hazard the 0002 migration comment cites for adding
the column, and H6 says "ENFORCE … not merely record it".

Fix: filter `app_store` rows by the configured environment in
`root_status`/`active_at`. Comp rows (`environment IS NULL`) stay exempt.

### P7 — the iOS subscribe flow mints a **new** mesh root when none exists
`ios/ProxenosRoot/ProxenosRoot/Subscription.swift:157` · **high** · confirmed (read)

`bind(jws:)` obtains its signer with `SecureEnclaveSigner.loadOrCreate(context:)`,
which is create-on-miss (`SecureEnclaveSigner.swift:40-59`). There is no
`guard SecureEnclaveSigner.rootExists`; the only enforcement is presentational
(`.disabled(…)` on two buttons), and `SubscriptionView.task` starts
`startObservingTransactions()` unconditionally — so the `Transaction.updates`
path reaches `bind` with no gate at all.

Failure path: user replaces their phone and restores from backup. The SE root is
`…ThisDeviceOnly` and enclave-resident, so it does **not** come across; the
subscription does. Opening the subscription pane delivers the pending renewal,
which mints root R2, PoPs under it (the server verifies against the
client-supplied key by design), and the server sees the same
`original_transaction_id` under a different root ⇒ **Rebound**: the row for the
real mesh root R1 is deactivated. `transaction.finish()` then consumes the
transaction. The fleet's `/v1/voucher` for R1 starts answering 403
`subscription_inactive` — a paying customer loses relay transit, and one of their
three rebinds is spent.

Both the type doc (`Subscription.swift:24-26`) and the UI copy
(`SubscriptionView.swift:37-41`) assert the opposite of what the code does. The
code is the wrong side.

Fix: refuse before touching the signer — add a non-creating `load(context:)`
accessor and `guard SecureEnclaveSigner.rootExists else { throw … }`. Throwing
leaves the transaction unfinished, which is the documented recovery path. Root
creation must stay a deliberate act on the ceremony screen, never a side effect of
a StoreKit delivery.

---

## Availability of the entitlement service

### P8 — the rate limiter's "keeps serving established sources" mitigation is weaker than it reads
`ee/crates/proxenos-entitlementd/src/routes.rs:131-153` · **low** ·
**substantially corrected by its refuter — my original claim was wrong**

I originally filed this as a fleet-wide lockout at **high**, and confirmed it by
reading. The refuter did the arithmetic I did not, and it does not hold:

- Saturating `RATE_MAP_MAX_SOURCES = 65_536` inside one 3600 s window requires
  **>18.2 fresh sources/second sustained**. My "~18 req/s" figure lands ~64,800
  entries and the window rolls over first — the ceiling arm is never taken.
  Sustaining saturation *across* rollovers needs ~1,092 new-source req/s
  (~3.9M req/h, ~65k fresh TLS handshakes/minute through the front proxy). That
  is a volumetric DDoS whose harm exists with or without this limiter.
- The refuse-new-sources ceiling is a **documented deliberate 10.4a choice**
  (`routes.rs:68-80`), and `routes.rs:78-80` explicitly weighs and defers the
  prefix-aggregation fix I proposed: "would divide the key space by a constant but
  still not bound it, so it is defense in depth on top of this ceiling rather than
  a substitute for it." Per this audit's own rules, a documented deliberate design
  choice is not a defect.

**What actually survives, and it is worth a line of prose:** seats refresh
vouchers *daily*, i.e. once per ~24 hourly windows, so a legitimate seat is
essentially **never** an "established" in-map source when it arrives — regardless
of rollover timing. The doc's stated mitigation ("keeps serving established ones")
is therefore worth much less than it reads *for this endpoint's actual client
population*. Under a flood, arriving seats share the collateral 429. That is a
defence-in-depth gap in an optional abuse bound, not an availability defect — and
the design already tolerates multi-day issuer unavailability (7-day vouchers,
daily refresh, 24 h relay slack).

Fix: correct the comment to say what the ceiling does for a daily-refresh
population. Treat aggregation as the already-recorded deferred hardening it is.

### P9 — `client_ip` reads only the first `X-Forwarded-For` *field line*
`ee/crates/proxenos-entitlementd/src/routes.rs:298-305` · **medium** · confirmed (read)

`text.rsplit(',').next()` correctly takes the rightmost *entry*, but
`headers.get(...)` returns only the first *field line*. RFC 9110 §5.3 makes
repeated field lines equivalent to one comma-joined line, so "the rightmost entry"
is only computed correctly if all lines are considered. Behind a proxy that emits
its value as an additional line rather than appending in place (HAProxy's `option
forwardfor` does exactly this), the attacker's line is the one read — full control
of the rate-limit key.

The code contradicts its own doc twice (`routes.rs:289-292`, `:233-236`) and the
compose file's claim that "appending and overwriting proxies are equally safe".
The documented Caddyfile happens to collapse to one line, which is why it has not
bitten. Fix: `headers.get_all("x-forwarded-for").iter().last()` before the
`rsplit`.

> **ERRATUM (tranche C).** `.last()` does not compile under the gate:
> `ValueIter` is a `DoubleEndedIterator` that does not override `last`, so
> `clippy::double_ended_iterator_last` fires and the `ee` lane runs
> `-D warnings`. Shipped as `.next_back()`. The diagnosis above is unaffected.

This stands on its own as a **rate-limit bypass** — each request keys a fresh
bucket, so the per-source limit never binds. (I originally chained it to P8 as a
cheap way to saturate the source map; drop that half — per P8's refutation the
binding constraint is request *volume*, which spoofing does not reduce.)

### P10 — the nonce store's sweep is O(n) under a blocking mutex, worst-case exactly under load
`ee/crates/proxenos-entitlementd/src/subscribe.rs:84-88` · **medium** · single

Past `NONCE_MAP_SWEEP_LEN` every issue runs `retain` over the whole map while
holding a `std::sync::Mutex` inside an async handler. With a 120 s TTL the live
set stabilises well above the threshold under sustained load, so the sweep removes
nothing and re-runs every call, blocking tokio workers shared with `/v1/voucher`.
The rate limiter was given a hard ceiling at 10.4a for precisely this reason
(`routes.rs:71-76` says why the sweep shape is not a bound); the nonce store kept
the rejected shape.

Fix: hard ceiling plus amortised eviction (bucket by expiry second, or sweep only
on growth increments).

> **ERRATUM (tranche C).** "Sweep only on growth increments" DEGENERATES under
> exactly the load this finding describes: once the post-sweep length sits at
> the ceiling the watermark cannot rise, so `len >= watermark` holds on every
> subsequent call and the scan runs per-call again. Shipped as a two-generation
> rotation instead — no scan on any path. And a ceiling summed across both
> generations (the first design) turns the memory bound into a full-TTL outage
> of the purchase path; the shipped bound is PER generation.

### P11 — `/v1/voucher` has no body cap
`ee/crates/proxenos-entitlementd/src/routes.rs:258-260` · **low** · single

The JWS routes get `DefaultBodyLimit::max(...)` with the comment "the bound
belongs before the parse, not after it"; `/v1/voucher` inherits axum's 2 MiB
default for a request whose only legitimate body is ~160 bytes. The `Json`
extractor runs before the handler, so the rate-limit refusal is reached only after
the cost is paid. Fix: a tight limit on that route, and check
`root_pub_sec1.len() != 130` before `decode_hex` allocates.

> **ERRATUM (tranche C).** The length check is a provable no-op and was NOT
> shipped: `decode_hex` returns `Some(v)` with `v.len() == 65` exactly when the
> string is 130 ascii hex chars, so any other length already falls to the
> existing `_ => malformed_root_key` arm. No input distinguishes the two, so no
> test could either. The body cap shipped alone.

---

## Hosted relay — gate and lifecycle

### P12 — hosted coordinator sessions are never entitlement-gated
`crates/proxenos-agora/src/coord.rs:162-165` · **high** · single

The `admits` predicate is `is_member || is_warming` with no reference to the
slot's entitlement horizon, and `verify_voucher`'s only call site in the whole
workspace is `access.rs:260` — the relay `on_connect` path. The sweep's kill list
comes from `slot.live`, which only relay admission writes, so
`entitlement_disconnect` closes the relay client connection and leaves a coord
session on a direct/holepunched path untouched. Phase 2's only teardown trigger is
`epoch_rx.changed()`, and membership does not lapse with entitlement — so a
lapsed mesh keeps fetching, publishing and receiving notifies indefinitely, for
free. `invariants.md:2594` states admission as the singular voucher-AND-membership
predicate; the coordinator half does not implement the voucher conjunct at all.

Fix: put the horizon in the session predicate and re-evaluate Phase 2 periodically
rather than only on epoch change; register coord sessions with the slot so the
sweep can tear down both planes.

### P13 — H1's non-enumeration property fails for warming slots
`crates/proxenos-agora/src/coord.rs:162` · **medium** · single + confirmed (read)

`is_warming(now, warming_secs)` **takes no peer argument**, so for the whole
warming window the predicate admits every peer. Transport admission is
`any_admits`, which returns true for any id whenever *any* slot is warming — so no
voucher and no membership is needed to reach the router. A stranger fetching a
foreign warming slot gets `NotNewer` instead of the withheld unknown-authority
frame, distinguishing "root X has a slot" (= is a customer) from "no slot", and is
additionally bound to that slot with a Publish channel into its install gate.

The pinning test fills both slots first and so cannot reach the warming arm.

Fix: minimally, answer `fetch_unknown_authority()` for a warming slot too — it has
nothing to serve (installed epoch 0, bytes `None`) — and reserve the bind for the
Publish path.

### P14 — `serve_conn_routed` has no entry check and Phase 1 never re-checks
`crates/proxenos-mesh/src/coord_server.rs:438-446` · **medium** · single

`serve_conn` closes a non-member before reading a frame (`:326-332`); the hosted
router does not. A stranger admitted by the coarse "some slot is warming"
transport relaxation parks on `accept_stream()` forever — no idle timeout, no
epoch watch, no admission re-check. N connections opened during one 120 s window
leave N QUIC connections and N tasks resident for the process lifetime. Fix: bound
Phase 1 with a short timer and re-evaluate `any_admits` on it.

### P15 — a bad `issuer_pubs` pin silently denies every voucher
`crates/proxenos-agora/src/lib.rs:316-326` · **medium** · single

The load does `fs::read` and guards only the empty-*list* case. A 66-byte file (a
trailing newline) or a 130-char hex paste yields an `issuer_key_id` that can never
match the 8-byte selector `mint_voucher` stamps, and `verify_voucher` deliberately
*skips* unparseable pinned keys rather than surfacing them — so every seat is
denied `entitlement: invalid voucher (unknown_issuer)` while startup logs success.
The bail's own message ("no voucher could ever verify") describes the state it
fails to catch. Fix: reject a pin that is not a 65-byte valid SEC1 point, and log
each pin's `issuer_key_id` at startup.

### P17 — `sweep` widens a per-connection decision to a per-endpoint action
`crates/proxenos-agora/src/slots.rs:541` · **low** · single

`clients.disconnect(endpoint, None)` tears down *every* registered connection for
that endpoint, though `live` is keyed by the exact `ConnectionId` and the API
accepts `Some(cid)`. An endpoint holding a member connection on slot B and a
warming connection on slot A loses both when A's window lapses. `found` also
over-reports. Fix: iterate `(cid, endpoint)` pairs and pass `Some(cid)`.

### P18 — prune races: detached slots and orphaned coord sessions
`crates/proxenos-agora/src/slots.rs:568` and `:576` · **low** · single (two findings)

(a) `get_or_create` releases the registry lock before the caller records the
connection, so `prune` can drop the slot in between; the admission then inserts
into a *detached* slot that `sweep` — which iterates only the registry map — can
never reach. That connection is never warming-expired, never
entitlement-disconnected, never revocation-disconnected: unbounded free transit
where the design bounds it at `warming_secs`.

(b) `prune` decides liveness from `slot.live`, which only relay admission writes,
so a slot with an active coord session can be dropped while the bound session
keeps serving through the orphan's install gate — and the next relay connect mints
a *second* slot for the same root. One mesh, two divergent membership views in one
process.

Fix for both: make registry membership part of the seating decision (a `pruned`
flag set under the write lock, checked when recording), and count coord sessions
toward `has_live`.

### P30 — the ZDR mitigation sentence is incomplete: the root hash is logged unconditionally
`crates/proxenos-agora/src/events.rs:78-86` · **medium** · single (recast by its refuter)

A lens first flagged the JSONL sink as durably persisting per-mesh
`root_pub_hash`, contradicting "the relay retains nothing durable per-mesh". The
refuter overturned that framing — the sink is opt-in (`events_jsonl`, `None` by
default), and serving telemetry at `tracing` level is expressly sanctioned — but
found a real defect running the *other* way, which is the one to act on:

`tracing::info!` emits `slot = <root_pub_hash hex>` **unconditionally**, before the
`let Some(path)` bail at `events.rs:86`, and `main.rs:11-13` defaults the
subscriber filter to `info`. So under a systemd deployment with default persistent
journald, the documented mitigation — "ships it off-box or leaves it unset"
(`events.rs:5-7`, `config.rs:39-42`, `agora/README.md:30-31`,
`invariants.md:2564`) — does **not** hold: unsetting `events_jsonl` still leaves
the paying roster's root hashes on disk.

The payload stays inside the ADR-0012 §2 operator-only concession, so this is a
wording-and-default gap rather than a leak of the `ee/`-only linkage. Fix: either
demote the unconditional line to `debug`, or correct the mitigation sentence in all
four places to say what an operator must actually do (set the filter, or ship the
journal off-box) — and pick one before the fsn1 flip, since that is when the
roster stops being the operator's own.

---

## Seat side

### P19 — typed refusal is decided on the bare HTTP status
`crates/proxenos-daemon/src/entitlement.rs:200-209` · **medium** · confirmed (read)

Any 404 or 403 becomes `FetchOutcome::Refused` without inspecting the
`{"error": …}` discriminant the service already sends. A Caddy route that stops
matching, a `url` with a path prefix, or an orange-clouded Cloudflare WAF turns
every paying seat's fetch into the settled fact "no subscription" — daily backoff,
DEBUG-only logging, and ≤7 days later the whole fleet loses transit with no WARN
anywhere. The comment claims "a proxy's error page" lands in the `Unreachable`
arm; a proxy's 403/404 page does not.

Fix: only return `Refused` when the body decodes to a known discriminant;
everything else is `Unreachable`. Log the first `Refused` after a `Minted` at WARN
— the mint→refuse transition is the un-vouchering event an operator must see.

### P20 — a stale `relay_health` row keeps the rebind trigger armed forever
`crates/proxenos-mesh/src/supervisor.rs:1395-1401` · **high** · single

`relay_health` is insert-only (`:1235` is its sole mutation; no `remove`/`retain`
exists), and relays absent from a sample keep their last known state by design
(`:1197-1199`). Narrow `relay_selection` or de-authorize a region while that relay
is gated, and its `gated = true` row survives for the process lifetime — while
`maybe_enqueue_rebind` scans the whole map. Every daily voucher rotation then
satisfies the trigger (the 600 s limiter is irrelevant at a 24 h cadence) and
drops every live QUIC connection — presence, a2a, in-flight mesh inference — on a
seat where nothing is refusing it. The function's own doc says "a healthy daily
refresh never rebinds … dropping every live connection for it would be pure
damage."

Fix: scan the current posture, not history —
`relay_map_belief.iter().any(|url| is_managed_relay(url) && relay_health.get(url).is_some_and(|h| h.gated))`,
and prune `relay_health`/`forced_refresh_at` in `reconcile_relay_map`.

### P21 — an expired cached voucher is reported as an active tier, forever
`crates/proxenos-daemon/src/entitlement.rs:289` + `crates/proxenos-mesh/src/supervisor.rs:1209-1212` ·
**low** · converged (2)

The `Refused` arm sets only `delay` — it never clears the cache, never calls
`relay_auth.set(None)` (which consequently has no caller at all), never deletes
`voucher.b64`. And the health fold decodes the cached voucher without ever
comparing `expires_at_unix` to `now`, though `now` is already a parameter and the
expiry is read on the same line.

Result after a cancellation: the pane draws a green `subscribed` badge whose
tooltip asserts validity until a date in the past, immediately beside the red
`not subscribed` gate badge and the subscribe banner — in exactly the state the
pane exists to explain. It survives restart, because the stale cache file is
re-read at boot. The ≤7-day post-cancellation *transit* residual is documented;
an indefinitely stale *displayed* tier is not.

Fix: gate the fold on validity (`Some(p) if now < p.expires_at_unix`), and have
the `Refused` arm clear the cache and the installed credential.

### P22 — `fetch_once` buffers an unbounded response body
`crates/proxenos-daemon/src/entitlement.rs:189-199` · **low** · single

`response.json()` reads the whole body with no cap; the only bound is the 30 s
timeout, so a compromised or broken endpoint can drive proxd toward OOM on every
refresh — taking sandboxes, inference and the mesh supervisor with it. The project
bounds the other direction explicitly (`routes.rs:265`). Fix: cap by
`Content-Length` and read bounded.

---

## Wire, docs, and the app

### P23 — `assert-bounded-egress.sh`'s ATS check cannot fire
`ios/tools/assert-bounded-egress.sh:76-77` · **medium** · single

Two independent defects in one check. `--include='*.plist'` suppresses the
explicitly-named `project.pbxproj` (verified empirically on both greps available
here: the same command without `--include` matches, with it does not), and the
pattern set omits `NSAppTransportSecurity` — the exact token `invariants.md`
names as the vehicle. So the assertion prints `PASS  no App Transport Security
exception` unconditionally, and that PASS goes into commit bodies as evidence
that egress is still bounded. This is not the script's recorded honest limit
(`:22-24` disclaims CI coverage, not a check that cannot fire).

Fix: split into two greps so the glob governs only the recursive arm, widen the
pattern, and add a self-test that greps a token known to be present and fails
loudly if it is not found.

### P24 — `voucher_signing_bytes` admits a compressed issuer key
`crates/proxenos-mesh-cert/src/voucher.rs:358-366` · **low** · single

The external-custody seam validates with `from_sec1_bytes(...).is_ok()` only,
while `mint_voucher` always stamps `issuer_key_id` from the 65-byte form. A KMS
returning compressed SEC1 (several do) yields a correctly-signed voucher that can
never verify against the pin artifact this repo writes. The *subject* key two
functions up has exactly this gate with a comment explaining why length is the
load-bearing half. Latent today (only the software signer ships), but it is a
public API asymmetry on the seam that exists precisely for external signers.

### P25 — the Fleet pane renders a stray empty badge on every authorized-but-unselected relay
`app/src/lib/panes/FleetPane.svelte:736` · **low** · converged (3)

`effectiveByName.get(r.name)?.gate_class !== "none"` is **true** when the lookup
misses (`undefined !== "none"`), so the block runs with `e === undefined` and
emits `<span class="badge undefined" title=""></span>` — an empty ~18px grey pill,
on every authorized relay that is not in `relay_selection`, and on *every* row
under the supported `relay_selection = []` posture. The sibling tier badge one
block up gets this right by relying on falsiness. `svelte-check` cannot catch it
because `gateBadge` accepts `undefined`.

### P26 — the subscribe banner's reserved slot is undersized (no-CLS)
`app/src/lib/panes/FleetPane.svelte:1415` · **low** · single

`.subscribe-slot` reserves `min-height: 40px` for a banner whose 210-character
copy wraps to two lines at the 838px content width (~56px), and three with a
second affected relay. When the gate clears — the exact M10.5a activation moment —
everything below jumps up.

(The companion claim that the *bootstrap relay table* is a no-CLS violation was
**refuted** and I've dropped it — see the refuted list at the end.)

### P27 — tag 98 now carries its first remote-influenced string, and the invariant text predates it
`docs/architecture/invariants.md:2682` · **low** · single (narrowed by its refuter)

Filed as "the tag-98 description is factually incomplete after 10.5a"; the refuter
graded that phase-close doc polish at most, which is fair. The residual worth
keeping is narrower and more interesting: tag 98 now carries its **first
remote-influenced string on the wire** — `gate_reason`, the relay's own refusal
text extracted by the seat's classifier. The 6.1 invariant text describes tag 98
as purely the seat's own state, which is no longer the whole truth, and the
untrusted-string handling (H8) is what governs it.

Land the wording with the phase close, and make the invariant say that one field
is relay-supplied data rather than seat-observed state.

### P28 — `/v1/subscribe` reports the artifact's period, not the row's
`ee/crates/proxenos-entitlementd/src/subscribe.rs:291-297` · **low** ·
**refuted as filed; the narrow version is accurate**

`expires_ms` is bound once from the submitted transaction and echoed on every
outcome arm, including `Unchanged` and non-advancing `Updated` — where the store
deliberately keeps the prior period. So the response can name an expiry the store
does not hold.

The verifier refuted the framing: `current_period_end` in the 200 body is an
**advisory** field the client may show, not an authority the phone acts on, so
"would prompt a needless re-purchase" overstates it. Keep it as a cosmetic
accuracy fix (carry the row's effective period on `BindOutcome`), not a defect.

### P29 — the ee store's read-decide-write uses a deferred transaction
`ee/crates/proxenos-entitlementd/src/store.rs:377` · **medium** ·
**proven by probe — I had this backwards earlier**

I first reported that concurrent binds "behave" and the concern did not
reproduce, based on two passing tests. A dedicated probe (in the patch file)
settles it the other way:

> `PROBE: B's write FAILED after 35.875µs: SqliteError { code: 517, message:
> "database is locked" }`

Two details make it decisive. The probe seeds **different rows** for the two
writers, so the conflict is snapshot-level, not row-level. And it fails in ~36 µs
— immediately, not after a wait — because **517 is `SQLITE_BUSY_SNAPSHOT`**, which
`busy_timeout` cannot rescue: the deferred transaction's read snapshot has already
been invalidated by the other writer's commit, and SQLite requires rollback and
retry rather than waiting.

So concurrent activity on `/v1/subscribe` — two seats binding, or an Apple
notification landing alongside a subscribe — surfaces as a hard 500, not as
serialization. Fix: `BEGIN IMMEDIATE` on the read-decide-write so the write lock
is taken at the SELECT, or an explicit retry loop on 517. The earlier passing
tests simply never created the interleaving.

---

## Found by reviewing the fixes (tranche B, 2026-08-03)

An adversarial review of tranche B's own diff (5 lenses + a skeptic per finding,
7 raised, 3 survived refutation). One was fixed in the same tranche
(`929cba2` — the coord deadlines could not fire across an await inside their own
`select!` arm, which defeated most of P14 and part of P12b). The two below are
open.

### P31 — a hosted mesh's coordinator directory is never populated
`crates/proxenos-mesh/src/coordinator.rs:154-196` · **medium** · confirmed (read)

**Durable home: [`future/0059`](../../future/0059-hosted-coordinator-directory-never-populated.md).**
This entry goes away with the file; that one does not.

`session()` sends its `DirPublish` self-publish as the FIRST frame, before the
poll interval whose first tick issues the binding fetch. On the hosted router
that lands in Phase 1, where directory requests are refused
(`refused_before_fetch(true)`, `coord_server.rs`); the client debug-logs the
refusal and never re-publishes — the self-publish happens exactly once per
session. So on a hosted relay no member's `NodeAddr` ever enters the
coordinator directory, and derived dialing has nothing to work with for a
paying tenant.

PRE-EXISTING since 10.2, not a tranche-B regression, and the directory is
advisory (membership distribution is unaffected). Two shapes of fix: publish the
directory entry after the first successful fetch instead of before it (a client
change, affects both personas), or let Phase 1 accept `DirPublish` from a peer
whose slot has already been resolved. The second is the smaller diff but needs
an H1 read — Phase 1 currently refuses every directory request identically
regardless of slot state, and making that answer state-dependent is the shape
that creates an oracle.

Also corrected in `929cba2`: `PHASE1_BIND_DEADLINE`'s docstring claimed the
binding fetch was the client's first frame. It is the second.

### P32 — P1's at-floor admit is safe only while the relay's floor tracks the mesh
`crates/proxenos-agora/src/store.rs:337` · **medium** · converged (2) + confirmed (read)

**Durable home: [`future/0058`](../../future/0058-coordinator-publish-requires-an-admitted-fetch.md)**,
together with P13 — they are one structural fact seen from two sides. The
normative residuals are in `invariants.md` under H1 and H3. This entry goes away
with the file; those do not.

The P1 ruling (split the comparison; admit a candidate exactly AT the floor) was
justified on the grounds that a snapshot at the floor is the mesh's current one,
and that a hostile version would require the root to have signed two snapshots at
one epoch. That holds only when `floor >= the revoking epoch`. `floor` is the max
epoch THIS RELAY ever installed — not the mesh's signed epoch.

Chain, verified end to end by two independent readers: mesh at epoch 12
(S12 ∋ {A, B}); seats go offline; the phone revokes B at epoch 13 and S13 never
reaches the relay, so the floor stays 12; after ~14 d idle `prune` drops the slot
and keeps the floor; B obtains a `tier=paid` voucher (`/v1/voucher` is
unauthenticated, root keys semi-public — H4's own premise), is warming-admitted
to the recreated slot, and publishes its retained S12. Self-inclusion passes
because B IS in S12; `AlreadyCurrent` cannot fire (fresh slot, `bytes: None`);
`12 < 12` is false and `12 <= 0` is false — so S12 installs. Filling ENDS
warming, so any seat added at epoch 13+ is then refused on both planes and cannot
publish S13 to correct it, until an agora restart clears the floor. The folded
`<=` refused this exact publish.

Bounding facts, all verified: it is a RACE — an honest seat that reconnects first
publishes S13 and B's S12 is then refused below it; the same stale relay view
persists anyway on a slot that never pruned, so B's transit is not new, only its
re-establishment after a prune is; and H3 already records that the relay's
revocation view is best-effort and that the SEAT's own admission, not the
relay's, is the security boundary.

Recorded as-built in `invariants.md` H3 rather than silently reverting the
ruling. **Ruled 2026-08-03: accept as a bounded residual**, with SIGHUP wired to
clear the epoch floors so recovery no longer needs the restart that drops every
other tenant's connections. The structural closure — which also closes P13 — is
`future/0058`.

---

## Proven by running code

`phase-10-audit-repro-tests.patch` (untracked, beside this file) collects the
reproductions refuter agents wrote against the real harnesses. They wrote them
into the tree despite read-only instructions; I ran them, captured the results,
and restored the tree. Results:

| Reproduction | Result | Proves |
|---|---|---|
| `refuter_stale_rebind_refills_the_budget` | **PASS** = exploit works | P3 — 8 cycles past a 3-rebind cap, `rebind_count` 0 each time, paid voucher per fresh root |
| `refuter2_refund_then_rebind_to_a_fresh_root` | **FAIL** (`left: 200, right: 403`) | P3 — a refunded transaction entitles a fresh root |
| `refuter_refunded_row_rebound_to_fresh_root` | **PASS** = exploit works | P3, independently |
| `refuter_non_advancing_renew_notification` | **FAIL** (period moved backwards, `1759913600` vs `1760000000`); logged `4th rebind after the fold = true` | P4 — the Renew arm walks the period backwards *and* refills the budget |
| `refuter_stale_gated_row_arms_every_rotation` | **FAIL** (`left: 1, right: 0`, "a healthy daily refresh must never rebind") | P20 — the function's own documented contract, violated |
| `deferred_txn_upgrade_returns_busy_snapshot` | **FAIL** — B's write dies in 35.875 µs with code **517 `SQLITE_BUSY_SNAPSHOT`**, on a *different row* | P29 — the deferred read-decide-write is not serializable and `busy_timeout` cannot save it |

(An earlier pair of tests, `concurrent_begin_immediate` / `concurrent_real_api_binds`,
both passed and led me to call P29 a non-issue. They never created the
interleaving; the dedicated probe above does. P29 is real — see its entry.)

## Refuted and killed — do not re-raise

Recorded so a future audit does not spend budget rediscovering them.

- **The warming cap is not a code defect.** Five independent refuters agreed: no
  per-slot *or* per-endpoint cap can reserve a bootstrap seat against an attacker
  who mints free endpoint keys, and membership is empty during warming so no
  signal can prefer a real member. The CGNAT case self-heals in ~25 s via
  iroh-relay keepalive, well inside the 120 s window. What survives is the prose
  overclaim in three places (folded into **P2**).
- **The hosted boot slot key needs no length gate.** `AuthorizedSet::from_snapshot`
  byte-compares the snapshot's authority claim against the pinned bytes *before*
  any signature check (`mesh-cert/src/lib.rs:1074-1077`), so a compressed,
  newline-suffixed or truncated `root_pub` fails `SnapshotAuthorityMismatch` and
  the process bails at `agora/src/lib.rs:353` before anything binds. A refuter
  reproduced this empirically. The claimed two-disjoint-slots divergence is
  unreachable; only the error *message* could be friendlier.
- **The bootstrap relay table is not a no-CLS violation.** The controls the
  scenario named (selection editor, Save/Revert) live inside the
  `authorized.length === 0` `{:else}` arm and do not exist during the bootstrap
  window; `bootstrap` and `authorized` are mutually exclusive at the wire; and
  `relay_map_belief` is frozen while the ceiling is inactive, so no poll-driven
  flap is possible. The table matches four sibling tables' house form, and its
  transient banner *is* correctly slotted — the phase-6 recorded discipline.
- **The agora JSONL sink does not breach the ZDR contract.** It is opt-in and
  `tracing`-level serving telemetry is sanctioned. The real defect runs the other
  way and is folded into **P30**.
- **The rate limiter is not a fleet-wide lockout.** See **P8** — the arithmetic
  does not support it and the ceiling is a documented deliberate choice.

## Cross-cutting note on the tests

Three of the defects above are *pinned in the wrong shape* by existing tests
rather than merely uncovered:

- `stale_snapshot_replay_refused_by_epoch_floor` (P1) asserts the lockout, with a
  comment that conflates two different rules.
- `warming_admits_are_connection_bounded` (P2) uses K distinct endpoints and its
  own comment describes the member's denial as correct behaviour.
- `foreign_slot_fetch_is_indistinguishable_from_unknown_authority` (P13) fills
  both slots first, so it structurally cannot reach the warming arm.

Each fix has to change its test alongside the code, and the fixed tests are the
regression evidence for the close text.
