# owed/release-readiness/t13/02 — the mesh does not reconnect after a network move
> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** Gate RELEASE (T13: the tracks table names this item in T13's row, README.md:312;
> its fate under REL-9): A laptop seat that changes networks can lose the whole mesh (no ssh dial,
> no fleet inference, no fleet view) until someone restarts proxd; the item's Filed line records
> it as a public-release blocker (rr-owed-gates-1117-1).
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

## Evidence the close needs

A repro that fails without the fix and recovers with it (a network switch with a seat measured
dark, then back within a bound the operator sets), on macOS and on one Linux seat.
