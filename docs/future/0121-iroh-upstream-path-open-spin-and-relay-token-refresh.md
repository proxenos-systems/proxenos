# future/0121 — two upstream iroh defects: the path-open retry spin, and a relay token that cannot be refreshed live

> **Status:** Open
> **Kind:** defect
> **Severity:** medium
> **Blocking:** Nothing now. Part A was a gate on the first externally-operated seat until 0.27.2 vendored the dedup (`third_party/iroh`, pinned `=1.2.0`; operator ruling 2026-09-28 after the second incident reversed the 2026-09-18 wait-for-upstream ruling). It stays Open while the fix is a vendored patch rather than a released iroh. Part B already ships with a working cure (the endpoint rebind) and gates nothing.
> **First flagged:** Part A — the mac-dev selfhost incident of 2026-09-18 (proxd at 340 % CPU and a 135 GB footprint). Part B — byzantion/10.5a (the voucher-refresh rebind), measured by `proxenos-agora`'s `local_twin` pair.
> **Owner:** founder — both halves are an upstream follow-up with n0.

Both defects live in upstream iroh, not in Proxenos: first measured on
`iroh 1.0.1` (`noq 1.0.1`), both still present in 1.2.0 (`noq 1.3.0`), which
the workspace has built against since 0.27.2 — vendored with the part-A fix.
They are folded into one note because they are one conversation with n0.

## Part A — a blocked path-open is re-queued once per connection, and the retry loop never ends

### What happened (mac-dev selfhost, 2026-09-18)

`proxd-a2215e4` (origin `ci-main`, attested), started 02:43Z. Measured at
18:20–19:19Z, before anything was touched:

| measure | value |
|---|---|
| CPU | 329–346 % across 24 threads |
| memory | physical footprint **135.1 GB** on a 128 GB host (42 GB resident, 93 GB compressed) |
| malloc shape | contiguous `Malloc Large` runs of 1120 / 280 / 75 / 15 × 128 MB — about 140 / 35 / 9.4 / 1.9 GB, each ~4× the last |
| host UDP out | **~42,000 datagrams/s** (`netstat -s -p udp`), 0 "no route" discards |
| packet capture (3.5 s, 200k packets) | 151k packets to ONE LAN peer (odin-dev, `192.168.1.107:33780`); 147k of them exactly 30 bytes; **five QUIC connection IDs at 30,269–30,298 packets each** — lockstep; the peer answering at ~14k/s with 41–42-byte ACKs |
| stack sample (5 s) | one worker 1652/1655 samples inside `RemoteStateActor::open_path_on_all_conns → open_path_on_conn → Connection::side → mutex`; ~12 `noq::ConnectionDriver` tasks in `poll_send → … → noq_udp::send_single → __sendmsg` |
| side effect | every fleet-view pull `dial timed out` from 09:45:30Z (odin-dev) and 09:57:00Z (frigg) until the restart — none before |

Onset was **not** boot. At 09:40:17–18Z both seats logged `Lost connection to
relay server` (an fsn1-side outage, ~7 minutes). CPU time corroborates:
30.4 CPU-hours over 16 h of uptime at ~3.3 cores puts the start ~9 h earlier.

odin-dev — same binary, same relay loss, same route-less-IPv6 warnings, up
2 d 13 h — sat at 1.9 % CPU and 92 MB. It accepts those connections; mac-dev
dials them. Only the client side opens paths.

A `launchctl kickstart -k` of the same binary cured it: 0.9–2.3 % CPU, 28
datagrams/s, 16 MB footprint, all peers and the coordinator back within 10 s,
fleet-view pulls succeeding.

The raw evidence (stack sample, full `vmmap`, the pcap, the since-start log
slice, both capture scripts) is operator-local at
`~/.proxenos/selfhost/logs/spin-evidence-2026-09-18/` on mac-dev.

### The second incident (mac-dev selfhost, 2026-09-28)

