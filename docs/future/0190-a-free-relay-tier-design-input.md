# future/0190 — A free relay tier: design input

> **Status:** Open
> **Kind:** design-input
> **Blocking:** **Gate RELEASE** via the free-tier track (T8) of the
> release-readiness PRD (docs/prds/release-readiness/README.md, hoisted
> 2026-10-06; the operator ruled the free tier a public-release gate
> 2026-10-05). The input to the free-relay-tier phase's PRD, which will be
> generated in its own session (phase TBD), alongside or just before the phone
> app (`future/0041` Track B), which the free tier mainly serves. Triggered by
> ratification of the ADR 0028 amendment (proposed 2026-10-01). Nothing here is
> built, and nothing here is normative: the decisions and the binding rules live
> in the amendment.
> **Date:** 2026-10-02.
> **Related:** [ADR 0028](../decisions/0028-relay-entitlement-and-subscription-tiering.md)
> (the amendment: the operator's decisions and the binding rules);
> [ADR 0012](../decisions/0012-zero-knowledge-boundary.md) §2 (the conceded
> entries; §7 here is their full inventory);
> [ADR 0020](../decisions/0020-embedded-coordinator-serving-in-proxd.md) (the
> embedded coordinator free meshes use);
> [`future/0046`](0046-hosted-relay-tiering-and-free-tier-gate.md) §2–§5 (the
> earlier free-tier design this takes up);
> [`future/0130`](0130-member-cert-validity-is-an-unexamined-constant-in-the-signer.md)
> (member-cert validity, which bounds the removed-device residual);
> [`future/0058`](0058-coordinator-publish-requires-an-admitted-fetch.md) (why
> the rejected alternative was costly, §15); [`future/0188`](0188-the-relays-default-journal-records-client-addresses.md) (relay access lines
> in the journal carry client IPs, live on fsn1 today); [`future/0189`](0189-the-entitlement-service-logs-each-roots-voucher-fetches.md)
> (entitlementd's info log is a per-mesh activity history, live for paid
> today); [`future/0041`](0041-phone-app-packaging-and-third-party-surfacing.md)
> §3 (free surfacing, and Track B).

This note holds the mechanics behind the ADR 0028 amendment: the platform
facts, the bounds, the data inventory, the required plan-template blocks, the
risks, and the open questions. The amendment holds the operator's decisions
and the rules that bind the build. Where the two differ, the amendment wins.

It folds in three rounds of the S2 privacy review, all NOT CLEAR:
- round 1 (2026-10-01): H1–H2, M3–M8, L9–L13;
- round 2 (2026-10-02): 1 HIGH, 6 MEDIUM, 8 LOW;
- round 3 (2026-10-02): 1 HIGH, 6 MEDIUM, 12 LOW.

After round 3 the operator ruled (2026-10-02) that the amendment fixes only
what its binding rules commit the build to. Everything else is recorded in
§12 as an open finding for the PRD phase's own review, with S2's proposed fix
as a starting point. The operator's decisions 12 and 14 (2026-10-02) make free
admission stateless, and require root proof-of-possession for delete and
renew.

## Ratified 2026-10-15: how §13 was answered

The amendment was ratified on 2026-10-15. Its decisions 15–20 record the
rulings. Where this note disagrees with the amendment, the amendment governs.

**Names (2026-10-30).** ADR 0028 now names the tiers BASIC (value 2 under the
v1 label, ruled 2026-10-15, which settles Q5 below) and PREMIUM (value 1,
formerly PAID). Read this note's FREE tier identifier as BASIC and its PAID as
PREMIUM; `verify_free_voucher` and `VerifiedFreeVoucher` are
`verify_basic_voucher` and `VerifiedBasicVoucher`. Lowercase "free" and "paid"
describe the offer.

**§13's questions, by how they were settled:**
- **Q1:** sustained transport at a capped rate (decision 16).
- **Q3:** $9.99/yr, yearly only, with the trial kept and offer codes for
  promotions (decision 15).
- **Q5:** tentative lean to a v1 value. It is not final (binding rule 14).
- **Q8:** Root's egress is unchanged in the test period (decision 17).
- **Q12:** a 90-day ceiling at `verify_cert` (decision 20).
- **Q13:** dropped (decision 19).
- **Q14:** both proposals ratified (decision 18).
- **Open finding #18:** the relay only reads the deny-list (binding rule 11).
- **Moved to the PRD:** Q2, Q4 and Q11.
- **Already closed:** Q9 and Q10.

**What doesn't apply in the test period.** There is no device or purchase
gate in the test period (decision 17), and the public release's gate is
still to be ruled. *(Settled 2026-12-27: ADR 0028 decision 21.)* Until that
ruling, these parts are a candidate design for the release, not the
test-period design:
- §1's platform records;
- the device half of §4;
- the Apple and Google lines of §7 and §10;
- Q6 and Q7.

**Apple DeviceCheck.** Sources:
<https://developer.apple.com/documentation/devicecheck>,
<https://developer.apple.com/documentation/devicecheck/accessing-and-modifying-per-device-data>,
<https://developer.apple.com/documentation/devicecheck/dcdevice>,
<https://developer.apple.com/documentation/devicecheck/dcdevice/generatetoken(completionhandler:)>.
- **Two bits per device** ("two binary digits of data per device").
- **The last-update time is a month.** A query returns `last_update_time`
  "in YYYY-MM format".
- **Scope: confirmed only to the developer account.** The token's app "must
  be associated with your developer account". The reference pages don't say
  whether the bits are per team or per app.
- **Persistence: not in the reference pages.**
  - The `DCDevice` page implies the bits outlive an owner: the developer
    decides "when to reset the bits for a given device; for example, when a
    user sells the device to someone else".
  - Apple's WWDC17 session 702, "Privacy and Your Apps", says the bits are
    kept "per team ID", "through deletion of your app, reinstallation of your
    app, through erase all contents and settings, as well as transfer of that
    device between users".
    (<https://developer.apple.com/videos/play/wwdc2017/702/>; Apple's page no
    longer serves the transcript, so it was read via
    <https://nonstrict.eu/wwdcindex/wwdc2017/702/>.)
  - That talk is the only source for per-team scope and for survival across
    an erase. Both stay open until a hardware test confirms them (§11).
- **Apple sees each call.** Every query and update carries the server's
  millisecond timestamp.
- **It works on macOS too.** `DCDevice` is available on a Mac. App Attest is
  not (its `isSupported` is false on Macs), which is why the binding rules
  require App Attest on Apple platforms.

**Apple App Attest.** Source:
<https://developer.apple.com/documentation/devicecheck/establishing-your-app-s-integrity>.
- The app makes a key pair in the Secure Enclave, and Apple's servers certify
  it. In this design a fresh key is minted and certified for each
  registration. Apple counts attested keys per device.
- The attestation embeds the hash of a one-time server challenge, against
  replay.
- The keys "don't survive app reinstallation, device migration, or
  restoration of a device from a backup".

**Google Play Integrity device recall.** Sources:
<https://developer.android.com/google/play/integrity/device-recall> and, for
the verdict labels, <https://developer.android.com/google/play/integrity/verdicts>.
- **Three bits per device**, held on Google's servers. They survive app
  reinstall and device reset.
- **Kept "for 3 years after the last read or write access".**
- **Each write stores "the month and year"** it was made.
- **A write can take "as long as 30 seconds"** before a read returns it.
- **A token can be used for writes "for up to 14 days"** after it is issued.
- **Shared by every app** in the developer account.
- **Status:** beta, "subject to change". It doesn't run on emulators. The
  verdict's device label is empty on a rooted or hooked device.
- **Policy:** device recall may be used only to fight abuse and fraud. It may
  not be used to track users or devices.
- **No compare-and-swap.** Neither platform documents an atomic read-and-set.

Both platforms date a write to the month. So a cooldown between registrations
can only be counted in whole months.

## 2. What iroh-relay 1.2.0 can enforce (re-verified 2026-10-02)

The workspace pins iroh-relay 1.2.0 (`Cargo.lock`). Paths are in its source
unless they name a crate.

- **Admit or deny, at connect only.**
  - `AccessControl::on_connect` returns `Access::Allow` or
    `Access::Deny { reason }` (`src/server.rs:285`).
  - `on_disconnect` fires once per admitted connection.
  - Both are unchanged since 1.0.1. There is no per-packet hook, and a live
    connection never re-presents its token.
- **Disconnect.** `Clients::disconnect(endpoint_id, Option<connection_id>)`
  (`src/server/clients.rs:181`) closes one connection, or all of an
  endpoint's, gracefully. It needs the endpoint id.
- **Same-endpoint connections.** `register` (`src/server/clients.rs:73`)
  makes a new connection active, and pushes the older one onto an unbounded
  inactive list. The older one stays open.
- **Admit before register.** `on_connect` runs in the handshake
  (`src/protos/handshake.rs:495`), and the client is registered only after it
  (`src/server/http_server.rs:897`). A disconnect aimed at a connection that
  was just admitted can therefore miss it.
- **The connect token.** `ClientRequest::auth_token()` already carries a
  Bearer token end to end (`future/0046` appendix, finding e). It carries a
  voucher today.
- **Rate.**
  - `Limits.client_rx` (`src/server.rs:489-509`) is ONE per-connection
    receive rate for every client on the relay.
  - It is a server-side READ limit: TCP backpressure throttles the sender, so
    a rebuilt client can't exceed it.
  - `set_client_rate_limit` (`src/server/http_server.rs:940`, new since
    1.0.1) changes that one rate at runtime.
- **No connection-rate limit.** `accept_conn_limit` and `accept_conn_burst`
  are "not currently implemented" (`src/server.rs:489-500`).
- **Bytes are relay-wide.** `bytes_sent` and `bytes_recv`
  (`src/server/metrics.rs:18,24`) count the whole relay. There is no
  per-connection or per-mesh count.
- **A hard per-box byte cap** isn't in iroh-relay. It comes from `tc` on the
  interface, or from the provider's traffic cap.
- **Logging.**
  - Every connection runs inside `info_span!("conn", peer = %peer_addr)`
    (`src/server/http_server.rs:499`), with `on_connect` in a child `handler`
    span (`:655`).
  - Every `Access::Deny` also emits `warn!("error accepting upgraded
    connection: …")`, which carries the reason (`:643`).
  - An actor error emits a WARN with the peer (`src/server/client.rs:356`).
- **iroh-relay's own RAM.**
  - A `sent_to` map: which endpoints each endpoint has sent to, kept for
    peer-gone notices (`src/server/clients.rs:36`).
  - A per-connection `ClientCounter` for its unique-clients metric
    (`src/server/client.rs:333`). Only `sent_to` shows which devices talk.

**Connection time is not an abuse signal.** Every iroh endpoint holds its
home-relay connection open continuously, so an idle mesh and a heavy one look
the same.

## 3. Stateless admission, live re-checks and the structural bounds

**The connect check (operator decision 12).** A seat presents a token carrying
its FREE voucher and its DeviceCert. The relay caps the token's length before
it decodes anything. The cap is the operator's number; S2 suggests 2–4 KiB.

The relay checks four things:
1. **The voucher's issuer signature**, through `verify_free_voucher`, against
   the FREE issuer key (§5).
2. **The cert's root signature**, and
3. **That the cert's root equals the voucher's root.** Checks 2 and 3 are one
   call: `verify_cert(cert, voucher.root_pub_sec1, now,
   VerifierPolicy::Production)`. It byte-compares the cert's issuer claim
   with that anchor, and refuses any `chain_depth` other than 1. A deeper
   chain is a format event.
4. **That the cert's endpoint id equals the handshake-proven `EndpointId`.**

Then, in order:
- the deny-list;
- the per-endpoint and per-mesh caps;
- the per-box limit.

**What the check means:**
- **One refusal string before the proof.** Every refusal before the proof
  passes is ONE identical string. It has no `entitlement:` prefix, so the
  seat's forced voucher refresh (`FORCED_REFRESH_MIN_INTERVAL_SECS`,
  `crates/proxenos-mesh/src/supervisor.rs:1035`) doesn't fire on the free
  path. After the proof, a refusal may say "blocked", "mesh at its cap" or
  "box full".
- **The seat checks itself.** It diagnoses its own cert and voucher expiry
  locally. The seat bounds its free-route voucher fetches to the daily
  cadence; entitlementd keeps no per-root fetch record to enforce it.
- **Stateless.** The relay holds no snapshot, no slot, no warming window and
  no coordinator role for free meshes. Free meshes coordinate through their
  own embedded coordinator (ADR 0020), or by members re-feeding each other.
- **Framing is closed against strangers.** A stranger can't hold a DeviceCert
  under the victim's root that binds its own endpoint. Three parties can,
  until that cert's `not_after` (`future/0130`):
  - a removed device;
  - an older cert of a current device;
  - a thief of a seat's transport key.

  Each such cert holds at most two of the mesh's connections (one active, one
  inactive). It can generate block evidence until the sweep cuts it off at
  `not_after`. Several such certs together can fill the mesh's cap.

