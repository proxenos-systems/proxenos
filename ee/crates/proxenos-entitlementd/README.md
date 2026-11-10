# proxenos-entitlementd

The entitlement service (byzantion/10.3–10.4, ADR 0028) — the ee/
(commercial-tier) workspace's first crate. Mints relay-entitlement vouchers
(`proxenos-mesh-cert`'s 10.1 artifact) for subscribed mesh roots.

Licensed `LicenseRef-Proxenos-Commercial` (see `ee/COMMERCIAL-LICENSE.md`) —
**not** AGPL. It consumes the AGPL `proxenos-mesh-cert` by path, the one
allowed edge direction (ADR 0010).

## Pieces

- **`store`** — the rail-agnostic SQLite subscription store; both rail
  discriminants (`app_store` | `comp`) and the H5(a) bind-uniqueness /
  rebind-bookkeeping schema from birth. Its OWN append-only migration set
  (`migrations/`); the root workspace's migrations are untouched.
- **`signer`** — issuer-key custody (the keyfile.rs sshd posture: 64-hex
  seed, 0600, zeroizing, never auto-generated) + the `VoucherSigner` seam;
  the software P-256 signer is the only implementer (KMS/HSM deferred —
  ADR 0028 decision 6).
- **`routes`** — `/healthz` + `POST /v1/voucher` (the body carries the FULL
  65-byte SEC1 root key, never the bare hash; typed refusals `unknown_root` /
  `subscription_inactive` / `malformed_root_key` / `rate_limited`), with a
  per-source-IP fixed-window rate limit (the H4 tail).
- **`comp`** — the on-box operator CLI semantics (`add | list | remove`),
  direct store writes, deliberately no admin HTTP endpoint.
- **retention** — `store::retention` and the daily sweep `serve` runs, plus
  the on-box `root delete`; see "Retention and deletion".
- **`appstore`** — the Apple rail (10.4): the pinned-chain JWS predicate
  (`jws`, H6), the decision table folding Server Notifications into rows
  (`fold`), the outbound App Store Server API client (`client`), and the
  first-bind liveness gate (`liveness`).
- **`subscribe` / `notifications`** — `POST /v1/subscribe(/nonce)`, which
  binds an Apple transaction to a mesh root behind a root-signed
  proof-of-possession (H5(b)), and `POST /v1/appstore/notifications`, which
  keeps that row true.

## Run (dev loop)

```
proxenos-entitlementd keygen --out issuer.key
proxenos-entitlementd comp --db ent.db add <root_pub_hash> --until never
proxenos-entitlementd serve --db ent.db --issuer-key-file issuer.key
curl -s localhost:8650/v1/voucher -d '{"root_pub_sec1":"<130-hex>"}' \
  -H 'content-type: application/json'
```

The App Store rail is absent until it is configured: supplying
`--app-store-bundle-id` (with at least one `--app-store-product-id`) is what
MOUNTS `/v1/subscribe*` and `/v1/appstore/notifications`. Without it a
deployment does not merely refuse those routes — it does not have them.

**Configuring it also requires the App Store Connect API key**, because a FIRST
bind asks Apple whether the subscription is live before creating a row — see
"First binds ask Apple" below. `serve` therefore needs `--asc-key-id`,
`--asc-issuer-id` and `--asc-key-file` (the `PROXENOS_ENTITLEMENT_ASC_*` vars)
alongside the bundle id, and refuses to start without them. A comp-only
deployment needs none of it.

---

# Runbook 1 — deploy

The image is built from the **repository root**, because `ee/` depends on the
AGPL `proxenos-mesh-cert` by path and that crate inherits its package metadata
from the root workspace manifest:

```
docker build -f ee/crates/proxenos-entitlementd/Dockerfile -t proxenos-entitlementd .
```

`compose.yaml` beside this README is a worked example — copy it, do not run it
as-is. It documents the front-proxy requirements, the `X-Forwarded-For`
caveat, and the hardening flags.

**The issuer-key mount is the step that will bite you.** The loader refuses any
key file with `mode & 0o077 != 0` outright — the sshd posture, deliberately a
refusal and not a warning:

```
Error: secret key file at /etc/proxenos/issuer.key is group/world-accessible (mode 444); refusing
```

That message means the key arrived as a **Docker/compose secret**, which
materializes mode `0444`. Use a **bind mount** instead, and get both halves
right — the loader checks the mode, the kernel checks the owner:

```
proxenos-entitlementd keygen \
  --out     /srv/proxenos/issuer.key \
  --pub-out /srv/proxenos/issuer.pub          # creates the seed 0600
sudo chown 10001:10001 /srv/proxenos/issuer.key               # the image's uid
sudo chmod 0600        /srv/proxenos/issuer.key
```

uid `10001` is fixed in the Dockerfile precisely so this instruction can be
written down. The `chown` is the half people miss. (`issuer.pub` is the public
half — it goes to the *relays*, not this box; see Runbook 2.)

**The ASC `.p8` needs the same treatment**, and for a reason that is easy to
miss: the `appstore` subcommands run *inside* this container via
`docker compose exec`, so a path on the host is invisible to them. Mount it,
with the same custody rule — it goes through the same loader as the issuer key,
because both are secrets whose leak compromises billing:

```
sudo chown 10001:10001 /srv/proxenos/asc.p8
sudo chmod 0600        /srv/proxenos/asc.p8
```

`compose.yaml` mounts it at `/etc/proxenos/asc.p8` and points
`PROXENOS_ENTITLEMENT_ASC_KEY_FILE` there. Set
`PROXENOS_ENTITLEMENT_ASC_KEY_ID` and `PROXENOS_ENTITLEMENT_ASC_ISSUER_ID`
beside it: `serve` reads all three whenever the App Store rail is configured,
and the exec'd `appstore` CLI then needs no flags at all. Drop the mount and the
three variables together on a comp-only deployment.

## First binds ask Apple

A `/v1/subscribe` that would CREATE a subscription — no row yet for that
`originalTransactionId` — asks the App Store Server API whether the
subscription is live, and refuses when it cannot get an answer. Every other
bind (a renewal, a re-present, a rebind) has a row whose own event history is
the guard, and never touches the network.

The gap it closes: refund a purchase *before* ever calling `/v1/subscribe` and
the `REFUND` notification arrives with no row to fold onto, so the fold drops it
(`unknown_transaction`, 200 — and V2 only retries on non-2xx, so Apple never
resends). The archived pre-refund artifact carries no `revocationDate`, the JWS
predicate is network-free, and nothing left on the path could know.

Two refusals come out of it, and both fail CLOSED:

| `error` | HTTP | Means |
|---|---|---|
| `subscription_not_live` | 403 | Apple reports the subscription refunded, expired, absent, or not this app's. The log names which. |
| `rail_unavailable` | 503 + `Retry-After` | Apple could not be reached, so the answer is unknown. |

Failing closed makes the ASC key an **availability** dependency for NEW
subscriptions specifically — no existing subscriber is affected, because
`/v1/voucher` is a pure store read and never waits on Apple. `serve` probes the
key once at startup in the background and logs `event="asc_key_rejected"` at
ERROR if Apple refuses it; that is the line to alert on. The probe never blocks
startup — the whole point of scoping the dependency to first binds is that the
service comes up and keeps minting regardless.

**TLS is the front proxy's job.** This listener speaks plain HTTP and is
published on loopback only. A front proxy is not optional: Apple will not
deliver Server Notifications to a plain-HTTP URL, and iOS App Transport
Security will not let Proxenos Root call one.

**Set `PROXENOS_ENTITLEMENT_TRUST_FORWARDED_FOR` once that proxy is in front.**
Without it every request is attributed to its socket peer — which behind a
proxy is the *proxy*, putting every mesh in the world into one shared
rate-limit bucket. The service warns about this at startup precisely because
the failure is otherwise silent: nothing looks wrong until one busy mesh
starts 429-ing everybody else.

Either proxy style is safe. `client_ip` reads the **rightmost**
`X-Forwarded-For` entry across **all** field lines, which with one trusted hop
is the address the proxy itself observed — whether the proxy overwrites the
header, appends to it in place, or emits its value as a second field line
(HAProxy's `option forwardfor`). RFC 9110 §5.3 makes the last two the same
thing, so reading only the first line would make them very different. Entries
to the left are client-supplied and are never read. What matters is
that exactly one trusted hop is in front: chain a second proxy without having
the outer one rewrite the header and the rightmost entry stops being the one
your trusted hop wrote.

**There is no admin HTTP surface** (ADR 0028). Operator work is CLI, over
`docker compose exec`:

```
docker compose exec entitlementd proxenos-entitlementd comp list
docker compose exec entitlementd proxenos-entitlementd comp add <hash> --until 2027-01-01
```

(`--db` is a flag on `comp` itself, not on its subcommands; the image supplies
it through `PROXENOS_ENTITLEMENT_DB` anyway.)

---

## Which purchases redeem

Admitting a product id (`PROXENOS_ENTITLEMENT_APPSTORE_PRODUCT_IDS`) lets a
purchase BIND. It does not make the purchase buy a voucher. `/v1/voucher`
redeems through a compiled-in `(rail, plan)` table (`store::redemption_tier`,
release-readiness T8.1's RT2-03):

| rail | plan | buys |
|---|---|---|
| `comp` | none | PREMIUM |
| `app_store` | `systems.proxenos.relay.yearly` | PREMIUM |
| `app_store` | `systems.proxenos.beta.relay.yearly` | PREMIUM |
| anything else | | nothing |

A root whose rows buy nothing answers `404 unknown_root`, as if it had none.
The table applies before a row is selected, so a row of another product never
hides a paying one. Adding a product to the table is a release, not a
configuration change.

A PREMIUM voucher runs 7 days from the fetch, but never past the selected row's
period end plus 48 hours (`VOUCHER_PERIOD_GRACE_SECS`). A subscription that
lapses at its period end therefore admits no new relay connection after about
two days, and the relay drops the live ones a day after that (its 24-hour
sweep slack). A refund that lands MID-period is not bounded by the clamp: the
row goes inactive at once, but a voucher already issued admits new
connections until its 7-day ceiling (a relay verifies vouchers offline and
cannot revoke one), and live ones last a day more: ~8 days worst case, as
byzantion/phase-10 decision 7 recorded. An
open-ended `comp` row is not clamped.

---

## Retention and deletion

**The rule.** A row is deleted 180 days after its paid period ends
(`store::retention`, `RETENTION_AFTER_PERIOD_END_SECS`). It is one rule for both
rails and it reads the period end alone, so 180 days is a ceiling: later Apple
events about an ended subscription do not extend it. A row with no period end
(an open-ended `comp` grant) is never due; it leaves by `comp remove` or
`root delete`.

**The sweep.** `serve` runs it at start and then once a day, on the host's
clock. Each sweep logs one `retention_sweep` line with counts per rail and
nothing that names a root. A host deletes nothing until it runs a build with
the sweep; that line at start is how to tell.

**Rows the sweep holds.** An `app_store` row past its 180 days is kept and counted (`held_still_active`), and the line is a WARN, when it is still marked `active` and the newest Apple-signed event stored on it is dated before its period end. Apple never told this service that such a row ended. While a period is really running, everything Apple has signed about it is dated inside it, and whenever this service stores an Apple event on a row it leaves active, it stores any later period that event carries. So no host clock, however wrong, deletes the row of a subscription this service knows to be running. A held row is one whose `EXPIRED` never reached this service. Check it, then delete it by hand:

```
docker compose exec entitlementd proxenos-entitlementd comp list
docker compose exec entitlementd proxenos-entitlementd root delete <hash> --yes
```

A row is not held once this service has stored anything Apple signed about it at or after its period end. That includes a row its own mesh marked `active` again by presenting a strictly newer copy of an ended purchase. It also means that under a host clock 180 days fast, a subscription in Apple's billing retry can be deleted once this service has stored anything Apple signed about it at or after its period end (such as its phone presenting again, or a renewal-status change); it returns when the subscriber taps Restore. The sweep cannot protect what this service was never told. A subscription that lapsed and then resumed at Apple, when no Apple event since the resume has reached this service, has a row that looks ended: it is deleted at its 180 days and returns when the subscriber taps Restore. And a row whose renewal never reached this service is judged by the period it last stored, so after its `EXPIRED` it can be deleted sooner than 180 days after the real end, never later.

A dated `comp` grant has no `inactive` state and is not protected this way: a
clock 180 days ahead deletes it, and `comp add` restores it.

**Deleting a root's rows on request.** `root delete <hash>` lists the root's
rows on both rails and deletes nothing. `--yes` deletes them all, this root's
superseded rows included. If one of them entitles right now the command refuses and says
why: deleting a live row cancels nothing at Apple, the mesh loses its relay
entitlement, and the row returns when the phone next presents the purchase.
`--yes --include-live` deletes it anyway. There is no HTTP route for any of
this. It misses one case: a subscriber who moved their purchase from an earlier
root keeps that root's row, which holds the purchase's Apple id. Until that is
fixed, answer a deletion request with the by-hand procedure in
`docs/prds/release-readiness/owed/t13/80-a-deletion-request-misses-a-moved-subscribers-older-row.md`.

**What a delete leaves behind.** Every connection sets `secure_delete`, so
SQLite zeroes a deleted row's bytes in the database file, indexes included,
and each sweep and each operator delete then empties the write-ahead log,
which held the older page images, and says so when it could not (the next
daily sweep tries again). Two limits: bytes freed by a build from
before this rule were not zeroed and stay until that page is reused, and
nothing here reaches below SQLite (the filesystem, the disk, a host snapshot).

**No backups.** The entitlement database is not backed up today, on either ring, and the host provider's backups and snapshots stay off. A backup would keep rows this service has already deleted. If a host or its database is lost:
- operator grants are re-added with `comp add`;
- a paid subscription's row returns when its subscriber opens the subscription screen in the app and taps Restore: Apple confirms the purchase and the row is created again. It does not return by itself. The app presents a purchase only on Restore, on a new purchase, or at a renewal delivered while that screen has been opened. Until then that mesh has no relay entitlement;
- the issuer key is not in the database (Runbook 2).

Production gets a short-retention backup, proved by a restore drill, before the first paid release: `owed/release-readiness/t13/73`.

**What changes once a row is gone.** Within the 180 days, nothing. After:
- a lapsed root answers `404 unknown_root`, no longer `403
  subscription_inactive`;
- an old artifact for that transaction is a first bind, which Apple's own
  answer refuses (expired or revoked);
- a subscription that resumes after more than 180 days gets a fresh row when
  the phone presents it. A renewal notice that arrives first is dropped
  (`unknown_transaction`), because a notification never creates a row;
- rebinds older than that are no longer visible in `comp list`.

# Runbook 2 — the issuer ceremony

The issuer key is what relays pin. It is generated once, never enters the
repository, never leaves the host it was generated on, and has no backup by
design — losing it means minting a new one and re-pinning, which is a
five-minute config change, whereas a leaked one mints vouchers for every mesh.

```
proxenos-entitlementd keygen \
  --out     /srv/proxenos/issuer.key \
  --pub-out /srv/proxenos/issuer.pub
```

`keygen` writes the seed at mode `0600` at `open(2)` and **refuses to overwrite
an existing file** — there is no flag to force it. It prints the two public
values:

```
issuer_pub_sec1: 04……      (130 hex chars — the 65-byte SEC1 point)
issuer_key_id:   8fc1af……  (8 bytes — the selector stamped into each voucher)
```

**`issuer_pubs` takes FILE PATHS, not hex.** Agora reads each entry with
`std::fs::read` and verifies against those raw bytes, so what you pin is the
`--pub-out` file — 65 raw bytes, world-readable, not a secret. Copy it to each
relay:

```toml
# agora's config, on the relay
[relay.entitlement]
issuer_pubs = ["/etc/proxenos/issuer.pub"]
```

Pasting the printed hex here fails at relay startup with
`read issuer_pub 04……: No such file or directory`. The printed hex is for
eyeballing and for comparing two boxes; the file is what the relay consumes.

`issuer_key_id` is a convenience for eyeballing which key a voucher came from;
relays verify against the pinned **public key**, not the id.

### Rotation

Rotation is three steps in this order. **Steps 1 and 3 restart the relay** —
pins are read once at startup, so there is no reload signal for them (SIGHUP
re-seeds the boot snapshot, not the entitlement config). A relay restart drops
live connections; seats redial, so the cost is a reconnect, not an outage, and
it is why the ordering below matters more than the speed.

1. **Pin both.** Copy the new `issuer.pub` to every relay, add its path
   alongside the old one in `issuer_pubs`, and **restart** each relay. Relays
   now accept vouchers from either issuer.
2. **Rotate the mint.** Point entitlementd at the new key file and restart it.
   Newly minted vouchers carry the new issuer; vouchers already in the field
   keep verifying under the old pin.
3. **Unpin the old.** After the longest voucher validity has elapsed — 7 days
   (`VOUCHER_VALIDITY_SECS`), so wait at least 8 — remove the old path from
   `issuer_pubs` and **restart** each relay.

Doing step 3 early strands every seat holding an un-expired old voucher until
its next refresh. Doing step 1 late rejects every seat immediately.

---

# Runbook 3 — App Store Connect prerequisites

> **STATUS: EXECUTED IN FULL (2026-08-05/06).** Steps 0–5 ran on the personal
> Apple Developer membership (team `9ZFZ9363G2`, throwaway App ID
> `dustin.douglas.TestingPleaseIgnore`); steps 6–9 ran at the byzantion/10.5b
> device leg once 10.6a's public HTTPS deployment existed. The hard gate is
> DISCHARGED: a real sandbox purchase reached an active row and a minted
> voucher, a cancellation stopped the mint (403 `subscription_inactive`), and
> the real Apple-signed JWS are committed under `tests/fixtures/appstore/`
> and consumed by the default-build test suite. Record:
> `docs/prds/byzantion/results/M10.5b.jsonl`; the list below stays as the
> reusable runbook (a production go-live walks it again with the real ids).

Work the list in order; several steps gate the ones after them.

### 0. The bundle id is a one-way claim — use a throwaway one for the rehearsal

App IDs do not move between teams outside an App Transfer (which requires a
shipped app), and reclaiming a deleted pre-release App ID on a different team is
not reliably guaranteed. So the sandbox rehearsal runs under a disposable
identity **outside the `systems.proxenos.` prefix entirely**:

- bundle id **`dustin.douglas.TestingPleaseIgnore`**, and
- a throwaway App Store Connect **app name** (the name is globally unique and is
  reserved at record creation — naming the sandbox record "Proxenos Root" would
  stake that name to the personal team, which is the very claim the throwaway
  bundle id sidesteps).

Avoiding the prefix costs nothing and keeps every option open for the PBC:
whether team B can later register a wildcard `systems.proxenos.*` while team A
holds an explicit id underneath it is the one genuinely uncertain behaviour
here, and the portal's "not available, please enter a different string" error is
commonly hit on exactly that cross-team conflict.

Two riders worth knowing:

- **The real app will use an EXPLICIT App ID, not a wildcard.** Wildcard App IDs
  cannot carry In-App Purchase, push, App Groups, Associated Domains, or iCloud,
  and Root needs IAP plus keychain sharing.
- **The sandbox product ids are NAMESPACED, not identical to production.**
  *(AS-BUILT, 2026-07-27 — this rider previously asked for identical ids.)* The
  rehearsal registered `dustin.douglas.relay.monthly` / `.yearly`. Production
  is `systems.proxenos.relay.yearly` only (§3), and the beta ring
  `systems.proxenos.beta.relay.yearly`. *(Since release-readiness T8.1,
  2026-10-16, a product id must also be in the compiled-in redemption table,
  "Which purchases redeem": the rehearsal ids are not, so a rehearsal purchase
  binds but never redeems.)*

  The original reasoning stands as far as it goes — product ids are unique per
  *account*, so a personal-team claim should not block the PBC team — but the
  instruction it carried ("verify at creation rather than assume") turned out
  to be unsatisfiable: App Store Connect's own tooltip says only *"after you
  use a Product ID for one product, it can't be used again, even if the product
  is deleted"*, and states no scope. Cross-account behaviour cannot be observed
  until the second account exists, which is after the claim would already be
  permanent. When the check is impossible, take the conservative branch.

  So the same rule the throwaway bundle id follows applies here: **stake
  nothing in the `systems.proxenos.` namespace from the personal team.** The
  cost is the one the rider already priced — fixture realism, not correctness.
  entitlementd takes product ids as CONFIG (`--app-store-product-id`), so the
  recorded fixtures and the test policy carry the sandbox ids and agree with
  each other, while production passes the real ones; nothing about the H6 chain
  predicate, which is what those fixtures exist to prove, depends on the
  string.

  The consequence to remember at rehearsal time: product ids live in THREE
  places that must agree (`Subscription.swift`'s `productIDs`,
  `Proxenos.storekit`, and entitlementd's `--app-store-product-id`), so the
  first two need the same **local, uncommitted** treatment as the bundle id
  below. The committed sources keep production.

The bundle-id switch is a **local, uncommitted** `PRODUCT_BUNDLE_IDENTIFIER`
change in the Xcode project; the committed `pbxproj` keeps production. Because
the bundle id is a different keychain access group
(`$(AppIdentifierPrefix)$(CFBundleIdentifier)`), the rehearsal also uses a
**scratch Secure-Enclave root** — which is correct: it binds a throwaway root to
a throwaway transaction and never touches the fleet root's billing state. The
house mesh rides a `comp` row by design.

### 1. Apple Developer Program membership

Confirm at developer.apple.com that membership is active and note the team id.
Enrolling an existing Apple ID as an individual keeps the same team, so an
existing Secure-Enclave root survives enrollment.

### 2. The app record

App Store Connect → Apps → new record, using the throwaway bundle id and name
from step 0. The record is never submitted for review — sandbox IAP does not
require it.

### 3. The subscription group and products

One subscription group with ONE product: the yearly plan at **$9.99 a year**
(ADR 0028's amendment, ratified 2026-10-15; yearly only at launch). Its id is
`systems.proxenos.relay.yearly` in production and
`systems.proxenos.beta.relay.yearly` in the beta app. Product ids are unique
per account and never reusable, so **never register a monthly id**: it buys
nothing here (see "Which purchases redeem").

Add the **14-day introductory offer** to the group.

**Billing Grace Period: OFF.** Turning it on requires grace modelling first
(`future/0264`). With it off, Apple treats a failed renewal as not entitled
during billing retry, which is what the voucher's period-end clamp assumes.

### 4. Paid Applications agreement + tax and banking — ACTIVE

**This is the classic blocker.** Until the Paid Applications agreement is signed
AND the tax and banking forms are complete, StoreKit returns an **empty product
array** in sandbox, with no error and no explanation. If products do not load,
check this before debugging anything else.

### 5. A Sandbox Tester Apple ID

App Store Connect → Users and Access → Sandbox → Testers. Use an address that is
not an existing Apple ID.

### 6. The sandbox Server-Notifications URL

App Store Connect → the app → App Information → App Store Server Notifications.
Sandbox and production have **separate** URL fields; fill in the sandbox one and
leave production empty until go-live. The URL must be public HTTPS — the service
therefore needs to be deployed somewhere reachable before this step means
anything.

### 7. Verify the wiring BEFORE any purchase

```
proxenos-entitlementd appstore \
  --key-id <kid> --issuer-id <uuid> --key-file /srv/proxenos/asc.p8 \
  --bundle-id dustin.douglas.TestingPleaseIgnore --environment sandbox \
  test-notification
# then, a few seconds later, with the token it printed:
proxenos-entitlementd appstore … test-notification --token <token>
```

Apple attempts a `TEST` delivery and then reports what happened. Doing this
first is the only way to learn the URL is wrong while nothing depends on it yet.
The `.p8` API key (App Store Connect → Users and Access → Integrations) is a
secret with the same custody rule as the issuer key: mode `0600`, refused
otherwise.

### 8. The rehearsal itself (10.5)

Sandbox renewals are accelerated — a month is about 5 minutes, a year about an
hour — which is what makes the cancel/lapse arm testable in one sitting:
purchase → notification → active row → minted voucher; cancel → `EXPIRED` →
the next mint refused.

### 9. Capture the fixtures — promptly (sandbox history is kept 30 days)

The rehearsal's real Apple-signed JWS become the committed conformance
fixtures (`tests/fixtures/appstore/`). Capture is post-hoc via the App Store
Server API from a LOCAL build — the deployed service is never instrumented:

```
proxenos-entitlementd appstore \
  --key-id <kid> --issuer-id <uuid> --key-file ~/.proxenos/secrets/AuthKey_<kid>.p8 \
  --bundle-id dustin.douglas.TestingPleaseIgnore --environment sandbox \
  notification-history --from 2026-08-05T00:00:00Z \
  --dump-dir ee/crates/proxenos-entitlementd/tests/fixtures/appstore
# the app-side transaction + renewal artifacts, same directory:
proxenos-entitlementd appstore … status <originalTransactionId> \
  --dump-dir ee/crates/proxenos-entitlementd/tests/fixtures/appstore
# the TEST artifact rides the poll, not history:
proxenos-entitlementd appstore … test-notification --token <token> \
  --dump-dir ee/crates/proxenos-entitlementd/tests/fixtures/appstore
```

Every artifact is verified through the H6 predicate BEFORE it is written, a
failed verification aborts the capture, and an existing file is refused —
a re-run can never clobber a committed fixture.

### Local StoreKit testing (no App Store Connect at all)

`ios/ProxenosRoot/ProxenosRoot/Proxenos.storekit` describes the subscription
group and the introductory offer, so a purchase can be driven entirely
on-device with no app record and no paid membership. Those transactions are
signed by the **Xcode test chain**, which entitlementd accepts only in a
`--features storekit-dev` build — a build that does not compile Apple's
production anchors in at all, so the two can never cross-accept (H6).

**Wiring it up is a manual step, and the file is not referenced by the Xcode
project** (byzantion/10.4b — recorded rather than papered over). To use it:
Product → Scheme → Edit Scheme → Run → Options → StoreKit Configuration →
`Proxenos.storekit`. That selection lives in a personal scheme, not a shared
one, so it does not survive a fresh clone.

There is deliberately **no `SKTestSession` automation**: purchase, refund and
expiry are exercised manually here and for real against Apple's sandbox at the
10.5b rehearsal, which is the arm that actually gates the phase. Automating the
local loop is worth doing when the iOS test suite has a second reason to exist
— today it would be the only consumer of a shared scheme, and a green
`SKTestSession` run proves nothing about Apple's chain.
