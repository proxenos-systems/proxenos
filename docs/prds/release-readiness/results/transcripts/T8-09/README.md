# T8-09: both relays redeployed with QUIC address discovery, and the first two re-measure legs, both direct (owed t8/09)

Owed release-readiness t8/09 is an owed defect with no numbered criteria, so this is a
transcript-only record, with no entry in `evidence-registry.json`. It holds the results of the
two steps that item names:
- M2: both relays were redeployed so that they serve QUIC address discovery (QAD).
- M3: two legs of the live re-measure were run.

Every time below is UTC on 2026-12-16 (the evening of 2026-12-15 in PST) unless a date is given.
Every step on a relay box was the operator's own command, run first-hand in the orchestrator's
session. Every M3 count was counted from the Mac seat's log. The arbiter re-counted the two legs'
counts from that log, with equal results; the revert's 2-minute counts were not re-counted. No
address, host name or node id is written here, and neither are the per-source limit's numbers.

## The builds measured

- **The relays.** Both run `proxenos-agora` built from `5a16fd1f1ba54cf6f7d60469e7d44bb81c2de0ab`,
  which pins iroh and iroh-relay 1.5.0 (`git show 5a16fd1f:Cargo.lock`).
  - The build was release, `--locked`, from a clean `git archive`, on a Linux build machine.
  - Binary sha256: `c8f84e8f646f3f1d4ae478fac5b1438acf24914dbb95b857d663d874bcf3ef69`. The same
    file went to both relays.
