# future/0121 — upstream iroh defects: the path-open retry spin, a relay token that cannot be refreshed live, and refused remotes that are never pruned

> **Status:** Open
> **Kind:** defect
> **Severity:** medium
> **Blocking:** Nothing now. Part A was a gate on the first externally-operated seat until 0.27.2 vendored the dedup (`third_party/iroh`, pinned `=1.2.0`; operator ruling 2026-09-28 after the second incident reversed the 2026-09-18 wait-for-upstream ruling). Part A is CLOSED as of 2026-11-05: upstream released the same dedup in iroh 1.4.0/1.4.1, and the workspace now builds on registry 1.4.1 (§"As built: upstream's fix", record T13n). The note stays Open for Part B, which already ships with a working cure (the endpoint rebind) and gates nothing, and for Part C (2026-11-17), which gates nothing here: its effect on a hosted relay's coordinator is bounded (owed `release-readiness/t9/66`, Fixed), and what stays open is owed `release-readiness/t9/182`, where the size of the relay's process is Gate RELEASE.
> **First flagged:** Part A — the mac-dev selfhost incident of 2026-09-18 (proxd at 340 % CPU and a 135 GB footprint). Part B — byzantion/10.5a (the voucher-refresh rebind), measured by `proxenos-agora`'s `local_twin` pair. Part C — the relay door build (join-ceremony R2b), 2026-11-17, measured by its heap instruments.
> **Owner:** founder — all three parts (A, B and C) are an upstream follow-up with n0.

Parts A and B live in upstream iroh, not in Proxenos: first measured on
`iroh 1.0.1` (`noq 1.0.1`), both still present in 1.2.0 (`noq 1.3.0`), which
the workspace has built against since 0.27.2 — vendored with the part-A fix.
Part C was found on 1.4.1 and re-read at 1.5.0 (unchanged at each cited line); it is located in
iroh's source, not yet attributed.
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
| packet capture (3.5 s, 200k packets) | 151k packets to ONE LAN peer (odin-dev, port 33780); 147k of them exactly 30 bytes; **five QUIC connection IDs at 30,269–30,298 packets each** — lockstep; the peer answering at ~14k/s with 41–42-byte ACKs |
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
| packet capture (4.2 s, 200k packets) | 47,815 packets/s, 192k of them to ONE LAN peer (odin-dev, port 41923), 191.5k exactly 30 bytes of UDP payload; **27.7 Mbit/s on the wire** |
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

**Corrected 2026-10-01: the held connections were counted, and there were more
than 2–3.** Before 0.28.1, every remote inference request left its
`proxenos/inference/1` connection open on both seats. The dialing seat's held
count toward a peer it routed inference to therefore grew with every request.
Counts are from mac-dev's since-start logs in the two evidence folders, with
ANSI codes stripped:

- **2026-09-18:** 5 `we_dialed` registrations to odin-dev (`718e2d6d`), and no
  `conn_closed` line anywhere in the log. One of the 5 is the presence
  connection (02:44:05Z, followed by its `presence_changed … to=up`). The log
  cannot split the other 4 between inference and the one cached ssh
  connection, because the line names no kind (`docs/future/0138`). Outbound
  `connect{alpn=…}` spans to odin-dev show both kinds open later. The capture
  above counted five lockstep connection IDs.
- **2026-09-28:** at the 04:42:07Z link drop, 21 `we_dialed` connections to
  odin-dev were open. All had been registered since the start 29 h earlier, and
  none had closed. After the presence connection's `keepalive_timeout` at
  04:43:24Z, 20 non-presence connections remained. One closed at 04:52:16Z.
  The other 19 closed together at 04:59:48–51Z with
  `transport_error("timed out")`, alongside the redialed presence connection
  (20 `conn_closed` lines in that burst).

The leak did not cause the spin. The re-queue in steps 1–2 above does, and any
fresh dial arms it. The leak compounded it: step 2 multiplies the queue by the
number of blocked connections K per tick, and step 4 sends one packet per
connection per queue entry. The counted K toward odin-dev was 5, then 21,
where 2–3 was assumed.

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
stay visible to the lane). `p9` shares the blind spot.

### As built: the 0.27.2 rollout (2026-09-28)

