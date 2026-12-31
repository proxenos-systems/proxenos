# owed/release-readiness/t13/202 — a self-hosted agora's coordinator has no bound on direct strangers

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** None (operator, 2026-12-22)
> **Filed:** 2026-12-22 — the mesh-door lane, from its reading of who can reach a coordinator directly

## The gap

A single-mesh agora (no `[relay.entitlement]`, a relay-less LAN coordinator included) can be dialed
directly by any machine on its network: LAN discovery is on unless its config turns it off
(`crates/proxenos-agora/src/config.rs`, `lan_discovery`). If the machine has a public address with
no firewall, or its router opens a port when iroh asks, that is any machine on the internet.

- **No cap can be set there.** `[transport]` is refused at start outside hosted mode
  (`crates/proxenos-agora/src/lib.rs`), and the endpoint binds with the per-source cap off
  (`crates/proxenos-agora/src/coord.rs`, `bind_single_mesh`). Nothing limits one source's
  share of the 64 handshake slots. In the runs of owed/release-readiness/t9/43 a flood from one
  address made 18 (Linux) and 71 (Mac) of 100 fetches by a directly dialing member fail.
- **It keeps memory for each distinct key that completes a handshake**, refused or not, until it
  restarts, as owed/release-readiness/t9/66 describes. Both of those items cover the hosted relay.

## Bounds

- By reading at `3047d34c`; nothing was run on a single-mesh agora. The two measurements cited were
  made on loopback, on the coordinator endpoint as a hosted relay binds it.
- A dial that arrives by relay from a non-member is dropped before its handshake, so it takes no
  slot and leaves no entry (`early_admission`, `crates/proxenos-ipc/src/transport.rs`).
- Since 2026-12-26 one endpoint id holds at most 4 slots there by relay. Direct dials are as
  described above.
- Since 2026-12-29 direct dials together hold at most 48 slots there.
- A seat that is already connected needs no new handshake. One that cannot connect keeps the member
  list it has and misses new ones, a revocation included, until it gets in.
- A daemon with `serve_coordinator` set is a seat, and is covered as one by
  owed/release-readiness/t13/109.

## Candidate fix

Give the single-mesh coordinator the handshake rule that owed/release-readiness/t13/109 gave to
seats (PR #1020). It counts handshakes in flight and not open connections, so members that are
already connected from one address use none of that address's share. The cap that exists counts live
connections, and at 16 or 4 fetches by members that dial by relay and directly at once failed (the
t9/43 runs), so `[transport]` as it is does not fit.
For the memory, use the endpoint rebuild of t9/66 if it is built; a restart frees it today.
