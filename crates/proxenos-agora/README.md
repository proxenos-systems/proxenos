# proxenos-agora

The Proxenos **base coordinator** (byzantion/2.1, [ADR 0010]): the embedded
mesh relay, membership distribution over the frozen `SignedSnapshot` format,
and the advisory NodeAddr directory — ONE component, roles config-toggled. A
pure relay and a relay-less LAN coordinator are both just configs.

**Coordinator-only mode is the formalized LAN-only membership-distribution
answer** (byzantion/5.4, `future/0043` §6): a `[coordinator]` section with no
`[relay]` runs membership distribution with zero relay infrastructure. Since
byzantion/5.4 ([ADR 0020]) the coordinator SERVING half is the shared
`proxenos_mesh::coord_server` implementation — proxd embeds the same code
behind `[mesh].serve_coordinator`, so any seat can serve coordination; this
standalone persona remains sufficient for every deployment shape, and the
RELAY half stays here permanently (the public box runs a component with no
credentials, no sandboxes, no capability engine).

**A relay that serves only one local network is not a supported setup.** Seats
there connect directly and find each other by LAN discovery (`lan_discovery`,
off by default on a Mac). For a mesh that stays on one local network, run
agora with no `[relay]` section, or let a seat serve the member list
(`serve_coordinator`). Run a relay where seats outside that network can reach
it. That includes a second network that only routes to the first: LAN
discovery does not cross to it, and an address in a static peer list holds
only until that machine restarts.

**Distribution + naming, never enforcement, never a signer.** Agora holds no
root key and no device keys (only its own transport key). As a mesh member it
holds no capability key and needs none: it serves the same when its own
certificate's capability slot is empty. It verifies ingest
against its pinned anchor as *hygiene* — every consumer re-verifies every
snapshot against its own pinned root under its own explicitly-chosen policy
(H9). The relay half's admission gate and the coordinator half's served
snapshot share ONE verified `Arc<RwLock<AuthorizedSet>>`, in lockstep by
construction.