Every leg ran on head `cdd25b1a` (PR #413). The seats run the
`branch-bundles.yml` artifacts from run `36401267728` (green on that head, all
five jobs). These are unattested by design: the seats move to the attested
release build after the close. Raw output is operator-local on mac-dev under
`~/.proxenos/selfhost/logs/drop-test-2026-09-28/`.

| seat / box | build | installed | how |
|---|---|---|---|
| mac-dev (canary) | `proxd-cdd25b1` | 09:35:17Z | `selfhost update --from run:36401267728 --accept-unattested`; lkg `5de83ef7` kept as the rollback |
| odin-dev | `proxd-cdd25b1` | 18:48:34Z | the same, detached on the seat; lkg `595e12f` |
| frigg | `proxd-cdd25b1` | 18:50:48Z | the same; lkg `595e12f` |
| fulla | `proxd-cdd25b1` | 18:52:33Z | the run's macOS bundle, hash-checked on mac-dev (`ca889862…`), then `SELFHOST_ALLOW_UNATTESTED=1 PROXD_SIGN_ID=-` (no `gh`, no signing identity by posture, as at 0.27.1); lkg `595e12f` |
| fsn1 agora | sha256 `899dcc9337a62d75fc4cdfe2542a12a98562d7ae77cccf5016ec5e8e5e1e07b1` | 18:57:44Z | built on odin from a clean detached worktree at `cdd25b1a` (`cargo build --release -p proxenos-agora`, iroh from `third_party/iroh`); max GLIBC symbol 2.34 against fsn1's 2.41 |

The canary's first build was a local `selfhost update` (`cdd25b1a`,
09:25:39Z). It was replaced by the bundle because a local build embeds no
guest image, and mac-dev had been sandbox-capable. The matrix ran on both.

**Interop matrix: mac-dev on iroh 1.2.0 / noq 1.3.0 against the 0.27.1
seats on iroh 1.0.1 / noq 1.0.1.** Every row passed on both canary builds.

- mac-dev's fleet-view pulls of odin-dev and frigg: both present and ~23 s
  fresh, 0 `fleet-view pull failed`. The served side logged mac-dev's 30 s
  dials closing `a2a-done`. Not applicable to fulla: it does not advertise
  inference.
- The old seats saw mac-dev `presence_changed … to=up` within 1 s of its
  start. Their own pulls of mac-dev are not applicable: none of them sets
  `use_fleet_inference`, and mac-dev advertises no inference.
- Mesh ssh from mac-dev to odin-dev, frigg and fulla: all fine. No grant
  names mac-dev as a destination, so there is no reverse row.
- Inference to odin's `qwen3.8-flash-next-vllm` answered; `route.decided`
  seqs 366010 and 366826 name device `c41d6486`, node `odin`.
- mac-dev reached `coordinator_connected` 0.8 s after `mesh_started`, with no
  repeating relay loss.

As each further seat moved, the same checks ran between every updated pair.
odin-dev, now on 1.2.0, dialed ssh to frigg and fulla while they were still
on 1.0.1; frigg and fulla saw each updated seat `up` within 1–2 s. After
step 4 all four seats showed the coordinator connected and all 12 peer
paths `direct`.

**The drop test: a real Wi-Fi drop on mac-dev.** The script sampled every
5 s: 2 min baseline, 3 min off, then recovery. The UDP figure is the whole
machine's datagrams out per second; the idle reference above is ~28/s.

| run | build | CPU mean / max % (baseline → off → after) | UDP/s mean (baseline → off → after) | ENOBUFS |
|---|---|---|---|---|
| `run-20260928T174039Z` | 0.27.2 | 0.1/0.4 → 0.5/11.7 → 0.3–0.6/≤12.3 | 8.7 → 0.4 → 7.9–17.3 | 0 |
| `run-20260928T181238Z` | 0.27.1 (control) | 0.9/5.1 → 2.6/6.7 → 0.6–0.7/≤4.9 | 14.1 → 0.4 → 14.4–28.6 | 0 |
| `run-20260928T183109Z` | 0.27.2 | 0.5/2.0 → 0.6/9.4 → 0.1–0.3/≤6.7 | 10.7 → 0.3 → 10.4–33.6 | 0 |

- **No run spun, including the unpatched control.** As expected, a drop
  does not reliably arm the spin; the repro above is the proof, not this
  test.
- **The first 0.27.2 run never got its mesh back.** The relay came back 17 s
  after the network, but the coordinator and peer dials did not, until a
  restart. The control and the repeat recovered in 16–18 s. Filed as
  future/0157; not blocking, by operator ruling.

**fsn1.**
- **Swap:** the running binary (sha256 `33f556f9…3b71`, the 2026-08-10 b4
  build) was kept as `/root/proxenos-agora-pre-0272`, and the new one
  installed `proxenos:proxenos 0755`. `systemctl restart` ran at
  18:57:44.061Z.
- **Config untouched:** `agora.toml`, `transport.key`, `snapshot.bin`,
  `issuer.pub` and `root-pub.sec1` were fingerprinted before the install and
  checked `OK` after the restart.
- **Boot:** `boot-seeded slot loaded (hosted) members=8 epoch=26
  policy=Production`.
