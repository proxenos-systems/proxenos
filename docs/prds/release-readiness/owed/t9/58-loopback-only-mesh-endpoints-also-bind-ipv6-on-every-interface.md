# owed/release-readiness/t9/58 — loopback-only mesh endpoints also bind IPv6 on every interface

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set it).
> **Filed:** 2026-11-17 — rr-join-r2b, found by the relay door build's fixed-address pin; number assigned by proxenos-cf

## The gap

`IrohTransport::bind` with `loopback_only` (and so `bind_local` and
`bind_endpoint_local`) replaces iroh's IPv4 default socket with `127.0.0.1:0`,
but iroh's IPv6 default socket, `[::]` at an OS-chosen port, stays bound: in
iroh 1.4.1 `bind_addr` replaces only the default of its own address family
(re-read at 1.5.0, the copy the workspace builds since #876: unchanged).
Measured during the door build: `bound_sockets()` for such an endpoint returned
`[127.0.0.1:<port>, [::]:<port>]`. The `bind` doc's "binds `127.0.0.1:0` (no
LAN exposure)" is untrue for IPv6.

Every `loopback_only = true` site is in a test (the daemon passes `false`;
`daemon/src/grants/spike.rs` is `#[cfg(all(test, feature = "mesh"))]`). So
hermetic tests open an IPv6 listener on the LAN while they run. Membership
still refuses a stranger, after the handshake.

The relay door build left `BindAddr::LoopbackOnly` byte-for-byte as it was,
with a comment naming the `[::]` socket; its own fixed address
(`BindAddr::Exactly`) clears both defaults.

## What is owed

Make `LoopbackOnly` loopback in both families (clear iroh's IP defaults and
bind `127.0.0.1:0`, or also `[::1]:0`), correct the `bind` doc, and pin it: a
loopback-only endpoint's `bound_sockets()` holds loopback addresses only.

## Related

- The relay door build (join-ceremony R2b): `a_fixed_address_binds_there_and_a_rebind_cannot_move_it`.
