# Changelog

Notable changes to Proxenos, newest first. The workspace follows SemVer and is
pre-`1.0`: a phase close bumps the minor, and patches carry fixes between
closes ([`docs/versioning.md`](docs/versioning.md)).

**Maintenance.** A user-visible change adds one fragment,
`changelog.d/<slug>.md`, in the commit that makes it: what changed, and what an
operator has to do about it ([`changelog.d/README.md`](changelog.d/README.md)).
There is no Unreleased section. The commit that bumps the workspace version
runs `node tools/release/changelog.mjs assemble <version> <date>`, which moves
the fragments under a new `## <version> — <date>` heading with their PR links.

## 0.31.1 — 2026-12-18

This patch carries the release-readiness work merged to `main` since 0.31.0 (165 PRs), ahead of the source release; no phase closes. [`docs/versioning.md`](docs/versioning.md) has the summary.

### Added

- **A trademark policy, `TRADEMARKS.md`.** It says how forks, packagers and
  others may use the Proxenos name and logos.
  ([#943](https://github.com/proxenos-systems/proxenos/pull/943))
- **`proxenos-test-client sandbox attach --raw` runs a program with the guest
  terminal set raw before any input is sent,** so a program on the other end
  can use attach as a byte pipe. The output filter is off and the exit record
  goes to stderr; the guest needs `sh` and `stty`.
  ([#916](https://github.com/proxenos-systems/proxenos/pull/916))
- **A TLS relay warns in its journal before its certificate lapses.** agora
  reads the certificate it serves every 6 hours and writes `warn`, then
  `error`, lines under `proxenos_agora::cert` once a renewal is overdue; alert
  on them (agora README).
  ([#879](https://github.com/proxenos-systems/proxenos/pull/879))
- **A hosted relay caps live connections per source address,** counted
  separately on its snapshot door and its coordinator endpoint.
  `[transport] door_per_source_live_conns` (absent: 4) and
  `coordinator_per_source_live_conns` each refuse a source's next direct
  connection on that endpoint before any handshake; machines behind one
  address share each allowance. SIGUSR1 re-reads both.
  ([#867](https://github.com/proxenos-systems/proxenos/pull/867))
- **A hosted relay can run the snapshot door** (`[relay.entitlement.door]`),
  off unless configured: it installs a newer root-signed member list from a
  machine that list names, into that mesh's existing slot.
  ([#867](https://github.com/proxenos-systems/proxenos/pull/867))
- **`proxd identity`, `proxd join` and `proxd leave` add a machine to a mesh
  without hand-copied files.** `identity` makes the machine's keys and shows
  what the phone needs; `join` checks the phone's files, asks you to type the
  root key's 16 characters, installs them and shows a join code; `leave`
  removes what `join` installed. Stop the daemon first. The phone app does
  not yet have the add screen, the pasted block or the join code's entry.
  ([#856](https://github.com/proxenos-systems/proxenos/pull/856))
- **`proxenos-entitlementd root delete <hash>` deletes one mesh root's rows.**
  It lists them first, deletes with `--yes`, and refuses a row that still
  entitles unless `--include-live` is given.
  ([#832](https://github.com/proxenos-systems/proxenos/pull/832))
- **A sandboxed agent can now see why it was refused.** A refused egress
  CONNECT names its reason (`403 Forbidden (proxenos: <reason>; why:
  /run/proxenos/egress-refusal)`), that file keeps one line per host group and
  reason, never a host, and every key the sandbox's SSH agent lists points at
  `/run/proxenos/agent-refusal`.
  ([#812](https://github.com/proxenos-systems/proxenos/pull/812))
- **The LLM Root beta build shows a banner on every screen and sheet.**
  Its icon is purple (production: blue). The app also gains a
  privacy manifest, and `ios/tools/archive.sh` archives and exports either
  ring.
  ([#759](https://github.com/proxenos-systems/proxenos/pull/759))
- **The phone app's subscription screen links the Terms of Service and the
  Privacy Policy.**
  ([#759](https://github.com/proxenos-systems/proxenos/pull/759))

### Changed

- **A coordinator now limits the size of a directory entry.** An entry may be
  up to 1,024 bytes and name up to 16 services. A larger one is refused, and
  the member's earlier entry stays.
  ([#961](https://github.com/proxenos-systems/proxenos/pull/961))
- **LLM Root's approval review is shorter, with each change in full one tap
  away.** It opens on its own screen, and gains an icon guide and a list of
  the members that stay the same.
  ([#958](https://github.com/proxenos-systems/proxenos/pull/958))
- **The `ee/` directory's license is v1.1: view and study only.** Any other
  use of the commercial tier needs a written agreement, and it takes no
  contributions. The AGPL core is unchanged.
  ([#943](https://github.com/proxenos-systems/proxenos/pull/943))
- **A seat removed from a mesh now sees its old peers time out over a relay,**
  where it used to see them refuse it, and backs off its redials to them. Its
  mesh status shows that those peers revoked it only if their closing of its
  connections reached it; when that close is lost, as on the fleet's own
  removal test, or when the seat was offline then or has restarted since, it
  shows them as it would offline peers (owed t8/14). Direct dials still show
  the refusal.
  ([#880](https://github.com/proxenos-systems/proxenos/pull/880))
- **Seats now carry their fleet operations on `proxenos/stoa/1`.** Pool views
  and peer audit reads move off `proxenos/a2a/1`, and their audit rows are
  `mesh.stoa_requested` and `mesh.stoa_served`. Upgrade every seat in a mesh
  together: until then, seats on different versions cannot see each other's
  models.
  ([#878](https://github.com/proxenos-systems/proxenos/pull/878))
- **SSH-agent forwarding between seats moves to `proxenos/ssh-agent/1`, and
  `[mesh].serve_agent` is now `serve_ssh_agent`.** A config that still holds
  `serve_agent` refuses to start. Upgrade every seat in a mesh together: until
  then, seats on different versions cannot forward SSH-agent requests to each
  other.
  ([#878](https://github.com/proxenos-systems/proxenos/pull/878))
- **The relay answers QUIC address discovery on UDP 7842 whenever
  `[relay.tls]` is set,** so seats can learn a public address for a direct
  link. Open UDP 7842 in the relay's firewall; agora does not start if it
  cannot bind that port (crates/proxenos-agora/README.md).
  ([#874](https://github.com/proxenos-systems/proxenos/pull/874))
- **A seat checks the member list again at every mesh request.** A removed or
  lapsed member gets no answer, SSH at `enforce = "audit"` included. The log
  has one warning per connection, and the audit log no refusal row.
  ([#864](https://github.com/proxenos-systems/proxenos/pull/864))
- **The daemon locks its state directory before it reads anything.** The lock
  is a small file beside the state directory, so the account must be able to
  create files in its parent. Stop an older daemon before running a newer one,
  `proxd join` or `proxd leave`: it does not take this lock.
  ([#856](https://github.com/proxenos-systems/proxenos/pull/856))
- **`selfhost` signs macOS builds with the company Developer ID by default.**
  A Mac without it fails at the sign step before anything is swapped: import it,
  or set a non-empty `PROXD_SIGN_ID`, which always wins.
  ([#847](https://github.com/proxenos-systems/proxenos/pull/847))
- **entitlementd deletes a subscription row 180 days after its paid period
  ends.** A row Apple never reported as ended is held for the operator. After
  a delete a lapsed root answers `unknown_root`, a resumed subscription returns
  only when the phone restores it, and old rebinds are no longer listed.
  ([#832](https://github.com/proxenos-systems/proxenos/pull/832))
- **The mesh no longer falls back to public DNS resolvers.** proxd and the
  relay resolve relay hostnames through the system's nameservers only; while
  those fail, relayed connections wait and direct ones keep working.
  ([#832](https://github.com/proxenos-systems/proxenos/pull/832))
- **The mesh transport moves to upstream iroh 1.4.1, retiring the vendored,
  patched 1.2.0.** Upstream now carries the same fix for the relay-loss CPU spin.
  1.4.1 seats interoperate with 1.2.0 seats and relays.
  ([#816](https://github.com/proxenos-systems/proxenos/pull/816))
- **The desktop app's logo, favicon and app icon are the symbolon mark.**
  The Fleet pane names the phone app "LLM Root".
  ([#814](https://github.com/proxenos-systems/proxenos/pull/814))
- **`mesh-root compose-request --new <petname>` no longer mints keys on its
  own.** Each `--new` takes `--adopt <petname>` (the keys in `--artifacts`;
  missing public files are back-filled) or `--mint <petname>`, and a refused
  run writes no key.
  ([#808](https://github.com/proxenos-systems/proxenos/pull/808))
- **`coord-publish publish` now states its baseline and stops at exit 4 when
  a publish revokes.** Pass `--previous` (the snapshot agora's boot file
  holds) or `--no-previous`; a revoking publish needs `--target
  hosted|self-hosted` and names its durable step until `--durable-confirmed`.
  ([#808](https://github.com/proxenos-systems/proxenos/pull/808))
- **A direct recipe can no longer reach a model server on the host's
  loopback.** Its base URL's destination is refused at registration, and a
  name resolving to loopback is refused at connect. Use the broker, or bind
  the server on the host's LAN address and set the destination's private opt-in.
  ([#787](https://github.com/proxenos-systems/proxenos/pull/787))
- **Recipes and network grants may no longer name `localhost`.** Registering,
  updating or issuing a destination that is `localhost`, a name under it, or a
  loopback or link-local address literal is refused. A stored row still lists,
  survives edits elsewhere, and is refused when it would connect.
  ([#787](https://github.com/proxenos-systems/proxenos/pull/787))
- **A recipe launch whose client goes away before its sandbox create begins
  no longer creates it.** This covers both the direct and the job launch: the
  launch stops and revokes the grants it minted. A create already under way
  (or one the client leaves just as it begins) still finishes; destroy that
  sandbox by hand.
  ([#782](https://github.com/proxenos-systems/proxenos/pull/782))
- **The phone app is named "LLM Root" on the home screen ("LLM Root Beta"
  for the beta build).** Its icons are the symbolon mark, blue for
  production and purple for the beta.
  ([#759](https://github.com/proxenos-systems/proxenos/pull/759))
- **LLM Root now signs member certificates for 90 days, not 30.** A
  validity-only ceremony is needed about four times a year; certificates
  signed by an older app build keep their 30 days.
  ([#759](https://github.com/proxenos-systems/proxenos/pull/759))
- **A new relay row in the ceremony composer starts with `https://`.** It is
  the only scheme a relay may use; a full address pasted after it keeps
  its own prefix, not two.
  ([#759](https://github.com/proxenos-systems/proxenos/pull/759))
- **LLM Root accepts a ceremony request with a member that holds no
  capability key.** A new member's row now says whether it holds one (with
  the key's first 16 hex characters) and shows 16 characters of its
  endpoint. A request that would drop the key of a member it keeps is
  refused. A request that removes a member and adds its endpoint back as a
  new member is not refused when the key changes: the new member's row
  warns when the key is dropped, replaced by another, or added where the
  removed member held none. A removal and a re-add in two separate requests
  are not warned.
  ([#759](https://github.com/proxenos-systems/proxenos/pull/759))
- **The phone app's subscription screen shows the period beside the price and
  says the subscription renews automatically and where to cancel it.** An
  introductory offer is called free only when it is a free trial.
  ([#759](https://github.com/proxenos-systems/proxenos/pull/759))

### Fixed

- **A coordinator now limits how long it waits for one peer.** In single-mesh
  mode, reading a request and writing its answer get 30 seconds each, as in
  hosted mode once a connection has named its mesh; in both modes, so does a
  notice. It closes a connection that passes the limit. In single-mesh mode,
  agora checks the member list again before it answers.
  ([#961](https://github.com/proxenos-systems/proxenos/pull/961))
- **LLM Root's approval review no longer cuts lines at larger text sizes.**
  ([#958](https://github.com/proxenos-systems/proxenos/pull/958))
- **An attach whose program echoes a large input back no longer stalls.**
  The daemon's per-sandbox control channel and its attach relay each read
  while they send, so 4 MiB echoes now complete on the AVF, Firecracker and
  Linux container tiers.
  ([#929](https://github.com/proxenos-systems/proxenos/pull/929))
- **`proxenos-test-client sandbox attach` keeps reading the program's output
  while it sends input**, so the client no longer stalls itself when a program
  echoes its input back.
  ([#925](https://github.com/proxenos-systems/proxenos/pull/925))
- **A Firecracker sandbox whose creation fails at its audit record can no
  longer finish its handshake.** If the VM's stop could not be confirmed, its
  pending handshake stayed armed, so it could still be sent its credentials.
  The handshake is now withdrawn before the stop, and the error says the
  sandbox may still be running.
  ([#889](https://github.com/proxenos-systems/proxenos/pull/889))
- **Agora now stops in order on SIGTERM, as it does on an interrupt.** On Unix, a
  stop signal sent while it is still starting is held until its run loop takes
  it. When the relay ends on its own, agora exits with an error and does not
  shut the relay down again.
  ([#867](https://github.com/proxenos-systems/proxenos/pull/867))
- **A hosted relay no longer installs a snapshot into a slot it has just
  pruned.** Pruning now leaves a slot alone while an install there is in
  progress, removing it on a later pass, and an install refuses a slot pruned
  since its early check. Before, it could land there and raise that mesh's
  replay floor from state nothing serves.
  ([#857](https://github.com/proxenos-systems/proxenos/pull/857))
- **On macOS and Linux, `proxenos-ssh dial` no longer outlives a killed or
  crashed ssh.** It exits once nothing reads its output any more, instead of
  holding a mesh stream and the remote session until the remote side
  next sent something. A pipeline that reads `dial`'s output now also ends
  `dial` as soon as its reader exits.
  ([#843](https://github.com/proxenos-systems/proxenos/pull/843))
- **Narrowing a network grant that still carries a `localhost` row works
  again.** Attenuating a grant issued before `localhost` destinations were
  refused no longer fails because of that row, as long as the narrowed grant
  keeps it unchanged; the row is still refused when it would connect. Adding or
  changing a `localhost` row is still refused.
  ([#801](https://github.com/proxenos-systems/proxenos/pull/801))
- **An egress name that does not resolve within 30 seconds is refused.** The
  sandbox gets `502 Bad Gateway`, and the attempt is recorded as
  `dns_resolution_failed`, as for any name that does not resolve. Before, the
  sandbox waited for the host's own DNS timeout, which can be two minutes.
  ([#801](https://github.com/proxenos-systems/proxenos/pull/801))
- **macOS sandboxes no longer leak descriptors and a thread per lifecycle.** Each AVF sandbox left
  three descriptors and one thread in proxd until a restart, which could exhaust a busy seat. proxd now
  reaches Virtualization.framework through its own crate, `proxenos-avf`.
  ([#796](https://github.com/proxenos-systems/proxenos/pull/796))
- **A macOS sandbox whose creation fails at its audit record no longer keeps
  running.** If writing the `sandbox.created` audit row failed after the VM had
  started, the create returned an error but left the VM running with its
  network policy in place, unlisted to the caller. The VM is now stopped, its
  network policy released and its pending handshake withdrawn; if the stop
  cannot be confirmed, the error says the sandbox may still be running.
  ([#788](https://github.com/proxenos-systems/proxenos/pull/788))
- **A `*.` egress destination no longer matches malformed names.** A CONNECT
  host such as `.github.com` or `x..github.com` is refused like any name outside
  the policy, instead of matching `*.github.com`.
  ([#787](https://github.com/proxenos-systems/proxenos/pull/787))
- **A restarting backend answers 503 with `Retry-After`, not 404.** While a
  model's backend is known but down (its probe failed on this seat, or a mesh
  peer reports it unreachable), the inference endpoint answers `503` with
  `Retry-After: 60`, so a client that retries 5xx rides out the restart. A
  model that was removed, disabled here, or never registered still answers
  `404`. Each such refusal logs a WARN naming each down backend and its model.
  Requests through an exact model id, an alias to one, or an `Any` alias such
  as the default `proxenos/default` get the 503; a class alias such as
  `proxenos/mid` still answers `404` while its backend is down. An `Any` alias
  does not count a down backend on a mesh peer that is offline.
  ([#786](https://github.com/proxenos-systems/proxenos/pull/786))
- **A Linux container sandbox whose create fails at its audit write and whose
  stop finds nothing to kill stays tracked.** Its row stays active with its
  supervisor and wall clock, instead of being closed orphaned.
  ([#773](https://github.com/proxenos-systems/proxenos/pull/773))
- **On Windows, `proxenos-ssh dial` no longer outlives a dead ssh.exe.** It
  exits when its input closes. The reported hang, where ssh.exe itself never
  exits, is not fixed yet; a piped Windows `dial` now loses replies sent after
  its input ends.
  ([#767](https://github.com/proxenos-systems/proxenos/pull/767))
- **A Linux container sandbox whose create fails at `pidfd_open` is stopped
  and closed when proxd can confirm the stop.** Otherwise its row stays
  active for the next start's reconcile.
  ([#766](https://github.com/proxenos-systems/proxenos/pull/766))
- **Destroying a Firecracker sandbox can no longer signal a recycled PID.**
  `destroy` sends its SIGKILL through a pidfd opened at spawn and watches that
  pidfd to confirm the VMM died. A host that lacks pidfd support (Linux 5.10+)
  no longer offers the micro-VM tier: the startup line names the reason.
  ([#762](https://github.com/proxenos-systems/proxenos/pull/762))
- **LLM Root's approval screen shows what you approve exactly as it is.** A
  relay's address was cut to fit one line, and at large text sizes
  addresses, names and confirmation words could wrap with added hyphens
  that look like part of them.
  ([#759](https://github.com/proxenos-systems/proxenos/pull/759))
- **LLM Root's approval screen shows a removed member's confirmation words
  whole.** They were cut to their first four characters.
  ([#759](https://github.com/proxenos-systems/proxenos/pull/759))
- **LLM Root asks for Face ID once, not once per renewal, after a
  subscription renewed while the app was closed.** It binds only the newest
  queued renewal and finishes the older ones unbound.
  ([#759](https://github.com/proxenos-systems/proxenos/pull/759))

### Security

- **Local-network discovery packets can no longer make proxd or a standalone
  coordinator reserve large amounts of memory.** hickory-proto moves to 0.26.2
  (RUSTSEC-2026-0491 and four smaller parser fixes). A small crafted packet from
  the same network made the process reserve about 18 MB, by the advisory's
  figure. mDNS discovery is on by default in proxd on Linux and Windows with
  `[mesh]`, and in the coordinator on every platform; a Mac with
  `lan_discovery = true` is affected too.
  ([#954](https://github.com/proxenos-systems/proxenos/pull/954))
- **A deeply nested inference request body no longer aborts proxd.** serde_json
  moves to 1.0.157 (RUSTSEC-2026-0650). A body nested deeply enough, from a
  sandbox, any local client or, with `serve_inference` on, an admitted fleet
  peer, overflowed the stack while it was parsed, stopping the daemon. Now the
  daemon refuses it: a sandbox or local client gets a `400`, and a fleet
  peer's request is refused as malformed.
  ([#949](https://github.com/proxenos-systems/proxenos/pull/949))
- **On macOS, a mesh key file or state folder with an access-list entry allowing
  another user is now refused.** The refusal prints the `chmod` command that
  clears the entry.
  ([#948](https://github.com/proxenos-systems/proxenos/pull/948))
- **On Windows, a mesh key file owned by any account but proxd's own, SYSTEM or
  Administrators is now refused.** The refusal prints the `icacls /setowner`
  command that makes this process's account its owner.
  ([#948](https://github.com/proxenos-systems/proxenos/pull/948))
- **A voucher token over 4096 characters is refused before it is decoded.** Paid
  relays and seats both check the cap, so an oversized token costs no decode.
  ([#948](https://github.com/proxenos-systems/proxenos/pull/948))
- **The mesh transport moves to iroh 1.7.0, with post-quantum key exchange by
  default.** Seat-to-seat connections and a seat's connection to the relay now
  offer the hybrid X25519MLKEM768 first and keep X25519 for older peers, so
  1.5.0 and 1.7.0 seats and relays interoperate while the fleet updates. 0.31.0
  shipped iroh 1.2.0, and no interop run between 1.2.0 and 1.7.0 is recorded,
  so update every seat and relay. Relays take it when redeployed, seats when
  updated; relay protocol v3 stays off (owed t8/19).
  ([#946](https://github.com/proxenos-systems/proxenos/pull/946))
- **`cookie` moves from 0.18.1 to 0.18.3 (GHSA-8wcq-xq25-7fhm, private cookie
  nonces that can repeat in forked processes).** The desktop app's `tauri`,
  `tauri-runtime` and `wry` pull `cookie`. For `proxenos-app --features
  desktop` on all targets, `cargo tree -e features -i cookie` lists only
  `cookie feature "default"`: the `private` and `secure` features are not
  enabled.
  ([#936](https://github.com/proxenos-systems/proxenos/pull/936))
- **Every seat now refuses a mesh member whose certificate has expired, and a
  seat stops talking to a coordinator the member list drops.** Before, a member
  whose certificate lapsed after its member list installed kept its connections
  and stayed admitted until a newer list installed or the seat restarted, and a
  seat kept fetching from, and re-feeding, a configured coordinator that a
  newer list had removed. Now each seat refuses a lapsed member's new
  connections and closes its open ones within one poll interval (5 s by
  default). A relay checks a member's expiry when a member list installs, but
  does not yet re-check it between installs: it can keep serving a member whose
  certificate lapsed since, and its coordinator can keep sending that member the
  member lists, until a newer member list installs there, the relay restarts or,
  on a hosted relay, the mesh's entitlement lapses (owed t13/111). The seat logs
  each lapse, and it
  logs an error naming the remedy when every other member has lapsed: once that
  happens no member list can reach it over the mesh, so the new one is copied
  onto each seat as its snapshot file. A coordinator client parks while its
  coordinator is not a member and comes back when a later list names it. A
  capability envelope signed by a member whose certificate has lapsed is
  refused. When a seat's own certificate lapses, the seat stops authorizing on
  both planes: under the enforcing posture (`on`) its local grant verdicts,
  signing at its own agent door included, are denied
  (`subject_seat_not_member`), and it refuses every envelope addressed to it
  that reaches clause 4 (`audience_mismatch`), until a new member list with a
  fresh certificate installs from its snapshot file.
  ([#891](https://github.com/proxenos-systems/proxenos/pull/891))
- **Revoking an ssh dial capability now ends the host ssh sessions opened with
  it.** A session into another fleet seat opened through `proxenos-ssh` kept
  running after its dial capability was revoked from another session, until
  either side closed it. It now closes: the client exits 255 and prints a
  line starting `proxenos-ssh: relay closed: capability_revoked` on stderr. A
  revoke that lands while the dial is still connecting refuses the dial. A
  dial capability minted with an expiry also ends its session at the expiry
  (`capability_expired`); `proxenos-ssh` mints its own without one.
  ([#890](https://github.com/proxenos-systems/proxenos/pull/890))
- **A mesh handshake that never completes no longer holds an inbound slot
  without end.** An inbound handshake not complete after 30 s now fails and
  frees its slot, so stalled handshakes no longer stop a seat or the relay's
  coordinator from taking connections (release-readiness t13/108). A peer that
  keeps opening new handshakes can still fill the slots (owed t13/109).
  ([#887](https://github.com/proxenos-systems/proxenos/pull/887))
- **A seat leaves a dial that a relay attributes to a non-member unanswered,**
  before the handshake, so a device the seat does not admit gets none of its
  address candidates through a shared relay (release-readiness t8/11). Each
  seat is protected once it runs this release. Two limits remain: a device
  that dials the seat directly needs only one of its addresses and its port:
  it learns the seat's endpoint id in the handshake and can still be sent the
  others, public ones included (owed t8/13); and a prober on the seat's relay
  can still tell the seat is online (owed t8/15). A member's relay dial to a
  seat that has not yet installed the membership that adds it is also left
  unanswered: within the same dial a later retransmit can connect, and past it the
  dialer waits out its redial backoff, where it used to be refused (owed t8/18).
  ([#880](https://github.com/proxenos-systems/proxenos/pull/880))
- **The mesh transport moves to iroh 1.5.0.** It carries upstream's fixes for
  relay frames that let one admitted member disconnect another, a bound on the
  relay handshake, and a macOS receive spin. Relays take it when redeployed,
  seats when updated; 1.4.1 and 1.5.0 interoperate. A relay first runs the new
  certificate-renewal client at its next renewal (owed t8/16).
  ([#876](https://github.com/proxenos-systems/proxenos/pull/876))
- **A seat's address candidates can reach a dialer the seat then refuses at
  admission,** its public address included once its relays serve QUIC address
  discovery. Who can do it is in crates/proxenos-agora/README.md. This release
  closes it for a dial that arrives through a relay (release-readiness t8/11);
  a direct dial remains (owed t8/13).
  ([#874](https://github.com/proxenos-systems/proxenos/pull/874))
- **Bun in every guest image no longer trusts `emSign ECC Root CA - G3`.**
  Bun moves to 1.4.4, whose bundled roots match Node 24.22.1's, and the image
  build refuses a Bun that bundles a distrusted root. Update proxd on every
  seat: the new images unpack on its next start.
  ([#869](https://github.com/proxenos-systems/proxenos/pull/869))
- **A mesh key file owned by another user is now refused.** On Unix, every mesh
  key load (proxd's and agora's transport keys, the capability key) refuses a
  key file whose owner is not the user the process runs as, as it already
  refused one readable by group or others.
  ([#867](https://github.com/proxenos-systems/proxenos/pull/867))
- **A mesh member with no capability key can now only coordinate.** A seat
  refuses every connection it dials, and closes its live ones when it loses its
  key. Each seat enforces this once it runs this release, so update them all.
  ([#864](https://github.com/proxenos-systems/proxenos/pull/864))
- **The virtualized tier now accepts only Firecracker v1.16.2 or a later v1.16
  release.** v1.16.0 and v1.16.1 carry CVE-2026-122192 / GHSA-48ww-rqpp-2mgm;
  our VMs do not meet its conditions, so this is hardening. Bundles ship
  v1.16.2; an override pointing at an older VMM loses the tier until it is
  unset or points at one of those.
  ([#842](https://github.com/proxenos-systems/proxenos/pull/842))
- **Updater signatures now bind the app version.** Each updater tarball is
  signed with its version (`--app-version`), and the app refuses an update
  whose signature names a different version than the manifest announces, or
  none (`requireSignedVersion`). This closes the replay of an older signed
  release under a newer version number before any release has shipped.
  ([#819](https://github.com/proxenos-systems/proxenos/pull/819))
- **Dependency security refresh: P-256/P-384/P-521 move to RustCrypto 0.14,
  tokio to 1.53.3, zstd to 0.13.4.** This clears RUSTSEC-2026-0385, -0386,
  -0387 on signing keys, -0391, -0398, -0403 and -0410; the Linux folder
  picker drops zbus (RUSTSEC-2026-0370, -0371, -0372).
  ([#807](https://github.com/proxenos-systems/proxenos/pull/807))
- **A sandbox on a Linux host can no longer create namespaces through
  `clone(2)`.** The container and Firecracker seccomp filters now refuse
  `clone` with any `CLONE_NEW*` flag with `EPERM`, as they already did
  `unshare`; fork and threads are unchanged. macOS and Windows guests run
  no in-guest seccomp and are unchanged.
  ([#803](https://github.com/proxenos-systems/proxenos/pull/803))
- **The vendored `arcbox-vz` is gone, so `cargo deny` sees the macOS VM binding.** `objc2-virtualization`
  is a pinned registry dependency, which the advisories lane checks; the vendored crate was invisible to it.
  ([#796](https://github.com/proxenos-systems/proxenos/pull/796))
- **The desktop app's updater moves off the vulnerable `zip` 4.6.1
  (GHSA-m665-v7pm-7grj).** `tauri-plugin-updater` 2.14.1 with `zip` 9.0.5;
  the Tauri runtime moves to 2.12. The updater verifies an update's signature
  before it unpacks it, and only a Windows build parses zip.
  ([#791](https://github.com/proxenos-systems/proxenos/pull/791))
- **Hosted-inference grant verdicts now name the sandbox that asked.** On a
  seat with `[grants]` armed, each `grant.allowed` and `grant.denied` row for a
  hosted inference request that arrived over a sandbox's inference channel
  carries that sandbox; before, the row named no one, and the sandbox could
  only be inferred from the adjacent `route.decided` row. A request through the
  host loopback listener still names no one, because that listener does not
  authenticate its caller. When a seat's grant set goes stale, each sandbox
  refused now gets its own `grant_set_stale` row per window, for hosted
  inference and SSH signing, instead of one shared row per class, which for
  hosted inference named no one and for SSH signing named whichever sandbox was
  refused first.
  ([#790](https://github.com/proxenos-systems/proxenos/pull/790))
- **Capability revocations now name who revoked them.** Every
  `capability.revoked` audit row from `RevokeCapability`, a failed recipe
  launch's cleanup or a session close carries the capability's owner and the
  revoking session; direct revokes used to carry no actor at all. A session
  close whose revocation of one grant fails now still revokes the rest, and a
  cascade whose audit row fails still records its other rows.
  ([#788](https://github.com/proxenos-systems/proxenos/pull/788))
- **Egress now judges the address an allowed name resolves to.** A name that
  resolves to loopback, link-local (cloud metadata), `0/8`, multicast or
  broadcast is refused, and a private LAN address only for a destination with
  the new `allow_private_addresses` opt-in (`recipe allow-private`). An
  unresolvable name is now refused before `allowed` (`dns_resolution_failed`),
  still answering `502`.
  ([#787](https://github.com/proxenos-systems/proxenos/pull/787))
- **A recipe launch submitted as a job now stops granting authority when its
  client goes, and a revoke now also revokes a child attenuated during it.**
  Once the session that submitted a launch closes, the launch can issue no new
  grants: a launch still before its first grant stops there, one mid-create
  leaves its sandbox running without network, SSH-agent or credential
  authority, and a running setup command is stopped. Before, the launch issued
  live grants after the session had closed, and an attenuation that read its
  parent just before a revoke could save a live child just after it.
  ([#778](https://github.com/proxenos-systems/proxenos/pull/778))
- **Revoking a sandbox's egress authority now ends its open tunnels.** A
  `RevokeCapability`, the session close that revokes a launch's grants, or the
  capability's expiry now cuts every live egress connection admitted under it,
  `.mesh` SSH sessions to other fleet seats included. Before, only new
  connections were refused.
  ([#761](https://github.com/proxenos-systems/proxenos/pull/761))
- **A relay entry with an invisible or non-ASCII character is refused before
  it is composed, shown or signed.** Its address must be in canonical spelling,
  with a host that is a DNS name or an IPv4 address, and its name and region
  lowercase ASCII. A repeated name or address is refused too, the same way on
  the phone, in the app and at signing; each refusal names the entry by its
  position. ASCII look-alikes (`fsnl` for `fsn1`) still pass: read an added
  relay row carefully.
  ([#759](https://github.com/proxenos-systems/proxenos/pull/759))
- **Guest images no longer trust the compromised eMudhra CA keys.** Every
  guest image (the Linux base image and the macOS, Firecracker and Windows
  guests) now ships Node 24.22.1, which drops `emSign ECC Root CA - G3` and
  refuses the eight compromised intermediates by key, and Debian's
  `ca-certificates` 20250419+deb13u1, which distrusts `emSign ECC Root CA -
  G3` and `AAA Certificate Services` (each of the eight compromised
  intermediates is cross-signed by AAA). System tools in a sandbox (curl,
  git, anything that reads `/etc/ssl/certs`) therefore fail TLS to a server
  whose only chain runs through AAA. The image build now fails if a guest's
  system store or its Node regains either root, or its Node is older than
  24.22.1. The same check covers the roots bundled in Bun; the guests' Bun,
  now 1.4.4, bundles neither. Proxenos does not control the harnesses and
  packages you install in a sandbox: one that bundles its own trust list (a
  native binary such as Claude Code's, or a Python package with its own CA
  bundle) keeps the roots it shipped with, so update your sandboxed
  harnesses to releases that drop the eMudhra roots. Update proxd on every
  seat: the new images unpack on its next start.
  ([#718](https://github.com/proxenos-systems/proxenos/pull/718))

## 0.31.0 — 2026-10-23

### Added

- **On Windows, `ssh_agent_forward_seat` opens the host agent door, and
  `proxenos-ssh enable --identity-agent` points OpenSSH at it.** The door is
  the pipe `\\.\pipe\proxenos-agent`; `enable` writes it as
  `IdentityAgent "//./pipe/proxenos-agent"`.
  `enable` says on success that the pipe was found by name only, its owner
  not checked. A non-default `--pipe` goes into both hooks as
  `//./pipe/<name>` too (OpenSSH's KnownHostsCommand parser folds `\\`), and
  a `--pipe` that is not a local pipe path is refused by `enable` and by both
  hooks. So is a pipe name Windows would open under another name: a `/` in
  it (with its `.` and `..` segments) or a trailing dot or space; every
  client that dials proxd or the HCS helper refuses such a name before
  opening anything. A proxd started with `ssh_agent_forward_seat` unset WARNs when
  another process holds the door's pipe name, since a leftover
  `IdentityAgent` line would send it your `.mesh` agent requests.
  ([#619](https://github.com/proxenos-systems/proxenos/pull/619))

### Changed

- **A grant-set file proxd cannot read while it runs is now recorded.** On a
  poll, a file that is there but was not read keeps the installed set as
  before, and now also logs a warning and appends `grant.set_rejected` with
  the new reason `custody_refused` (Windows: the file, or its directory, is
  owned by, or grants, another account) or `read_failed` (any other failed read, such as
  permissions on macOS or Linux, or on Windows a file another program still
  holds open or locked at a second poll), once per refused file and again
  when the file changes, rather than every poll. A revocation copied in
  unreadable no longer goes unnoticed until the next restart refuses.
  ([#619](https://github.com/proxenos-systems/proxenos/pull/619))
- **proxd now refuses to start when its mesh snapshot or grant set exists
  but cannot be read**, on every platform; only an absent file still means
  "none yet". On Windows, a file another process holds open is retried for
  about a second first.
  ([#619](https://github.com/proxenos-systems/proxenos/pull/619))
- **On Windows, `ssh_agent_socket` takes a named pipe.** Set it to
  `\\.\pipe\openssh-ssh-agent`; any other configured shape now refuses
  startup, and an inherited non-pipe `SSH_AUTH_SOCK` (Git Bash's) is
  ignored instead of refusing it. A configured pipe name Windows would
  rewrite before opening it (a `/`, or a trailing dot or space) refuses
  startup too, since it can reach a pipe on another machine; and an agent
  pipe whose open stalls answers as unavailable after about two seconds
  instead of holding the request, and holds proxd's exit for at most that
  long. An agent pipe that exists but refuses proxd's account (as when
  another account holds its name) is warned once, not only at startup.
  ([#619](https://github.com/proxenos-systems/proxenos/pull/619))
- **On Windows, `[mesh] serve_agent = true` now serves `proxenos/agent/1`
  instead of refusing startup.** Name the agent with a top-level
  `ssh_agent_socket = '\\.\pipe\openssh-ssh-agent'`; a peer is still refused
  unless a signed grant names it. It refuses from a network logon (an SSH
  session), where the agent signs nothing. proxd now refuses a state
  directory granting anyone but its account and SYSTEM, or whose DACL is not
  protected with both entries inherited by files and subfolders at every
  depth, and refuses a `state.db`, its `-wal`, `-shm` or `-journal` file or
  `config.toml` granting anyone else (`config.toml` judged on the handle it
  is read through, before startup uses it); a directory it creates is set
  that way, and an existing one is migrated by hand. It refuses the same of
  the mesh root, snapshot and grant set and the directory holding each (at
  startup by not starting, at a later poll by keeping the installed set,
  with a WARN), and of `ssh\host-pins` (the pin read fails). Copy mesh files
  into place: a move keeps the old DACL. An `ssh\host-pins` an elevated
  proxd wrote is now refused; reset it with
  `icacls <state>\ssh\host-pins /reset`. A configured path whose
  directories are all absent is judged by its first existing ancestor, and
  refuses startup if that grants anyone else (a drive root).
  ([#619](https://github.com/proxenos-systems/proxenos/pull/619))
- **On Windows, `[mesh].ssh_host_keys_dir` absent now means
  `C:\ProgramData\ssh`, and the exposure scanner checks Windows seats.** The
  loopback-sshd runbook gains a Windows section with a dead-man script; the
  Windows known_hosts defaults have no reader yet.
  ([#619](https://github.com/proxenos-systems/proxenos/pull/619))

### Fixed

- **Linux: proxd creates the YubiKey factors directory.** On a fresh seat
  proxd makes `<state_dir>/approval/factors`, owner-only, when it starts, so
  the runbook's `mkdir` step is needed only where the directory is missing. `enroll`
  still refuses a directory that group or others can write to.
  ([#735](https://github.com/proxenos-systems/proxenos/pull/735))
- **On Windows, another local account can no longer stand in for proxd's
  pipe.** Its clients (`proxenos-ssh`'s `.mesh` hooks included) refuse a pipe
  that any account but LocalSystem or their own serves, naming that account
  (so proxd refuses an HCS helper service installed under an `--account`
  other than LocalSystem; a helper run in an elevated console by proxd's own
  user owns its pipe as that user and is still reached); and the pipe no
  longer frees its name for a moment after a failed client connect or a
  cancelled accept, nor drops a client that connected as an accept was
  cancelled. A pipe that cannot stand up its next instance retries every
  100 ms with one warning, instead of spinning a core and logging a warning
  per attempt. If the host agent door's accept loop ever ends while proxd
  is running, proxd logs an error and shuts down (exiting non-zero) rather
  than keep serving with the door's pipe name free for another process.
  ([#619](https://github.com/proxenos-systems/proxenos/pull/619))

## 0.30.0 — 2026-10-22

### Added

- **Linux: an AppArmor profile lets container sandboxes run on Ubuntu 24.04+.** The AppImage writes
  one for your proxd to `~/.local/share/proxenos/apparmor/proxd`; load it once with the `sudo`
  commands a failed container create prints (with the container tier on, proxd's startup line
  names them too), then restart proxd. It lifts Ubuntu's unprivileged-user-namespace restriction
  for proxd and the programs it starts (and for anything running as you that replaces that
  binary), unlike setting the sysctl to 0. The default virtualized tier never needed it.
  ([#715](https://github.com/proxenos-systems/proxenos/pull/715))
- **A `recipe.updated` audit row records what each edit changed.** It names
  every changed field, with old and new values for the security-relevant ones
  (tier, egress, mounts, credentials, inference target, limits).
  ([#691](https://github.com/proxenos-systems/proxenos/pull/691))
- **proxd reports its Linux sandbox mode and guarantee at startup.** One log
  line says root or rootless and what holds the sandbox rootfs read-only, or
  WARNs each caveat; `proxenos-doctor sandbox` prints the same report.
  ([#664](https://github.com/proxenos-systems/proxenos/pull/664))
- **The Grants pane lists the signing keys its records name.** Each key
  shows the records that cover it, what each covers, and whether this
  seat's posture would ask. Keys no decoded record names are not listed.
  ([#632](https://github.com/proxenos-systems/proxenos/pull/632))
- **A recipe launch no longer asks for a harness folder.** On the Linux
  container tier, macOS and Windows `container`, proxd keeps one per recipe in
  `~/.proxenos/recipes/<recipe id>/harness`
  (`%LOCALAPPDATA%\proxenos-recipes\<recipe id>\harness` on Windows). The
  workspace is still required.
  ([#629](https://github.com/proxenos-systems/proxenos/pull/629))
- **`[approval] prefer_factor` picks which enrolled factor an approval asks first.**
  By default Touch ID goes first and a YubiKey is the fallback; the next factor is
  tried only if one fails before its prompt appears. Known issue on a Mac set to
  `"yubikey_piv"`: a PIN dialog left open by a timed-out ask holds the token, so
  later asks wait out their deadline with no Touch ID fallback until someone answers
  or cancels it at the Mac; a PIN typed into it approves nothing (`future/0315`).
  Remove the line before rolling back below 0.30.0, which refuses it at startup.
  ([#627](https://github.com/proxenos-systems/proxenos/pull/627))
- **Linux: proxd and `proxenos-factor enroll` warn when the hard core-file limit is 0.** The
  YubiKey PIN prompt then runs at a core limit of 0, and a crash handler such as Apport could
  keep PIN digits; proxd warns at startup or its first ask with a YubiKey enrolled
  (enforcement `on`).
  ([#627](https://github.com/proxenos-systems/proxenos/pull/627))
- **Linux: `proxenos-factor`, the YubiKey PIV approval helper.** It asks for the PIN
  with the desktop's askpass or pinentry, showing the whole approval line, and refuses
  before spending anything when no unlocked desktop session or prompt is in reach.
  `proxenos-factor enroll` enrolls a YubiKey after one PIN entry and one touch prove
  the slot's key. Each ask also posts a desktop notification naming the request, and
  Linux bundles now carry the helper beside `proxd`.
  ([#627](https://github.com/proxenos-systems/proxenos/pull/627))
- **A Mac can approve with a YubiKey.** `proxenos-approval enroll --kind
  yubikey_piv` enrolls slot 9c from its attestation. Each ask then shows a
  banner and Apple's PIN dialog naming the request, then waits for a touch.
  Before it shows anything, it checks the token itself: a missing or busy
  YubiKey, a different key in slot 9c, or a blocked PIN fails the ask with
  nothing spent. `enroll` also checks the token against its attestation, and
  refuses an attestation-issuer file that is not DER (export it with `-F der`).
  Apple's dialog asks again after a wrong PIN, so one ask can use every
  remaining try; three wrong entries block the PIN until it is reset with the
  PUK, outside Proxenos.
  ([#627](https://github.com/proxenos-systems/proxenos/pull/627))
- **A YubiKey approval runbook, `docs/user/yubikey-approval.md`.** It covers
  generating the key once and enrolling it at each seat, Linux's pcscd and
  polkit, `prefer_factor`, PIN recovery and why a YubiKey might never ask.
  ([#627](https://github.com/proxenos-systems/proxenos/pull/627))
- **proxd reads a YubiKey PIV enrollment (format 2) and checks it against its
  attestation on every read.** On Linux the `proxenos-factor` helper serves it,
  and on a Mac `proxenos-approval` does; Windows reads none this phase. An older
  proxd refuses such a file as malformed; on a Mac it keeps using Touch ID. The
  startup line names each helper by factor kind.
  ([#627](https://github.com/proxenos-systems/proxenos/pull/627))
- **A wrong YubiKey PIN ends the ask and spends its use.** Once the key is
  ready and the prompt is shown, the ask counts as answered: on Linux the
  prompt is not shown again, so one ask uses at most one PIN retry.
  ([#627](https://github.com/proxenos-systems/proxenos/pull/627))
- **The desktop app follows your system's dark mode.** Every pane, dialog
  and badge re-colours with the OS appearance setting; the Terminal keeps
  its dark background in both. Light-mode status badges are slightly darker
  so their text stays readable.
  ([#626](https://github.com/proxenos-systems/proxenos/pull/626))
- **Host groups in the recipe editor.** Node.js, GitHub, Python, Rust and Go
  groups show how much of each a recipe's egress allows; a click adds the
  missing hosts. The seeded allow-list is unchanged.
  ([#596](https://github.com/proxenos-systems/proxenos/pull/596))
- **proxd warns at startup about a stored recipe that allows a wildcard
  host.** Each `*.<domain>` row in a stored recipe gets one WARN per start,
  naming what the wildcard admits (for `*.github.com`, GitHub's SSH-over-443
  endpoint) and how to narrow it. The recipe editor shows the same text on
  a **⚠ wildcard** badge beside each such row. Nothing is refused: an
  enabled recipe still launches, and a disabled one is named as what it
  would allow once re-enabled.
  ([#596](https://github.com/proxenos-systems/proxenos/pull/596))

### Changed

- **On Linux Firecracker and Windows HCS a recipe's harness home now persists
  between launches,** in one per-recipe disk image (`harness_image`) proxd
  manages; sign in once. Recent harness writes may be lost if the host or proxd
  crashes; delete the image to reset.
  ([#701](https://github.com/proxenos-systems/proxenos/pull/701))
- **Breaking (Linux): the container tier is opt-in; recipes and the CLI default to virtualized.**
  Container creates and stored container-tier recipes refuse until `allow_container = true` is set
  under `[sandbox]` in `config.toml`. `--interactive` logs in each launch until harness images
  land; so does a new `--interactive` or app recipe on Windows, where `--tier container` keeps the
  recipe's harness folder. Remove the key before downgrading: older proxd refuses it.
  ([#698](https://github.com/proxenos-systems/proxenos/pull/698))
- **A recipe keeps its id across edits, and its harness folder moves to
  `<collection>/<recipe id>/harness`.** A save or toggle updates it in place, so
  the folder and sign-in survive a rename. Sign-ins in name-keyed folders are
  not carried over.
  ([#691](https://github.com/proxenos-systems/proxenos/pull/691))
- **A recipe launch refuses a folder that contains the harness collection.** A
  workspace of `~`, `~/.proxenos` or `/` (Windows `C:\Users\<you>`) is refused,
  as is another recipe's harness folder; choose a folder that does not contain
  `~/.proxenos/recipes`.
  ([#691](https://github.com/proxenos-systems/proxenos/pull/691))
- **A sandbox-wide signal now reaches every process in the sandbox.**
  That includes attach sessions and `setsid`'d processes, so a HUP, USR1 or
  USR2 ends any of them that has no handler for it.
  ([#690](https://github.com/proxenos-systems/proxenos/pull/690))
- **A Linux host that cannot confine a container sandbox now refuses the
  create up front.** It returns `unavailable` naming the fix, where it used
  to fail later as `internal`; `proxenos-doctor sandbox` lists the checks.
  ([#664](https://github.com/proxenos-systems/proxenos/pull/664))
- **When the Linux micro-VM tier is unavailable, proxd now names every
  missing prerequisite, not just the first.** The startup warning and the
  refusal a micro-VM sandbox gets list each of `/dev/kvm`, the `firecracker`
  binary and the embedded guest image that is missing, so fixing one no
  longer reveals the next on the following restart. A host with no
  `/dev/kvm` at all is told that, distinctly from one that only lacks permission,
  and the binary's remedy now matches `proxenos-doctor virtualization`'s (a
  Linux proxd bundle ships it).
  ([#660](https://github.com/proxenos-systems/proxenos/pull/660))
- **Firecracker sandboxes now accept non-ASCII env values, and a malformed
  sandbox spec reads "invalid sandbox spec".** A literal such as
  `GIT_AUTHOR_NAME=José` used to be refused on the Linux micro-VM tier; it
  now reaches the sandbox as it does on macOS and Windows. Separately, an
  env value that cannot ride a VM's kernel command line, a command line over
  the backend's ceiling, and a malformed or reserved guest mount path used
  to read as "invalid resource limits" or "feature not supported". The
  error code is still `bad_request`.
  ([#660](https://github.com/proxenos-systems/proxenos/pull/660))
- **A merge to `main` no longer builds `proxd` bundles.** Run
  `gh workflow run ci.yml --ref main` before `selfhost update --from latest`;
  `latest` installs the newest dispatched build, or an older per-merge one
  while it lasts.
  ([#650](https://github.com/proxenos-systems/proxenos/pull/650))
- **Fleet's relay list is reviewed before it is saved.** Ticking a relay
  writes nothing until Save and restart now or Save, restart later; each
  row shows one Status, and the Fleet sidebar entry carries a dot while
  changes are unsaved or wait for a restart.
  ([#635](https://github.com/proxenos-systems/proxenos/pull/635))
- **The Fleet pane names seats by their confirmation words.** Each seat
  shows the same four words the phone shows, with a toggle back to UUIDs
  and an optional local label. "This seat" adds its eight key-binding words
  and a `rotation pending` badge when its live keys differ from the
  installed ones.
  ([#632](https://github.com/proxenos-systems/proxenos/pull/632))
- **The Grants pane shows enforcement as a table.** Each enforcement point
  reads `allowed`, `logged only` or `required` at each posture, with this
  seat's column marked. A human-in-the-loop record no longer reads "inert";
  it shows what this seat's posture does with it.
  ([#632](https://github.com/proxenos-systems/proxenos/pull/632))
- **The recipe editor covers the remaining CLI-only fields and refuses a
  version mismatch.** It edits SSH destinations, Require virtualized and
  Signing approval. Save and Enable are refused unless the app and daemon
  versions match.
  ([#632](https://github.com/proxenos-systems/proxenos/pull/632))
- **The recipe editor marks hosts that no host group lists.** Each allowed
  host shows which group lists it, or "not in any group", and a summary
  counts the outside hosts. A wildcard row is always outside, and its
  warning is a triangle with the full text on hover.
  ([#632](https://github.com/proxenos-systems/proxenos/pull/632))
- **Launching a recipe asks for one folder, and remembers it.** The app
  remembers each recipe's workspace folder and keeps the harness's own home,
  with its tools and logins, at `~/.proxenos/recipes/<recipe id>/harness`
  (`%LOCALAPPDATA%\proxenos-recipes\<recipe id>\harness` on Windows).
  Removing a recipe keeps that folder.
  ([#632](https://github.com/proxenos-systems/proxenos/pull/632))
- **Building on Linux now needs the pcsc-lite development files**
  (`libpcsclite-dev` on Debian and Ubuntu, `pcsc-lite-devel` on Fedora) for
  the YubiKey helper. README's "Building from source" lists them.
  ([#627](https://github.com/proxenos-systems/proxenos/pull/627))
- **Proxenos Root's allowance card no longer names an approval method.** It
  says each use needs a user-verified human approval at the seat, by any
  factor enrolled there.
  ([#627](https://github.com/proxenos-systems/proxenos/pull/627))
- **The desktop app's sidebar is grouped: Run, Models, Fleet, Daemon.**
  "Sandbox Recipes" is now "Sandboxes", and each entry has an icon. Setup
  leaves the list: a Setup button sits at the bottom of the sidebar until
  the app connects, and Status offers "Run setup again".
  ([#626](https://github.com/proxenos-systems/proxenos/pull/626))
- **Each desktop pane opens with one short line instead of a paragraph.**
  The longer explanation moves into an About sheet behind the (i) beside
  it, and hints next to headings and controls become (i) glyphs with the
  same text on hover.
  ([#626](https://github.com/proxenos-systems/proxenos/pull/626))
- **The desktop app uses one word for each thing.** A sandbox runs
  "virtualized" or as a "container", and a machine in your fleet is a
  "seat". The Kind and Isolation columns are gone; on Linux, a sandbox
  running as a container carries a warning glyph that says what that means.
  ([#626](https://github.com/proxenos-systems/proxenos/pull/626))
- **Firecracker sandbox processes hold no Linux capabilities.** The guest's
  init drops every capability, the bounding set included, before it serves
  an exec, as the container tier's does. A workload that relied on guest
  root's capabilities (mount, raw sockets, chown) no longer has them.
  ([#625](https://github.com/proxenos-systems/proxenos/pull/625))
- **Container and Firecracker sandboxes no longer swap.** A sandbox's memory
  limit now caps its whole memory: a workload that spilled into swap is
  stopped at its limit instead. On a host without per-cgroup swap accounting,
  limits cap RAM only, and proxd warns at startup.
  ([#625](https://github.com/proxenos-systems/proxenos/pull/625))
- **A daemon start no longer rewrites stored seeded recipes.** A new default
  reaches fresh installs and new registrations only. An install that ran any
  0.27.1–0.29.x build already holds today's seeded rows. One that never did
  keeps its older rows: from before 0.20.0, the seeded `claude-code`, `pi`
  and `opencode` stay at the container tier instead of the VM floor; from
  before 0.23.0, Pi keeps its one pinned model instead of listing the
  broker's models; from before 0.27.1, the seeded rows keep `*.github.com`.
  Only the last is named at startup (a WARN). For any of them, upgrade
  through 0.29.x first, or remove and re-register the seeded recipes.
  ([#596](https://github.com/proxenos-systems/proxenos/pull/596))
- **Proxenos Root shows when the member certificates it signs expire.**
  Its baseline and restore warnings are one line each, with the full text a
  tap away, and errors share one style, with a code on the approval screen.
  ([#594](https://github.com/proxenos-systems/proxenos/pull/594))
- **CI-built proxd bundles now carry an SPDX 2.3 SBOM (`sbom.spdx.json`)
  instead of a copy of `Cargo.lock`.** Every producer refuses a bundle without
  one; its bytes are normalized so a same-host rebuild still matches.
  ([#592](https://github.com/proxenos-systems/proxenos/pull/592))
- **A connection whose OS identity is not the store's owner is refused
  `unauthenticated`, not `internal`.** proxd's log names the stored and the
  presented identity; the answer names neither.
  ([#541](https://github.com/proxenos-systems/proxenos/pull/541))

### Fixed

- **A failed wall-clock stop no longer retires a live macOS or Windows
  sandbox.** When a sandbox's time limit expired and the VM's stop did not
  confirm, the daemon still marked the sandbox terminated and dropped its
  tracking, so the VM could keep running with no way to destroy it. The
  sandbox now stays listed as active, the daemon logs a warning and retries
  the stop (10 s, doubling to every 5 minutes) until it is confirmed or you
  destroy the sandbox, as native Linux already did.
  ([#710](https://github.com/proxenos-systems/proxenos/pull/710))
- **A sync `sandbox exec` or `recipe launch` setup command now stops when
  its client goes away.** Its session closes within seconds, grants
  revoked. A request sent mid-exec, or a client half-closing its write
  side, ends it too; a proxd restart stops the command at once.
  ([#699](https://github.com/proxenos-systems/proxenos/pull/699))
- **`sandbox destroy` and `sandbox signal` no longer need `--lifecycle-cap`.**
  They use the calling session's own owner capability, so a sandbox left
  running by an exited `recipe launch` can be ended from the CLI instead of
  only from the app. An explicit `--lifecycle-cap` still works as before.
  ([#692](https://github.com/proxenos-systems/proxenos/pull/692))
- **A sandbox exec's wall time is now enforced.** Past it, the daemon stops
  that exec alone and reports `wall_clock_exceeded`; the test-client's 30 s
  default now applies (`--wall-time-ms 0` or `--exec-wall-ms 0` disables it).
  ([#690](https://github.com/proxenos-systems/proxenos/pull/690))
- **`proxenos-ssh dial` now warns when the include's `IdentityAgent` door has
  moved.** The line is fixed at `enable` time; if proxd restarts under another
  runtime directory, ssh offers `.mesh` hosts no keys. `dial` names both paths
  and `enable --force --identity-agent` to re-run, or `enable --force` to drop
  the line.
  ([#683](https://github.com/proxenos-systems/proxenos/pull/683))
- **Firecracker and Windows guests built on an SELinux host no longer differ
  from build to build because of the SELinux label.** `mkfs.ext4` no longer
  copies the build container's per-run label into every inode. Hosted-CI
  Firecracker guests never carried it.
  ([#681](https://github.com/proxenos-systems/proxenos/pull/681))
- **Two running copies of the app can no longer overwrite each other's
  config.toml edits.** A relay-selection save made against an older file
  is refused and asks for a review; every app write now replaces the file
  whole.
  ([#635](https://github.com/proxenos-systems/proxenos/pull/635))
- **`selfhost update` and `install` no longer overwrite the running or rollback build.**
  A candidate with the same build stamp as `current` or `lkg` (an uncommitted tree stamps
  `<sha>-dirty` every time) is refused before any file changes: commit, or install another
  build first.
  ([#627](https://github.com/proxenos-systems/proxenos/pull/627))
- **Sandboxes now reap orphaned processes.** On the container, Firecracker
  and macOS tiers the sandbox's init collects processes reparented to it, so
  a killed process group no longer leaves zombies holding PID slots for the
  sandbox's life.
  ([#625](https://github.com/proxenos-systems/proxenos/pull/625))
- **Firecracker and macOS VM sandboxes now apply a recipe's `pids_max` and
  always cap their commands' memory, and the seeded `pids_max` is 4,096.** A
  runaway is stopped before the guest freezes (on macOS a guest-root process
  can lift both). Windows VMs don't yet; saved recipes keep their value.
  ([#625](https://github.com/proxenos-systems/proxenos/pull/625))
- **A Linux sandbox whose creation fails at the final audit write is now torn
  down.** It used to keep running, unlisted to the caller (container and
  Firecracker tiers).
  ([#607](https://github.com/proxenos-systems/proxenos/pull/607))
- **A container sandbox that exits on its own no longer leaves its state
  behind.** proxd now removes `<state_dir>/sandbox-state/<id>` once the exit
  is observed. Directories left by earlier versions for sandboxes that are no
  longer running can be deleted by hand.
  ([#607](https://github.com/proxenos-systems/proxenos/pull/607))
- **A container sandbox past its wall-clock limit is only recorded as stopped
  once proxd sees it die.** A stop that cannot be confirmed keeps the sandbox
  listed and destroyable, logs a warning, and is retried.
  ([#607](https://github.com/proxenos-systems/proxenos/pull/607))
- **Corepack and Yarn 4 now reach allowed hosts from a sandbox.** Sandboxes
  with an egress allow-list also set `NODE_USE_ENV_PROXY=1` and
  `YARN_HTTPS_PROXY` (a recipe's own value wins). On the VM tiers this adds
  92 bytes to the boot command line (seeded `claude-code` shape: 1,120 →
  1,212 of 2,047 bytes; Firecracker 1,441 of 1,952), so a recipe already near
  the limit can now be refused at create.
  ([#596](https://github.com/proxenos-systems/proxenos/pull/596))
- **The app now notices when proxd restarts under it.** A command that finds
  the daemon connection gone drops the session and the sidebar reads
  "disconnected", instead of "connected" over panes failing with a broken
  pipe; Connect starts a new session.
  ([#593](https://github.com/proxenos-systems/proxenos/pull/593))
- **The app's auto-refresh now defaults to every 10 s on a fresh profile.**
  It read Off until a cadence was picked in Settings; a cadence already
  chosen, Off included, is kept.
  ([#593](https://github.com/proxenos-systems/proxenos/pull/593))
- **A seat's coordinator connection now retries when a dial hangs, instead of
  waiting on it forever.** Each attempt is bounded at 30 s, like the peer
  redials, and a timed-out attempt logs `coordinator dial timed out` at INFO.
  ([#590](https://github.com/proxenos-systems/proxenos/pull/590))
- **A seat whose mesh root changed no longer presents the old root's cached
  relay voucher.** At startup proxd skips and removes a cached voucher that
  names another root or does not decode; the refresh task can then fetch one
  for the new root. Root-switch runbooks still clear the cache by hand.
  ([#585](https://github.com/proxenos-systems/proxenos/pull/585))
- **Two first connections to an empty store can no longer both become its
  owner.** On Windows LocalSystem and the daemon's account could race; the
  same account connecting twice at once no longer drops a connection.
  ([#541](https://github.com/proxenos-systems/proxenos/pull/541))
- **Migration checksums no longer depend on a checkout's line endings.** A
  store a Windows bundle created before this fix is healed once, with a WARN;
  those bundles then refuse it.
  ([#541](https://github.com/proxenos-systems/proxenos/pull/541))

### Security

- **proxd no longer trusts the compromised eMudhra CA keys.** `webpki-roots`
  1.0.10 drops `emSign ECC Root CA - G3`, and `rustls-webpki` 0.103.16 refuses
  the distrusted emSign intermediates whose private keys were recovered in
  October 2026 (RUSTSEC-2026-0381, RUSTSEC-2026-0382). proxd's hosted-backend
  and mesh HTTPS clients trust the bundled roots, so update every seat.
  ([#712](https://github.com/proxenos-systems/proxenos/pull/712))
- **Seats and relays refuse a member cert that expires more than 90 days (plus
  a one-day clock-skew allowance) past their clock.** A seat or relay whose
  clock was behind admits the member again once its clock corrects. A clock
  that runs ahead still refuses members as expired until a restart or a newer
  member list, so sync a relay's clock before it starts.
  ([#709](https://github.com/proxenos-systems/proxenos/pull/709))
- **A rootless Linux sandbox's rootfs is now a read-only mount.** A sandbox can
  no longer chmod, chown, retime or set xattrs on the shared base image; writes
  there fail `EROFS`. On Linux this release replaces the base image at its
  first start, which discards any change a sandbox made to it earlier: it
  first kills every surviving sandbox it can identify, then restores owner
  access to any directory a sandbox locked. If that start still fails on the
  wipe, stop any leftover sandbox (`systemctl --user stop 'proxenos-*.scope'`)
  and proxd, find an entry the daemon's user cannot chmod (`find
  <state_dir>/base-image ! -user "$(id -un)"`, such as one created as root),
  fix it by hand, delete `<state_dir>/base-image` and start proxd.
  ([#682](https://github.com/proxenos-systems/proxenos/pull/682))
- **agora's journal no longer records client addresses or endpoint ids.**
  Only agora's own targets log below `error`, and a line prints no span field
  and only allow-listed, identity-free fields, whatever `RUST_LOG` says.
  ([#666](https://github.com/proxenos-systems/proxenos/pull/666))
- **A paid relay refuses a voucher of another tier as an unknown issuer.**
  The refusal and its log line no longer name the tier.
  ([#666](https://github.com/proxenos-systems/proxenos/pull/666))
- **proxd's TLS stack moves to rustls 0.23.46**, which fixes four advisories
  published 2026-10-14 (RUSTSEC-2026-0346 through 0349). None is reachable
  in proxd's configuration: no brotli certificate compression, no Encrypted
  Client Hello, no custom session store, and no hybrid post-quantum key
  exchange to downgrade. Nothing to do beyond updating.
  ([#645](https://github.com/proxenos-systems/proxenos/pull/645))
- **The include `proxenos-ssh enable` writes now quotes `%h` so that a
  `HostName` line holding `"` (OpenSSH 8.5–9.8) or splitting the hook's
  arguments (Windows) can no longer break out.** OpenSSH 9.6 and later, and
  distributions' patched older builds, refuse such names on the command
  line. `dial` warns while an old include is on disk and names the command
  to re-run: `proxenos-ssh enable` with the include's flags,
  `--identity-agent` for a live door line on Unix, and `--force` where it
  can tell one is needed. Both hooks now refuse (exit 255) any host argument
  that is not a plain hostname (whitespace included; it is no longer
  trimmed), under any Match.
  ([#565](https://github.com/proxenos-systems/proxenos/pull/565))
- **proxd's TLS stack no longer accepts TLS 1.3 handshake messages across
  encryption-level boundaries** (rustls 0.23.45, GHSA-2mjx-qc3c-rqvc), on the
  mesh's QUIC links and its HTTPS clients alike. Nothing to do beyond updating.
  ([#538](https://github.com/proxenos-systems/proxenos/pull/538))

## 0.29.0 — 2026-10-07

### Added

- **Codex shares the existing Claude Code workflow, skills, and guard checks.**
  Follow [the local setup guide](.agents/README.md) to connect the optional
  private memory store and review the Codex hook definition before use.
  ([#497](https://github.com/proxenos-systems/proxenos/pull/497))
- **`harness-recipes.md` §Hermes gains a daily-use runbook:** a Flash-Next
  recipe with a userland Rust toolchain (rustup plus zig as the C linker),
  the panoptest MCP entry, the serving seat's budget, and the known limits
  with their future items.
  ([#458](https://github.com/proxenos-systems/proxenos/pull/458))
- **A sandboxed agent can read why the brokered SSH agent refused it,** in
  `/run/proxenos/agent-refusal`. AVF and Firecracker sandboxes need a guest
  image from this release.
  ([#436](https://github.com/proxenos-systems/proxenos/pull/436))
- **Recipes carry an SSH-agent approval setting, `deny` by default.**
  `recipe register --agent-approval prompt` lets a recipe's sandboxes ask;
  existing recipes keep their content hashes.
  ([#436](https://github.com/proxenos-systems/proxenos/pull/436))
- **A sandbox's SSH signature can wait for your Touch ID (macOS).** When
  grant enforcement is `on` and a sandbox may ask
  (`--agent-approval prompt`), a key only a phone-signed allowance covers
  raises a Touch ID sheet instead of a refusal. Enroll once with
  `proxenos-approval enroll`, and again after adding or removing a
  fingerprint.
  ([#436](https://github.com/proxenos-systems/proxenos/pull/436))

### Changed

- **An `[approval]` table in `config.toml` blocks a rollback below
  0.29.0.** Remove it before rolling back.
  ([#436](https://github.com/proxenos-systems/proxenos/pull/436))
- **selfhost installs each build in its own directory, `bin/builds/<sha>/`,**
  with the Touch ID helper (macOS) or the Firecracker VMM (Linux) beside its
  `proxd`. Older flat installs still roll back and prune.
  ([#436](https://github.com/proxenos-systems/proxenos/pull/436))

### Fixed

- **`selfhost update --from branch:<name>` now resolves from the branch's
  commits, not GitHub's stale run listing.** It checks every artifact page,
  skips expired bundles and warns when HEAD was never dispatched. For a deleted
  or rebased branch, use `--from run:<id>`.
  ([#493](https://github.com/proxenos-systems/proxenos/pull/493))
- **`selfhost update --from latest` no longer trusts GitHub's stale run
  listing.** It now takes the newest main commit with a green
  `proxd-artifact-<os>` push build, and a `diverged` running build installs
  with a warning. An older installed updater keeps its old resolver: for the
  first update, run `tools/selfhost/selfhost update --from latest` from a
  checkout containing this fix.
  ([#490](https://github.com/proxenos-systems/proxenos/pull/490))
- **A hosted-inference or fleet-SSH request cancelled mid-check no longer
  loses its audit row.** The task that spends the grant use now writes it.
  ([#436](https://github.com/proxenos-systems/proxenos/pull/436))
- **On macOS, launchd now waits 50 s for proxd's shutdown drain, up from its
  5 s default.** The app no longer freezes while a restart waits. Existing
  installs keep 5 s until re-registered: toggle launch at login off and on, or
  run `selfhost stop`, then `selfhost start`.
  ([#436](https://github.com/proxenos-systems/proxenos/pull/436))
- **selfhost no longer rolls back a healthy update whose daemon is still
  verifying its audit chain.** `install`, `update` and `rollback` wait up to
  120 s, report progress every 5 s, and on a timeout show proxd's own log.
  ([#436](https://github.com/proxenos-systems/proxenos/pull/436))

## 0.28.2 — 2026-10-02

### Added

- **Linux proxd bundles now carry the Firecracker guest image and the pinned
  `firecracker` VMM, so bundle-installed seats offer the micro-VM tier.** The
  seat must still provide read-write `/dev/kvm`. A VMM set by
  `PROXENOS_FIRECRACKER_BINARY` or `firecracker_binary` in config.toml still
  wins, and `proxenos-doctor virtualization` now reads config.toml too (pass
  `--state-dir` for a non-default state directory).
  ([#469](https://github.com/proxenos-systems/proxenos/pull/469))
- **`proxenos-test-client sandbox attach <sandbox>` mints its own exec
  capability, so `--exec-cap` is no longer needed.** The target can be a UUID,
  a unique UUID prefix or a name. For a wildcard name it refuses to mint and
  asks for `--exec-cap`.
  ([#459](https://github.com/proxenos-systems/proxenos/pull/459))
- **`sandbox attach --tmux[=SESSION]` starts or rejoins a tmux session in the
  sandbox** (default `main`), so closing your terminal detaches instead of
  ending the work. Write `--tmux=work`, not `--tmux work`. A Windows sandbox
  refuses it. Any process in the sandbox can drive the session.
  ([#459](https://github.com/proxenos-systems/proxenos/pull/459))
- **`sandbox attach` restores your terminal on every exit.** Type `~.` at the
  start of a line to detach. `--term` sets the guest's TERM.
  ([#459](https://github.com/proxenos-systems/proxenos/pull/459))
- **The app warns before a launch that would over-commit this computer's
  memory,** with Launch anyway or Cancel. It counts only your own sandboxes
  and only launches from the app; proxd does not check yet.
  ([#463](https://github.com/proxenos-systems/proxenos/pull/463))

### Changed

- **Container-tier sandboxes can write `/tmp`,** unless the recipe mounts at
  or under `/tmp`. ([#459](https://github.com/proxenos-systems/proxenos/pull/459))
- **Firecracker sandboxes get a writable `/tmp`,** unless the recipe mounts
  at or under `/tmp`. Every VM-guest tmpfs is now `nosuid,nodev`.
  ([#459](https://github.com/proxenos-systems/proxenos/pull/459))
- **`sandbox attach` works on Firecracker sandboxes.** Rebuild the guest image
  (`assets/firecracker-guest/build.sh`) to pick it up.
  ([#459](https://github.com/proxenos-systems/proxenos/pull/459))
- **`/dev/tty` works in an attach on both Linux tiers,** so ssh, git and less
  can prompt. Rebuild the base and Firecracker guest images to pick it up.
  ([#459](https://github.com/proxenos-systems/proxenos/pull/459))
- **A container sandbox's devpts is capped at 256 ptys,** so one sandbox can
  no longer take the host's whole pty pool.
  ([#459](https://github.com/proxenos-systems/proxenos/pull/459))
- **`sandbox attach` filters the sandbox's output by default,** dropping the
  escape sequences that make a terminal act on the host (clipboard, file
  transfer, notifications, C1 controls). `--raw-output` turns the filter off;
  inline images need it.
  ([#459](https://github.com/proxenos-systems/proxenos/pull/459))
- **The app's recipe editor offers more CPU and memory sizes, bounded by this
  computer.** Nothing to do.
  ([#463](https://github.com/proxenos-systems/proxenos/pull/463))

### Security

- **A sandbox's mount destinations can no longer widen its own confinement.**
  Create, recipe registration and launch now refuse, with a `bad_request`, a
  guest mount path that holds `:`, whitespace, `"`, a control or non-ASCII
  character, is not absolute or not in normal form, is `/` or at or under
  `/dev`, `/proc` or `/sys`, or exceeds 4,095 bytes. Spell paths plainly
  (`/tmp`, not `/tmp/`) and move mounts out of `/dev`, `/proc` and `/sys`; a
  recipe stored earlier with such a path will not launch until registered
  again. ([#468](https://github.com/proxenos-systems/proxenos/pull/468))
- **A literal env value can no longer forge a guest kernel parameter or stop
  a VM from booting.** On the VM tiers, create refuses a literal holding `"`
  or a character whose UTF-8 holds byte 0xA0 (`à`), and on Firecracker any
  non-ASCII literal. Pass such a value through a file or a credential.
  ([#468](https://github.com/proxenos-systems/proxenos/pull/468))

## 0.28.1 — 2026-10-01

### Fixed

- **A seat no longer leaves a mesh connection open for every fleet inference
  request,** which had piled up until proxd restarted. Nothing to do: the
  update's restart frees the connections a seat already holds.
  ([#461](https://github.com/proxenos-systems/proxenos/pull/461))

## 0.28.0 — 2026-09-28

### Added

- **A sandbox can SSH to a fleet seat its recipe declares.** On a seat armed
  `on`, a sandbox from a recipe declaring `<uuid>.mesh` can run `ssh
  user@<uuid>.mesh` (at most 4 connections at once); signing needs an
  `ssh-signing` grant. Dial the seat once from the host first, to pin its host
  key. For a rotated key, run `ssh-keygen -R <uuid>.mesh -f
  <state_dir>/ssh/host-pins`, dial again, then relaunch the sandbox. Refusals
  are a `403` with a `network.connection_denied` reason, or a `502` once proxd
  has dialed. See `docs/architecture/harness-recipes.md` §"Declaring a fleet
  seat". ([#411](https://github.com/proxenos-systems/proxenos/pull/411))
- **proxd logs one WARN per revoked sandbox network capability,** naming what
  its loss refuses. If the launching session closed, relaunch the sandbox from
  a session that stays open.
  ([#414](https://github.com/proxenos-systems/proxenos/pull/414))

### Changed

- **A `.mesh` destination must name exactly one fleet seat:** `<uuid>.mesh`,
  over `ssh`, on port 22. `recipe register --ssh`, the app, `IssueCapability`
  and attenuation refuse anything else. A recipe stored earlier still lists
  but cannot launch: remove it and register a corrected one.
  ([#410](https://github.com/proxenos-systems/proxenos/pull/410))
- **A recipe declaring a fleet seat launches only on a seat whose `[grants]
  enforce` is `on`;** `recipe launch` refuses it otherwise. A raw
  `SandboxCreate` carrying such a destination is refused.
  ([#410](https://github.com/proxenos-systems/proxenos/pull/410))
- **A sandbox trusts a declared fleet seat's host key only from the host's pin
  store.** Your `known_hosts` lines can revoke a key but never vouch for one.
  For an unpinned seat, proxd warns at launch: dial it once with `ssh
  <uuid>.mesh`, then relaunch.
  ([#410](https://github.com/proxenos-systems/proxenos/pull/410))
- **A failed `recipe launch` revokes the capabilities it pre-issued** at
  once, not at session close.
  ([#414](https://github.com/proxenos-systems/proxenos/pull/414))
- **A sandbox's signing verdicts name the sandbox in the audit log:**
  `grant.allowed` and `grant.denied` rows now carry `actor_sandbox`. Nothing
  to do. ([#411](https://github.com/proxenos-systems/proxenos/pull/411))
- **An `ssh-admission` grant now also admits that seat's sandboxes** whose
  recipes declare the target; the gortyn/5 ceremony re-presented the four
  affected grants. What a sandbox may sign is still decided by `ssh-signing`
  grants. ([#422](https://github.com/proxenos-systems/proxenos/pull/422))
- **Dialing your own seat over fleet SSH is refused as `bad_request`,** not
  `unavailable`; a sandbox's CONNECT to its own seat is refused
  `mesh_self_target`.
  ([#411](https://github.com/proxenos-systems/proxenos/pull/411))

## 0.27.2 — 2026-09-28

### Added

- **proxd logs `host_resumed` when its host woke from sleep,** so the relay
  resets after a wake are not mistaken for a relay fault. Nothing to do.
  ([#405](https://github.com/proxenos-systems/proxenos/pull/405))
- **The Fleet pane shows when this seat's host last woke,** from a new
  mesh-status field (tag 98, field 11) that `proxenos-test-client fleet
  status` also prints.
  ([#405](https://github.com/proxenos-systems/proxenos/pull/405))

### Changed

- **A model served only by an unreachable mesh peer is a `503`, not a
  `404`,** so clients retry. Nothing to do.
  ([#405](https://github.com/proxenos-systems/proxenos/pull/405))
- **Dependencies: iroh 1.0.1 → 1.2.0,** vendored in `third_party/iroh` with
  one patch and pinned `=1.2.0`. Nothing to do.
  ([#413](https://github.com/proxenos-systems/proxenos/pull/413))

### Fixed

- **A mesh seat no longer floods the network and runs out of memory after
  losing its relay.** Before, only restarting proxd cured it. Nothing to do.
  ([#413](https://github.com/proxenos-systems/proxenos/pull/413))

## 0.27.1 — 2026-09-24

### Added

- **The `hermes` harness recipe.** `recipe register --harness hermes` builds a
  keyless brokered Hermes Agent recipe on the VM floor; it is not seeded.
  Pass `--model` naming a tool-calling model with a context window of at least
  131,072 tokens.
  ([#383](https://github.com/proxenos-systems/proxenos/pull/383))

### Changed

- **Breaking (CLI):** `recipe register --tier separate-kernel` is now `--tier
  virtualized`, with no alias; the old value is refused. Registered recipes
  are unaffected.
  ([#383](https://github.com/proxenos-systems/proxenos/pull/383))
- **`recipe register --interactive --tier virtualized` is accepted;** it still
  defaults to the container tier. Log in with `/login` inside the guest, and
  allow `api.anthropic.com`, `claude.ai` and `platform.claude.com`.
  ([#383](https://github.com/proxenos-systems/proxenos/pull/383))

### Fixed

- **Security: the seeded recipes no longer allow `*.github.com`,** which
  admitted `ssh.github.com:443`; they allow `registry.npmjs.org` and
  `github.com` only. Seeded rows flip on the next daemon start of 0.27.1 to
  0.29.x; later versions leave them and warn (see 0.30.0). A recipe you
  registered from the `claude-code` base keeps the glob (above all with
  `--agent-brokering`): `recipe remove` it and register it again. ([#395](https://github.com/proxenos-systems/proxenos/pull/395))
- **A sandbox that would boot without its mounts is now refused** with
  `bad_request`: a VM kernel command line past 2,047 bytes. Shorten
  `extra_env`.
  ([#395](https://github.com/proxenos-systems/proxenos/pull/395))
- **`tools/offload/README.md` no longer claims a brokered recipe injects
  `PROXENOS_ENDPOINT`.** To run `offload` in a sandbox, set
  `PROXENOS_ENDPOINT=http://127.0.0.1:52002` in the recipe's `extra_env`.
  ([#383](https://github.com/proxenos-systems/proxenos/pull/383))
- **App:** the Recipes pane labels a VM-floor recipe `virtualized`, not
  `micro-VM`, and the Grants pane names ssh signing among the live
  enforcement points.
  ([#383](https://github.com/proxenos-systems/proxenos/pull/383))

## Earlier versions (0.0.1 – 0.27.0)

These rows were reconstructed when this file was started (2026-09-24) from the
phase ↔ version table in [`docs/versioning.md`](docs/versioning.md), which stays
the authority for what each version marks, and from the merge that bumped the
workspace version on `main`. There are no release tags yet, so a row's date is
the day its version landed on `main`. Each close text lives in the linked PRD
or phase summary.

| Version | Landed on `main` | What it marks | Details |
|---|---|---|---|
| `0.27.0` | 2026-09-23 ([#337](https://github.com/proxenos-systems/proxenos/pull/337)) | gortyn/phase-4 close: mesh agent forwarding | [PRD](docs/prds/gortyn/phase-4-mesh-agent-forwarding.md) |
| `0.26.0` | 2026-09-15 ([#316](https://github.com/proxenos-systems/proxenos/pull/316)) | gortyn/phase-3 close: sandbox ssh-agent brokering | [PRD](docs/prds/gortyn/phase-3-ssh-agent-brokering.md) |
| `0.25.0` | 2026-09-02 ([#294](https://github.com/proxenos-systems/proxenos/pull/294)) | gortyn/phase-2 close: the SSH stream bridge; loopback-only seats behind the mesh | [PRD](docs/prds/gortyn/phase-2-ssh-stream-bridge.md) |
| `0.24.1` | 2026-08-20 ([#235](https://github.com/proxenos-systems/proxenos/pull/235)) | patch: the repo-correctness hardening batch | [PRD](docs/prds/repo-correctness-hardening.md) |
| `0.24.0` | 2026-08-18 ([#226](https://github.com/proxenos-systems/proxenos/pull/226)) | gortyn/phase-1 close: the factor-signed grant plane, ceremony v5 on the phone | [PRD](docs/prds/gortyn/phase-1-capability-grant-model.md) |
| `0.23.0` | 2026-08-18 ([#225](https://github.com/proxenos-systems/proxenos/pull/225)) | gortyn/phase-1 spike close: ADR 0029 ratified by execution | [PRD](docs/prds/gortyn/phase-1-capability-grant-model.md) |
| `0.22.0` | 2026-08-07 ([#168](https://github.com/proxenos-systems/proxenos/pull/168)) | byzantion/phase-10 close: billing & subscription | [PRD](docs/prds/byzantion/phase-10-billing-and-subscription.md) |
| `0.21.0` | 2026-07-22 ([#155](https://github.com/proxenos-systems/proxenos/pull/155)) | byzantion/phase-9 close: writable workspace on all four backends | [PRD](docs/prds/byzantion/phase-9-writable-workspace.md) |
| `0.20.0` | 2026-07-17 ([#72](https://github.com/proxenos-systems/proxenos/pull/72)) | byzantion/phase-8 close: the Firecracker micro-VM tier | [PRD](docs/prds/byzantion/phase-8-firecracker-microvm.md) |
| `0.19.1` | 2026-07-16 ([#70](https://github.com/proxenos-systems/proxenos/pull/70)) | patch: the vLLM backend | [PRD](docs/prds/byzantion/vllm-backend.md) |
| `0.19.0` | 2026-07-16 ([#69](https://github.com/proxenos-systems/proxenos/pull/69)) | byzantion/phase-7 close: the Windows seat | [PRD](docs/prds/byzantion/phase-7-windows-seat.md) |
| `0.18.1` | 2026-07-13 ([#66](https://github.com/proxenos-systems/proxenos/pull/66)) | patch: the adversarial-review fix batch | [versioning.md](docs/versioning.md) |
| `0.18.0` | 2026-07-12 ([#65](https://github.com/proxenos-systems/proxenos/pull/65)) | byzantion/phase-6 close: fleet UI and relay selection | [PRD](docs/prds/byzantion/phase-6-fleet-ui-and-relay-selection.md) |
| `0.17.0` | 2026-07-10 ([#64](https://github.com/proxenos-systems/proxenos/pull/64)) | byzantion/phase-5 close: fleet discovery and the embedded coordinator | [PRD](docs/prds/byzantion/phase-5-fleet-discovery-and-embedded-coordinator.md) |
| `0.16.1` | 2026-07-09 ([#63](https://github.com/proxenos-systems/proxenos/pull/63)) | patch: copyright holder is Proxenos Systems PBC | [versioning.md](docs/versioning.md) |
| `0.16.0` | 2026-07-09 ([#62](https://github.com/proxenos-systems/proxenos/pull/62)) | byzantion/phase-4 close: fleet-aware routing | [PRD](docs/prds/byzantion/phase-4-fleet-aware-routing.md) |
| `0.15.0` | 2026-07-06 ([#61](https://github.com/proxenos-systems/proxenos/pull/61)) | byzantion/phase-3 close: cross-machine identity and audit | [PRD](docs/prds/byzantion/phase-3-cross-machine-identity.md) |
| `0.14.0` | 2026-07-05 ([#57](https://github.com/proxenos-systems/proxenos/pull/57)) | byzantion/phase-2 close: fleet coordination | [PRD](docs/prds/byzantion/phase-2-fleet-coordination.md) |
| `0.13.0` | 2026-07-04 ([#52](https://github.com/proxenos-systems/proxenos/pull/52)) | byzantion/phase-1 close: mesh transport | [PRD](docs/prds/byzantion/phase-1-mesh-transport.md) |
| `0.12.1` | 2026-06-30 (`15a64037`) | patch: post-phase-12 docs de-risk (`future/0031` Path B) | [versioning.md](docs/versioning.md) |
| `0.12.0` | 2026-06-30 ([#46](https://github.com/proxenos-systems/proxenos/pull/46)) | v1.0/phase-12 close: the Windows-native HCS sandbox | [PRD](docs/prds/v1.0/phase-12-windows-native-sandbox-prd.md) |
| `0.11.0` | 2026-06-27 ([#43](https://github.com/proxenos-systems/proxenos/pull/43)) | v1.0/phase-11 close: the Pi and OpenCode harnesses | [PRD](docs/prds/v1.0/phase-11-additional-harnesses.md) |
| `0.10.8` | 2026-06-23 ([#42](https://github.com/proxenos-systems/proxenos/pull/42)) | patch: pre-1.0 release readiness (the defer-`1.0.0` decision) | [PRD](docs/prds/v1.0/pre-1.0-release-readiness.md) |
| `0.10.1`–`0.10.7` | 2026-06-23 ([#41](https://github.com/proxenos-systems/proxenos/pull/41)) | v1.0/phase-10: the Linux app and AppImage (per-milestone patches), then Linux-app polish, the sandbox-capable selfhost and the PR #41 remediation | [PRD](docs/prds/v1.0/phase-10-linux-app.md), [10.5](docs/prds/v1.0/10.5-linux-app-polish.md) |
| `0.9.0` | 2026-06-20 ([#40](https://github.com/proxenos-systems/proxenos/pull/40)) | v1.0/phase-9 close: the LM Studio backend | [PRD](docs/prds/v1.0/phase-9-lmstudio-backend.md) |
| `0.8.2` | 2026-06-15 ([#30](https://github.com/proxenos-systems/proxenos/pull/30)) | patch: CI/CD housekeeping | [versioning.md](docs/versioning.md) |
| `0.8.1` | 2026-06-14 ([#29](https://github.com/proxenos-systems/proxenos/pull/29)) | patch: the 8r cleanup | [PRD](docs/prds/v1.0/8r-cleanup-milestone.md) |
| `0.8.0` | 2026-06-14 ([#28](https://github.com/proxenos-systems/proxenos/pull/28)) | v1.0/phase-8 close: the control-plane app and distribution; v1.0 feature-complete | [PRD](docs/prds/v1.0/phase-8-control-plane.md) |
| `0.7.0` | 2026-06-12 ([#27](https://github.com/proxenos-systems/proxenos/pull/27)) | v1.0/phase-7 close: the unified inference endpoint | [PRD](docs/prds/v1.0/phase-7-endpoint.md) |
| `0.6.0` | 2026-06-11 ([#26](https://github.com/proxenos-systems/proxenos/pull/26)) | v1.0/phase-6 close: the routing engine | [PRD](docs/prds/v1.0/phase-6-routing.md) |
| `0.5.0` | 2026-06-10 ([#25](https://github.com/proxenos-systems/proxenos/pull/25)) | v1.0/phase-5 close: hosted adapters | [PRD](docs/prds/v1.0/phase-5-hosted-adapters.md) |
| `0.4.0` | 2026-06-09 ([#24](https://github.com/proxenos-systems/proxenos/pull/24)) | v1.0/phase-4 close: harness recipes | [PRD](docs/prds/v1.0/phase-4-harness-recipes.md) |
| `0.3.0` | 2026-06-09 ([#24](https://github.com/proxenos-systems/proxenos/pull/24), with `0.4.0`) | v1.0/phase-3 close: network policy, stamped at v1.0/4.5 | [PRD](docs/prds/v1.0/phase-3-network-policy.md) |
| `0.2.0` | 2026-06-08 ([#23](https://github.com/proxenos-systems/proxenos/pull/23)) | v1.0/phase-2 close: the oMLX adapter | [PRD](docs/prds/v1.0/phase-2-omlx-adapter.md) |
| `0.1.0` | 2026-06-07 ([#22](https://github.com/proxenos-systems/proxenos/pull/22)) | v1.0/phase-1 close: the pool registry | [PRD](docs/prds/v1.0/phase-1-pool-registry.md) |
| `0.0.4` | 2026-06-04 (`64608562`) | doc census and housekeeping | [versioning.md](docs/versioning.md) |
| `0.0.3` | 2026-05-21 (`91ea8360`) | the foundation → v1.0 boundary | [versioning.md](docs/versioning.md) |
| `0.0.2` | 2026-05-05 (`f3246861`) | foundation/phase-3 close: the credential broker | [summary](docs/foundation/phase-3-summary.md) |
| `0.0.1` | 2026-04-21 (`e322d383`, the workspace skeleton) | foundation/phases 1–2: identity and the capability system | [1](docs/foundation/phase-1-summary.md), [2](docs/foundation/phase-2-summary.md) |
