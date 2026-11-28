# owed/release-readiness/t13/109 — a peer that keeps opening handshakes can still fill an endpoint's handshake slots

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** **Gate BETA, outside distribution**: before the first distribution outside the
> PBC (the operator's pick of 2026-11-27).
> **Filed:** 2026-11-27 — the handshake-deadline lane, from the operator's pick of that date on the limit that owed t13/108's fix leaves; number assigned by the orchestrator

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