- **Relay:** all four house seats re-admitted 0.48–0.54 s after the restart,
  with zero denies for any endpoint. The scratch tenant `13043389…` was not
  online.
- **Coordinator:** the seats saw their old coordinator connections die at the
  30 s QUIC idle timeout (18:58:14–17Z) and reconnected 1.2–1.4 s after that.
  Seat-to-seat presence never dropped.
- **Rollback:** reinstall `/root/proxenos-agora-pre-0272`, then
  `systemctl restart proxenos-agora`.

**Soak, 18:58:41–19:28:10Z.** Quiet on every seat. CPU is proxd's CPU time
over the window; UDP is the whole machine's datagrams out per second, from
counters read at both ends.

| seat | CPU | UDP/s |
|---|---|---|
| mac-dev | 0.5 % | 11.7 |
| odin-dev | 0.5 % | 10.4 |
| frigg | 0.5 % | 8.0 |
| fulla | 0.4 % | 8.6 |

- Zero `dial timed out` and zero ENOBUFS on any seat.
- fsn1's agora sat at 0.9 % CPU and 40 MB RSS.
- **fulla's own link dropped** at 19:02:03Z for ~2 min, unplanned
  (`Local IP no longer valid`, then `Network is unreachable`). It is the
  soak's only event: fulla's peers went `gone` and came back `up` at
  19:04:10Z; its coordinator reconnected at 19:04:16Z. That makes a second
  patched seat that rode a real local link drop, with no spin and no stall.
- At the end, all four seats had the coordinator connected and all 12 peer
  paths `direct`.

**macOS Local Network permission.** Every new proxd build on a macOS seat
raised the Local Network prompt again. That held on mac-dev (Developer ID)
and on fulla (ad-hoc), even with an unchanged `identifier proxd`. Until the
prompt was answered, the seat reached its LAN peers only through the relay
(~310–390 ms instead of ~5 ms). Nothing in proxd's own log shows this; the
system log's `LocalNetwork` lines do.

### On a seat older than 0.27.2

Detection on a seat: proxd CPU in the hundreds of percent with
`netstat -s -p udp` showing tens of thousands of datagrams/s out, typically
some minutes after a `Lost connection to relay server` line. Cure: restart the
daemon (`launchctl kickstart -k gui/<uid>/systems.proxenos.dogfood` on macOS,
`systemctl --user restart proxenos-dogfood.service` on Linux). Exposure: any seat that dials peers, at every relay outage.

Not worth doing on our side: a v4-only bind (quiets the WARN lines, does not
touch the spin), or restructuring the fleet-view pull to reuse a held
connection (lowers the arming rate; any other fresh dial still arms it).

### As built: upstream's fix, registry iroh 1.4.1 (2026-11-05)

n0-computer/iroh **#4551** ("fix(iroh): bound pending_open_paths while a
connection is stuck", merge `43e232fb`, 2026-10-06) closed #4390. It is in
1.4.0 (2026-10-20) and 1.4.1 (2026-10-21) and not in 1.3.0 (2026-09-28).
Despite its title it is not a bound. Its diff is the dedup this note
vendored, line for line: `if !self.pending_open_paths.contains(open_4tuple)`
around the one `push_back` (`remote_state.rs:1086` in 1.4.1), with the 333 ms
schedule untouched. So the open question going in, whether a bound alone
would stop the per-tick CPU and the PATHS_BLOCKED flood, never arose.

The repro, on odin under the fleet lock, panoptest 0.6.0-dev suite
`discriminate-ignored` (added for this run, because `discriminate` selects
no `#[ignore]`d test):

| build | run | verdict |
|---|---|---|
| splice S1 (`778d13b07daee287`): registry iroh 1.2.0, no patch | `20261105-225741Z-3207751-000000` | MET, 1 selected / 1 failed: 220 % of one core at `[relay-down 29]`, ~145 s into the outage |
| the head: registry iroh 1.4.1 | `20261105-230054Z-3222809-000000` | VIOLATED (the control), 1 selected / 1 passed: every window under the 80 % threshold |

