# future/0054 — macOS-native Bonjour LAN discovery (coexist with mDNSResponder)

> **Status:** Open
> **Kind:** deferred-feature
> **Severity:** low
> **Blocking:** Not blocking (the operator may set this verdict and the
> severity; see the 2026-11-16 note) — on a mesh with a relay, LAN discovery
> on macOS is a same-segment convenience, since peers are found via the relay
> + coordinator; a mesh with NO relay finds a peer only by LAN discovery or by
> current `direct_hints` on its peer entry, so a Mac there with no current
> hints is not found until it sets `lan_discovery = true`. Fix =
> a macOS-native `AddressLookup` provider that delegates to the system
> `mDNSResponder` (`DNSServiceRegister`/`DNSServiceBrowse`) instead of binding a
> private 5353 socket, so macOS LAN discovery can be default-on again.

## Background

The mesh's mDNS LAN discovery (byzantion/2.1) is provided by
`iroh-mdns-address-lookup` → `swarm-discovery`, which binds a private
`UDP *:5353` (`INADDR_ANY`) socket. On macOS this collides with the
always-running system `mDNSResponder`, the single host-wide Bonjour stack that
owns 5353. Even though `swarm-discovery` sets `SO_REUSEADDR` + `SO_REUSEPORT`
and joins the `224.0.0.251` group correctly, Darwin's `SO_REUSEPORT` semantics
load-balance unicast mDNS replies across the reuse group, so a share of
responses are stolen from `mDNSResponder` and system-wide Bonjour silently
breaks (AirPrint/AirPlay/`.local`/nearby-devices all stop being discovered).
This was hit in practice: an AirPrint printer became undiscoverable while proxd
ran (reachable by IP the whole time — a purely local mDNS-stack failure).

Socket-option tuning cannot fix this on Darwin — the library already does the
recommended setup and it still breaks. Running any second raw 5353 listener
next to `mDNSResponder` is the fundamental macOS pitfall (well-known for Go's
`hashicorp/mdns`, `grandcat/zeroconf`, `pion/mdns`, etc.).

## Interim fix (shipped, fix/macos-mdns)

`LAN_DISCOVERY_DEFAULT` (`crates/proxenos-daemon/src/mesh.rs`) makes the
absent-`lan_discovery` default **platform-scoped**: OFF on macOS, ON on
Linux/Windows. The config knob still overrides either way
(`lan_discovery = true` opts macOS back in and accepts the Bonjour trade-off).
This removes the *default* macOS LAN-discovery capability rather than fixing the
underlying incompatibility.

## Note (2026-11-16): a mesh with no relay, and `proxd join`

- A mesh with no relay finds a peer's address only by LAN discovery or by
  the `direct_hints` on its `[[mesh.peers]]` entry (which hold only until that
  peer restarts: proxd binds no fixed port). This is a reading of the code,
  not a run: `proxenos-ipc` `transport.rs` builds the endpoint on iroh's
  `Minimal` preset, and the only address lookup it adds is mDNS, when
  `lan_discovery` is set; a static entry's hints are dialed
  (`proxenos-mesh` `supervisor.rs`, the static-peer dial and
  `address_for_peer`); with no relay nothing else supplies the address.
  `tools/fleet/test-mesh.md`'s LAN-only test mesh sets `lan_discovery = true`
  on every seat for this reason.
- `proxd join` (the join ceremony's base part) now prints, for a mesh with no
  relay, `lan_discovery = true` under `[mesh]`, with a comment on a Mac naming
  the cost to the Mac's own discovery: the person pasting the lines accepts
  the Bonjour trade-off this item describes.
- The Blocking verdict and the severity above stand as written until the
  operator sets them.

## The real fix (this item)

On macOS, don't run a private mDNS socket at all — delegate to the system
responder via the platform APIs (`<dns_sd.h>`: `DNSServiceRegister` /
`DNSServiceBrowse` / `DNSServiceResolve`). This coexists cleanly with everything
else on the host and is the macOS-correct approach, letting macOS LAN discovery
return to default-on.

Shape:

- A macOS-only `AddressLookup` provider (the iroh `Endpoint::builder`
  `.address_lookup(...)` seam already used in `proxenos-ipc/src/transport.rs`)
  backed by `DNSServiceBrowse`/`Resolve`, advertising under the SAME
  append-only service name `proxenosv1` (`LAN_DISCOVERY_SERVICE_NAME`).
- FFI to `dns_sd.h` → `unsafe`; `proxenos-ipc` is already one of the four crates
  where `unsafe` is permitted (each block carries a `// SAFETY:` comment), so it
  can live there beside the existing transport wiring. Alternatively a thin
  vendored/third-party safe wrapper.
- On success, flip `LAN_DISCOVERY_DEFAULT` back to unconditional `true` (or drop
  the macOS special-case) and update the invariant in
  `docs/architecture/invariants.md` + the CLAUDE.md one-liner.

## Residual note (Windows/Linux)

The interim fix keeps LAN discovery default-on on Windows and Linux. Windows'
native responder is designed to share 5353 (multicast delivered to all joined
sockets), and Linux servers usually run no responder at all — but a desktop
`avahi-daemon` or Apple Bonjour on Windows carries a milder version of the same
interference. `lan_discovery = false` is the opt-out there today; if either
platform proves to need the same delegation, this item is the natural home.

## Why not fix it in the socket layer

Binding a specific interface address (instead of `INADDR_ANY`) would require
`iroh-mdns-address-lookup` to expose interface selection — it does not at 0.4,
so it would mean a `[patch.crates-io]` vendor of `swarm-discovery` (as we do for
`p9`/`iroh`) — and it *still* would not fix the Darwin reuse-port unicast
splitting. Rejected in favor of the native delegation above.
