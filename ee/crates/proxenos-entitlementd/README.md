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
- **`in_time`** — a request's content must arrive within 30 seconds of its
  headers. Otherwise the answer is `408 request_timeout`, and the connection is
  closed. The service's own work, such as asking Apple, does not count.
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
- **`basic*`** — the free relay registration (release-readiness T8.5):
  `basic_routes` (`/v1/basic/*`), `basic` (its limits), `basic_store` (its
  table) and `basic_totals` (two daily totals); see "Free relay registration".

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

The free relay registration is absent in the same way until
`--basic-issuer-key-file` is given; see "Free relay registration".

---

# Runbook 1 — deploy

The image is built from the **repository root**, because `ee/` depends on the
AGPL `proxenos-mesh-cert` by path and that crate inherits its package metadata
from the root workspace manifest:

```
docker build -f ee/crates/proxenos-entitlementd/Dockerfile -t proxenos-entitlementd .
```

The build needs BuildKit. At byzantion/10.6a, Debian's own `docker.io` refused
its `RUN --mount` line; with the `docker-buildx` package installed and
`DOCKER_BUILDKIT=1` set, the build passed.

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

## Free relay registration

A mesh registers itself for the free relays, with its root's signature and no
account (ADR 0028 rules 1, 4 and 6). `--basic-issuer-key-file`
(`PROXENOS_ENTITLEMENT_BASIC_ISSUER_KEY_FILE`) mounts five routes; without it
they do not exist. All are `POST` under `/v1/basic/`. `nonce` reads no body; the
others take one of at most 1024 bytes:

| route | does | answers `200` with |
|---|---|---|
| `nonce` | issues a one-time number, good for 120 seconds | `nonce`, `expires_at` |
| `register` | registers the root, or extends its registration | `outcome: registered`, `expires_at`; or `outcome: already_paid`, and nothing is stored |
| `renew` | extends a live registration, and never creates one | `outcome: renewed`, `expires_at` |
| `delete` | deletes the registration | `outcome: deleted`, whether or not there was one |
| `voucher` | mints a BASIC voucher | `token` |

`register`, `renew` and `delete` carry the root's signature over the number and
over that one action, so a proof for one is refused by the others. A voucher
fetch carries none: the full root key is what it takes, as on `/v1/voucher`.
A BASIC voucher runs 7 days, never past the registration's end, so after a
delete one already fetched still works for up to 7 days. `/v1/voucher` answers a
root that is only registered here as it answers an unknown one.

A refusal's `error` is one of:

| `error` | HTTP | means |
|---|---|---|
| `rate_limited` | 429 + `Retry-After` | over a limit below |
| `unreadable_body` | 413 or 400 | over 1024 bytes, or the body broke off |
| `request_timeout` | 408 | the body did not arrive within 30 seconds |
| `malformed_request` | 400 | not the route's JSON, or a number or signature that is not hex |
| `malformed_root_key` | 400 | not 65 bytes in hex |
| `bad_nonce` | 401 | the number is unknown, used or older than 120 seconds |
| `bad_signature_encoding` | 401 | not a 64-byte `r‖s` signature |
| `malformed_bind` | 401 | the 65 bytes are no P-256 key |
| `bad_pop_signature` | 401 | not this root's signature over this number and action |
| `not_registered` | 404 | `renew`: no live registration |
| `unknown_root` | 404 | `voucher`: no live registration |
| `nonce_capacity`, `busy` | 503 + `Retry-After` | too many callers at once |
| `registrations_full` | 503 | 100,000 are stored |
| `internal` | 500 | a fault here |

**The limits** are constants, not settings; `--rate-limit` sizes the paid
routes' limits only. Per hour:

| | an IPv4 address or IPv6 /64 | an IPv6 /48 |
|---|---|---|
| registrations, renewals and deletes together | 10 | 30 |
| voucher fetches | 60 | 300 |

An action is two requests, its number and itself. As on the paid routes, the
limits need `--trust-forwarded-for` behind the front proxy.

