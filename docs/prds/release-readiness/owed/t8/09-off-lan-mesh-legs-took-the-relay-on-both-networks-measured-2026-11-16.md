# owed/release-readiness/t8/09 — Off-LAN mesh legs took the relay on both networks measured 2026-11-16

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Filed:** 2026-11-19 — the orchestrator, from a code-read diagnosis and its plan; number assigned by the orchestrator
> **Blocking:** None (the operator's ruling rr-relay-qad-plan1-3, 2026-11-19): not a release gate. If it is still unfixed when the release is cut, it moves to `docs/future/`.

On 2026-11-16, both off-LAN networks measured (a public Wi-Fi, and a phone
hotspot where plain STUN worked) carried a member's mesh link to another member through the
managed relay. On the hotspot, the seat's network report showed no public IPv4 address. No raw record
of the measurement is in the repository; it stands on session notes.

The cause is, so far, a code read and not confirmed on a live box. Each seat builds a relay's
config with `iroh::RelayConfig::from(url)` (crates/proxenos-mesh/src/endpoint.rs:267 and
crates/proxenos-ipc/src/transport.rs:749). In iroh-relay 1.4.1, the Cargo.lock version, that
conversion asks the relay for QUIC address discovery on port 7842 (src/relay_map.rs:272-284 and
:304-309, src/defaults.rs:7). Agora's embedded relay does not serve it (crates/proxenos-agora/src/relay.rs:12
and :56-57 at e74c5c74), so no seat learns a public address from the relay.

The relay side landed at 99d9d753 (agora serves QUIC address discovery on UDP 7842 whenever
`[relay.tls]` is set); what remains is M2, the redeploy with UDP 7842 open and the host firewall's
per-source limit in place, which first exercises QAD under the relay's inherited Let's Encrypt
certificate, and M3, the live re-measure.

Byzantion/phase-1 M1.4's live run (docs/prds/byzantion/phase-1-mesh-transport.md:1129-1145)
recorded the pair kinds apart: its CGNAT-to-public pair held 1.0 direct, and both CGNAT-to-NAT
pairs read 0.0 direct. The 2026-11-16 links were not compared with those pair kinds.