**Zero-Data-Retention.** Received membership/directory state is RAM-only —
the crate has no persistence API. Boot state is a read-only,
deployment-authored snapshot file (re-read on SIGHUP; the service never
writes it). Restart ⇒ deny-all until re-fed by the deploy channel. The
operational event stream (JSONL) is deployment-configurable; a strict-ZDR
deployment ships it off-box or disables it. Disabling it is only half the
mitigation, because every event is also traced. The journal subscriber
(`src/logging.rs`, `future/0188`) holds three lines no `RUST_LOG` can move:
below `error`, only agora's own targets reach it (an allow-list; iroh and its
network stack write peer addresses into their own warnings); no line prints a
span's fields (iroh's `conn` span carries the client's IP and port); and a
line prints only the fields named in `JOURNAL_FIELDS`, an allow-list of
identity-free names (counts, outcomes, agora's own configuration, its own
`coordinator_id` and its own certificate's dates). A device or slot id
(`peer`, `endpoint_id`, `slot`, …) is never listed, so no field carries one
into the journal, nor does a field a future line adds until someone lists it
(an id written into a message's text is not caught, `future/0188`). Of other
crates' `error` lines, most of those a stranger can cause at will are dropped,
since enough of them could push agora's own lines past the system journal's
rate limit: iroh-relay's `failed to handle connection`, which it still counts,
and iroh's lines about a mapped address it does not know. With the last goes one
rare `RemoteStateActor panicked` line. An accept failure, such as running out of
file descriptors, still prints. So does `Failed to serve connection` from a TLS
relay's plain-HTTP port, which a stranger can also cause: the filter cannot
tell it from a certificate order's error. Access events also trace at `debug`.
Changing any of this is a rebuild: there is no runtime override, by design (the
identifying build for the operator's own relays is release-readiness T8.6's).

**The box clock must be synced before agora starts.** Every install verifies
each member cert against this box's clock. That check refuses:
- a cert whose `not_after` has passed;
- since release-readiness T8.3, a cert expiring beyond the 90-day
  remaining-life ceiling (plus the one-day clock-skew allowance) past the
  clock.

A clock far behind, such as a boot that reads 1970 before time sync, drops
every member at the boot install for the ceiling. Like a seat, agora heals
that on its own for certs minted with `not_before = 0`, as Root mints them:
each sweep tick re-verifies the installed bytes once the clock would admit a
dropped cert, so the members return within one `sweep_secs` (agora's
top-level config key, default 2 s, clamped ≥ 1) of the clock syncing. A hosted
relay does this at most once in 60 s for a mesh, and the check waits for its
turn among the meshes, so there it can take longer. A cert with a later
`not_before` is dropped as not yet valid at such a clock, and that does not
heal.

A clock far ahead drops every member as expired instead, and that does not
heal. The same holds for a forward step while a ceiling heal is pending: the
heal rebuilds at the stepped clock, as a restart at that clock would. No member can deliver a fix, because every member channel into it is
membership-gated: the coordinator closes a non-member, and a boot-seeded slot
never warms. Recovery from a clock that was ahead is one of two things:
- restart agora once the clock is synced;
- deploy a boot file with a GREATER epoch, then SIGHUP.

A SIGHUP of the same file does nothing: identical bytes are already current.

**A membership also ends between installs, when its certificate does.** Agora
judges every member against this box's clock at each new connection, at each
coordinator request and on each sweep, with no skew allowance; the last second
of the certificate still counts. A lapsed member is refused as a non-member,
its relay connections close at the next sweep, and the directory stops listing
it. A single-mesh coordinator session that is idle at the lapse stays open,
served nothing, until its next request or the next install. So a clock that
jumps ahead after an install closes members at once. They are admitted again
when the clock is right, unless a list was installed or a pending ceiling heal
ran in between. On a clock that cannot be read, no member is served.

**When every member of a hosted mesh has lapsed, the relay is closed to that
mesh,** the renewed list included: no member is left to publish it, and a
filled slot does not warm again. While one member is still current, that member
can publish. The ways back (read from the code, not run):
- for any mesh but the boot-seeded one, restart agora: that mesh's slot starts
  empty, so a machine with a current voucher and the renewed list, which must
  name it, can publish the list during the warming window. Every other mesh's
  connections drop too, and every epoch floor is cleared;
- for the boot-seeded mesh, deploy the renewed list as the boot file, then
  SIGHUP (which clears the epoch floors as well). A restart alone does not help:
  its slot never warms;
- if the snapshot door below is on, submit the renewed list there from a
  machine that list names, with a current voucher.

Each machine of such a mesh needs the renewed list copied onto it in any case:
the machines refuse one another too.

The box contract that prevents a wrong clock:
- agora's system unit orders `After=` and `Wants=time-sync.target`;
- a time service sets the clock, such as systemd-timesyncd or chrony;
- only where agora cannot check the clock itself (below), a wait unit is
  enabled, so that the target means "synced": `systemd-time-wait-sync.service`
  for systemd-timesyncd, or `chrony-wait.service` for chrony. Without one,
  `time-sync.target` is reached before the clock syncs.

**Give `systemd-time-wait-sync` a start limit wherever it is enabled.** systemd
ships it with none: while no time service sets the clock, `time-sync.target` is
not reached, and agora is never started. With this drop-in
(`systemctl edit systemd-time-wait-sync`), the target is reached after 3
minutes at most, and agora starts:

```
[Service]
TimeoutStartSec=180
```

**On Linux, agora also checks the clock at its start.** Before it reads the boot
snapshot or binds a port, it asks the kernel whether a time service has
synchronised the clock:
- if so, it starts at once;
- if not, it waits for 5 minutes at most and starts as soon as the clock is
  synchronised. Meanwhile it serves nobody and logs a warning every minute.
  After 5 minutes it starts anyway and logs `THE BOX CLOCK IS STILL NOT
  SYNCHRONISED`: if the clock is far ahead then, every member is dropped, as
  above. There is no setting for this;
- if the box cannot tell, it starts at once and logs that the clock was `NOT
  CHECKED`. Once the box has answered "no", a later question that fails does not
  end the wait.

**Without a working time service, every start takes the full 5 minutes.** The
kernel stops counting a clock as synchronised just under 9 hours after its time
service last set it, or sooner, even while the clock is still right. So a relay
restarted long after its time service stopped waits too. To see what agora will
find, run `timedatectl show -p NTPSynchronized`: `yes` means that it starts at
once.

**A unit with a system-call filter must allow the question.** Agora asks it in a
short-lived child process, so a filter that kills the caller does not take the
relay down, but the clock then goes unchecked. systemd's `@system-service` group
leaves the call out: add `adjtimex` and `clock_adjtime` to `SystemCallFilter=`.
A hand-written filter must also let agora start a child and wait for it.
`ProtectClock=yes` refuses the call whatever the filter allows; a wait unit
(above) is then the only guard.

The check covers the start only, not a clock that jumps later. On macOS and
Windows there is no check.

## The hosted relay box's per-source caps (`[transport]`)

A hosted relay (`[relay.entitlement]`) caps how many live connections one
source holds on its snapshot door when that runs, and may cap them on its
coordinator endpoint (ADR 0028's door amendment, rule 7). The two endpoints
count a source SEPARATELY, each under a key of its own, independent of the
door's table: connections an address holds on the coordinator never spend
its allowance at the door, nor the reverse. Each key is an integer of 1 or
more, or `"off"`.

```toml
[transport]
door_per_source_live_conns = 4   # the door's; absent means 4
```

- **`door_per_source_live_conns`**: absent means 4, a quarter of the door's
  box-wide bound of 16 live connections (a join holds one for about 17 s of
  the door's own deadlines: the 10 s read and 5 s answer deadlines, then up
  to 2 s waiting for the submitter to close; plus its handshake, up to 10 s
  waiting for a turn to have its list checked, and the door's decision, none
  of which the door's deadlines cover). A cap turned on by a re-read counts
  only the connections accepted after it.
- **`coordinator_per_source_live_conns`**: absent, the coordinator is
  uncapped (`COORDINATOR_CAP_WHEN_ABSENT` in `src/config.rs`), as ADR 0028's
  door amendment records: the box's firewall keeps its port closed. In the
  runs of 2026-12-22, fetches by members that dial by relay and directly at
  once failed with a share of 16 or 4, and none failed with the cap off. Set
  it only with a measured basis: a seat over its address's share is refused
  outright, not queued.
- **A source is one IPv4 address, or one IPv6 /64.** Every machine behind one
  address (one NAT, one household, one office, one prefix) SHARES that
  endpoint's allowance. A machine there that floods also refuses its
  neighbours on that endpoint.
- **Only direct connections are counted.** A connection that arrives through
  a relay has no source address of its own and is not counted. Measured: a
  seat dialing with the relay URL and no direct hint arrives relayed and is
  not counted; a dial of the coordinator's address directly is counted, per
  source. Read, not run: a seat with `direct_hints`, or whose relay hint its
  relay ceiling strips, dials directly and so is counted. A source's count
  falls when its connection closes, but no sooner than 3 seconds after its
  handshake ended, unless that finished under a member's key (the door knows no
  members); nothing is kept after.
- **What a refused client sees:** its connection attempt is refused before
  any handshake. The dial fails; nothing on the wire names the cap. A first
  direct attempt from an address not yet proved is answered with QUIC's retry
  first (one more round trip), so a spoofed address cannot spend a real one's
  allowance.
- **Absent table:** both keys' absent values (above).
  `[transport]` on a single-mesh (non-hosted) relay refuses to start.
- **The config refuses unknown keys,** so deploy the binary that knows
  `[transport]` before writing it.
- **To change either without a restart, edit the key and send SIGUSR1**
  (`kill -USR1 <pid>`). SIGUSR1 re-reads these two keys and touches nothing
  else: no slot, no epoch floor, no connection. It takes effect on the next
  connection. **The only confirmation is agora's log line**
  `SIGUSR1: per-source caps re-read (0 = off)` with
  `coordinator_per_source_live_conns` and `door_per_source_live_conns` set to
  the shares now in force; a file that does not read or parse keeps both
  current shares and logs a warning saying so. A file that still parses is
  applied as written, so write the new file in full and move it into place
  rather than editing it where it is while a signal may arrive.
- **SIGUSR1 sent to an agora older than this key TERMINATES it:** such a
  binary has no handler for the signal. Deploy the binary first. SIGUSR1 also
  terminates a single-mesh (non-hosted) agora of ANY version: only the hosted
  loop handles it.
- **SIGHUP and a restart both clear every mesh's epoch floor** (the replay
  guard against a removed machine's older member list), and a restart also
  drops every connection. Do not use either to change these keys.
- Wiring `systemctl reload` to SIGUSR1 is the box's own unit file's choice;
  agora does not set it.

## The hosted relay's ceilings for one mesh

One mesh may hold 512 connections on a hosted relay and one machine 8, or 640
and 16 with those already marked for closing. These ceilings are fixed: no
setting changes them. The journal line `mesh_at_capacity` says that a member's
connection was refused at one of them; it comes at most once a minute for each
mesh, with the number refused since the last such line and no name.

One list that a member publishes may hold 2,048 certificates and 1 MiB. A larger
one is refused, and the relay goes on with the list it has: it relays no machine
that only the new list names, and still relays one that the new list has removed.
After a restart the relay has no list. It then relays no machine of such a mesh,
but for the short time in which it waits for a list, until the list is smaller, or
until a machine brings an older list that fits: the relay then goes on with that one.
The list of the boot file has no such bound. The journal has a `snapshot_rejected`
line whose reason starts with `too large`, at most once a minute for each mesh, with
the number refused since the last such line. A line whose reason starts with `busy`
means that a list had to wait, found no place to wait in, lost its place to a newer
one, or that its check broke off, as when the relay stops. A mesh can have one list
waiting, and it keeps its place in the queue unless a newer one takes it.

**Sessions with the coordinator.** A hosted relay serves 8 of one machine in a
mesh, 512 of one mesh and 2,048 in all. A new one is always served once its connection
is answered (the next paragraph says when it is not). Past a number the
relay closes the oldest one of the same machine in that mesh, of the machine with the
most in that mesh, or of the mesh with the most on the relay. That machine connects
again by itself if it is still there; its own journal calls the close a shutdown of
the coordinator, as when the relay stops. No setting changes the numbers. At debug
level the journal has a `coord_session_replaced` line when a full mesh or a full box
closed one. While the box is full, it has a `coord_sessions_at_capacity` line, at most
once a minute, with the number closed for that since the last such line.

A closed session counts on until its connection is gone. While 8 of one machine in a
mesh, 64 of one mesh or 256 in all are left, the relay leaves a new connection
unanswered, and the machine tries again by itself; past the 256, a mesh that has none
left still gets in. For a connection that comes directly and not by the relay, only the
256 count. The journal then has a line that starts with `dials left unanswered`, at most
once a minute, with the number of attempts since the last such line.

A list of 1 MiB takes about 20 round trips to or from a hosted coordinator, and has
30 seconds: a line slower than about 260 kbit/s does not get it. While a
mesh has several large lists or directory answers under way, some wait for others.

## The hosted coordinator's endpoint is replaced

A hosted relay closes its coordinator's endpoint and binds a new one under the
same key after 450,000 arrivals, and at most once in 2 minutes. An arrival is a
relay connection that the gate lets in, a direct dial to the coordinator whose
handshake finishes, is refused or fails, or a dial by relay whose handshake is
refused, fails or finishes under another key than its relay connection's; one
that the handshake deadline cuts off does not count. The relay connections that
are open at a replacement count again for the next one. An endpoint that closes by
itself is replaced the same way, whatever the count says, at most once in 30
seconds. A single-mesh relay does neither: when its coordinator's endpoint closes
by itself, agora stops with an error.

**What machines see.** Their relay connections, the slots and the revocations
stay. A machine's connection to the coordinator ends, and its next dial reaches
the new endpoint. Until the new endpoint is on the relay, a dial by relay goes
unanswered and the machine tries again.

**The old endpoint leaves the relay first.** agora waits up to 5 s for the
relay to let go of the old endpoint's connection, asks the relay to drop it,
and waits up to 5 s more, until the relay has held none for one second. Then it
binds the new endpoint in any case.

**The lines it writes,** all under `agora` but the last:
- `error` "the coordinator's endpoint closed by itself; binding a new one". The
  new one is bound 30 s after the last bind at the soonest.
- `warn` "the coordinator's endpoint is due for replacement before the gap has
  passed; it waits for the gap's end", with a `count`: 450,000 arrivals came
  less than 2 minutes after the last replacement, or after the start. Once for
  each endpoint.
- `warn` "the relay still holds a connection of the coordinator's old endpoint;
  binding the new one", with a `count`: it was still there when both waits had
  passed.
- `warn` "the coordinator's new endpoint did not bind; trying again", with the
  bind's `error` and the `count` of failed tries in a row. The next try comes
  after 1, 2, 4 and so on up to 30 s. While this line repeats, the relay has no
  coordinator.
- `info` "the coordinator's endpoint was replaced".
- `error` "the coordinator's endpoint has not reached this box's relay: check
  that `[coordinator] relay_urls` names this box's own relay and that the relay
  answers there": 30 s after an endpoint's bind the gate has let in no
  connection of the coordinator, and again every 5 minutes while that holds.
  agora goes on serving. If `relay_urls` names another relay, the connections to
  that relay do not count as arrivals, so the endpoint may not be replaced in
  time. With no `relay_urls` nothing is checked.
- `info` "the coordinator's endpoint has reached this box's relay": once, for an
  endpoint that got the line before.
- `error` "Endpoint dropped without calling `Endpoint::close`. Aborting
  ungracefully.", from the network library, under `iroh::socket`: the close of
  the old endpoint took longer than 3 s. That endpoint ends by itself, within
  about a minute.

Alert on agora's own `error` line, and on "did not bind" when it repeats.

**A hosted relay names one relay address, its own.** With more than one entry
in `[coordinator] relay_urls`, agora does not start. A relay that is running
when its file gets a second entry goes on serving; a SIGUSR1 then re-reads
neither per-source cap and logs the warning `SIGUSR1: config re-read failed;
the per-source caps are unchanged (0 = off)`.

## The snapshot door (`[relay.entitlement.door]`)

A hosted relay may run the snapshot door (ADR 0028's door amendment): a
second endpoint, under a key of its own, that takes a newer root-signed
member list from a machine that list names and offers it to that mesh's
existing, filled slot. It admits nobody, serves no read, and refuses
everything else with one identical answer.

```toml
[relay.entitlement.door]
bind = "0.0.0.0:<the door's port>"                      # one UDP address, its family only
transport_key = "/etc/proxenos-agora/door-transport.key" # the door's own key (64 hex, 0600, owned by agora's user)
```

- **Absent table: no door.** Nothing else changes. The door's key must not
  be the coordinator's; agora refuses to start if it is.
- **The port** is the door's fixed port that joining machines use; change it
  only with the join step. It is not chosen yet: ADR 0028's door amendment
  records it when it is (whether UDP 443 is free on a relay is unrun).
- **One address family:** an IPv4 address serves IPv4 only, an IPv6 address
  IPv6 only (owed t9/59).
- **The bind address:** `0.0.0.0` listens on every IPv4 interface, and the
  endpoint tells a peer the machine's interface addresses; binding one
  specific address narrows what it tells (owed t9/100).
- **The door's per-source cap** is `[transport]`'s
  `door_per_source_live_conns` (above), on at 4 when absent, counted apart
  from the coordinator's.
- **Logging:** each decision is one `door_installed`, `door_already_current`
  or `door_refused` line at `debug` (and in the opt-in JSONL sink), naming
  the submitter's endpoint and
  the slot only, and on a refusal the refusing step's name (e.g.
  `signature`), which identifies nobody; the client's one answer is the same
  whatever the step. At `info`, a `door counts` line when the counts move.
  A door install also logs the store's `snapshot_installed` line with
  `source=door` at `info`; a door candidate refused on its epoch at the
  gate's final check (after its certificate pass) logs the store's
  `snapshot_rollback_refused` line at `warn`, and one refused on its epoch
  before that logs no `snapshot_rollback_refused` line. Neither names the
  submitter.
  Debug is off by default. The opt-in sink writes on the thread that emits: a
  runtime worker or, for a successful answer that took a turn, the blocking
  thread that ran the decision. So a stalled sink can hold a door permit: a
  refusal's after its close, and a successful answer's before it is sent; an
  over-bound refusal's also holds the door's accept loop and its stop (owed
  t9/106). A stalled sink write on a worker inside a handler holds the door's
  stop too: the stop's abort cannot interrupt a synchronous write, and the stop
  joins its handlers. One on the blocking thread does not hold the door's stop,
  but it holds that mesh's turn to check a list and one of the box's, and the
  end of the process still waits for it.
- **To see the address a machine comes from,** watch the door's port on the box
  while that machine tries again. No door line names a source address, at any
  level. This needs tcpdump on the box; where it is not there, installing it is
  the relay operator's own decision.

  ```
  sudo env TZ=UTC tcpdump -n -q -tttt -Q in -i any udp dst port <the door's port>
  ```

  It prints a line for each packet that arrives, with its time in UTC, as in
  agora's log, and the address it came from; also for a machine that is turned
  away before the door decides. Whether the attempt was installed, already
  current or refused is in the next `door counts` line, at most `sweep_secs`
  after the decision (2 when absent).
  It does not tell apart two machines behind one address, or two attempts
  before the same `door counts` line, and it also shows everyone else who uses
  the door meanwhile. **Keep it on the screen:** no `-w` and no redirect, so
  that no address is stored. End it with Ctrl-C. **Never on a free relay:** it
  has no door, and ADR 0028's free-tier amendment (binding rule 9) forbids
  packet capture there.
- **Deploy the binary before writing the table** (the config refuses unknown
  tables). No relay runs the door before its security review.

Everything is behind the `mesh` feature — ON by default since 2026-08-07 (the
ADR 0015 addendum; this crate carries its own `default = ["mesh"]` because
nothing depends on it, so the daemon's default can't reach it via feature
unification). The default `--workspace` gate builds and tests it; plain
per-crate invocations work too:

```
cargo nextest run -p proxenos-agora
cargo clippy -p proxenos-agora --all-targets -- -D warnings
cargo run -p proxenos-agora -- --config agora.toml
```

Minimal relay-role config (`verifier_policy` absent = `Production`):

```toml
root_pub = "/etc/proxenos-agora/root-pub.sec1"
boot_snapshot = "/etc/proxenos-agora/snapshot.bin"
events_jsonl = "/var/lib/proxenos-agora/events.jsonl"

[relay]
http_bind = "0.0.0.0:3340"

[relay.tls]
https_bind = "0.0.0.0:443"
domain = "relay.example.org"
contact = "ops@example.org"
prod_acme = true
cache_dir = "/var/lib/proxenos-agora/acme"
```

With `[relay.tls]` set, the relay also serves QUIC address discovery on UDP
port 7842 at `https_bind`'s IP address; with `0.0.0.0` that is IPv4 only. The
box's firewall must allow UDP 7842 inbound, with a per-source limit on new
flows. agora does not start if it cannot bind UDP 7842 on that address. A
plain-HTTP relay serves no address discovery.

**Keep the coordinator's port closed.** A hosted relay box admits no inbound
UDP but port 7842, and the snapshot door's port while a door runs. LAN
discovery is off there unless its config sets `lan_discovery = true` under
`[coordinator]`, and it stays off. The coordinator listens on a UDP port that
changes at each start, and no seat's settings name that port: a seat's first
dial comes by relay. Before another UDP port is opened, or LAN discovery is
turned on, the coordinator needs a measured bound on direct dials.

**A TLS relay checks the certificate it serves.** With `[relay.tls]` set,
iroh-relay orders and renews the certificate itself: a failed order writes an
`error` line under `iroh_relay::server`, and the journal shows no line for a
successful one, which iroh-relay logs at `debug`. So agora connects to its
own HTTPS listener 10 minutes after it starts and every 6 hours after that,
reads the dates of the certificate it is serving (never the ACME cache, which
holds the private key), and writes these lines under `proxenos_agora::cert`:
- `info` "served certificate", with `not_before`, `not_after` and `renew_at`,
  at the first check and whenever the dates change, so a renewal shows as a
  new line;
- `warn` "certificate renewal overdue" once the renewal point (`renew_at`, a
  third of the certificate's lifetime before `not_after`, when iroh-relay's
  ACME client orders) is 24 hours past, sooner for a certificate that lives
  under 6 days; from 7 days before `not_after` the same line is an `error`. A
  certificate with at most 7 days left when its renewal becomes overdue, as
  a short one can have, reads `error` at once, with no `warn` first;
- `error` "served certificate has lapsed", and `warn` "served certificate is
  not yet valid";
- `warn` "certificate check failed", with a `reason` and the check's `error`
  text, when the read fails. The relay keeps serving.

Every line but "served certificate" repeats at every check while it holds:
the overdue, lapse, not-yet-valid and failure lines. The first check waits 10
minutes after each start, so a relay that restarts more often than that runs
no check. A plain-HTTP relay has no certificate and runs no check. A relay has
the check once it is redeployed from a build that carries it.

**Those lines warn no one unless something reads them.** A deployment that
wants the warning needs one of: an alert to a person on any
`proxenos_agora::cert` line at `warn` or above, and on iroh-relay's ACME
`error` lines; or a check from outside the box that reads the certificate on
the relay's public name and port 443 at least daily and alerts at the same
points. Without one of them the lines can only be read after the fact.

A checker that disconnects right after the TLS handshake, without sending a
request, can be counted by iroh-relay as an errored connection. One was
measured: splice S7 in owed t8/16 drops the request, and under it that count
read 1 (`20261127-003734Z-40278-000000`). A checker that closes TLS cleanly was
not tried. The `failed to handle connection` line that goes with the count stays
out of agora's journal, so an alert on error lines does not fire on such a
checker. That is tested on a plain-HTTP listener. For a TLS one it is read in
iroh-relay 1.7.0, which writes the line in one place for both, so run the
checker once and read the journal.

Once a relay a seat uses serves QUIC address discovery, which an agora relay
does only after it is redeployed from this release with `[relay.tls]` set and
UDP 7842 open, the addresses the seat advertises include its public address
and port. A device can be sent those addresses once its connection to the
seat completes the handshake, which is before the seat refuses a non-member.
A seat running this release leaves a dial that a relay attributes to a
non-member unanswered before the handshake, so a device that reaches it only
through a relay learns none of them (owed release-readiness t8/11); a seat
that predates this release still sends them. A direct dial still completes
the handshake: a device that reaches one of the seat's addresses and its
port, on the same local network for instance, needs nothing else of the
seat's; it learns the seat's endpoint id in the handshake and can still be
sent the others, public ones included (owed t8/13, from a code read of iroh
1.5.0). And a device on the seat's relay that holds the seat's endpoint id
can still tell from a crafted packet that the seat is online (owed t8/15).
Endpoint ids are known to current and former members, to
the relay's operator, to devices on the local network of a seat that announces
itself, and to anyone holding a record that lists them. Two cases are
realistic: a removed member, whose old membership snapshots list every
member's endpoint id; and a device that has shared a local network with a seat
that announces itself, which a seat does by default on every platform except
macOS. How long a relay still admits a removed member's device depends on what
the relay holds: a relay that keeps no membership and checks admission only at
connect (the free relay tier) admits the device until its certificate expires;
a relay that holds the mesh's membership disconnects it once it installs the
snapshot that removes it, unless it also serves another mesh the device
belongs to.

Spec: `docs/prds/byzantion/phase-2-fleet-coordination.md` (the 2.1 milestone
section is the executable spec); normative rules in
`docs/architecture/invariants.md` → "Mesh coordinator & device identity".

[ADR 0010]: ../../docs/decisions/0010-coordinator-open-closed.md
[ADR 0020]: ../../docs/decisions/0020-embedded-coordinator-serving-in-proxd.md