**A second issuer key, for free relays only.**

```
proxenos-entitlementd keygen --tier basic \
  --out     /srv/proxenos/basic-issuer.key \
  --pub-out /srv/proxenos/basic-issuer.pub
sudo chown 10001:10001 /srv/proxenos/basic-issuer.key
sudo chmod 0600        /srv/proxenos/basic-issuer.key
```

**Never pin `basic-issuer.pub` on a paid relay:** whoever got hold of the BASIC
key could then sign paid vouchers that the relay accepts. `serve` refuses to
start when both files hold the same key.

**The front proxy** must forward the five routes and keep no log of them. This
service writes no line there (see "Retention and deletion"), and a proxy's log
would put an address and a time beside each registration. The access log is not
the only one. Caddy keeps no access log unless a `log` directive asks for one,
but it logs its own errors of 500 and above, such as a 502 while this service
restarts, with the caller's address and the path (read in the source of 2.10.2,
`ServeHTTP` in `modules/caddyhttp/server.go`). The lines that stop this are
settled with T8.10, before any deployment.

**An older build does not start on this database.** A build with these routes
adds the registrations' table when it first opens the database, with a BASIC
key or without. A build from before them then refuses to open it, and there is
no backup to go back to ("No backups" below).

**When the failures total rises** (`--metrics-listen`; "Retention and deletion"
has both totals). It does not tell a full table from a fault. A new registration
answered `registrations_full` shows a full table; one answered `internal`, a
fault. While the table is full, renewals, deletes, the vouchers of registered
meshes and everything paid go on; only new registrations are refused.

1. Real growth or a flood? The registrations total shows a slow rise or a jump.
   The rows do not say where they came from.
2. Raise the limit: `MAX_REGISTRATIONS` in a new build, with no new migration.
   Look at the free disk space first: a million rows are about 120 MB, and the
   hourly clean-up needs at least as much again for the write-ahead log (both
   estimated). With more rows it also holds the write lock for longer; past 5
   seconds, paid writes that wait for it fail.
3. Or wait: a row that nobody renews ends after 90 to 120 days.
4. The last resort is to take two settings out of the configuration together:
   `PROXENOS_ENTITLEMENT_BASIC_ISSUER_KEY_FILE` and
   `PROXENOS_ENTITLEMENT_METRICS_LISTEN`. With the second one alone `serve` does
   not start, and the paid routes are down too. With both out, all five routes
   are closed and the paid routes go on. The registered meshes lose the free
   relays within 7 days, as their vouchers run out.

Do not delete a flood's rows by their end date: real registrations of the same
month carry the same one.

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

**Rows the sweep holds.** An `app_store` row past its 180 days is kept and counted (`held_still_active`), and the line is a WARN, when it is still marked `active` and the newest Apple-signed event stored on it is dated before its period end. Apple never told this service that such a row ended. While a period is really running, everything Apple has signed about it is dated inside it, and whenever this service stores an Apple event on a row it leaves active, it stores any later period that event carries. So no host clock, however wrong, deletes the row of a subscription this service knows to be running. A held row is one whose `EXPIRED` never reached this service. Check it, then delete it by hand. `root delete` deletes every row it lists, not the held row alone, so read its listing (the command without `--yes`) first:

```
docker compose exec entitlementd proxenos-entitlementd comp list
docker compose exec entitlementd proxenos-entitlementd root delete <hash>
docker compose exec entitlementd proxenos-entitlementd root delete <hash> --yes
```

A row is not held once this service has stored anything Apple signed about it at or after its period end. That includes a row its own mesh marked `active` again by presenting a strictly newer copy of an ended purchase. It also means that under a host clock 180 days fast, a subscription in Apple's billing retry can be deleted once this service has stored anything Apple signed about it at or after its period end (such as its phone presenting again, or a renewal-status change); it returns when the subscriber taps Restore. The sweep cannot protect what this service was never told. A subscription that lapsed and then resumed at Apple, when no Apple event since the resume has reached this service, has a row that looks ended: it is deleted at its 180 days and returns when the subscriber taps Restore. And a row whose renewal never reached this service is judged by the period it last stored, so after its `EXPIRED` it can be deleted sooner than 180 days after the real end, never later.