**Live connections are re-checked** (S2 round 2 HIGH 1, refined in round 3).
`AccessControl` sees only connect and disconnect, and home-relay connections
last days or weeks.
- **The RAM record.** Each live connection's record is `(root_pub_hash,
  endpoint_id, connection_id, expires)`, with
  `expires = min(cert.not_after, voucher.expires_at)`. The endpoint id stays,
  because `Clients::disconnect` takes it and the per-endpoint cap counts by
  it.
- **The sweep.** It is the decision 7 sibling, and runs on each deny-list
  reload and each tick. It targets:
  - every connection past `expires`;
  - every live connection whose root is on the deny-list.
- **How it disconnects.**
  - It always calls `Clients::disconnect(endpoint_id, Some(connection_id))`,
    never `None`.
  - It re-targets the same connection every tick, until `on_disconnect`
    clears the record. iroh admits a connection before registering it (§2),
    so one call can miss.
- **The single exit.** A record leaves ONLY through `on_disconnect`. The
  per-root count changes only at `on_connect` and `on_disconnect`.
- **What this enforces:**
  - a removed device leaves at its cert's `not_after`;
  - a block cuts sessions that are already open;
  - a lapsed registration stops at the voucher's expiry.

**Three server-side limits bound a free mesh.**
1. **A per-connection rate,** `Limits.client_rx` on free boxes.
2. **A per-mesh live-connection cap.** It is a RAM-only count of live
   connections per root, held in our `AccessControl` with no slot. It is
   needed because a root can sign any number of devices. Inside it sits a
   per-endpoint cap: at most one active and one inactive connection per
   `EndpointId`. Older duplicates are disconnected, because iroh-relay keeps
   them open as inactive (§2).
3. **A per-box hard cap.** The byte cap is set at the OS (`tc`) or by the
   provider. An optional live-connection limit in `AccessControl` answers
   "box full".

**What the limits give.**
- Rate × concurrent connections is a steady-connection estimate. Every
  reconnect receives fresh burst credit, so it is not an unconditional
  per-mesh throughput bound. The qualification approved 2026-10-15 and the
  required churn measurements are in the [T8 PRD](../prds/release-readiness/t8-free-relay-tier.md)
  §The cost bound; the box's byte cap remains the spend control.
- Mesh farming is bounded three ways: the device keying (operator decision
  10), the per-mesh cap, and the per-box cap.
- What remains is crowding on a testing-grade box, which the operator accepts.
- In v1, the per-connection rate, not a block, is the control for bulk
  transfer.

**The usual case.** Mesh inference traffic (streamed tokens) needs very little
bandwidth. A low per-connection rate on free boxes still serves the
phone→fleet inference case well. Bulk transfer (scp, large syncs) is where the
cap bites, and that is the natural upgrade to paid. No number is set here.

## 4. Registration, renewal and delete

*Device registration below (DeviceCheck, App Attest, Play Integrity) is,
for now, the recorded fallback among decision 17's open options. The
operator's TENTATIVE direction (2026-10-15) is invite codes for the private
beta and a one-time purchase for the public beta and the release. Nothing is
decided: the T8 PRD's D3
([`t8-free-relay-tier.md`](../prds/release-readiness/t8-free-relay-tier.md))
carries the options for the ruling.* *(Settled 2026-12-27: ADR 0028 decision
21.)*

**Registration.**
1. Root asks entitlementd for a nonce.
2. Root sends the root public key, the platform proof, and (proposed) a root
   proof-of-possession over the nonce:
   - **Apple platforms:** a DeviceCheck token, plus an App Attest attestation
     whose challenge is the bare nonce, and an assertion over
     H(root public key ‖ nonce).
   - **Android:** a Play Integrity token whose request hash is
     H(root public key ‖ nonce).
3. Before taking any lock, entitlementd:
   - checks the nonce;
   - verifies the attestation or the integrity verdict, and the root proof;
   - applies a per-source RAM rate limit.
4. Under a global single-flight lock, entitlementd:
   - does nothing if the root already has an active paid row;
   - reads the device bit;
   - allows a NEW registration only if the bit is unset, or if its last write
     is older than the cooldown;
   - sets the bit, writes the per-root row, and mints a FREE voucher;
   - after a successful write, holds the lock for at least the platform's
     propagation delay.

**Renewal and delete** (operator decision 14).
- **Both need root proof-of-possession.** That is a root signature over a
  single-use server nonce, under a new domain label in `proxenos-mesh-cert`.
  It follows the subscribe-bind precedent
  (`ee/crates/proxenos-entitlementd/src/pop.rs`).
- **Renewal only extends.** It extends an existing, unexpired row, and never
  creates one. For an absent or expired root, it answers exactly as for an
  unregistered root. It never touches the device bit, and a seat's voucher
  refresh never extends the expiry.
- **Proposed: renewal carries root proof-of-possession only, with no platform
  proof.** It spends no device bit, and it avoids minting a fresh App Attest
  key per renewal, since Apple counts attested keys per device.
- **Delete** removes the row. Root's copy warns that afterwards, this phone
  can't register again until the cooldown passes.

**The design choices.**
- **No linkable value (rule 5).** No value reaches Apple or Google that they
  could link to the root without entitlementd's discarded nonce.
  - The App Attest attestation challenge is the bare nonce. Only the
    assertion, which Apple never sees, carries H(root ‖ nonce).
  - A bare H(root public key) would be `root_pub_hash` itself.
  - The DeviceCheck transaction id is random.
- **A cooldown, not a permanent mark.** Device recall survives a factory
  reset, and DeviceCheck may too. A permanent mark would lock a second-hand
  phone's new owner out of the free tier for years. With the cooldown, a
  device mints at most one new free mesh per cooldown. Legitimate re-rooting
  and second-hand buyers wait at most one cooldown.
- **Single-flight, and why in that order (M6, L11).**
  - Neither API offers compare-and-swap, and a device-recall write can take up
    to 30 s to become readable.
  - The cheap checks come before the lock, so a flood can't hold it.
  - The hold applies only after a successful write.
  - The per-device bound limits the RATE at which new meshes appear, not how
    many free meshes a device holds over time.
- **App Attest is required on Apple platforms (L12).** `DCDevice` works on a
  Mac, but App Attest doesn't. So no Apple-platform registration happens
  without a verified App Attest attestation.
- **App Attest keys are not kept.** entitlementd checks the attestation and the
  assertion within the one registration, and keeps neither. App Attest is a
  new client dependency for Root.
- **The row (M5).**
  - It is a `WITHOUT ROWID` table keyed only by `root_pub_hash`. It has no
    surrogate id, and no `created_at` or `updated_at`.
  - The `ee/` idiom, a rowid plus timestamps (`0001_subscriptions.sql`), would
    rebuild registration order and timing. So would the mint line's
    `row = row.id` (`ee/crates/proxenos-entitlementd/src/routes.rs:478`).
  - The expiry rounds up to at least a week, preferably a month.
- **Paid activation.** A free row SURVIVES paid activation and lapses at its
  own expiry, so a lapsed trial doesn't hit the cooldown.
- **Consent (round 2, L9).** Under the proposed registration proof, only the
  root's holder can create a row. Without it, anyone holding a root public key
  and a device could, spending their own device's bit.
- **Play Integrity minimality (L12).**
  - entitlementd reads only `requestHash`, the device-integrity label and the
    device-recall values.
  - Optional signals are not enabled.
  - Device recall is read only on a registration attempt.
- **A $0.99 purchase only if strictly necessary** (operator decision 11). If
  it is ever needed, it covers both platforms, as a one-time purchase that
  unlocks free-relay access for that device.

## 5. The tier gate, the FREE tier value, and the connect token

**The tier gate stays in the library (M3).**
- Widening `verify_voucher` (in `crates/proxenos-mesh-cert/src/voucher.rs`)
  to accept FREE would move the tier check into every caller. A miss in the
  paid gate's admission path would then let a FREE voucher create a slot and
  warm on a PAID box.
- So `verify_voucher` stays PAID-only, with its signature and behaviour
  unchanged.
- A distinct `verify_free_voucher` returns a distinct `VerifiedFreeVoucher`,
  so the paid gate can't compile against a FREE voucher.
- **A separate FREE issuer key is a rule,** trusted only on free boxes.
  Pinning a key is not a wire-format change. A paid relay never trusts the
  FREE key, and the FREE key can't mint paid admission.

**The FREE tier value (stop and ask).** The voucher's closed tier enum gains a
FREE value. This is drafted as proposed; no vector or code is edited. The
impact:
- **Golden vectors.**
  - The existing set (`crates/proxenos-mesh-cert/tests/vectors/voucher*.bin`,
    tier 1) stays byte-identical, and a FREE set would be added.
  - The payload fields and the label `proxenos-relay-voucher-v1\0` are
    unchanged.
  - If the operator rules that a new tier needs a v2 label, decision 3's "a v2
    is a new label constant" path applies instead.
- **Unit tests.** Three tests in `voucher.rs` use `tier = 2` as "unknown".
  - The mint-side row (`mint_refuses_malformed_shapes_at_the_source`) moves
    to another unknown value if FREE takes 2.
  - `verify_refusal_matrix` and `ordering_tier_gate_precedes_expiry` test
    `verify_voucher`, which stays PAID-only. They keep tier 2, as the pins
    that `verify_voucher` refuses FREE.
- **Mint.** Minting (`mint_voucher`) and the signing bytes
  (`voucher_signing_bytes`) gain a FREE path. `verify_voucher`'s own PAID
  check stays as it is.

*As built (T8.4, 2026-10-30):* the mint row moved to 3; the two verify tests
keep tier 2 under its name, `VOUCHER_TIER_BASIC`, and the refusal matrix adds
3 and `u32::MAX` as the values no tier names; `verify_voucher` and
`verify_basic_voucher` share one private tier check (`verify_for_tier`).

**Crossing boxes (M4).**
- **Suffix nesting.** Seats match managed relays on label suffix
  (`host_under_suffix`, `crates/proxenos-mesh/src/endpoint.rs:139`), and
  deployed seats default to `relay.proxenos.systems`
  (`crates/proxenos-daemon/src/entitlement.rs:53`). A free suffix nested under
  it would receive every PAID voucher. So the free suffix and every paid
  suffix are disjoint siblings, never nested.
- **Old seats.** A seat doesn't verify the voucher it caches
  (`read_cached_voucher`, `crates/proxenos-daemon/src/entitlement.rs:114`).
  A pre-free seat handed a FREE voucher would attach it to paid relays. So
  FREE vouchers are served only on a route or request flag that pre-free-tier
  seats never call.
- **The paid route hides FREE status.** A `/v1/voucher` request without the
  FREE flag answers a FREE-only root exactly as an unknown root:
  `404 unknown_root` (`ee/crates/proxenos-entitlementd/src/routes.rs:464`).
  FREE status can be learned only on the FREE route or flag.
- **Paid-box logging.** Today a paid box denies a stray FREE voucher at INFO,
  inside the `conn{peer=IP}` span.
  - Under the separate FREE key, the denial fails at issuer selection, as
    `unknown_issuer`.
  - A voucher-plus-cert token decodes as `malformed`.
  - So before the first FREE mint, paid boxes return the generic refusal for
    a tier mismatch, and log slot-less lines at `debug` (`future/0188`).

**The connect token.**
- It is a new UNSIGNED wire shape that carries two already-signed artifacts:
  the FREE voucher and the DeviceCert (ADR 0011). Nothing in it is newly
  signed, and no human approves it.
- Its length is capped before decode (§3). The voucher is ~220 base64url
  characters. A depth-1 DeviceCert adds its payload and a P-256 signature.
- A seat sends it only to free relays.

## 6. Logging and retention

**At the relay, as it stands today.** At agora's default `info` filter, access
lines reach the host journal with three things:
- the client's IP:port, from iroh-relay's `conn` span field;
- the `endpoint_id`;
- the reason.

Agora's subscriber (`crates/proxenos-agora/src/main.rs:11-13`) prints span
fields. The transcript
`docs/prds/byzantion/results/transcripts/M10.6-h2-m105a-live.log:11-13` shows
it. Agora terminates TLS itself, so the IP is the real client's. This is live
on fsn1 today (`future/0188`).

**At the relay: the amendment's rules for free boxes.**
- **Every line that names a root, an endpoint or a connection emits at
  `debug`:** access lines, sweep lines, deny-list lines and cap-eviction lines
  alike. Summary lines at info carry counts only.
- **A global INFO ceiling in code.** Free mode applies it whatever `RUST_LOG`
  says. `EnvFilter::try_from_default_env()` replaces the default wholesale, so
  a configured default alone isn't a control.
- **`iroh_relay` stays at `error`,** and the subscriber prints no span fields.
- **`events_jsonl` is unset.**
- **The journal** is volatile, or has a stated `MaxRetentionSec`.
- **Per-IP accounting is forbidden.** That covers:
  - packet capture;
  - per-socket counters (`ss -ti`);
  - conntrack accounting;
  - flow export;
  - nftables `log` statements.

  The one exception is an nftables rate meter with a timeout and no `log`.
- **No logging widening (dropped at ratification, 2026-10-15).** Identifying
  lines above `debug` appear only in a test rig with no production FREE
  issuer key pinned (binding rule 9).

**At the seat.** iroh's relay actor logs every relay connection failure at
WARN, denials included (`iroh-1.2.0/src/socket/transports/relay/actor.rs:330`).
The seat's own journal keeps it durably. It is listed in §7.

**At entitlementd, as it stands today.**
- The mint line logs `root` and `row = row.id` at info on every mint
  (`ee/crates/proxenos-entitlementd/src/routes.rs:478`). The bind line logs
  `root` too (`subscribe.rs:443`).
- `compose.yaml` sets `RUST_LOG: "info"`, with no log-driver limits.
- So daily seat refresh records each mesh's seat count and the days it was
  online, indefinitely. This is live for paid today (`future/0189`).

**At entitlementd: the rules.**
- **The free routes keep no log.** That covers the registration, renewal and
  delete routes, and their proxies keep no access log either.
- **The free routes emit no per-root identifier at any level:** no root, no
  row id, no hash prefix. Other routes emit none at info or above.
- **Log retention** is named in days and configured.

## 7. Data inventory

This extends the byzantion/phase-10 PRD's per-party inventory. Each new
stream is a block below. Retention says how long the datum lasts and what
ends it.

**Free registration request**
- *Holds:*
  - the platform proof: a DeviceCheck token plus an App Attest attestation
    and assertion (Apple platforms), or a Play Integrity token (Android);
  - the root public key;
  - a server nonce.
- *Flows:* Root app → entitlementd. The DeviceCheck or Play Integrity token
  alone goes on to Apple or Google, to validate. The App Attest assertion is
  checked at entitlementd and never goes to Apple.
- *Stored:* not at entitlementd. The route keeps no log.
- *Retention:* gone when the request completes.

**Device record at Apple**
- *Holds:* two bits and the month of the last update. Apple also sees each
  call's timestamp.
- *Flows:* entitlementd ↔ Apple DeviceCheck.
- *Stored:* at Apple.
- *Retention:* until Proxenos resets or updates it (WWDC17; to confirm).

**Device record at Google**
- *Holds:* three bits and the month and year of each write. Google also sees
  each call.
- *Flows:* entitlementd ↔ Google Play.
- *Stored:* at Google.
- *Retention:* three years after the last read or write.

**App Attest key (Apple platforms)**
- *Holds:* a key pair minted for one registration. The private half is in
  the Secure Enclave, and Apple certifies the public half.
- *Flows:* Root app ↔ Apple. The attestation and the assertion go to
  entitlementd.
- *Stored:* on the phone. Not at entitlementd.
- *Retention:* until the app is reinstalled, the device migrates, or a backup
  is restored (Apple's rule).

**Free-registration row**
- *Holds:* `root_pub_hash` and an expiry rounded up to at least a week. It is
  a `WITHOUT ROWID` table with no surrogate id, no timestamps, and no device
  field.
- *Flows:* Root app → entitlementd, at registration, and at renewal or delete
  with root proof-of-possession (decision 14).
- *Stored:* at entitlementd (`ee/`), durably.
- *Retention:* until its expiry, or its deletion by Root. It survives paid
  activation and lapses at its own expiry.
- *Consent:* under the proposed registration proof, only the root's holder can
  create a row. Without it, anyone holding a root public key could (§4).

**Voucher fetch timing (free roots)**
- *Holds:* per-root fetch timing (liveness metadata), as for paid roots.
- *Flows:* seat → entitlementd, bounded to the daily cadence on the FREE
  route.
- *Stored:* entitlementd's logs. The free routes carry no per-root identifier
  at any level.
- *Retention:* a retention in days, named and configured (`future/0189`).

**Free voucher**
- *Holds:* the paid voucher's fields, with the tier set to FREE, signed by the
  FREE issuer key.
- *Flows:* entitlementd, on a FREE-only route or flag → seat → free relays
  only (a disjoint managed suffix).
- *Stored:* cached at the seat, like a paid voucher. Checked at the relay at
  connect.
- *Retention:* at the seat, replaced on refresh. At the relay, see the
  per-connection record.

**Connect token, at connect**
- *Holds:* the FREE voucher, including its `issued_at`, plus the seat's
  DeviceCert. Root mints every cert today with `userID: "operator"`,
  `role: "member"` and empty allowed routes
  (`ios/ProxenosRoot/ProxenosRoot/CeremonyEngine.swift:469`). So in substance
  the cert carries:
  - the mesh's public key;
  - the root's custody class (`key_provenance`);
  - the device's keys (its endpoint id and capability key);
  - the device ID (UUID);
  - `not_after`, which shows when the cert was last signed (plus the signer's
    validity: 30 days, 90 from a phone build carrying `future/0130`'s
    2026-10-11 change).

  The token carries the WHOLE cert, so a future multi-seat `user_id` or a
  non-empty `allowed_routes` would reach free relays too. Rule 12 and the
  0012 note name those fields, so such a change is a disclosure change.

  The relay also sees the device's IP.
- *Flows:* seat → free relay, on the auth-token carriage. The length is capped
  before decode.
- *Stored:* only for the checks.
- *Retention:* gone when `on_connect` returns.

**Per-connection record**
- *Holds:* `(root_pub_hash, endpoint_id, connection_id, expires)`, and a
  per-root count of live connections.
- *Flows:* none; it is held on the relay.
- *Stored:* free relay RAM.
- *Retention:* a record leaves ONLY through `on_disconnect`. The sweep causes
  disconnects; it doesn't delete records. The per-root count changes only at
  `on_connect` and `on_disconnect`, and a root's count entry goes when its last
  connection closes. Everything is gone at restart.

**Deny-list entry**
- *Holds:* a root fingerprint and an expiry. Nothing else.
- *What it is:* an operator-authored enforcement record with no usage value.
  Any automatic, threshold-triggered block would be a durable usage-derived
  record, and so an ADR 0020 reopening event.
- *Flows:* operator → each free box.
- *Stored:* proposed: one file in the free box's agora state directory.
  - It is read at start and on each reload.
  - It is not version-controlled.
  - The box is kept out of provider snapshots.
- *Retention:* until its expiry, or until the operator removes it. Expired
  entries are dropped on each reload and each tick, and the file is rewritten
  without them.

**Refusal reason**
- *Holds:* ONE identical string for every refusal before the proof passes.
  After it, "blocked", "mesh at its cap" or "box full".
- *Flows:* free relay → seat, at connect.
- *Stored:* the seat's RAM status (tag 98). Not at the relay.
- *Retention:* gone at the seat's restart.

**The seat's journal**
- *Holds:* iroh's WARN line for each relay connection failure, denials
  included.
- *Flows:* the seat's tracing.
- *Stored:* the seat's own journal.
- *Retention:* the seat host's journal retention.

**Free-box access lines**
- *Holds:* the existing event key set. Unless suppressed, iroh's span adds the
  client IP:port, and slot-less lines carry the endpoint id.
- *Flows:* tracing only. The opt-in JSONL sink stays unset (`events_jsonl`).
- *Stored:* under the rules in §6, nothing at the default filter.
- *Retention:* none durable while the rules hold. Otherwise, the journal's
  retention (`future/0188`).

**Not held for a free mesh.**
- No snapshot, so no member list, no relay list and no BYO hostnames.
- No revocation list.
- No slot, so no epoch floor: today's `epoch_floors` map is fed by coordinator
  installs into slots, which free boxes don't do.

**Not built.** Per-mesh traffic counters are deferred. They wait on an upstream
iroh-relay feature request for live per-connection relayed-byte counters for
embedders. A patched pin is the fallback, and only on real abuse.

**The free relay (a separate box).**
- *Holds (RAM-only):*
  - the per-connection records and the per-root live counts;
  - iroh-relay's `sent_to` map (§2). Through it the relay knows which of a
    mesh's devices talk to each other through it. That is ADR 0012 §2's
    conceded who-connects-to-whom.
- *Holds (durable):* the deny-list, fingerprints and expiries only.
- *Enables:* admission, the sweep, the structural limits, and the operator's
  block.
- *Compromise impact:*
  - the free roster, and the certs of the devices that connect while it is
    compromised;
  - the deny-list;
  - denial of service.

  All of it sits inside ADR 0012 §2's conceded envelope. The box cannot mint,
  forge a cert, or decrypt. It holds no issuer key.
- *Restart:* empty, except for the deny-list.

**The entitlement service (`ee/`)**
- *Gains:*
  - the free-registration rows;
  - the FREE mint and the FREE issuer key;
  - the DeviceCheck key and the Play Integrity credential (§9).
- *Still keeps:* nothing per device.

**Apple and Google**
- *Learn:* that a device ran a Proxenos app; each time Proxenos read or set
  its bits; and, on Apple platforms, the App Attest attestation.
- *Never learn:* which mesh. No value they could link to the root without
  entitlementd's discarded nonce reaches them (rule 5).
- *Conceded residual (M5):* their call timestamps, joined with entitlementd's
  records, could link a root to a device to an account. Three things narrow
  that join:
  - the row has no timestamps and a coarse expiry;
  - no per-root identifier is logged at info;
  - the registration route keeps no log.

**Never admitted or retained at Proxenos:**
- a per-device record;
- a value sent to Apple or Google that they could link to the root without
  the discarded nonce;
- an IP in any per-mesh record;
- any per-seat or per-pair traffic split;
- a usage value in any durable store, log, metric or export;
- a paid voucher admitted at a free box;
- a FREE voucher admitted at a paid box;
- a free mesh's snapshot at a free box.

## 8. Approval surface

Four approvals change. Each one answers the four plan-template questions.

**The FREE voucher (machine-signed)**
- *What exactly does the approver see?* No human approves a voucher.
  entitlementd signs it with the FREE key, machine to machine. The control is
  the library's tier gate, plus each box's trusted key.
- *Can a compromised composer change what is signed without changing what
  the approver sees?* A compromised FREE key mints only FREE admission, and
  rotation recovers it. A paid box never trusts the FREE key.
- *Is it a diff or an inventory?* Not applicable.
- *Where does human-readable naming come from?* The voucher carries no
  names.

**Root proof-of-possession (decision 14): delete and renew, and registration
as proposed**
- *What exactly does the approver see?* Root's own copy, naming the action
  ("Renew free relays for this mesh", "Delete this mesh's free registration",
  "Register …"), and the Face ID prompt for the root key.
- *Can a compromised composer change what is signed without changing what
  the approver sees?*
  - The signed bytes are a fixed label and a single-use server nonce.
  - Proposed: the action is also bound, either in the signed bytes (a label
    or field per action) or by the server tying each nonce to one action.
    Otherwise a nonce fetched for "renew" could be signed and spent on
    "delete".
  - The build fixes which, and the approval surface is reviewed before the
    label freezes.
- *Is it a diff or an inventory?* A single action.
- *Where does human-readable naming come from?* Root's copy. Nothing on the
  wire names the action for display.

**Free registration's platform proof (the phone user)**
- *What exactly does the approver see?* The registration copy in §10.
- *Can a compromised composer change what is signed without changing what
  the approver sees?* The platform proof is not a root signature. Under the
  proposed registration proof, the root's signature binds the registration to
  this mesh.
- *Is it a diff or an inventory?* A single action.
- *Where does human-readable naming come from?* Root's copy.

**The operator's block**
- *What exactly does the approver see?* A root fingerprint and its
  cert-proven live-connection count. They are read on the box only, with no
  network read surface; the form of that read surface is open finding
  round-3 #10 (§12).
  - There is no volume, because the box has no per-mesh byte count.
  - A block records no evidence outside its entry.
  - A block is never automatic or threshold-triggered.
- *Can a compromised composer change what is signed without changing what
  the approver sees?* Nothing is signed. A compromised free box can refuse
  anyone, the denial of service ADR 0012 already concedes.
- *Is it a diff or an inventory?* A diff: one entry added or removed, with its
  expiry.
- *Where does human-readable naming come from?* There are no names. A
  fingerprint is all the operator has.

The connect token is unsigned and has no approver (§5).

## 9. Custody

**The PAID voucher issuer key.** Unchanged (decision 6).

**The FREE voucher issuer key** (a rule, §5)
- *Where it lives:* entitlementd. Its public half is trusted only on free
  boxes.
- *Form:* software P-256, file 0600, zeroized.
- *Who can reach it:* the service operator.
- *Open:* the leak line, and a plural FREE key set (open finding round-3 #17,
  §12).

**The DeviceCheck auth key** (ES256, from the Apple developer account)
- *Where it lives:* entitlementd.
- *Form:* software secret, 0600.
- *Who can reach it:* the service operator.
- *If it leaks:* an attacker can reset the bits of any device whose
  app-generated token they hold. That opens farming from devices they control.
  The per-mesh and per-box caps bound it, and Apple-side revocation recovers
  it.

**The Play Integrity server credential** (Android, design input)
- *Where it lives:* entitlementd.
- *Form:* software secret, 0600.
- *Who can reach it:* the service operator.

**The App Attest key** (Apple platforms, one per registration)
- *Where it lives:* the device's Secure Enclave.
- *Form:* hardware-held, non-extractable.
- *Who can reach it:* the Root app only.

**The mesh root private key**
- *Where it lives:* the phone's Secure Enclave.
- *Form:* hardware-held.
- *Who can reach it:* no one else. It never leaves the phone (operator
  decision 8). It signs decision 14's proofs, as it signs subscribe-bind.

## 10. Disclosure copy

**Where:**
- Root's registration and subscription panes;
- the desktop Fleet pane;
- the pricing page;
- the note of the release that ships free relays;
- the fair-use page (the limits and the "Speed" line).

The base is S2's round-1 copy (M8), corrected by rounds 2 and 3.

- **Registration (Apple):** "Proxenos stores your mesh's root fingerprint (the
  public half of the key on this phone) and when its free registration ends;
  no device ID. Apple keeps a two-bit mark for this phone, with the month it
  was set; it may outlive an erase or a resale. Apple sees each check, and
  certifies a new app key each time you register."
- **Registration (Android):** the same, except: "Google keeps a three-bit
  mark, for three years after it was last read or written, and it survives a
  factory reset."
- **What a free relay sees:** "Free relays see, for each of your devices while
  it's connected: your mesh's public key and how its key is stored, the
  device's keys and device ID, when you last signed its certificate, and its
  IP address. They also see which of your devices talk to each other through
  them."
- **Refresh:** "Your devices fetch a fresh free pass about once a day, so
  Proxenos sees when your mesh is online."
- **Limits:** "Free relays cap each connection's speed and each mesh's
  connections."
- **Speed (approved by the operator, 2026-12-27; letter for letter):** "Free
  relays limit each device's speed. While a device sends something large
  through one, such as a file copy, SSH and other live use to or from that
  device can freeze for 10 seconds or more, and new connections can fail until
  it is done. Direct connections don't have this limit."
- **The tier oracle:** "Anyone with your mesh's public key (a current or former
  device, or a relay) can learn whether it's registered free."
- **Liveness:** "Anyone who knows a device's address, including anyone who
  used to be in your mesh, can see when it connects to and leaves a free
  relay."
- **Revocation:** "A device you remove keeps using free relays until its
  certificate expires (currently 90 days), and meanwhile it can use your
  mesh's free allowance. It could also get your mesh blocked."
- **Delete:** "After you delete this mesh's free registration, this phone can't
  register a free mesh again until <cooldown> has passed."
- **Blocks:** "Proxenos may block a free mesh suspected of abuse. A block
  lists only the mesh's root fingerprint and expires after N days."
- **Counters, only if they are ever built:** "free relays count traffic per
  mesh, in memory, to enforce limits".

The remaining disclosure lines are open finding round-3 #16 (§12).

## 11. Evidence plan

**Clause 2: measurements the budgets and limits are derived from**
- **fsn1's real monthly egress** for the operator's own mesh (the Hetzner
  traffic graph). The budgets are derived from it. Collect it before any
  budget number is set.
- **A free box's RAM per connection and its throughput** (the H3c method). The
  per-box limits are derived from them.

**Clause 1: claims that need real hardware or a live box**
- **A rebuilt client sending flat out to a live free box,** held to the
  per-connection rate. This proves the backpressure claim, and it is also
  clause 2: the rate and the per-mesh cap are derived from it.
- **DeviceCheck on hardware.** Do the bits survive an app reinstall and a
  device erase, and what does a query return after each? A spare device
  serves, as in the `future/0069` restore drill.
- **A macOS VM.** On a Mac, `DCDevice` works but App Attest reports
  unsupported. Registration from a macOS VM must be refused (L12).
- **The sweep on a live free box.**
  - A connection reaching `not_after` is disconnected.
  - Adding a root to the deny-list disconnects that root's live connections.
  - A record leaves only when `on_disconnect` fires.
- **The journal on a live free box,** after allow, deny and disconnect
  traffic, under the deployed unit's environment. The grep method is open
  finding round-3 #4 (§12): search for fixture values, not field names. Check
  the metrics export too, following the 10.6b as-built precedent.

**Clause 4: leaves no code**
- **The per-box byte cap** (`tc` or the provider's cap). The record is the
  only artifact.

**No record: gate tests express these**
- `verify_voucher` unchanged and PAID-only, beside a distinct
  `verify_free_voucher`;
- the FREE vectors, with the existing vectors byte-identical;
- decision 14's proof-of-possession vectors;
- the four connect checks, each refusing alone;
- the token length cap;
- the one prefix-free refusal string before the proof;
- the deny-list read only after the proof;
- the per-endpoint cap;
- expiry and block eviction against a fake clock, including the re-target
  until `on_disconnect`;
- single-flight registration, with the cheap checks before the lock;
- renewal never creating a row;
- `/v1/voucher` answering a FREE-only root as `404 unknown_root`;
- a free box holding no snapshot or slot;
- a paid box refusing a FREE voucher with the generic string.

**At ratification**
- The price and the tier model are stated facts across the tree.
- The ratifying change attaches a classified `scripts/prose-grep.sh` sweep,
  with one run per term: `2.99`, `29.99`, `subscription-or-nothing`, `paid
  feature`, `purchase-gated`, `LAN-only`, `free tier`, `VOUCHER_TIER_PAID`.
- It covers `crates/`, `docs/`, `app/`, `ee/` and `ios/`, per
  `docs/plan-template.md`.

## 12. The S2 findings, open findings for the PRD phase, and residual risks

After round 3, the operator ruled (2026-10-02) that the amendment fixes only
what its binding rules commit the build to. The rest is recorded here as
OPEN findings for the PRD phase's own review.

The statuses below were reconciled against S2's round-3 report
(2026-10-02). They agree with S2's own list, with one addition: L9 of round
2, which S2 marked "not closed", is narrowed here by decision 14.

**Round 1 (2026-10-01), with round-3 status**
- **H1 (warming): resolved by design** (decision 12). Free boxes have no slots
  and no warming; the block is checked on every connect, and the sweep cuts
  live connections.
- **H2 (journal):** the §6 rules (`future/0188`). Refined in round 3: every
  identifying line goes to `debug`, under an INFO ceiling in code.
- **M3 (check order):** one string before the proof. Refined in round 3: the
  string drops the `entitlement:` prefix.
- **M4 (tier leaks):** refined in round 3: `/v1/voucher` answers a FREE-only
  root as unknown.
- **M5 (timing join):** refined in round 3: the free routes emit no per-root
  identifier at any level.
- **M6 (double-spend):** single-flight. No change.
- **M7 (entitlementd log):** refined in round 3, as for M5 (`future/0189`).
- **M8 (disclosure):** refined in round 3 to add the device ID and the delete
  cooldown. More is open (#16).
- **L9 (block evidence):** the rules stand. Open: the read surface (#10) and
  the deny-list file's writers (#18).
- **L10 (liveness):** risk a, and §10. No change.
- **L11 (tier oracle):** narrowed in round 3 to the FREE route.
- **L12 (Play Integrity):** minimality. No change.
- **L13 (inventory):** refined in round 3: the 0012 note now agrees with §7.

**Round 2 (2026-10-02), with round-3 status**
- **HIGH 1 (live re-check):** rule 2a. Refined in round 3:
  - records leave only through `on_disconnect`;
  - disconnect is always called with `Some(connection_id)`;
  - the sweep re-targets until the record is cleared.
- **M2 (framing):** the wording stands. Round 3 corrected "one cert can fill
  the cap" (§3).
- **M3 (tier gate):** stands. Round 3 corrected the test facts (§5).
- **M4 (crossing boxes):** stands, refined by the 404 rule. Open: #12.
- **M5 (the row):** stands. Round 3 replaced "deleted on paid activation"
  with "survives paid activation".
- **M6 (per-IP accounting):** stands. Round 3 bounded the widening exception,
  as the operator's call.
- **M7 (disclosure):** refined in round 3 to add the device ID.
- **L8 (record):** stands. The endpoint id is kept on purpose (§3).
- **L9 (row consent):** narrowed by decision 14, and by the registration-PoP
  proposal. Open: #16.
- **L10 (filter):** superseded in round 3 by the INFO ceiling in code.
- **L11 (single-flight order):** stands.
- **L12 (Apple platforms):** stands. Round 3 corrected App Attest to one key
  per registration.
- **L13 (one verify call):** stands.
- **L14 (deny-list custody):** stands. Open: #18.
- **L15 (wording):** extended in round 3 to the renewal and delete routes.

**Round 3 (2026-10-02): the rule-level fixes,** numbered as relayed to the
drafter, not as S2 numbered them.
1. **Delete and renew need root proof-of-possession** (decision 14).
   - Renewal only extends a row.
   - Proposed: renewal carries the proof only; registration carries it too
     (rule 6).
2. **The sweep** exits only through `on_disconnect`, calls disconnect with
   `Some(connection_id)`, and re-targets (rule 2a).
3. **`/v1/voucher` without the FREE flag** answers a FREE-only root as
   `404 unknown_root` (rule 1).
4. **The pre-proof string has no `entitlement:` prefix.** Fetches are daily,
   and the seat diagnoses its own expiry (rule 3).
5. **The free row survives paid activation.** A paid root's registration is a
   no-op (rule 6).
6. **Rule 5's wording:** no linkable value without the discarded nonce. The
   attestation challenge is the bare nonce.
7. **No logs on the free routes,** and no per-root identifier at any level
   there (rule 10).
8. **Identifying lines go to `debug`,** under a global INFO ceiling. The
   widening exception is bounded, and is the operator's call (rule 9).
9. **The ADR 0012 note agrees with §7,** and the device ID is disclosed.
10. **"Does not change" is corrected** for the paid-box refusal string and log
    level.

**Round 3: OPEN findings for the PRD phase,** in S2's numbering, each with
S2's proposed fix.
- **#4, the residual grep method.**
  - Fix: grep the journal for the test fixtures' actual values (a known IP,
    endpoint id or root hash), in both hex and byte-array form, not for field
    names. A sweep line built on agora's single-mesh template logs `swept` as
    byte arrays, which a field-name grep passes.
- **#8, entitlementd storage.**
  - Covers SQLite WAL and `secure_delete`, the tick that deletes expired rows,
    and volume backups.
  - Fix: the free table runs with `PRAGMA secure_delete=ON` and a periodic
    `wal_checkpoint(TRUNCATE)`; a tick deletes rows past expiry; the data
    volume is not backed up, or its backup retention is no longer than the
    expiry rounding.
- **#10, the form of the block read surface.**
  - Why: a roster that can be enumerated and polled becomes a hand-built
    usage history. No binding rule covers it.
  - Fix (for rule 11): the read surface is on-box, prints to the terminal
    only and never to the journal, offers per-fingerprint lookup or top-N
    only, and exports nothing.
- **#12, the rollback cache file, and nested suffixes.**
  - Why: a new seat rolled back to an old binary reads `voucher.b64` and
    attaches whatever it holds to paid relays; and `managed_suffixes` is
    operator config, so a parent suffix can nest both tiers.
  - Fix: the FREE token is cached in a different file from `voucher.b64`, and
    seat config refuses a free and a paid suffix that nest in either
    direction.
- **#14, how free relays enter the phone-signed relay list.**
  - Why: the ADR 0019 relay list is the owner's consent to whose
    infrastructure may observe the mesh's metadata, and a free relay sees
    more than a paid one.
  - Fix: free relays enter the list only through a Root ceremony that shows
    §10's "what a free relay sees" copy, and a seat does not try free relays
    without a FREE voucher.
- **#16, the remaining disclosure lines.**
  - Third-party register and renew are now narrowed by decision 14 and the
    registration-PoP proposal.
  - "Box full" still needs a line.
- **#17, the FREE key.**
  - Why: a leaked FREE key mints vouchers for roots the attacker made, with
    no device registration, which bypasses decision 10 until rotation.
  - Fix: add that leak line to §9, and pin a plural FREE key set on free
    boxes so rotation needs no format event (decision 6's paid-key pattern).
- **#18, who writes the deny-list file.**
  - Why: if agora rewrites the file on each tick while the operator edits it,
    an added block can be lost or an expired entry brought back. Operator-side
    copies (master files, shell history) also sit outside the pruning.
  - Fix: agora only reads the file and ignores expired entries in RAM;
    pruning is done by the on-box authoring CLI.
- **#19, a relay-side cap on `not_after`** (`future/0130`).
  - Fix: the free relay refuses a cert with `not_after > now + 31d`, which
    bounds remaining life at the check; or resolve 0130 first. This does
    not establish a bound from signing or removal: an overlong signed cert
    can become admissible later. The ratified remaining-life form and its
    approved qualification are in the [T8 PRD](../prds/release-readiness/t8-free-relay-tier.md)
    §D8; this older 31-day proposal does not govern that build.
    (A phone build carrying `future/0130`'s 2026-10-11 change mints 90-day
    certs, so a 31-day cap would refuse every cert it signs.)

**The residual risks**
- **a. No cross-mesh isolation at the relay.**
  - The relay forwards a datagram to ANY connected destination `EndpointId`
    (`src/server/client.rs:524`, `handle_frame_send_packet`, into
    `src/server/clients.rs:200`). `AccessControl` sees only connect and
    disconnect.
  - So an endpoint of mesh A that learns an endpoint id of mesh B can push
    datagrams at B. B drops them, but B's downlink and the box still carry
    them.
  - It is also a liveness probe, narrowed by `owed/release-readiness/t8/11`
    (PR #880, 2026-11-26): B leaves a dial the relay attributes to a
    non-member unanswered before the handshake, but B's QUIC layer still
    answers a malformed or wrong-version packet statelessly, so the silence
    does not hide B from a prober on its relay (`invariants.md`, the mesh
    admission rule). A former member knows B's endpoint ids.
  - Steady-connection estimate: the sender's rate times its connection cap;
    reconnects add fresh credit (§3). The box cap bounds total spend.
  - It already exists on hosted paid relays; a free box makes it cheaper to
    attempt.
  - Optional upstream ask: a per-packet or per-destination policy hook.
- **b. No connection-rate limit upstream.** Handshake floods and connect-check
  CPU floods (two signature verifications per attempt) are limited at the OS,
  by an nftables per-IP rate meter with a timeout and no `log`, or by the
  provider's DDoS protection.
- **c. Crowding.** Farmed devices holding live connections can crowd a free
  box. Device cost, the per-mesh and per-endpoint caps, the per-box limit and
  more boxes bound it. The residual is crowding on a testing-grade tier, which
  the operator accepts.
- **d. The free routes are flood targets.**
  - Each registration triggers an outbound call to Apple or Google.
  - Renewal and delete each cost a signature verification.
  - Defence: the cheap checks and a per-source rate limit run before the lock,
    and free routes are rate-limited apart from paid voucher refresh.
- **e. A tier oracle.** The FREE route tells anyone holding a root public key
  whether that root is registered free. `/v1/voucher` hides FREE status.
  Members, relays and former members hold root public keys.
- **f. The timing join** with Apple and Google (§7).
- **g. A valid cert outlives its holder's membership.** This is accepted by
  operator decision 12, and the sweep enforces the bound.
  - Who keeps access: a removed device, an older cert of a current device, or
    a thief of a seat's transport key.
  - For how long: until that cert's `not_after`. The signer's default
    lifetime is 90 days from a phone build carrying `future/0130`'s
    2026-10-11 change, 30 before it (`defaultValiditySeconds`,
    `ios/ProxenosRoot/ProxenosRoot/CeremonyEngine.swift:17`); the last
    ceremony (epoch 31, 2026-10-22) minted 30-day certs
    (`docs/prds/gortyn/results/M8-fleet-ops.md`). Since release-readiness
    T8.3 (2026-10-21), every verifier refuses a cert with more than 90 days
    plus one day of remaining life (`MEMBER_CERT_MAX_REMAINING_LIFE_SECS` +
    `MEMBER_CERT_CLOCK_SKEW_SECS` in `crates/proxenos-mesh-cert/src/lib.rs`;
    `future/0130`; open finding #19).
  - What they can do meanwhile: use the mesh's free allowance, and possibly
    get the mesh blocked.
  - Confidentiality stays at the seats.

## 13. Open questions for the operator

None of these is decided here.

1. **Transport or establishment?** Does the free tier include sustained
   relayed transport, or only connection establishment? If it is
   establishment only, `future/0046` §2 applies.
2. **Paid budgets: per box or per mesh?** Read here as per box. Does a
   per-mesh connection cap apply on paid boxes too?
3. **At $9.99/yr, keep the monthly SKU? Keep the 14-day trial?** App Store
   Connect changes are the operator's.
4. **The numbers.** They need measurements (§11), not guesses:
   - **Budgets and caps:** the per-box budgets (free and paid) and the per-box
     connection limit; the per-connection rate and the per-mesh cap.
   - **Token and sweep:** the token length cap (S2 suggests 2–4 KiB) and the
     sweep tick.
   - **Voucher and row:** the free voucher's validity; the row's expiry
     rounding (at least a week, preferably a month); the renewal step.
   - **Registration:** the cooldown; the single-flight hold; the per-source
     and route rate limits.
   - **Blocks:** the deny expiry.
   - **Logs:** the journal `MaxRetentionSec`; entitlementd's log retention.
5. **The FREE tier value (stop and ask).** A v1 value, or a v2 domain label?
6. **Replay, narrowed.** App Attest is required on Apple platforms, and
   Android binds through the request hash. Is that enough?
7. **DeviceCheck facts to confirm.** Are the bits per team or per app? Do
   they survive an app reinstall and a device erase?
8. **Root's bounds.**
   - The egress invariant names exactly two origins, and DeviceCheck and App
     Attest are OS-mediated calls to Apple.
   - "Nothing root-signed leaves except the subscribe-bind proof" gains
     decision 14's proof.
   - How is each restated?
9. **Superseded:** registration without a root signature. It is replaced by
   the registration-PoP proposal (rule 6), pending ratification.
10. **Resolved by decision 14:** how Root's delete proves that the caller
    holds the root.
11. **Coordination for free meshes (an open PRD question).** Does embedded or
    peer coordination work for a typical phone+laptop free user?
12. **Should `future/0130` cap member-cert validity before launch?** That cap
    bounds risk g (open finding #19).
13. **Logging widening.** Keep the bounded exception (rule 9), or drop it?
14. **The two proof-of-possession proposals** (rule 6). Ratify renewal
    carrying the root proof only, and registration carrying the root proof?

## 14. Follow-up build items

**Root (iOS)**
1. **The registration pane.**
   - DeviceCheck plus a fresh App Attest attestation and assertion.
   - The salted binding, and the root proof (proposed).
   - The §10 copy.
2. **Renew and delete actions** with the root proof (decision 14). Delete
   carries the cooldown warning.
3. **Copy.** `ios/ProxenosRoot/ProxenosRoot/SubscriptionView.swift:23` and
   `:73-82` need the free-relay option.
4. **StoreKit config.** `Proxenos.storekit:26,53` follows App Store Connect.
5. **Egress.** `ios/tools/assert-bounded-egress.sh` covers the new
   OS-mediated calls and the new root-signed proof.

**entitlementd (`ee/`)**

6. **Registration, renewal and delete routes.**
   - Order: nonces, then the attestation, integrity and root-proof checks,
     and a per-source rate limit, all before the single-flight lock.
   - Renewal only extends a row.
   - Registration for a paid root is a no-op.
   - The routes keep no logs, nor do their proxies.
7. **Platform clients.** DeviceCheck, App Attest verification (required on
   Apple platforms), and a minimal Play Integrity client.
8. **The FREE mint.**
   - It runs only on a FREE-only route or flag, under the separate FREE
     issuer key.
   - `/v1/voucher` without the flag answers a FREE-only root as
     `404 unknown_root`.
   - Free fetches stay at the daily cadence.
9. **The row.** A `WITHOUT ROWID` migration keyed by `root_pub_hash`. It
   survives paid activation. Storage hygiene is open finding #8.
10. **Credentials.** The FREE key, the DeviceCheck key and the Play Integrity
    credential.
11. **Logging.** No per-root identifier on the free routes at any level, and
    none at info or above elsewhere. Retention is set in `compose.yaml`
    (`future/0189`).
12. **The SKU table.** `ee/crates/proxenos-entitlementd/README.md:333-341`.

**Voucher, proof and token (`proxenos-mesh-cert`)**

13. **The voucher API.** `verify_free_voucher` and `VerifiedFreeVoucher` are
    added. `verify_voucher` is unchanged.
    - The tier value and its vectors are gated on the stop-and-ask.
    - Only the mint-side test at `:756` moves. `:826` and `:1000` stay.
14. **Decision 14's proof.** A new domain label, its golden vectors, and the
    action binding (§8).
15. **The connect token.** Its encoding, its length cap, and composite vectors.

**Relay (`proxenos-agora`)**

16. **A free-box mode.**
    - **Shape:** relay-only. No `[coordinator]`, no slot registry, no warming.
    - **Admission:** the stateless check, the FREE key only, and the length
      cap.
    - **The sweep:** `Some(connection_id)`, re-targeted until `on_disconnect`.
      Records leave only through `on_disconnect`.
    - **Caps:** per root and per endpoint, plus `client_rx` and the optional
      per-box limit.
    - **Refusals:** one prefix-free refusal string before the proof, and the
      deny-list after it.
    - **The deny-list file:** reloaded and pruned on each tick.
    - **Code sites:** `access.rs:398`; `run_hosted` at `lib.rs:337-345` is the
      model.
17. **Logging.**
    - A global INFO ceiling in code.
    - Identifying lines at `debug`, and `iroh_relay` at `error`.
    - No span fields.
    - Free boxes and fsn1 alike (`future/0188`).
    - Paid boxes get the generic refusal for a tier mismatch before the first
      FREE mint.

**Seat (`proxenos-mesh`, `proxenos-daemon`)**

18. **Per-tier tokens on disjoint suffixes** (`supervisor.rs:232`,
    `endpoint.rs:178`, and the default at `entitlement.rs:53`). Refusing
    nested suffixes in seat config is open finding #12.
19. **The free connect token,** built from the FREE voucher and the seat's own
    DeviceCert.
20. **Free-path behaviour.**
    - The seat diagnoses its own cert and voucher expiry locally.
    - There is no forced refresh on the free path.
    - Fetches stay at the daily cadence.
21. **Coordination for a free mesh.** The seat uses its embedded coordinator
    (ADR 0020), or peer re-feeding.
22. **Classify the free refusals** (`supervisor.rs:1017-1057`).

**App**

23. **`app/src/lib/panes/FleetPane.svelte`:** `:689`, `:128`, `:742` and
    `:810`.
24. **`app/src-tauri/src/fleet.rs:129-133`** (`classify_gate`), and
    `RelayGateClass` (`types.rs:970`) with its binding.

**Docs**

25. **Normative text.** These are never changed silently:
    - `docs/architecture/invariants.md:4199-4216`, the hosted relay. It is
      paid-only, so free boxes need their own text.
    - `invariants.md:3689`, Root's egress.
    - `invariants.md:3709`, "nothing root-signed leaves except the
      subscribe-bind proof", which gains decision 14's proof.
    - `.claude/rules/mesh.md:74`.
26. **`README.md:548`:** the stale billing bullet.
27. **ADR 0036's decision 4:** lapse behaviour.

**Ops**

28. **Each free box needs:**
    - an nftables per-IP rate meter, with a timeout and no `log`;
    - provider DDoS protection;
    - the `tc` or provider byte cap;
    - a volatile journal, or a stated `MaxRetentionSec`;
    - exclusion from provider snapshots.

## 15. Alternatives considered

**Membership-based admission (option a): rejected 2026-10-02 (operator
decision 12).**
- **How it would have worked.** Free boxes would coordinate for free meshes,
  with warming off. Admission would be a FREE voucher AND membership in a slot
  that has members.
- **What it needed.**
  - `future/0058`'s publish-decoupling closure, which 0058 calls
    milestone-sized. Without warming, a seat whose slot is empty can't
    otherwise publish its membership.
  - A coordinator role on every free box.
- **What it would have exposed.** Each free mesh's full snapshot: device keys,
  UUIDs, seat names, the revocation list, and relay URLs, BYO hostnames
  included.
- **What else it would have cost.** Without warming, a seat with an empty slot
  would need a direct path to the box's coordinator endpoint, until an
  upstream per-destination forwarding hook existed.
- **What it bought.** Revocation would have reached the relay with the next
  snapshot. Stateless admission gives that up. The cert's `not_after` bounds
  the loss, and the sweep enforces that bound (risk g).