`proxd` at `5de83ef7`, still iroh 1.0.1, up since 2026-09-26 23:26Z. The
trigger was NOT a relay outage. At 04:42:07Z mac-dev's own link dropped
(`Lost connection to relay server: Local IP no longer valid`, an empty system
DNS config, `ENETUNREACH`); fsn1 was up. So the exposure is **any relay loss on
a dialing seat**, the seat's own network included — a far commoner event than
an fsn1 outage. A two-minute relay loss the evening before (three `Ping
timeout` losses 20:26:53–20:28:36Z on 2026-09-27) left no spin: not every relay
loss arms it.

The order matched 2026-09-18: fleet-view pulls to odin-dev (`c41d6486`) began
failing `dial timed out` at 04:44:40Z, seven minutes BEFORE the first
`sendmsg … No buffer space available` (`ENOBUFS`, 04:52:05Z). Connections
already held kept working: a warm ssh stream to the same seat moved 26.5 MB at
06:06:50Z while fresh dials to it still timed out. At 06:26:03Z the peer
`ac34b590…` dialed in ~20 connections in a burst (22 registrations in two
minutes; not explained).

Measured before the restart:

| measure | value |
|---|---|
| CPU | 227 % at 06:51Z; 113 % at 07:15Z |
| memory | physical footprint **22 GB** at 06:51Z, almost all `Malloc Large` (~2 h after the first `ENOBUFS`) |
| host UDP out | ~52,600 datagrams/s |
| packet capture (4.2 s, 200k packets) | 47,815 packets/s, 192k of them to ONE LAN peer (odin-dev `192.168.1.107:41923`), 191.5k exactly 30 bytes of UDP payload; **27.7 Mbit/s on the wire** |
| flooding connections | **two**, DCID prefixes `de47b9…` (103k packets) and `7bab91…` (89k) |

The evidence (stack sample, `vmmap` summary, footprint, pcap and the capture
script, the since-start log) is operator-local at
`~/.proxenos/selfhost/logs/spin-evidence-2026-09-28/` on mac-dev. A restart
cured it again.

### Why a detect-and-rebind watchdog cannot cure it

Considered and rejected on 2026-09-28. The wedged `RemoteStateActor` sits in
the retry's synchronous drain (`while let Some(addr) = addrs.pop_front()` over
a queue that grows while it drains, with no `.await` in the loop), so no
cancellation token, `select!` arm or endpoint close reaches it. An endpoint
rebind (the part-B cure) would build a new endpoint beside it and leave the old
actor burning its core and holding its memory, and every seat would reconnect
at once. Only a process restart, or not entering the loop, ends it.

### Mechanism (read from the pinned source, then reproduced)

`iroh-1.0.1/src/socket/remote_map/remote_state.rs`:

1. `open_path_on_conn` (`:1058-1062`): when `open_path_ensure` fails with
   `RemoteCidsExhausted` or `MaxPathIdReached`, the address is `push_back`ed
   onto `pending_open_paths` — no dedup, no bound — and a retry is scheduled
   333 ms out.
2. The retry (`:304-311`) `mem::take`s the queue and calls
   `open_path_on_all_conns` for every entry, i.e. once per connection to that
   remote. Every connection still blocked pushes the address again. With K
   blocked connections the queue multiplies by K per tick.
3. The drain loop never awaits. Once the queue is large the actor never
   returns to its `select!`: it stops handling `AddConnection`, so **every new
   dial to that remote times out** — the "unreachable peer" symptom.
4. Each attempt calls `noq::Connection::open_path_ensure`, which
   `lock_and_wake`s the connection (`noq-1.0.1/src/connection.rs:397`) — the
   mutex contention in the sample — and on failure `noq-proto` queues a
   PATHS_BLOCKED / PATH_CIDS_BLOCKED frame
   (`noq-proto-1.0.1/src/connection/mod.rs:581-590`). One ~30-byte packet per
   connection per queue entry: the lockstep flood in the capture.