A dated `comp` grant has no `inactive` state and is not protected this way: a
clock 180 days ahead deletes it, and `comp add` restores it.

**Free relay registrations.** They have a table of their own,
`basic_registrations`: the root's hash and an end date, nothing else. A
registration lasts 90 to 120 days unless it is renewed; the end is rounded up to
a 30-day grid, so a row does not show the day it was made. `serve` cleans
up before it takes the first request and then every hour, and logs only a
failure: after a `basic_housekeeping_failed` warning, expired rows can still be
there. It deletes the expired ones, writes the others again in the order of
their hashes and empties the write-ahead log, because SQLite's files keep the
order in which rows were written. A copy of the disk can therefore show the
order of the changes since the last clean-up. On a host clock that is far ahead,
the clean-up deletes live registrations, and each of those meshes has to be
registered again from the phone; a registration made meanwhile keeps its late
end.

Without a BASIC issuer key (`--basic-issuer-key-file`, from
`keygen --tier basic`) no mesh can register and `/v1/basic/*` does not exist;
the clean-up runs all the same. Our code writes no log line on those routes, at
any level: a line would put a time beside a sign-up. For the same reason `serve`
switches off the database driver's own line per statement, the warning about a
slow one included, for the paid routes too: both sides open the database with the
same settings. Two warnings about those connections stay, for both sides: the
driver's, when a request waited more than two seconds for one, and ours, when one
came back inside a transaction and was closed, as a dropped request can cause.
The driver also reports a connection that turned out to be broken. None of these
lines says which request.

Two daily totals show part of what the silence hides.
`serve --metrics-listen <address>` answers `GET /metrics` there, in Prometheus'
text form and without a label; it is off unless given. It asks nobody who they
are, so give it a private address, never the one that the front proxy serves.
- `proxenos_basic_registrations_last_day`: new registrations.
- `proxenos_basic_failures_last_day`: internal errors, and registrations refused
  because 100,000 are stored. It does not tell the two apart; "Free relay
  registration" says what does.

In neither: a request refused for load (`busy`, `nonce_capacity`), and possibly a
registration or a failure whose caller left before the answer.

Both are the last FINISHED UTC day, so no single registration gets a time. They
are in memory only: a restart loses the counts of the running day and of the last
finished one, and there is no sample until a day has finished.

The day on which the service starts is not a whole one; after a start shortly
before midnight it lasts minutes. Its new registrations are therefore never
shown. Their first sample comes after the first whole UTC day, and a service that
is restarted every day never shows one. Its failures are shown, counted from the
start. The day on which a clock that ran days ahead is set right is treated the
same way. If the clock is set forward, by hours or by days, the service does not
notice: what is left of that day is then shown as if it were a whole one.

**Deleting a root's rows on request.** `root delete <hash>` lists the rows the
request reaches and deletes nothing: the root's rows on both rails, its free
relay registration, and every row under another root that holds the same Apple
purchase. A subscriber who
moved their purchase between meshes has one under each root it was bound to.
`--yes` deletes them all, or, if one of them needs a flag below, refuses,
deletes nothing and says why: deleting a live row cancels nothing at Apple, the
mesh loses its relay entitlement, and the row returns when the phone next
presents the purchase. Neither flag covers the other's rows:

- `--include-live`: this root's own rows that entitle right now, and its free
  relay registration while that is live;
- `--include-other-root-live`: rows under other roots that are still marked
  `active`, whatever their end date. Such a row is another mesh's purchase,
  which a request for this root does not prove. A period that has just ended may
  already be renewed, with Apple's notice still on its way, and that notice does
  nothing once the row is gone. The flag also deletes a row that really ended but
  whose `EXPIRED` never came.

