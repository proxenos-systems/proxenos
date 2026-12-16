# T8-09: both relays redeployed with QUIC address discovery, and the first direct legs (owed t8/09)

Owed release-readiness t8/09 is an owed defect with no numbered criteria, so this is a
transcript-only record, with no entry in `evidence-registry.json`. It holds the results of the
two steps that item names:
- M2: both relays were redeployed so that they serve QUIC address discovery (QAD).
- M3: two legs of the live re-measure were run.

Every time below is UTC on 2026-12-16 (the evening of 2026-12-15 in PST) unless a date is given.
Every step on a relay box was the operator's own command, run first-hand in the orchestrator's
session. Every M3 count was counted from the Mac seat's log, then re-counted from that log by the
arbiter, with equal results. No address, host name or node id is written here, and neither are
the per-source limit's numbers.

## The builds measured

- **The relays.** Both run `proxenos-agora` built from `5a16fd1f1ba54cf6f7d60469e7d44bb81c2de0ab`,
  which pins iroh and iroh-relay 1.5.0 (`git show 5a16fd1f:Cargo.lock`).
  - The build was release, `--locked`, from a clean `git archive`, on a Linux build machine.
  - Binary sha256: `c8f84e8f646f3f1d4ae478fac5b1438acf24914dbb95b857d663d874bcf3ef69`. The same
    file went to both relays.
