# owed/release-readiness/t8/21 — A mesh endpoint bound to loopback still asks the local router for a port
> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** second-opinion
> **Filed:** 2026-12-22 — the mesh-door lane, from its local review round
> **Blocking:** None (the arbiter's default; the operator may set it).

## The gap

`IrohTransport`'s endpoints keep iroh's port mapper, except the snapshot door's
(`crates/proxenos-ipc/src/transport.rs`, `build_endpoint`). At iroh 1.7.0 an endpoint with an IPv4
socket asks for a mapping when it binds (`src/socket.rs`, the call to `update_local_port`), also when
that socket is on `127.0.0.1`. portmapper 0.20.2 then looks for a UPnP router on the local network
and, if one answers, asks it for a UDP mapping of two hours (`src/lib.rs`, `get_mapping`;
`src/upnp.rs`). Neither closing nor dropping the endpoint waits for a release of that mapping.

So a `loopback_only` bind, which only tests use, acts on the network of the machine it runs on. The
raw iroh endpoints that tests build do the same unless they turn the mapper off.

## Bounds

Read in the libraries' source, not captured: whether a router answered is not known.

No production path binds with `loopback_only` (t8/17). A mapping made this way does not reach the
endpoint, which listens on `127.0.0.1` only. Until it runs out, it does reach any other program on
that machine that takes the same UDP port on its network address.

The bind's IPv6 socket is t8/17. Whether a hosted relay's coordinator should ask is t9/112.

## Candidate fix

- `loopback_only` binds with the mapper off, pinned like the door's (`the_door_endpoint_maps_no_port`
  reads the source, since no test can see a UPnP search on loopback). t8/17 changes the same bind.
- The raw endpoints in tests turn it off too, or say why they keep it.
