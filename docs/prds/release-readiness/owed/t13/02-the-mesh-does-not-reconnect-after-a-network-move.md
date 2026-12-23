# owed/release-readiness/t13/02 — the mesh does not reconnect after a network move
> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** Does not block the release (operator ruling rr-t13-02-gate-1, 2026-12-22): it stays
> open and is watched. A new sighting is fixed when it is seen and does not make it a blocker again. A
> decision on it is due by the full public app store release. If it is still open when the release is cut,
> it moves to `docs/future/` and stays watched there.
> **Filed:** 2026-10-19 — release-readiness coordinator, on the operator's ruling the same day (paraphrased: a public-release blocker; test more to prove the cause and get it resolved, since seamless mesh reconnection is a selling point)

## The gap

After a seat moves networks, its proxd can lose the mesh until it is restarted. iroh's relay
connect fails with `Resolve failed, IPv4: Request timed out` on every attempt while the host's own
resolver answers the same name. Nothing heals it; restarting proxd does, within about 20 s.

## Seen twice on mac-dev (log: `~/.proxenos/selfhost/logs/proxd.out.log`)

- **2026-09-26**, a LAN move (the seat's address changed): `Lost connection to relay server: Local IP no
  longer valid`, then `iroh_dns: Failed to read the system's DNS config, using Google DNS servers as
  fallback`, then 84 resolve timeouts over 66 min while `dscacheutil` and `dig` resolved fsn1.
- **2026-10-19**, home LAN → another network for about an hour → home, across lid-closed sleeps:
  `host_resumed` and `Local IP no longer valid` at 18:09Z; a captive-portal probe timeout at 18:27Z
  (the other network); back home about 19:16–19:24Z; then 463 resolve timeouts over about 3.5 h with
  the host resolver answering. No DNS-config warning this time, so the 09-26 Google fallback is not
  the only way in. Every mesh peer was `gone`, so the seat had no `ssh` dial, no fleet inference and
  no fleet view. The fix was again `launchctl kickstart -k gui/$UID/systems.proxenos.dogfood`.

## Mechanism (a hypothesis; the first job is to prove or replace it)

iroh re-reads the system DNS configuration only on a MAJOR link change (iroh 1.4.1
`src/socket.rs`, `handle_network_change`, ~:1660-1671: `self.sock.dns_resolver.reset()`; the
same in the 1.2.0 the workspace vendored until 2026-11-05), once. If that read lands before macOS has switched to the new
network's resolvers, or the return home is classed minor (the same Wi-Fi interface), the resolver
keeps a stale nameserver set and nothing re-reads it. The log does not show which nameservers the
resolver held, so this is unverified.

## Bounds

- Every seat that changes networks: laptops above all (the normal case for a user), any tier.
- Measured on macOS only. Linux and Windows seats are unmeasured.
- The coordinator (`proxenos-agora`) and the relay were healthy; odin was blamed first both times.

## Candidate fixes (unverified)

- **Prove the cause first:** a repro on mac-dev (switch Wi-Fi networks, or toggle a USB/Ethernet
  path, across a sleep) with iroh's DNS and netmon logging at debug, recording the nameserver set
  before and after; then the same on a Linux seat.
- **A proxd-side self-heal** that needs no vendored patch: `Endpoint::dns_resolver()`
  (iroh 1.4.1 `src/endpoint.rs:1484`) exposes `DnsResolver::reset()` (iroh-dns 1.4.1). Call it
  on `host_resumed` (`crates/proxenos-daemon/src/host_clock.rs`) and after N consecutive relay resolve
  failures while the host resolver answers, rate-bounded; pin it with a test that injects a stale
  resolver.
- **Upstream:** report the major-change-only reset to iroh, with the repro.

*2026-12-22: the operator decided against a self-repair in proxd for now, and set the bound: at most 2 minutes
off the mesh once the network is back (rr-t13-02-gate-1).*

## What to save when it is seen

For a seat that stays off the mesh after a network change. **Take 1 to 4, and compare 2 with 3,
before proxd is restarted:** the suspected cause is that proxd still asks the old network's DNS servers, and a
restart loses which ones it asks.

1. The time now, and when the network changed.
2. One minute of `sudo tcpdump -n -i any port 53` (macOS and Linux): each address that a query for the
   relay's name goes to, or that there was no such query. This is the one that can name the cause. Do step 4
   before or after that minute, not in it: it makes the system ask for the same name.
3. The system's own DNS servers, routes and addresses. macOS: `scutil --dns`, `route -n get default`,
   `netstat -rn`, `ifconfig`. Linux: `resolvectl status`, `cat /etc/resolv.conf`, `ip route`,
   `ip -6 route`, `ip addr`.
4. Whether the system itself finds the relay, by its host name. macOS: `dscacheutil -q host -a name RELAY`.
   Linux: `getent hosts RELAY`.
5. proxd's log from ten minutes before the change; a restart does not lose it. Linux, for the app's service:
   `journalctl --user -u proxd.service --since '2 hours ago'`. The Mac app's proxd: the whole folder
   `~/Library/Logs/Proxenos`. Copy it before step 1: it holds about 50 MB at most, and a fault can fill that in about
   a minute (measured with iroh's log at debug). There is no such folder if "Start the daemon at login" was last turned
   on in version 0.31.1 or earlier. Then do not turn that switch off and on before 1 to 4: it restarts proxd.
6. After the restart: how long the seat took to come back.

Compare 2 with 3 before the restart:

- **A query went to a server that is not in 3:** the suspected cause is shown, if no other program on the
  machine uses a DNS server of its own.
- **Every query went to servers in 3:** not decided. The capture does not say which program asked, so the
  system may have asked and proxd not.
- **No query for the relay's name:** proxd may have no DNS server at all. It never falls back to public ones,
  so it then asks nobody. Or it did not ask in that minute: take a second minute, still before the restart.

In the last two cases, keep everything and look in proxd's log (5) for what its DNS part said:

- `failed to read system DNS configuration, using fallback` is a warning, so the default log level shows it.
  proxd has no fallback, whatever the line says. Read in the source of the resolver, not seen in a log.
  T13p's close text names only debug lines because its case is the other one: the read worked and found no server.
- `no nameservers configured to query` is a debug line, seen in a test of proxd at debug level
  (`docs/prds/release-readiness/results/transcripts/T13p/capture.txt`). The default level, `info`, does not
  show it, so a log without it does not show that proxd had a DNS server.

If the Mac app's proxd keeps no log yet (5), the captures are the only evidence, so take the second minute before the
restart.

**All of it is private.** It shows every name the machine looked up in that minute, addresses, network, relay
and host names, and device ids. Send it to us privately. What 1 to 4 show is never posted: in public, say only
whether it was the same DNS server or a different one. Whether you share proxd's log (5) is your own choice; check
it first (`docs/user/daemon-log-on-a-mac.md`, "Sharing the log").

Not tried: `tcpdump` and the Linux commands were not run, and nothing was run on a seat with the fault. There
is no list for Windows.

## Evidence the close needs

A repro that fails without the fix and recovers with it (a network switch with a seat measured
dark, then back within a bound the operator sets), on macOS and on one Linux seat.