- **The Mac seat** ran `6e826670bcf52fa424905d86f3a062a1d01b5fa4` (#905's merge), which pins iroh
  1.5.0 (`git show 6e826670:Cargo.lock`).
- **The Linux seat** it was measured against: its build was not read.
- **Not claimed for iroh 1.7.0.** The relays and the Mac seat ran iroh 1.5.0. The Linux seat's
  build was not read, so its iroh version is not known. Nothing here is claimed for iroh 1.7.0,
  which the workspace pins since #946.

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
- `QADv6` found no AAAA record. That this follows from the IPv4-only bind is an inference, not
  a measurement.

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

The counted window before the redeploy (2026-12-14T02:12:19Z to 2026-12-16T01:46:57Z) held no
`udp_v4: true`; the seat's reports between that window's end and 04:37:42Z were not counted
here. After the probe, both drop counters read 0 packets.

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
  `path_report` lines. The edit took effect at a proxd restart. It was reverted afterwards
  (below).
- **Counting.** Every count is an exact-string `grep -c` over the log's byte range for the leg,
  with colour codes stripped first. No field parser was used.
- **The ratio** is a pair's `direct` samples ÷ all its samples after the settle, as byzantion/1.4
  defines it (`docs/prds/byzantion/phase-1-mesh-transport.md:923-930`). This record adds its own
  counting rule:
  - `mixed` and `unknown` count as not direct;
  - the four kind counts (`direct`, `relay`, `mixed`, `unknown`) must add up to the peer's
    `path_report` total. They did in both legs.
- **The settle.** Each leg is 10 minutes after a 1-minute settle. The settle is cut at the log's
  byte offset after the settle minute, not from the pair's first `Up`. The run's runbook prescribed
  this cut. It deviates from the plan and from byzantion/1.4's first-`Up` rule, and the arbiter
  accepted the deviation.
- **The Linux seat** logged at `info`, so its own network reports and path reports were not
  taken.

### L0: home LAN (the control)

- **Window:** 05:05:38Z start, 05:06:38Z settle end, 05:16:38Z end.
- **Network reports:** 26 `net_report generated`; 26 `udp_v4: true`; 26 `global_v4: Some`.
- **The path to the Linux seat:** 60 samples. Direct 60, relay 0, mixed 0, unknown 0 (the sum,
  60, equals the total).
- **Direct share:** 60 of 60 = 1.00, at ≥ 30 samples. The run's results file, a session file that
  is not in the repository, graded L0 PASS against 0.95. This record withdraws that grade, because
  the records do not show the Linux seat's network during L0.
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
- **The Mac seat held a hotspot address during L1.** The hotspot's subnet prefix appears on 186
  lines of L1's byte range and on 0 lines of L0's. The arbiter counted it, and the prefix is not
  written here.
- **Supporting only:** 36 of L1's `path_report` lines for the Linux seat hold an `rtt_ms` value
  beginning 3 or 4, against 0 in L0. These are exact-prefix counts, so they are prefix-ambiguous:
  `rtt_ms=35` also matches `rtt_ms=3`. The path's round trip changed between the legs. This is
  consistent with a different network but does not prove one.

### The revert

The Mac seat's config was restored from its backup, checked by hash before and after the copy,
so `mesh=debug` is gone. After the operator's restart, the 2 minutes that followed held:
- 0 `path_report` lines;
- 5 network reports, all `udp_v4: true`.

## What this does not show

- **Which address the direct path used.** `path_report` carries no address, so the log shows that
  the path was direct, not which address it used.
- **Coverage.** One seat pair was measured (with the second peer's counts beside it), on two
  networks, in one sitting.
- **L0's class.** The records do not show the Linux seat's network during L0, so L0 is not graded
  against byzantion's same-NAT target (`phase-1-mesh-transport.md:933`).
- **That L1's direct path crossed the hotspot.** The Mac seat held a hotspot address during L1,
  but `path_report` carries no address and the records do not show the seat's other interfaces
  down, so L1's direct path is not shown to cross the hotspot.
- **The CGNAT-to-NAT class.** The M3 plan placed L1 under byzantion's hard-pair row
  (`phase-1-mesh-transport.md:936`). These records do not show the hotspot network's NAT type, so
  L1 is not counted as a CGNAT-to-NAT measurement. That class is not measured here.
- **Legs not taken:**
  - L2, from another home or office Wi-Fi, is still owed. It is the leg that closes t8/09.
  - L3, a public Wi-Fi that blocks UDP, was not taken.
  - L4, a seat to the production relay's coordinator, was not taken.
- **IPv6.** QAD is IPv4 only on both relays.
- **The Linux seat's side.** Its build was not read, and its own reports were not taken.

## The prose sweep

This result corrects facts other text may state: that QAD is off, that off-LAN legs take the
relay, and that byzantion/phase-1 M1.4's CGNAT-to-home-NAT 0.0 is a NAT result. M1.4 ran on
2026-07-04 through the spike relay. That relay's config template says its binary does not support
QAD (`spikes/iroh-mesh/scripts/relay-config.toml.tmpl:46-49`); the deployed relay's config was not
read. So every hit was classified.

**Commands**, run at `f69999aa7b20ad1ee581dc97d2867a0eebda13b8`. Each was
`scripts/prose-grep.sh '<phrase>' --count`, wrap-blind and case-blind, with these phrases:
- `address discovery`, `QAD`, `7842`, `udp_v4`;
- `not confirmed on a live box`, `took the relay`, `off-LAN`;
- `stayed relayed`, `stay relayed`, `deliberately NOT enabled`;
- `finding 11`, `CGNAT`, `0.0 direct`, `iroh-relay 1.4.1`, `relay-only`.

`scripts/prose-grep.sh` runs rg, whose defaults skip hidden and binary files. The hits in
`.github/workflows/ci.yml`, in `.claude/rules/mesh.md` and in the fuzz corpus zip came from
`git grep -i -F` with the same phrases at the same commit.

Everything under a `results/transcripts/` folder is out of class: raw captures (JSON, JSONL,
logs, interop matrices) are data, not prose, and the rest are other items' records of their own
runs.

**Fixed in this change:**
- owed t8/09: the stale cause, version and firewall lines, plus a sentence on M1.4 and gortyn/2.4's
  finding 11.
- `README.md:567-572`: the CGNAT-to-home-NAT sentence.
- `docs/future/0046-hosted-relay-tiering-and-free-tier-gate.md:99`: it no longer credits the
  README with a hard-NAT reading.

**Not edited, because they are closed records.** Owed t8/09 corrects what these lines rest on:
M1.4's CGNAT-to-NAT 0.0, gortyn/2.4's finding 11, and G1's close text.
- `docs/prds/byzantion/phase-1-mesh-transport.md:1145-1147` and `:1169-1171`.
- `docs/prds/gortyn/results/M2.4-real-fleet.md:130`, `:134-137`, `:339-341` and `:434`.
- `docs/prds/gortyn/phase-2-ssh-stream-bridge.md:284-287`: G1's close text, "no hole punch through
  the carrier's CGNAT", on the same eight sessions as finding 11.
- `spikes/iroh-mesh/results/M1.4.jsonl`.

**Kept, still true:**
- owed t8/09 `:1` (its title) and `:10`: true of the 2026-11-16 measurement.
- owed t8/11 `:60-62`: a conditional that is now met. The item is Fixed.
- owed t8/10 `:9-14`: a code read pinned to its version. The interim limit it names is now in
  place.
- `crates/proxenos-agora/README.md:223-227` and `:272-274`, and
  `docs/prds/release-readiness/README.md:583`: operator steps and a data-inventory row, true after
  the redeploy.
- Feature descriptions, not deploy state:
  - `docs/decisions/0012-zero-knowledge-boundary.md:125-129` and `:150-153`;
  - `docs/architecture/invariants.md:4685`, `:5199` and `:5420`;
  - `docs/prds/release-readiness/t8-free-relay-tier.md:230`;
  - `crates/proxenos-agora/src/relay.rs:12-20`;
  - `.claude/rules/mesh.md:90-91`.
- The rest of the QAD code, its tests and its notes: the rest of
  `crates/proxenos-agora/src/relay.rs`, its `logging.rs` and `cert.rs:633`, its
  `Cargo.toml:97-100` and `tests/coord/nonmember_candidates.rs:5`; the root `Cargo.toml:394`;
  `changelog.d/relay-quic-address-discovery.md` and `relay-candidates-before-admission.md`.
- `.github/workflows/ci.yml:2947`, `:2949` and `:2962`: the guard that keeps iroh-relay's
  `test-utils` out of every shipped binary's graph, beside the QAD round-trip test.
- `docs/prds/release-readiness/t8-free-relay-tier.md:34` (off-LAN as the free tier's goal) and
  `:1107`; owed t8/10 `:1`, `:6` and `:20-22`; owed t8/11 `:6`.
- The spike relay's own files, true of that relay: `relay-config.toml.tmpl:46-49` and
  `hetzner-cloud-init.sh:12`, under `spikes/iroh-mesh/scripts/`.
- `relay-only` as a path mode, a test rig or a box shape, not a claim that off-LAN legs take the
  relay: `spikes/iroh-mesh/` (sources, `Cargo.toml`, README and results), `spikes/context-delta/`,
  `docs/spikes/context-delta-transport.md`, `tools/iroh-interop/`,
  `crates/proxenos-agora/tests/coord/`, owed t8/11 `:84`, owed t13/20 `:22`, ADR 0012 `:142`,
  ADR 0019 `:120`, ADR 0028 `:422`, `docs/future/0046` `:21`, `0190` `:1209` and `0219` `:60`,
  `t8-free-relay-tier.md:185` and `:1302`, byzantion/phase-1 `:1033`, `:1062` and `:1142`,
  byzantion/phase-5, byzantion/phase-10-billing `:651`, gortyn `M5-fleet-ops.md:203`,
  `docs/prds/release-readiness/README.md:5398`, and owed t9's index line `:203` (a file name).
- Rulings fragments, merged as-builts and records true of their own version.
- The generated owed index lines, t8/09's and t8/10's.
- Plans, ADR quotes and closed-phase prose that treat CGNAT as a cost tail or a hard pair as an
  expectation, not a measured claim.
- The CGNAT gating policy left open: `docs/future/0046` (§3 and its other CGNAT lines) and its
  index line, ADR 0028 `:80` and `:90`, byzantion/phase-10-billing `:65`.
- CGNAT as a scenario or a leg's name, not a NAT result: the bootstrapping member's slot case
  (`crates/proxenos-agora/src/slots.rs:72`, byzantion/phase-10-audit-findings,
  phase-10-billing `:560`, `:568` and `:1652`); the test tooling's CGNAT leg
  (`tools/gortyn-m23/g3-flip.md`, `tools/gortyn-m24/`, `spikes/iroh-mesh/src/` and
  `spikes/iroh-mesh/Cargo.toml:133`); `docs/versioning.md:153` and
  `docs/prds/gortyn/phase-2-ssh-competitive-one-pager.md:156-157` (sessions through the bridge,
  one leg behind CGNAT).

**Out of class:**
- `Cargo.toml:205` and `crates/proxenos-prover/README.md:35` (an unrelated feature).
- CGNAT as an address range, in the private-address refusals and their checker.
- `7842` or `QAD` inside a hash, a timestamp or encoded test data: `Cargo.lock:2511`,
  `docs/prds/byzantion/vllm-backend-design-notes.md:261`,
  `docs/decisions/0023-evidence/console-s2.log`, and the fixtures under
  `crates/proxenos-backends/tests/integration/fixtures/` and
  `ee/crates/proxenos-entitlementd/tests/fixtures/appstore/`, and the binary
  `crates/proxenos-mesh-cert/fuzz/corpus/verify_voucher_seed_corpus.zip`.
- Machine records outside `transcripts/`: `docs/prds/gortyn/results/M2.4.jsonl`,
  `docs/prds/release-readiness/results/T13n.jsonl`, and `spikes/iroh-mesh/results/M1.1.jsonl`
  and `M5.5.jsonl`.
