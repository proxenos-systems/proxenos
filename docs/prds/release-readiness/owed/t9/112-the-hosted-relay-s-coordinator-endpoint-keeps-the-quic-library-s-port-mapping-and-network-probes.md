# owed/release-readiness/t9/112 — The hosted relay's coordinator endpoint keeps the QUIC library's port mapping and network probes

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** second-opinion
> **Blocking:** None (hardening; the operator's pick, rr-867-secreview-d1-1).
> **Filed:** 2026-11-30 — join-r2b, from #867's second security review (rr-867-secreview-d1-1); number assigned by the orchestrator

## The gap

The relay door's endpoint binds with the QUIC library's port mapping off
(`crates/proxenos-ipc/src/transport.rs`). The hosted relay's coordinator endpoint keeps it, and the
library's network probes with it, as main has it. A relay box is reached at a known address, so it
may need neither.

Stated as read and not verified: the review raised it, and no verifier checked it. Nobody has read
whether the coordinator's relay selection depends on the probes.

## What closing it takes

1. A reading of whether the hosted coordinator relies on either behaviour.
2. If it does not, its endpoint binds without what it does not need (port mapping off, as the door's
   is), with a pin. If it does, a stated limit.
