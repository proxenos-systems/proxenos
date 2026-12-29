# owed/release-readiness/t9/189 — A seat sends a refused member list again at every poll

> **Status:** Owed
> **Kind:** hardening
> **Severity:** low
> **Owed-because:** later-phase
> **Filed:** 2026-12-29 — local review, 2026-12-28

## The gap
A seat whose member list is newer than its coordinator's sends the whole list at each poll (every 5 s by
default). It logs the reason of a refusal and does nothing else with it
(`crates/proxenos-mesh/src/coordinator.rs`, `poll_once`). That is right after `busy`. After a refusal that
stays the same, such as `too large` on a hosted relay, each connected seat sends the same bytes every 5 s for
as long as the session lasts, and writes a warning each time.

## Bounds
A hosted relay takes no list over 1 MiB or 2,048 certificates and checks no certificate of a larger one. It
writes one line a minute for each mesh. The bytes still cross the network and are read up to the frame's
limit.

## Candidate fix
After a refusal that does not start with `busy`, wait longer before the same bytes are sent again: the
backoff that the seat's own directory entry has already, up to about a minute. A new list is sent at once.