5. Nothing brakes the senders: `noq-udp` turns every errno except `EAGAIN`
   into `Ok(())` (`unix.rs:214-227`, including `ENOBUFS`, macOS's
   send-buffer-full signal) and iroh's `Sender::poll_send` rewrites `Err` and
   `Pending` to `Ready(Ok(()))` (`socket/transports.rs:1318-1340`).

What arms it, per the trace-level run of the repro: every FRESH connection hits
`RemoteCidsExhausted` at `AddConnection` (no spare CIDs yet) and schedules the
relay address; the retry opens it on all held connections. While the relay is
down each such retry burns a new path ID on every held connection (path_id 2,
3, 4 … at the dial cadence) until they sit at the cap and fail every tick.
Proxenos supplies exactly that shape: 2–3 held connections per peer plus the
30 s fleet-view pull dial (`crates/proxenos-daemon/src/fleet.rs`).

### Ruled out (each measured, not argued)

- **IPv6 / `EHOSTUNREACH`** — the symptom that started the investigation. The
  `sendmsg error … No route to host` lines are rate-limited holepunch probes to
  peer-advertised addresses; odin-dev logs the same lines and idles. A rig that
  hands route-less v6 candidates to `connect` stays at 0.1 % CPU.
- **Our dial loops** — presence redial backs off 1 s→60 s with an in-flight
  guard; the fleet-view pull is a fixed 30 s tick; no loop of ours touches a
  send path.
- **A dependency bump** — iroh has been 1.0.1 since it entered the lock
  (`b0142ae6`, 2026-07-01).
- **macOS-only** — upstream reports cover macOS, iOS and Windows; the code is
  platform-neutral.

### Reproduction

`crates/proxenos-agora/tests/coord/path_open_spin.rs`,
`relay_outage_does_not_spin` — RAW iroh endpoints, no Proxenos code: an
in-process relay, a client holding three connections to one peer, a short-lived
dial every 0.5 s, then the relay is shut down.

| build | result |
|---|---|
| iroh 1.0.1 (pinned) | **spins** — 45 % then 244 % of one core, 60–70 s into the outage |
| iroh 1.2.0 / noq 1.3.0 (latest, temporary bump) | **spins** — 190 %, 145–150 s into the outage |
| iroh 1.0.1 + `if !pending_open_paths.contains(addr)` around the push | **holds ≤ 6 %** through a 3-minute outage and the recovery |
| iroh 1.2.0 pristine (2026-09-28, the bump commit) | **spins** — 191 %, 145–150 s into the outage (10 % the window before) |
| iroh 1.2.0 vendored + the dedup (0.27.2) | **holds ≤ 4 %** through the outage and the recovery; 213–286 s wall |
| the same, the one-line guard reverted in `third_party/iroh` | **spins** — 178 %, 145–150 s into the outage (11 % the window before) |
| iroh 1.2.0 + upstream PR #4522 at `eaca51d4` (report-only, never committed) | **holds ≤ 3 %**; 218 s wall |

#4522 against 1.2.0: nine of its ten hunks apply; the tenth (its two new
constants, `OPEN_PATH_RETRY_DELAY` and `MAX_PENDING_OPEN_PATHS`) rejects on
context only — upstream `main` has constants 1.2.0 lacks — and was inserted
verbatim. Its own unit-test hunk applied.

The test stays `#[ignore]`d (operator ruling, 2026-09-28): it takes 3.5–5
minutes, and between re-vendors the drift check holds the patched source
byte-for-byte, so a per-PR run would re-prove an unchanged tree. It is run by
hand at every re-vendor, both ways (patch in, patch reverted), and against any
upstream release that claims the fix.

### Upstream state (checked 2026-09-28)