It does not reach another root's `comp` rows, which hold no Apple id, another
root's free relay registration, or a different purchase bound to another root,
which nothing here ties to the requester. And it finds the rows under other roots only through the Apple ids
that this root's own rows hold: once those rows are gone, by the sweep or by
hand, a request for this root no longer finds the others. A delete also takes
the purchase's count of moves between meshes, which is limited to three in each
paid period: when the purchase is presented again, Apple is asked whether it is
live, and the count starts at zero. There is no HTTP route for any of this.

Use the by-hand procedure in
`docs/prds/release-readiness/owed/t13/80-a-deletion-request-misses-a-moved-subscribers-older-row.md`
in two cases: to delete only this root's rows while another root's row is still
marked `active`, and on a host whose build is older than this. In the first case the
procedure leaves the root's free relay registration in place: run `root delete
<hash> --yes --include-live` afterwards, which then reaches nothing else. An older
build has no `root delete`, or one that misses the rows under other roots: its
`root delete --help` does not list `--include-other-root-live`. In the
procedure's listing, `live` is 0 once a period has ended. Under another root, go
by `status` instead: a row marked `active` there may be a paying mesh's, for the
reason above, so its delete is your decision too.

**What a delete leaves behind.** Every connection sets `secure_delete`, so
SQLite zeroes a deleted row's bytes, indexes included. The zeroed page goes to
the write-ahead log first, and the database file keeps the old bytes until the
log is written back. Each sweep and each operator delete does that and empties
the log, and says so when it could not; the hourly clean-up of the free relay
registrations does it too, so a registration that a phone deletes is out of the
files at the next clean-up that empties the log. Two limits: bytes freed by a
build from before this rule were not zeroed and stay until that page is reused,
and nothing here reaches below SQLite (the filesystem, the disk, a host
snapshot).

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

This runbook is for the key of the PAID relays (`--issuer-key-file`). The key for
the free relays is another one, made with `keygen --tier basic` (see "Free relay
registration"): never pin it on a paid relay, and do not rotate it by the steps
below. Steps for rotating it are not written yet.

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
> Apple Developer membership (team `ABCDE12345`, throwaway App ID
> `<rehearsal-bundle-id>`); steps 6–9 ran at the byzantion/10.5b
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

- bundle id **`<rehearsal-bundle-id>`**, and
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
  rehearsal registered `<rehearsal-monthly-product-id>` / `.yearly`. Production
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

  The consequence to remember at rehearsal time *(AS-BUILT, release-readiness
  R1, 2026-10-12 — this paragraph previously prescribed local, uncommitted
  edits)*: product ids must agree across `Subscription.swift`'s `productIDs`,
  `Proxenos.storekit` (production only) and each ring's entitlementd
  (`PROXENOS_ENTITLEMENT_APPSTORE_PRODUCT_IDS` in `compose.yaml` and
  `compose.beta.yaml`). The app's ids are committed PER RING — one
  `#if PROXENOS_RING_BETA … #else … #endif` block — and a ring is chosen by
  BUILDING it: the `ProxenosRoot Beta` scheme compiles the sandbox ring
  (`systems.proxenos.beta.relay.yearly`, `https://entitlement.beta.proxenos.systems`).
  **Never hand-edit the literals**: checks 4 and 5 of
  `ios/tools/assert-bounded-egress.sh` FAIL on an origin or product id outside
  its pinned arm, and on ids that disagree with the compose files.

The bundle id is committed per ring the same way *(AS-BUILT, R1; the 10.5b
rehearsal's throwaway id was a local, uncommitted `PRODUCT_BUNDLE_IDENTIFIER`
edit)*: Debug and Release carry `systems.proxenos.ProxenosRoot`, Beta carries
`systems.proxenos.ProxenosRoot.beta`, and switching is choosing the scheme —
editing `PRODUCT_BUNDLE_IDENTIFIER` fails check 4. Because the bundle id is a
different keychain access group (`$(AppIdentifierPrefix)$(CFBundleIdentifier)`),
each ring's build also uses its own **Secure-Enclave root** — which is correct:
a sandbox purchase binds a root that never touches the fleet root's billing
state. The house mesh rides a `comp` row by design.
*Superseded 2026-10-26 (operator ruling): the committed ids are now
`systems.proxenos.Root` (Debug, Release) and `systems.proxenos.Root.beta`
(Beta), in the pbxproj, `compose.yaml`, `compose.beta.yaml` and check 4 of
`ios/tools/assert-bounded-egress.sh`; the ids above are R1's as-built.*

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

