# owed/release-readiness/t8/17 — A `loopback_only` mesh bind leaves its IPv6 socket on every interface
> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** later-phase
> **Filed:** 2026-11-26 — the seat-refusal lane, from its direct-dial class measurement
> **Blocking:** None (the arbiter's default, rr-seat-refusal-loopback-1; the operator may set it).

`IrohTransport`'s `loopback_only` bind (crates/proxenos-ipc/src/transport.rs, `build_endpoint`)
calls iroh's `bind_addr((Ipv4Addr::LOCALHOST, 0))` without `clear_ip_transports()`. iroh 1.5.0's
`bind_addr` restricts one address family (src/endpoint.rs:343-345), so iroh's default IPv6
socket stays bound to every interface. The doc of `IrohTransport::bind` says `loopback_only` binds
`127.0.0.1:0` "(no LAN exposure)"; that is false on a host with IPv6. spikes/iroh-mesh's own
transport carries the same doc line.

Measured 2026-11-26 on mac-dev (record T13u): in one diagnostic run, a seat bound
`loopback_only` held an IPv6 socket on the unspecified address, and in another, with iroh's
portmapper disabled, it advertised two public IPv6 addresses on its own bound port. In 30 runs of
the direct-dial test it advertised one loopback and two public IPv6 addresses in 29, and one
loopback and three public in the other; the cause of the third was not measured.

No production path: proxd's mesh config sets `loopback_only: false`
(crates/proxenos-daemon/src/mesh.rs), and agora's coordinator binds pass `false`. Every bind that
sets it true is test or spike code. So a test or spike seat listens briefly on the host's global
IPv6 and advertises it, on a developer machine and a CI runner alike.

Candidate fixes, none chosen:
- `clear_ip_transports()` before binding `127.0.0.1:0` and `[::1]:0`, as iroh's own doc example
  does, with a pin on the bound sockets; this moves the counts any test measured under the old
  bind.
- Correct the doc line only, and leave the bind as it is.