Tracked, unfixed, nothing merged: n0-computer/iroh **#4390** (open since
2026-07-03, `bug`; attributes the regression to v1.0.0 via #4296 wiring
`MaxPathIdReached` into the requeue branch) and **#4509** (Windows, 160 GB);
open PR **#4522** (bound at 64 + dedup + a restructured retry path, +210/−15,
a community author; still no review, last touched 2026-09-10); two earlier
community PRs (#4398, #4414) closed unmerged by their authors. The latest
release, **1.2.0** (2026-09-11), is still affected (the bug site is
`remote_state.rs:1063`, `open_addr` renamed `open_4tuple`).

What the upstream reports do NOT yet carry, and this incident adds:

- the trigger that needs no unroutable addresses: a **relay outage** plus a
  client that keeps opening short-lived connections to a peer it also holds
  connections to;
- the consequences beyond memory: the multi-core spin, the **PATHS_BLOCKED
  flood at a healthy peer** (~43k packets/s here), and the wedged actor turning
  every new dial to that remote into a timeout;
- a standalone repro that fails on **1.2.0**;
- the second trigger (2026-09-28): the seat's OWN link dropping, with the
  relay healthy — any relay loss on a dialing seat, not only a relay outage;
- that the flood comes from as few as two connections, and that fresh dials
  time out minutes before the flood fills the send buffer;
- #4522's numbers on the same repro (above).

### As built: the vendored fix (0.27.2)

Operator ruling 2026-09-28, after the second incident (a commoner trigger, 10
days after the first): vendor rather than wait. iroh 1.2.0 is vendored
pristine under `third_party/iroh` with ONE patch,
`third_party/iroh-pending-open-paths-dedup.patch` — `if
!self.pending_open_paths.contains(open_4tuple)` around the single `push_back`,
the 333 ms retry schedule untouched — wired through `[patch.crates-io]` and
pinned `iroh = "=1.2.0"`. Not #4522: ~70× the diff, unreviewed upstream, a
bigger security review and a harder re-roll. Kept in the build three ways: the
exact pin (a caret plus an unused patch is only a cargo warning), the drift
check (`scripts/check-third-party-drift.sh`: vendored tree == crates.io
tarball + the patch), and that script's lock-source guard (any `iroh` entry in
`Cargo.lock` with a `source =` line fails CI). Normative text:
`docs/architecture/invariants.md`, the iroh pin bullet.

**Advisories are blind to it.** `cargo deny check advisories` does not match a
path-patched crate: on 2026-09-28 (cargo-deny 0.19.8) a local fixture
advisory-db naming iroh < 1.2.1 flagged the registry iroh 1.2.0 and went
silent once iroh resolved from `third_party/iroh`. While the vendor stands,
check each iroh release's advisories BY HAND (the RustSec entries for `iroh`,
`iroh-relay`, `iroh-base` and `noq*` — only `iroh` is vendored, so the rest
stay visible to the lane). `arcbox-vz` and `p9` share the blind spot.