Add the **14-day introductory offer** to the group. The price is the licensing
ruling's; App Store Connect is the source of truth for it, and this table
follows. The monthly plan is retired: never register a `…relay.monthly` id,
because a product id can never be reused once claimed. (The 2026-08 rehearsal
registered two products, `<rehearsal-monthly-product-id>` and `.yearly`, at the
old prices.)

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
  --bundle-id <rehearsal-bundle-id> --environment sandbox \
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
  --bundle-id <rehearsal-bundle-id> --environment sandbox \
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
project** (byzantion/10.4b — recorded rather than papered over). The shared
schemes `ProxenosRoot` and `ProxenosRoot Beta` (committed by release-readiness
R1) carry **no StoreKit configuration, by design**: `ProxenosRoot` mirrors the
operator's own scheme, which had none, and Beta runs against the App Store
Connect sandbox. For a local run, set the production arm of `RelaySales.offered`
(`ios/ProxenosRoot/ProxenosRoot/RelaySales.swift`) to `true`, since the
production app does not offer the subscription. Then: Product → Scheme → Edit
Scheme → Run → Options → StoreKit Configuration → `Proxenos.storekit`. Keep both
edits out of your commits.

There is deliberately **no `SKTestSession` automation**: purchase, refund and
expiry are exercised manually here and for real against Apple's sandbox at the
10.5b rehearsal, which is the arm that actually gates the phase. Automating the
local loop is worth doing when the iOS test suite has a second reason to exist
— a green `SKTestSession` run proves nothing about Apple's chain.

---

# Runbook 4 — a second ring on the same host

A deployment ring is `{issuer keypair, entitlementd, relay set, app build}`
(`docs/future/0057`). A second ring on this host is a second compose project
with its own issuer key, port, volume and App Store rail. The beta ring's file
is [`compose.beta.yaml`](compose.beta.yaml): project and service
`entitlementd-beta`, `127.0.0.1:8651`, volume `entitlement-beta-data`, keys
under `/srv/proxenos-beta/`, Apple's sandbox, and the beta bundle and product
ids.

The ordered stand-up, with an undo for each step and the decommission, is
[`docs/beta/operator-runbook.md`](../../../docs/beta/operator-runbook.md)
Part A. It is written for the host of its own that the beta ring has had since
W2 (2026-11-10). For a ring that does share a host, do not follow its A7 and
A10 as written: A7 replaces the whole Caddyfile and A10 stops Caddy and deletes
the host, which would take the other ring down. Add and remove only that ring's
own two site blocks there; A7's first block holds for both rings and stands in
the file once. On a shared host, too: copy the Caddyfile before each edit and
run `caddy validate` before the reload; after each start, reload or removal
check the other ring's `/healthz`; and remove only that ring's stored
certificate, since the ACME account is shared. Three rules carry over to any
later ring:

- **Every command names the project and the file**, so a stray command can't
  reach the other ring's database. The service names differ (`entitlementd`
  and `entitlementd-beta`), so a beta `comp add` run against production's
  project fails with "no such service" and writes nothing.
- **Only that ring's relays pin its issuer key.** A beta voucher then cannot
  verify on a production relay, and a production voucher cannot verify on a
  beta relay.
- **An entitlement host is permanent for every build that calls it.** Never
  move or rename an entitlement host (production
  `entitlement.proxenos.systems` or beta `entitlement.beta.proxenos.systems`)
  without keeping the old address serving real responses for as long as
  builds that call it are installed. The app refuses redirects by design
  (`RefuseRedirects` in `ios/ProxenosRoot/ProxenosRoot/EntitlementClient.swift`),
  so a redirect cannot move an installed build: it fails the call. DNS is
  unaffected, so the server behind a name may move; the name itself may not.

