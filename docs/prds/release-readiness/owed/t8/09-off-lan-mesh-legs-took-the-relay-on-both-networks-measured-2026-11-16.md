# owed/release-readiness/t8/09 — Off-LAN mesh legs took the relay on both networks measured 2026-11-16

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Filed:** 2026-11-20 — the orchestrator, from a code-read diagnosis and its plan; number assigned by the orchestrator
> **Blocking:** None (the operator's ruling rr-relay-qad-plan1-3, 2026-11-19): not a release gate. If it is still unfixed when the release is cut, it moves to `docs/future/`.

On 2026-11-16, both off-LAN networks measured (a public Wi-Fi, and a phone
hotspot where plain STUN worked) carried a member's mesh link to another member through the
managed relay. On the hotspot, the seat's network report showed no public IPv4 address. No raw record
of the measurement is in the repository; it stands on session notes.

A code read found the likely cause. Each seat builds a relay's config with
`iroh::RelayConfig::from(url)` (crates/proxenos-mesh/src/endpoint.rs:301 and
crates/proxenos-ipc/src/transport.rs:1176). That conversion asks the relay for QUIC address
discovery on port 7842. It still does so in iroh-relay 1.7.0, the version Cargo.lock pins
(Cargo.lock:3286-3287; iroh-relay src/relay_map.rs:272-284 and :304-309, src/defaults.rs:7).
Agora's embedded relay did not serve it (crates/proxenos-agora/src/relay.rs:12 and :56-57 at
e74c5c74), so no seat learned a public address from the relay.

A live read on 2026-11-20 and 21 found what that code read predicted:
- neither relay listened on UDP 7842;
- on a phone hotspot, all 8 of the Mac seat's `QADv4` probes timed out.

Since then, M2 and two of M3's legs show discovery answering and the measured seat pair direct;
L1's direct path is not shown to cross the hotspot
(docs/prds/release-readiness/results/transcripts/T8-09/README.md).

The relay side landed at 99d9d753: agora serves QUIC address discovery on UDP 7842 whenever
`[relay.tls]` is set. M2 redeployed both relays with it on 2026-12-16 (UTC):
- UDP 7842 is open in each relay's cloud firewall, and in the production relay's host firewall.
- A per-source limit on new flows sits in an nftables table on each relay's host. The beta relay
  had no host firewall before.

M3 is the live re-measure.

> As of the T8-09 record (2026-12-16): M2 is done on both relays. M3's legs L0 (home LAN) and L1
> (a phone hotspot) were run, both on 2026-12-16 (UTC). On each leg:
> - 26 of 26 of the Mac seat's network reports read `udp_v4: true`;
> - its path to a Linux seat was direct in 60 of 60 samples.
>
> L1's direct path is not shown to cross the hotspot: path reports carry no address. L2, a leg
> from another home or office Wi-Fi, is still owed. It is the leg that closes this item.
> The relays and the Mac seat ran iroh 1.5.0; the Linux seat's build was not read. Nothing here is
> claimed for 1.7.0 (#946). Record: `docs/prds/release-readiness/results/transcripts/T8-09/README.md`.

Byzantion/phase-1 M1.4's live run (docs/prds/byzantion/phase-1-mesh-transport.md:1134-1147)
recorded the pair kinds apart: its CGNAT-to-public pair held 1.0 direct, and both CGNAT-to-NAT
pairs read 0.0 direct. The 2026-11-16 links were not compared with those pair kinds.

That run (2026-07-04) went through the spike relay. That relay's config template says its binary
does not support QUIC address discovery (spikes/iroh-mesh/scripts/relay-config.toml.tmpl:46-49);
the deployed relay's config was not read. Agora replaced it on 2026-07-05 (f3464789).
Gortyn/2.4's finding 11 (eight cellular sessions relayed,
docs/prds/gortyn/results/M2.4-real-fleet.md:339-341, run 2026-08-31), and G1's close text that
rests on it (docs/prds/gortyn/phase-2-ssh-stream-bridge.md:284-287), came before 99d9d753, while
agora's relay served none. So none of these can tell NAT behaviour from the missing discovery.
The CGNAT-to-NAT pair kind has not been measured since the relays serve it: L1's records do not
show the hotspot network's NAT type (the T8-09 record). This names a gap; it adds no condition
to the close.