The live rollout (S2 of the plan: canary mac-dev, a real network drop on it,
the mixed-version interop matrix, the rest of the seats, fsn1's agora last)
records its result here.

### On a seat older than 0.27.2

Detection on a seat: proxd CPU in the hundreds of percent with
`netstat -s -p udp` showing tens of thousands of datagrams/s out, typically
some minutes after a `Lost connection to relay server` line. Cure: restart the
daemon (`launchctl kickstart -k gui/<uid>/systems.proxenos.dogfood` on macOS,
`systemctl --user restart proxenos-dogfood.service` on Linux). Exposure: any seat that dials peers, at every relay outage.

Not worth doing on our side: a v4-only bind (quiets the WARN lines, does not
touch the spin), or restructuring the fleet-view pull to reuse a held
connection (lowers the arming rate; any other fresh dial still arms it).

## Part B — a relay `auth_token` cannot be refreshed on a live endpoint; a denied home relay never recovers

### What happens

`RelayConfig::auth_token` (iroh #4205) is read ONCE, at `ActiveRelayActor`
creation. On a running endpoint there is no way to change it:

1. `ActiveRelayActor::new` builds `relay_client_builder` once from the
   token-carrying options (`socket/transports/relay/actor.rs:272`, stored
   `:279`); every reconnect clones the stored builder (`:488`) — so even a
   relay restart re-presents the original token.
2. `Endpoint::{insert,remove}_relay` mutate the map and send
   `ActorMessage::RelayMapChange` (`socket.rs:1236-1256`); the handler only
   schedules a net-report re-run (`:1763`). No actor is stopped.
3. `reap_active_relays` retains handles whose inbox is already closed
   (`actor.rs:1327`) — it cleans up stopped actors, it does not stop them.
4. A denied HOME relay actor never exits: the inactivity arm is guarded
   `if !self.is_home_relay` (`actor.rs:473`, `:646`) and the dial backoff is
   `.without_max_times()` (`:355`). It retries forever with the credential it
   was born with.

This bites exactly where a rotating credential matters — our relay admission
is a ~7-day signed entitlement voucher refreshed daily and minted on demand
when a subscription activates: bind with no credential → denied → fetch a fresh
voucher → `remove_relay` + `insert_relay` with it → nothing happens. The #4205
discussion reads as designed for a long-lived API key, where reading the token
once is entirely reasonable.

Measured on 1.0.1 (the relevant symbols byte-identical in 1.0.2), pinned by
`proxenos-agora`'s
`local_twin::a_live_relay_auth_swap_never_re_authenticates` and
`local_twin::a_relay_side_disconnect_reconnects_with_the_original_token`; the
control is a FRESH endpoint with the same token, admitted immediately.
Unchanged on 1.2.0 (2026-09-28): the whole `local_twin` suite, both pins
included, passes on the vendored 1.2.0 — the vendored patch does not touch
the relay actor.

### What we ship instead

`IrohTransport::rebind` (`crates/proxenos-ipc/src/transport.rs`): rebuild the
endpoint with the same key, ALPNs, admission hook and discovery posture, swap
it under the shared handle, close the old one. It works
(`local_twin::voucher_refresh_rebinds_and_admits_live`) and it is expensive by
construction — every live connection on the endpoint drops to refresh one
relay's token.

### The ask, in preference order

1. `insert_relay` restarts an actor whose config materially changed.
2. An explicit `Endpoint::reset_relay(&RelayUrl)` (or an
   `ActiveRelayMessage::Reconnect`), leaving `insert_relay` as it is.
3. Resolve the token per connection attempt (a closure / `Watcher` as well as
   a `String`) — the most flexible, also covers expiry during a long-lived
   connection, and the largest change.

Even a doc line on `RelayConfig::auth_token` ("read once at actor creation; does
not apply to live actors") would have saved the investigation. Adjacent
upstream: #4319 (home-relay failover in a self-hosted multi-relay fleet) touches
the same actor lifecycle.

The full draft report — tone notes, who authored what upstream, and a repro
snippet ADAPTED from `local_twin` that has not been compiled standalone — is the
operator's `~/workspace/iroh-relay-auth-token-refresh-issue.md`. Compile the
snippet, or trim it to prose, before posting.

## Closing this note

- Part A closes when an upstream iroh release carries the fix, the repro
  passes on it (run by hand — it stays `#[ignore]`d by the 2026-09-28 ruling),
  the vendor, its `[patch.crates-io]` entry and the exact pin are dropped, and
  a selfhost seat has ridden a real relay outage quietly. The vendored fix
  alone does not close it.
- Part B closes when a live token swap re-authenticates without a rebind
  (`a_live_relay_auth_swap_never_re_authenticates` starts failing — its own
  doc says to re-evaluate the rebind then), or is Declined if upstream rules
  the rebind the intended path.