---

# Runbook 5 — production to comp-only

Production (`entitlement.proxenos.systems`) runs Apple's sandbox today, with
the byzantion/10.6a rehearsal's throwaway bundle and product ids. It becomes
**comp-only** at the beta stand-up (W2 step 8), and its App Store rail comes
back with the real ids when relay access is sold (ADR 0028 decision 21). The
issuer key stays, so relay pins don't move and no relay restarts.

The live database starts over **empty**, holding only the house root's
`--until never` comp row. The old database, with the rehearsal rows, leaves
the host as the **archive** (kept until the release, then deleted). No backup
is taken afterwards: the database is not backed up today, and production's
backup comes only with `owed/release-readiness/t13/73` ("No backups", under
Retention and deletion). Production is down for the few minutes of steps 2–5:
vouchers refuse, seats retry, and every seat keeps its cached seven-day
voucher meanwhile.

The operator runs this on the host (`proxenos-entitlement-1`). Every compose command
names production's project and file, as Runbook 4 asks: `<P>` and `<F>` are
the two values step 1 prints, and `<V>` is the data volume.

1. **Find the project, the file and the volume.**

   ```
   ! ssh root@<entitlement host> 'docker inspect --format "{{index .Config.Labels \"com.docker.compose.project\"}} {{index .Config.Labels \"com.docker.compose.project.config_files\"}} {{range .Mounts}}{{if eq .Destination \"/var/lib/proxenos\"}}{{.Name}}{{end}}{{end}}" $(docker ps -q --filter label=com.docker.compose.service=entitlementd)'
   ```

   It prints `<P> <F> <V>`.

