# owed/release-readiness/t13/109 — a peer that keeps opening handshakes can still fill an endpoint's handshake slots

> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** **Gate BETA, outside distribution**: before the first distribution outside the
> PBC (the operator's pick of 2026-11-27).
> **Filed:** 2026-11-27 — the handshake-deadline lane, from the operator's pick of that date on the limit that owed t13/108's fix leaves; number assigned by the orchestrator
> **Fixed:** PR #1020 (2026-12-22) — shipped crates/proxenos-ipc/src/transport.rs::SEAT_HANDSHAKE_SHARES; deviation the limit is by proven address, not one that holds without the address, so a flood from several real addresses can still fill the slots; pin proxenos-ipc::one_proven_source_cannot_hold_the_last_slot; run 20261223-001357Z-44258-000000 MET 0/1; applies when the endpoint is a seat's, not a relay's

*Severity medium is the filer's proposal; the severity is the operator's call, pending.*

## The gap

Owed t13/108 put a deadline on each inbound mesh handshake (`INBOUND_HANDSHAKE_DEADLINE`,
`crates/proxenos-ipc/src/transport.rs`). The deadline bounds how long one handshake holds one of
an endpoint's `MAX_INFLIGHT_HANDSHAKES` slots, not how many handshakes a peer opens. A peer that
keeps opening new handshakes can still keep every slot full, and while they are full the
endpoint takes no new connection.

Main has no per-source cap. PR #867 adds one, off for seats; for the relay's coordinator
endpoint, owed t9/43 tracks it. Where no such cap is on, nothing bounds how many slots one peer
takes.

## What is owed

A limit on how many handshake slots a peer can keep that holds without trusting the source
address. Its fix is being sized. A fix that checks the source address before a slot is taken
must also rework owed t13/108's test: its stalled dialers are unchecked sources, which would
then never take a slot, so the test would pass without showing anything.

Whatever fix is chosen, a seat whose inbound handshake slots are all held says so at the default
log level.

## Shipped (PR #1020)

The operator decided how a seat shares out its 64 handshake slots (rr-t13-109-slots-1):

- Up to 32 go to direct dialers whose address is not proven. Past that, a direct dialer proves its
  address first (QUIC Retry).
- One proven source, an IPv4 address or an IPv6 /48, holds at most 8, and a dial above that is
  refused at once.
- A relayed dial is not counted by address.
- A relay's two endpoints have no shares. For the coordinator, owed t9/43 is closed with a written
  rule: its port stays closed.

The first 32 are not checked, because of a measurement on one Mac: when every dialer was asked for
the proof, a member that dialed by relay and directly at once, the direct copy first, left a slot
held until the 30 s deadline in 40 of 40 dials.

Since 2026-12-26 a relayed dial counts by its endpoint id, at most 32 on a seat, and a relay's
coordinator has shares for relayed dials (owed t9/43, "The relayed part").

A seat whose slots are all held says so: one warning, at most once a minute for each endpoint, with
counts and no address.

What stays, and was decided with it: a flood from several real addresses can still fill the slots.

*(2026-12-29: direct dials together now hold at most 48 of the 64 slots, on a seat and on a relay's
coordinator (rr-operator-3559).)*

The proofs are one batch at 360eb273708cc0ccab745c9538fe567d898b2f60, on macOS, one break and one
test a run, listed in PR #1020: 26 runs, each 1 run and 1 failed, and both controls passed, 13 of 13
in `proxenos-ipc` (`20261223-002013Z-22244-000000`) and 2 of 2 in `proxenos-agora`
(`20261223-002035Z-33977-000000`). Two of the 26 are for the default of owed t9/43's LAN rule, not
for this item.

Owed t13/108's test had to be reworked, as this item foresaw: it now binds without a seat's shares,
as a relay does, so its stalled dialers still take every slot. Its two recorded breaks still turn it
red: no deadline (`20261223-001828Z-70458-000000`) and stalled dialers that take no slot
(`20261223-001816Z-64422-000000`), each 1 run and 1 failed.
