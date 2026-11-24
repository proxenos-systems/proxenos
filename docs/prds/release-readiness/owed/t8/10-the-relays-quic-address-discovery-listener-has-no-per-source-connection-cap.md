# owed/release-readiness/t8/10 — The relay's QUIC address discovery listener has no per-source connection cap
> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** later-phase
> **Filed:** 2026-11-21 — the relay-qad build lane, from the relay QAD plan's Q1 ruling (rr-relay-qad-plan1-3)
> **Blocking:** None (the operator's ruling rr-t8-10-header-1, 2026-11-21): not a release gate. If it is still unfixed when the release is cut, it moves to `docs/future/`.

Agora's embedded relay serves QUIC address discovery on UDP 7842 whenever `[relay.tls]` is set
(crates/proxenos-agora/src/relay.rs at d8f5f6eb). iroh-relay 1.4.1's QAD accept loop spawns a task
per connection with no access hook and no limit (iroh-relay src/quic.rs:143-147), and its
QuicConfig exposes only a bind address and a rustls config (src/server.rs:429-445), so agora
has no knob that bounds connections per source. The interim bound is a per-source limit in the
relay box's firewall, which limits new flows per source address; it does not bound
established connections or many sources.

The operator's direction for relay-box endpoints is a per-source cap in the transport, by
validated source address (rr-join-r2-flood-1).

Candidate fixes: agora's own QAD listener with that cap (the per-source live-connection cap on
the branch feat/join-r2b-relay-door, unmerged at filing on 2026-11-21, for the coordinator and
door endpoints, is the likely model), or an upstream hook in iroh-relay's QAD server.