2. **Stop, and take the archive.** The copied files may land owned by root
   (and `scp` makes them root's too); the undo puts their owner back to the
   service's uid before restoring them.

   ```
   ! ssh root@<entitlement host> 'D=/root/prod-db-$(date -u +%F) && install -d -m 0700 $D && docker compose -p <P> -f <F> stop entitlementd && docker cp -a $(docker compose -p <P> -f <F> ps -aq entitlementd):/var/lib/proxenos/. $D/ && ls -ln $D && sha256sum $D/*'
   ! scp -rp root@<entitlement host>:/root/prod-db-<date> ~/<your archive>/ && shasum -a 256 ~/<your archive>/prod-db-<date>/*
   ```

   The two lists of hashes must match. That copy on your Mac is the archive.

3. **Keep a rollback copy of the compose file, then drop the rail.** In
   `<F>`, delete (or comment out) the three `PROXENOS_ENTITLEMENT_APPSTORE_*`
   lines, the three `PROXENOS_ENTITLEMENT_ASC_*` lines and the `asc.p8`
   mount line. Keep everything else, the issuer mount above all.

   ```
   ! ssh root@<entitlement host> 'cp -a <F> <F>.pre-comp-only'
   ! ssh -t root@<entitlement host> 'editor <F>'
   ! ssh root@<entitlement host> 'diff <F>.pre-comp-only <F>; grep -vE "^\s*#" <F> | grep -cE "APPSTORE_|ASC_|asc\.p8"'
   ```

   The diff shows only those lines; the count is `0`.

4. **Empty the live database.** The archive from step 2 is the only copy of
   the old rows now on the host, besides the volume itself.

   ```
   ! ssh root@<entitlement host> 'docker compose -p <P> -f <F> run --rm --no-deps --entrypoint sh entitlementd -c "rm -f /var/lib/proxenos/entitlement.db /var/lib/proxenos/entitlement.db-wal /var/lib/proxenos/entitlement.db-shm && ls -la /var/lib/proxenos"'
   ```

5. **Start empty, comp the house root, check.** The house root's hash is the
   SHA-256 of its 65-byte public key.

   ```
   ! shasum -a 256 ~/.proxenos/selfhost/state/mesh/root-pub.sec1
   ! ssh root@<entitlement host> 'docker compose -p <P> -f <F> up -d && sleep 5 && curl -fsS http://127.0.0.1:8650/healthz && echo && docker compose -p <P> -f <F> exec entitlementd proxenos-entitlementd comp add <house hash> --until never && docker compose -p <P> -f <F> exec entitlementd proxenos-entitlementd comp list && docker compose -p <P> -f <F> logs --no-color --since 2m | grep -E "serving|app store rail"'
   ! curl -s -o /dev/null -w '%{http_code}\n' https://entitlement.proxenos.systems/v1/voucher -H 'content-type: application/json' -d "{\"root_pub_sec1\":\"$(xxd -p -c 65 ~/.proxenos/selfhost/state/mesh/root-pub.sec1)\"}"
   ! curl -s -o /dev/null -w '%{http_code}\n' -X POST https://entitlement.proxenos.systems/v1/subscribe/nonce
   ```

   Expect all of these:
   - `comp list` shows exactly one row: the house hash, `rail=comp`,
     `until=never`;
   - a `serving` line with the SAME `issuer_pub` as before, and no
     `app store rail enabled` line;
   - the house voucher answers `200`. The body goes to `/dev/null`, so the
     bearer token never reaches the screen;
   - the subscribe route answers `404`: without a bundle id it is not
     mounted at all.

   **Undo (only before step 7):** stop production, remove the new database
   (its `-wal` must not meet the old file), put the archive back, restore
   the compose file and start. After step 6, copy the archive back from
   your Mac first. The
   service runs as uid 10001 in a 0700 directory, so the restored files
   must be 10001's, or it cannot write its database.

   ```
   ! ssh root@<entitlement host> 'docker compose -p <P> -f <F> stop entitlementd && docker compose -p <P> -f <F> run --rm --no-deps --entrypoint sh entitlementd -c "rm -f /var/lib/proxenos/entitlement.db /var/lib/proxenos/entitlement.db-wal /var/lib/proxenos/entitlement.db-shm" && chown -R 10001:10001 /root/prod-db-<date> && docker cp -a /root/prod-db-<date>/. $(docker compose -p <P> -f <F> ps -aq entitlementd):/var/lib/proxenos/ && cp -a <F>.pre-comp-only <F> && docker compose -p <P> -f <F> up -d && docker compose -p <P> -f <F> exec entitlementd proxenos-entitlementd comp list'
   ```

   Expect the old rows back in `comp list`.

   **After step 7** the restored compose file would mount a shredded key
   and name a revoked one, so the rail can't come back. Rolling back then
   means the old database under the CURRENT comp-only file: run the same
   line without `cp -a <F>.pre-comp-only <F> &&`. The rail itself returns only
   when relay access is sold (ADR 0028 decision 21), with its own key.

6. **Clear the host's old copy.** Only after step 5 passes and the Mac's
   archive hashes matched in step 2:

   ```
   ! ssh root@<entitlement host> 'find /root/prod-db-<date> -type f -exec shred -u {} + && rmdir /root/prod-db-<date>'
   ```

   After it, the old rows' only home is your archive, as the PRD's data
   inventory says.

7. **Retire the rehearsal key.** Delete the host's copy, then ⚠ revoke the
   key `GGX4Z26KZB` in App Store Connect and delete its copy on your Mac.
   Revocation is irreversible, so the rail can't come back with that key; it
   gets a key of its own when relay access is sold (ADR 0028 decision 21).

   ```
   ! ssh root@<entitlement host> 'shred -u /srv/proxenos/asc.p8 && ls /srv/proxenos/'
   ! shred -u ~/.proxenos/secrets/AuthKey_GGX4Z26KZB.p8
   ```

   The PRD's custody table expects that key to have no homes afterwards.
   Move `<F>.pre-comp-only` into your archive too and delete it from the
   host; its ASC values name a revoked key.

   The key was revoked on 2026-11-12.