- **The Mac seat** ran `6e826670bcf52fa424905d86f3a062a1d01b5fa4` (#905's merge), which pins iroh
  1.5.0 (`git show 6e826670:Cargo.lock`).
- **The Linux seat** it was measured against: its build was not read.
- **Not claimed for iroh 1.7.0.** Every figure here was taken on iroh 1.5.0 builds, before the
  workspace moved to iroh 1.7.0 (#946).

## Before the redeploy

- **2026-11-20 and 21**, a live read of both relays:
  - neither relay listened on UDP 7842;
  - no firewall layer on either relay allowed UDP 7842;
  - on a phone hotspot, all 8 of the Mac seat's `QADv4` probes timed out, and all 8 network
    reports read `udp_v4: false`.

  That read is recorded in session notes, not in this repository.
- **The Mac seat's log, from 2026-12-14T02:12:19Z to 2026-12-16T01:46:57Z:**
  - 6,373 `net_report generated` lines;
  - 6,373 of them `udp_v4: false`;
  - 0 `udp_v4: true`;
  - 0 `global_v4: Some`.

## M2: the redeploy

### The beta relay (first)

**Before.** As read on 2026-11-21:
- no host firewall;
- a cloud firewall allowing TCP 22, 80 and 443, and ICMP.

The binary live before the swap had sha256
`b3723eb4e6b3abd188b1f15e2c2865c053f6971f57aa37f3e45d097ebdb43dba`. A copy was kept for rollback.

**Done.**
- **A per-source limit** on new UDP 7842 flows, in its own nftables table on the host, loaded by
  a oneshot systemd unit. The syntax check passed, and the table holds its 2 counters.
- **A cloud-firewall rule** admitting UDP 7842 inbound from any IPv4 source. It sits beside the
  TCP 22, 80 and 443 and the ICMP rules.
- **The new binary**, installed and restarted. The unit was active at 03:51:30Z, with 0 restarts.

**Read back.**
- The relay-up line: "agora relay up (hosted multi-tenant); voucher+membership admission ON from
  first accept; QUIC address discovery answers any prober ... `qad=Some(0.0.0.0:7842)`".
- The boot-seeded slot line: members=4, epoch=2, `Production`. There was no `ZERO` line and no
  `WARN` line.
- The relay was bound on UDP 7842.
- TLS handshake error lines ran as before: 36 in the 3 hours before the restart, 44 in the 3 hours
  after. The orchestrator judged them background noise.

**Probe.** A throwaway endpoint whose relay map named the beta relay:
- 4 `QADv4` probe reports;
- a network report with `udp_v4: true` and `global_v4: Some(<redacted>)`;
- `QADv6` found no AAAA record, as expected for an IPv4-only bind.

Both drop counters read 0.

### The production relay

**Before.**
- The binary was the `d8bdf09d` build, sha256
  `c77170e7f77a76787666569402fda0b7166e28cccee7afe4e8a60538d95336d5`, which pins iroh-relay 1.2.0
  (`git show d8bdf09d:Cargo.lock`).
- HTTPS was bound on the IPv4 wildcard, so QAD is IPv4 only.
- Nothing listened on UDP 7842.
- The host firewall denied incoming by default and allowed TCP 22, 80 and 443.
- The last relay-up line was from 2026-11-13 and had no `qad` field.
- The cloud firewall had no UDP rule.

Before the restart, the relay's boot snapshot was checked equal to the epoch-4 snapshot of the
2026-12-11 renewal.

**Done.**
- The same nftables table and unit as on the beta relay. Its 2 counters are present.
- A host-firewall allow for UDP 7842, IPv4 and IPv6.
- The same cloud-firewall rule as on the beta relay.
- Before the restart, every session running at the time said nothing of its own was using the
  mesh.
- The new binary, installed and restarted.

**Read back**, from 04:38:11Z:
- the issuer pin loaded;
- the boot-seeded slot line: members=5, epoch=4, `Production`;
- the relay-up line as on the beta relay, with `qad=Some(0.0.0.0:7842)`;
- no `ZERO`, error or `WARN` line;
- bound on UDP 7842.

**Probe.** The probe was the Mac seat's own live proxd, read from its log:
- At 04:38:32.438Z, a `QADv4` probe report from the production relay, with a latency of
  148.66 ms.
- A network report with `udp_v4: true` and `global_v4: Some(<redacted>)`; the production relay
  was the preferred relay.
- The two reports before it, at 04:37:42Z and 04:38:06Z, fell during the restart. They timed out
  and read `udp_v4: false`.

It was the seat's first `udp_v4: true` since at least 2026-12-14T02:12Z. After the probe, both
drop counters read 0 packets.

### The per-source limit, by kind

Each relay counts, per source IPv4 address:
- **concurrent tracked flows to UDP 7842**, with a cap;
- **new flows to UDP 7842**, with a rate cap.

A packet over either cap is dropped and counted. The limit does not bound:
- QUIC connections multiplexed on one flow;
- many sources;
- spoofed sources.

Those stay owed as t8/10. There is no IPv6 rule, because QAD binds only the IPv4 wildcard.

## M3: the re-measure

### Method

- **The Mac seat's log level** gained `mesh=debug` for the window, so that it writes
  `path_report` lines. The edit took effect at a proxd restart run by the operator. It was
  reverted afterwards (below).
- **Counting.** Every count is an exact-string `grep -c` over the log's byte range for the leg,
  with colour codes stripped first. No field parser was used.
- **The ratio** is byzantion/1.4's (`docs/prds/byzantion/phase-1-mesh-transport.md:923-930`):
  - `direct` samples ÷ all samples;
  - `mixed` and `unknown` count as not direct;
  - the four kind counts must add up to the peer's total.
- **The settle.** Each leg is 10 minutes after a 1-minute settle. This deviates from the
  runbook, and the arbiter accepted the deviation: the settle is cut at the log's byte offset after
  the settle minute, not from the pair's first `Up`.
- **The Linux seat** logged at `info`, so its own network reports and path reports were not
  taken.

### L0: home LAN (the control)

- **Window:** 05:05:38Z start, 05:06:38Z settle end, 05:16:38Z end.
- **Network reports:** 26 `net_report generated`; 26 `udp_v4: true`; 26 `global_v4: Some`.
- **The path to the Linux seat:** 60 samples. Direct 60, relay 0, mixed 0, unknown 0 (the sum,
  60, equals the total).
- **Direct share:** 60 of 60 = 1.00, against the gating target of ≥ 0.95 for the LAN↔LAN
  same-NAT class (`phase-1-mesh-transport.md:933`): pass, at ≥ 30 samples.
- The host did not sleep.
- There were 120 `path_report` lines across the seat's two supervised peers. The second peer
  was also direct in 60 of 60 samples.

### L1: a phone hotspot

The operator reported the Mac seat on the hotspot at 21:42 PST on 2026-12-15.
- **Window:** 05:42:07Z start, 05:43:07Z settle end, 05:53:07Z end.
- **Network reports:** 26 `net_report generated`; 26 `udp_v4: true`; 26 `global_v4: Some`.
  There were 52 `QadProbeReport` lines.
- **The path to the Linux seat:** 60 samples. Direct 60, relay 0, mixed 0, unknown 0 (the sum
  checks).
- **Direct share:** 60 of 60 = 1.00, recorded, with no target.
- The host did not sleep. The second supervised peer was also direct in 60 of 60 samples.
- **The proof that the leg ran on the hotspot.** The hotspot's subnet prefix appears on 186
  lines of L1's byte range and on 0 lines of L0's. The arbiter counted it, and the prefix is not
  written here.
- **Supporting only:** 36 of L1's `path_report` lines for the Linux seat start `rtt_ms=3` or
  `rtt_ms=4`, against 0 in L0. The path's round trip changed between the legs. This is consistent
  with a different network but does not prove one.

### The revert

The Mac seat's config was restored from its backup, checked by hash before and after the copy,
so `mesh=debug` is gone. After the operator's restart, the 2 minutes that followed held:
- 0 `path_report` lines;
- 5 network reports, all `udp_v4: true`.

## What this does not show

- **Which address the direct path used.** `path_report` carries no address, so the log shows that
  the path was direct, not which address it used.
- **Coverage.** One seat pair was gated (with the second peer's counts beside it), on two
  networks, in one sitting.
- **The CGNAT-to-NAT class.** The M3 plan placed L1 under byzantion's hard-pair row
  (`phase-1-mesh-transport.md:936`). These records do not show the hotspot network's NAT type, so
  L1 is not counted as a CGNAT-to-NAT measurement. That class is not measured here.
- **Legs not taken:**
  - L2, from another home or office Wi-Fi, is still owed. It is the leg that closes t8/09.
  - L3, a public Wi-Fi that blocks UDP, was not taken.
  - L4, a seat to the production relay's coordinator, was not taken.
- **IPv6.** QAD is IPv4 only on both relays.
- **The Linux seat's side.** Its build was not read, and its own reports were not taken.