The workspace dropped `third_party/iroh`, its patch, the `[patch.crates-io]`
entry and the exact pin. It now requires `iroh = "1.4.1"`, a caret floor:
1.4.1 rather than 1.4.0 for the rustls-webpki update (#4624). Normative text:
`docs/architecture/invariants.md`, the iroh bullet. The drift check keeps
guarding `p9` and no longer names iroh. iroh is now visible to `cargo deny
check advisories` (`future/0172`, the 2026-11-05 note). A mixed fleet, 1.4.1
seats beside 1.2.0 seats and relays, interoperates: panoptest
`iroh-interop-matrix` run `20261106-010053Z-28067-000000` MET, 16/16 cells
(all 20 datagrams each) and 4/4 negative controls (`tools/iroh-interop`, at
a9a1f2da; record T13n).

**Deviation from the closing condition below.** "A selfhost seat has ridden
a real relay outage quietly" is met on the vendored 1.2.0. That was this
same guard, byte for byte, and mac-dev and fulla rode real link drops on it
(§"As built: the 0.27.2 rollout"). It is not yet met on a 1.4.1 build,
because no seat runs one: the fleet rollout is a separate operator decision.
The first seat on 1.4.1 that rides a relay or link loss is the live check,
and a spin there reopens Part A.

**The floor moves to 1.5.0 (2026-11-24, PR #876).** The workspace now requires
`iroh = "1.5.0"`; the guard is at `remote_state.rs:1086` in 1.5.0 too. On mac-dev, panoptest
`discriminate-ignored`, at da1f7e1a: the control at registry 1.5.0,
`20261125-034728Z-69443-000000`, VIOLATED, 1 run / 1 passed; registry 1.2.0 still fails it,
`20261125-035116Z-73450-000000`, MET, 1 run / 1 failed at `[relay-down 29]` (record T13t; the
failing excerpt is in
`docs/prds/release-readiness/results/transcripts/T13t/splice-failures.txt`).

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
the relay actor. Unchanged on 1.4.1 (2026-11-05): both pins and
`voucher_refresh_rebinds_and_admits_live` pass on registry 1.4.1, so the
rebind is still the cure. 1.4.0 touched relay reconnects only to keep
receive outputs and retry after dropped messages (#4573); a live token swap
still never re-authenticates.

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

## Part C — a refused remote stays registered; nothing prunes it

Added 2026-11-17 by the operator's direction (rr-iroh-0121-update-1). The
held state is LOCATED in iroh's source and measured, but NOT yet attributed:
no heap profile has been taken, and most of the bytes are not in the map named
below.

### Read from source (iroh 1.4.1, re-read at 1.5.0: unchanged)

- A finished handshake is registered with the socket BEFORE the
  after-handshake hook runs (`endpoint/connection.rs` :346-362). A remote the
  hook rejects is already registered.
- Registration inserts the remote's endpoint id into a two-way address map
  (`socket/mapped_addrs.rs` :317-366, called from `socket/remote_map.rs`
  :377). The map has no removal function.
- The per-remote actor ends after 60 s idle. Pruning inactive endpoints is a
  commented-out TODO (`socket/remote_map.rs` :48-51).

### Measured (mac-dev, Darwin, loopback, 2026-11-17)

An endpoint that refuses a stream of strangers, each with a fresh key, holds
about **2.1 to 2.5 KB per refused key** after 90 s idle. That was not released
within a 13-minute run. Two endpoints were measured: a hosted relay's
coordinator (4000 refused keys per cycle, seven cycles, live heap from
1,024,453 B to 62,879,397 B) and the relay's snapshot door. The held state
follows distinct keys, not ports: one key re-dialed from fresh ports left
6 B per handshake. The map above is far smaller than 2.2 KB per id, so most of
the bytes are held somewhere not yet located.

The Proxenos side is every endpoint that completes handshakes it then refuses.
The hosted relay's coordinator is bounded: its endpoint is replaced after a
count of arrivals (owed `release-readiness/t9/66`). The door, a seat's endpoint
in proxd and the size of the relay's process are owed `release-readiness/t9/182`.

### For the conversation with n0

The ask, once attributed: prune or remove a remote's registration when its
connection is rejected by the after-handshake hook, or when it has been
inactive past a bound (the commented-out `MAX_INACTIVE_NODES`). Until it is
attributed, the report is the measurement and the source reading above.

## Closing this note

- Part A closes when an upstream iroh release carries the fix, the repro
  passes on it (run by hand — it stays `#[ignore]`d by the 2026-09-28 ruling),
  the vendor, its `[patch.crates-io]` entry and the exact pin are dropped, and
  a selfhost seat has ridden a real relay outage quietly. The vendored fix
  alone does not close it.
  **Closed 2026-11-05** on iroh 1.4.1, with the deviation stated in §"As
  built: upstream's fix": the outage ride is on the identical vendored guard,
  and the first 1.4.1 seat's ride is still owed.
- Part C closes when an upstream iroh release releases a refused or inactive
  remote's state, and the coordinator measurement above, repeated on that release, shows the
  live heap returning after the idle. Owed t9/66 closed on its own terms.
- Part B closes when a live token swap re-authenticates without a rebind
  (`a_live_relay_auth_swap_never_re_authenticates` starts failing — its own
  doc says to re-evaluate the rebind then), or is Declined if upstream rules
  the rebind the intended path.
