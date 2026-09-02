#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/2.4 C7 — the standing check over the committed M2.4 evidence.
//
// Re-derives the whole record from the committed transcripts through the ONE
// derivation (tools/gortyn-m24/m24-evidence.mjs) and compares it to the
// committed docs/prds/gortyn/results/M2.4.jsonl field by field: criterion
// ids, `pass`, `status`, `gate` and the `actual`/`expected` prose are
// byte-equal, because the template is deterministic. A hand-edited number, a
// flipped verdict, a criterion quietly dropped, or a transcript changed
// underneath the record all show up as a mismatch — and every leg's summary
// is recomputed from its own raw rows on the way (that half lives in the
// derivation, so it cannot drift from the assembler's).
//
// It also checks the provenance the record claims: one tools HEAD across the
// fleet sessions, clean trees (unless `--allow-dirty`), the `pin` naming that
// HEAD, every transcript the derivation read listed in EXACTLY one sidecar's
// `evidence_files`, and the narrative naming the assembler.
//
// The standing close does not get to bless its own bracket by changing the
// parameters it asks the derivation to use. When either the record or the
// transcript directory resolves to the committed M2.4 artifact, an
// independent literal pins the complete record before any record-supplied
// options are read. Custom fixtures remain parameterized for future rounds.
//
//   node tools/gortyn-m24/validate-m24-evidence.mjs                # the repo's evidence
//   node tools/gortyn-m24/validate-m24-evidence.mjs --self-test    # hermetic
//     [--transcripts DIR] [--record FILE] [--narrative FILE] [--allow-dirty]
//
// Exit 0 on success, 1 on a failed check, 2 on a usage error. Nothing in the
// gate or CI runs this (node is not a gate prerequisite); it is registered as
// a panoptest `generic` suite so "did it run" is recorded.
//
// Zero-dependency; node >= 18.

import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import {
  appendFileSync,
  existsSync,
  lstatSync,
  mkdirSync,
  mkdtempSync,
  readFileSync,
  realpathSync,
  readdirSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { assertIso, parseOptions, readJson, requireOptions, stats } from "./common.mjs";
import { CRITERIA_IDS, SIDECARS, deriveRecord, expectedScanText, writeSyntheticFixture } from "./m24-evidence.mjs";
import { workTreePaths } from "../gortyn-m23/evidence-boundary.mjs";

const NAME = "validate-m24-evidence";
const HERE = dirname(fileURLToPath(import.meta.url));
const RESULTS = join(HERE, "..", "..", "docs", "prds", "gortyn", "results");
const COMMITTED_TRANSCRIPTS = join(RESULTS, "transcripts");
const COMMITTED_RECORD = join(RESULTS, "M2.4.jsonl");
const COMMITTED_NARRATIVE = join(RESULTS, "M2.4-real-fleet.md");
const COMMITTED_EVIDENCE_ROOT = "ab1d95103a428cf2910877d0da5b974db04ce5c0395a3c960208778aabf03c65";
const COLLECTION_HEAD = "e02e0a54560f768ecf6c9934ce644ac1184967a6";
const RECORD_FIELDS = ["hypothesis", "run_id", "host", "pin", "derivation", "criteria", "verdict", "notes"];
const DERIVATION_FIELDS = [
  "module", "assembler", "validator", "g3_target_s", "g4_target_ms", "g5_cold_target_ms",
  "g5_warm_target_us", "allowance_tb", "usage_profile", "cert_not_after", "e20_seats", "e21_seats",
  "g5_hosts", "deferred", "defer_gate", "bracket_unmet",
];
const EVALUATED_CRITERION_FIELDS = ["id", "expected", "actual", "pass", "status"];
const DEFERRED_CRITERION_FIELDS = [...EVALUATED_CRITERION_FIELDS, "gate"];
const USAGE_PROFILE_FIELDS = ["sessions", "keystrokes"];

// The committed close is not allowed to authorize changes to its own brackets,
// deferrals, prose, or verdict. This literal is intentionally independent of
// the record and derivation code; disagreement refuses before record-supplied
// options are read. Custom/scratch records retain their declared parameters.
const STANDING_DERIVATION = Object.freeze({
  "module": "tools/gortyn-m24/m24-evidence.mjs (deriveRecord)",
  "assembler": "tools/gortyn-m24/assemble-m24-record.mjs",
  "validator": "tools/gortyn-m24/validate-m24-evidence.mjs",
  "g3_target_s": 5,
  "g4_target_ms": 250,
  "g5_cold_target_ms": 300,
  "g5_warm_target_us": 10000,
  "allowance_tb": 20,
  "usage_profile": {
    "sessions": 200,
    "keystrokes": 400000
  },
  "cert_not_after": "2026-09-17T23:49:32Z",
  "e20_seats": [
    "mac-dev",
    "odin-dev",
    "frigg",
    "fulla"
  ],
  "e21_seats": [
    "mac-dev",
    "odin-dev",
    "frigg",
    "fulla"
  ],
  "g5_hosts": [
    "thor",
    "odin"
  ],
  "deferred": {},
  "defer_gate": "2.5",
  "bracket_unmet": [
    "G3.flip_stall_mechanism_b",
    "G5.cold_dial_direct_real_pair",
    "G5.warm_stream_open_real_pair"
  ]
});
const STANDING_RECORD = Object.freeze({
  "hypothesis": "M2.4",
  "run_id": "20260829-real-fleet",
  "host": "frigg (linux, Linux 6.18.44-200.fc44.x86_64, OpenSSH_10.2p1, OpenSSL 3.5.7 9 Jun 2026); fulla (macos, Darwin 25.5.0, OpenSSH_10.2p1, LibreSSL 3.3.6); odin (linux, Linux 7.1.7-200.fc44.x86_64, OpenSSH_10.2p1, OpenSSL 3.5.7 9 Jun 2026); thor (macos, Darwin 25.6.0, OpenSSH_10.3p1, LibreSSL 3.3.6) — the live gortyn fleet, epoch 21 / grant seq 3 at the close",
  "pin": "tools/gortyn-m24 + tools/gortyn-m23 at e02e0a54560f768ecf6c9934ce644ac1184967a6 (clean trees on every fleet session); per-seat proxd frigg=proxd-d2c3fd9, fulla=proxd-d2c3fd9, odin=proxd-d2c3fd9, thor=proxd-d2c3fd9; node frigg=none, fulla=none, odin=v22.23.2, thor=v26.7.0; sidecars M2.4-s3-run.json, M2.4-s4-run.json, M2.4-s5-run.json; transcripts/M2.4-*",
  derivation: STANDING_DERIVATION,
  criteria: [
    {
      "id": "E20.validity_refresh_fulla_join_seq2",
      "expected": "the epoch-20 ceremony on the real fleet: every cert re-minted past the epoch-19 expiry, fulla joins as the ninth member, and grant seq 2 installs on every live seat (3 ssh-admission records + the re-carried inference-egress grant, the seq-1 id revoked by omission); the compose → mac-dev-install wall clock recorded as the M8 metric",
      "actual": "phone-rooted ceremony (v5 request; runbook §1–§7): membership 8 → 9, the NEW member 9b412944-0cff-47cc-a1d8-9da529b81d41 (fulla); every epoch-20 member's not_after outlives the epoch-19 expiry 2026-09-17T23:49:32Z — the refresh, read back over tag 98 (transcripts/M2.4-e20-tag98-{before,after}-mac-dev.json). grant.set_installed seq 2 on 4 seats (mac-dev, odin-dev, frigg, fulla), records_verified 4, dropped_unverifiable 0, revoked [\"offload-hosted-fallback-mac-dev\"] (a widening in time is omit + a new id under mint_compare, never an edit); mesh.snapshot_installed epoch 20 / members 9 on each. Wall clock t0 (compose) → mac-dev's own set_installed row = 7.3 min on ONE clock (the M1.1-d baseline was 17.3 min without a join) — recorded, never gated",
      "pass": true,
      "status": "evaluated"
    },
    {
      "id": "G1.client_matrix_mac_dev_to_odin_dev",
      "expected": "unmodified ssh, scp, sftp and rsync reach odin-dev from mac-dev over the LAN through `ProxyCommand proxenos-ssh dial`, each leg moving real bytes checked by sha256 at both ends; VS Code Remote-SSH recorded as the fifth, manual client",
      "actual": "LAN, mac-dev → odin-dev: transcripts/M2.4-g1-lan-g1.json (OpenSSH_10.3p1, LibreSSL 3.3.6, openrsync: protocol version 29, 1,048,576 B payload, sha256 both ends): 6 leg(s) passed (ssh-true, ssh-cat-roundtrip, scp-up-down, sftp-put-get, rsync-up-down, cleanup). VS Code Remote-SSH: run, its authenticated-via-proxy line in transcripts/M2.4-g1-lan-vscode.txt is bound to audit peer c41d6486-5f89-4b3e-9e51-357baef8e1da",
      "pass": true,
      "status": "evaluated"
    },
    {
      "id": "G1.client_matrix_odin_dev_to_mac_dev_cgnat",
      "expected": "the same matrix in the reverse direction while the dialing seat is behind CGNAT (mac-dev on the iPhone tether): the bridge does not depend on a routable address on either side",
      "actual": "CGNAT, odin-dev → mac-dev (mac-dev on pure cellular, Wi-Fi off): transcripts/M2.4-g1-cgnat-g1.json (OpenSSH_10.2p1, OpenSSL 3.5.7 9 Jun 2026, rsync  version 3.4.4  protocol version 32, 1,048,576 B payload, sha256 both ends): 6 leg(s) passed (ssh-true, ssh-cat-roundtrip, scp-up-down, sftp-put-get, rsync-up-down, cleanup). VS Code Remote-SSH: run, its authenticated-via-proxy line in transcripts/M2.4-g1-cgnat-vscode.txt is bound to audit peer 47a22b92-ecae-4dfc-8e0b-028ea98c47c9",
      "pass": true,
      "status": "evaluated"
    },
    {
      "id": "G1.frigg_target_smoke",
      "expected": "frigg answers as a TARGET from both dialers (mac-dev and odin-dev) — the third seat, admitted by its own seq-2 record",
      "actual": "from mac-dev: transcripts/M2.4-g1-frigg-g1.json (OpenSSH_10.3p1, LibreSSL 3.3.6, openrsync: protocol version 29, 1,048,576 B payload, sha256 both ends): 6 leg(s) passed (ssh-true, ssh-cat-roundtrip, scp-up-down, sftp-put-get, rsync-up-down, cleanup). VS Code Remote-SSH: not run. From odin-dev: transcripts/M2.4-g1-frigg-odin-g1.json (OpenSSH_10.2p1, OpenSSL 3.5.7 9 Jun 2026, rsync  version 3.4.4  protocol version 32, 1,048,576 B payload, sha256 both ends): 6 leg(s) passed (ssh-true, ssh-cat-roundtrip, scp-up-down, sftp-put-get, rsync-up-down, cleanup). VS Code Remote-SSH: not run; audit read-back absent — M2.4-only ratification item: the derivation accepted a null without a deferral; the six client outcomes remain ratified smoke, but lack matrix-scoped hash-chain target/path binding, a limitation that does not invalidate the observed client behavior; future G1 collections require the three audit arguments",
      "pass": true,
      "status": "evaluated"
    },
    {
      "id": "G2.loopback_only_fleet_gate",
      "expected": "after the per-seat P2-16 flips, no Linux/macOS seat's sshd answers on port 22 from off the box and every one binds loopback only — the SAME scanner as the BEFORE picture, in --expect-loopback gate mode, where an inconclusive leg (unresolved/error) FAILS rather than reading as not-exposed",
      "actual": "tools/fleet/scan-ssh-exposure.sh --expect-loopback (port 22, mode \"gate\"; transcripts/M2.4-g2-scan-gate.{json,txt}, the text rendered from the JSON): 4 non-Windows seat(s) — thor external[v4=closed v6=absent] on-node[loopback]; odin external[v4=closed v6=absent] on-node[loopback]; frigg external[v4=closed v6=absent] on-node[loopback]; fulla external[v4=closed v6=absent] on-node[loopback]; 2 Windows seat(s) carve out (mjolnir, baldur). The BEFORE picture (M2.3, transcripts/M2.3-g2-scan-before.*) had 3 seats binding wildcard and 5 answering externally — the gate run exits 0",
      "pass": true,
      "status": "evaluated"
    },
    {
      "id": "G3.flip_stall_mechanism_a",
      "expected": "a live ssh session through the ProxyCommand survives an INTERFACE flip on the dialing seat (Wi-Fi dropped, traffic moves to the iPhone tether) with a keystroke stall ≤ [target 5] s, the flip executed and stamped by the probe at its command's EXIT",
      "actual": "mechanism A (mac-dev (thor) → odin-dev (odin), carrier T-Mobile, tunnel_down_verified true): max_inter_echo_gap_ms 1485 against the [target 5] s bracket, first_echo_after_flip_ms 1320, survived true, 1783/1783 echoed (0 lost), RTT p50 13.6 / p95 351 / max 1388 ms recomputed from transcripts/M2.4-g3-a-samples.jsonl; the paired restore exited 0 — the actions[] entry, not the printed summary line, is the restoration signal. The TARGET's served row records path_kind \"direct\" (the migration proof; the dialed row's \"direct\" records open time only)",
      "pass": true,
      "status": "evaluated"
    },
    {
      "id": "G3.flip_stall_mechanism_b",
      "expected": "the same survival under a forced direct→relay migration (UDP to the target blocked on BOTH families), stall ≤ [target 5] s; the migration proved by the TARGET's served row, never the dialer's",
      "actual": "mechanism B (mac-dev (thor) → odin-dev (odin), carrier T-Mobile, tunnel_down_verified true; block `pf anchor com.apple/g3, v4 AND v6 (M1.4 both-families rule): 'block drop out quick proto udp from any to 192.168.1.107' + inet6 twins for fd52:6197:d085:445d:49af:bb52:a9f8:655a and fe80::4407:fad:8232:fd12; installed at flip (60 s), held past session close (--restore-at 190, teardown-flushed, restore code 0)`): max_inter_echo_gap_ms 15632 against the [target 5] s bracket, first_echo_after_flip_ms 15591, survived true, 1783/1783 echoed (0 lost), RTT p50 328 / p95 6642 / max 15535 ms recomputed from transcripts/M2.4-g3-b-samples.jsonl; the paired restore exited 0 — the actions[] entry, not the printed summary line, is the restoration signal. The TARGET's served row records path_kind \"mixed\" (the migration proof; the dialed row's \"direct\" records open time only). FINDING: the stall 15632 ms exceeds the [target 5] s bracket",
      "pass": false,
      "status": "evaluated"
    },
    {
      "id": "E21.seq3_ceremony_wall_clock",
      "expected": "the epoch-21 ceremony: 9 existing members unchanged, grant seq 3 the steady-state set — `ssh-mac-dev-from-odin-dev` REVOKED by omission (that revocation IS G4) and fulla's record added; the compose → install wall clock recorded",
      "actual": "phone-rooted, 9 existing / 0 new: grant.set_installed seq 3 on 4 seats (mac-dev, odin-dev, frigg, fulla), revoking ssh-mac-dev-from-odin-dev; tag 98 after the install reads epoch 21 with 9 members (transcripts/M2.4-e21-tag98-after-mac-dev.json). Wall clock t0 → mac-dev's set_installed row = 40.6 min, ONE clock. The fleet's next validity refresh is due 30 d after this signing",
      "pass": true,
      "status": "evaluated"
    },
    {
      "id": "G4.revocation_teardown_real_fleet",
      "expected": "the M2.3 in-process bracket on the REAL fleet at N = 1: the seq-3 install revokes a HELD cross-seat session and the target's sweep closes it — install → teardown ≤ [target 250] ms, both stamps on the target's own clock; delivery → teardown recorded beside it",
      "actual": "the held odin-dev → mac-dev session, torn down by the epoch-21 install (mac-dev is compose host, target and the one clock): install → teardown 1.00 ms (mac-dev's grant.set_installed seq 3 row → its served ssh.stream_closed row, clean=false; both from mac-dev's hash chain, so ONE clock at the audit timestamp's millisecond resolution). delivery → teardown 3420 ms from t_drop (the file drop, also stamped on mac-dev). The held client exited 255 with one stderr line `proxenos-ssh: relay closed: error (3610 B up, 4294 B down)` at 2026-09-01T19:28:38.732Z — stamped on ODIN's clock and therefore recorded, never differenced against a mac-dev stamp (cross-seat). N = 1: a single real-fleet sample ratifies the bracket if it sits inside, and MOVES it otherwise — never a re-collection trigger",
      "pass": true,
      "status": "evaluated"
    },
    {
      "id": "G5.cold_dial_direct_real_pair",
      "expected": "the real-pair cold dial 2.3 left bracketed: the first dial after the DIALER's proxd restarts (the only event that drops the cached QUIC connection — iroh keep-alives mean no idle gap ever yields one), client spawn → sshd's banner byte, direct path, ≤ [target 300] ms p95 on both directions",
      "actual": "g5-real-pair.mjs, 5 boots × (1 cold + 30 warm dials + 5 `ssh <alias> true`) per direction, every row `direct` and every cohort cold-first/warm-rest BY the audit row (a reconnect fails the run instead of relabelling): thor p50 28.2 / p95 37.4 / max 37.4 ms; odin p50 48.2 / p95 775 / max 775 ms spawn → first byte (door-side dial_us thor p50 13333 / p95 22433 / max 22433 µs; odin p50 15471 / p95 743039 / max 743039 µs, off the dialing seat's tracing line — never the audit row). The M2.3 loopback FLOOR was 14.8 / 9.33 ms p95; this number carries discovery and path setup. FINDING: M2.4-g5-direct-odin p95 775 ms outside the bracket",
      "pass": false,
      "status": "evaluated"
    },
    {
      "id": "G5.warm_stream_open_real_pair",
      "expected": "a stream opened on the already-live cached connection: the door's own dial_us ≤ [target 10] ms p95 on the real pair, labelled warm BY the audit row and required to be so",
      "actual": "thor dial_us p50 3594 / p95 5993 / max 19972 µs (n=150), client spawn → first byte p50 23.9 / p95 62.4 / max 123 ms; odin dial_us p50 5122 / p95 26645 / max 1065384 µs (n=150), client spawn → first byte p50 40.3 / p95 130 / max 1091 ms. The cold − warm p50 delta is the dial's own cost on the real path: thor 4.29 ms; odin 7.94 ms. FINDING: M2.4-g5-direct-odin dial_us p95 26645 µs outside the bracket",
      "pass": false,
      "status": "evaluated"
    },
    {
      "id": "G5.idle_close_edge",
      "expected": "the edge 2.3 could not measure: does an idle gap ever drop the cached ssh connection? Recorded, not gated — a dial after each of several idle gaps, labelled by the audit row",
      "actual": "the gap series thor 5s→warm, 15s→warm, 30s→warm, 60s→warm, 120s→warm; odin 5s→warm, 15s→warm, 30s→warm, 60s→warm, 120s→warm: every post-gap dial is WARM, which is the documented consequence of iroh heartbeating each cached QUIC connection while the supervisor never idle-closes the ssh conn — `cold` on this fleet follows a dialer proxd RESTART and nothing else. Recorded; the 2.3 note \"the cache's idle-close edge is unmeasured\" is discharged",
      "pass": true,
      "status": "evaluated"
    },
    {
      "id": "G5.cold_dial_relay_real_pair",
      "expected": "the same cold dial with the direct path blocked, so every dial rides fsn1: RECORDED as the relay bound, not gated (the direct bracket does not carry the relay's RTT)",
      "actual": "under the mechanism-B block, 5 boots: cold spawn → first byte p50 679 / p95 716 / max 716 ms, door dial_us p50 661916 / p95 701234 / max 701234 µs; warm p50 342 / p95 432 / max 533 ms / dial_us p50 305053 / p95 394730 / max 498572 µs. Every row's path_kind is `relay` and every first-after-restart row `cold`. Recorded as the relay bound — the [target 300] ms p95 bracket is ratified QUALIFIED to the direct path",
      "pass": true,
      "status": "evaluated"
    },
    {
      "id": "G6.direct_rtt_real_pair",
      "expected": "keystroke RTT and the fixed + marginal SSH byte model on the REAL pair over the direct path, both ends' rows agreeing on every tally; the raw per-keystroke samples retained",
      "actual": "rtt-probe over `ssh <alias> cat` through the real ProxyCommand, 600 keystrokes at 100 ms, after a zero-input control session with the same command: RTT median 4.04 / p95 5.61 / max 244 ms recomputed from transcripts/M2.4-g6-direct-g6-rtt-samples.jsonl (600 rows), 600/600 echoed, 0 lost. Bytes at the door: control 2,962 up / 3,342 down B (fixed KEX + session setup), MARGINAL 51.7 / 51.7 B per keystroke; the served rows on the TARGET record path_kind [\"direct\",\"direct\"] and pair the dialer's tallies exactly. The M2.3 local twin read ≈ 87 / 88 B marginal (thor / odin)",
      "pass": true,
      "status": "evaluated"
    },
    {
      "id": "G6.relay_rtt_real_pair",
      "expected": "the relay column M2.3 could not fill: the same probe through fsn1, against the direct twin — RECORDED, not gated (the PRD's G6 wording)",
      "actual": "same pair, same command, the direct path blocked so every byte rides fsn1 (relay: managed — never a URL): RTT median 304 / p95 552 / max 3455 ms over 600 keystrokes, 600 echoed / 0 lost; the relay's interactive OVERHEAD against the direct twin is 300 ms at the median. Bytes: control 2,962 up / 3,342 down B, marginal 49.4 / 48.2 B per keystroke; the target's served rows record [\"relay\",\"relay\"] — the migration proof",
      "pass": true,
      "status": "evaluated"
    },
    {
      "id": "G6.relay_cost_model_monthly",
      "expected": "the per-seat monthly relay figure published from the measured fixed + marginal model against the provider allowance (ADR 0028's H3c rule: the relay's budget is the allowance), under a DECLARED usage profile",
      "actual": "from the relay leg: fixed 6,304 B per session (up+down) + 97.7 B per keystroke (up+down). Under the DECLARED profile 200 sessions/month × 400,000 keystrokes/month: 40,332,800 B ≈ 40.3 MB per seat per month, 0.000202 % of the 20 TB fsn1 allowance (≈ €4/mo, ADR 0028). An EXTRAPOLATION, stated as one: no metering exists, the profile is declared rather than measured, and SSH keystroke traffic is the only stream modelled — recorded, never gated",
      "pass": true,
      "status": "evaluated"
    }
  ],
  verdict: "FINDINGS",
  notes: [
    "Box ↔ seat, stated once: thor = the seat `mac-dev`, odin = `odin-dev`; frigg and fulla name both. The scanner's BEFORE/AFTER tables key on the BOX name (its LAN identity), the audit rows and grant records on the seat's device uuid.",
    "Enforcement posture is `off` on every seat throughout — ssh admission enforces at `off` by construction (the poller installs in every posture and the sweep is grant-gated); `audit` would make every gate meaningless because retention never tears down. Arming is post-close, per the arming runbook.",
    "Clocks: every latency here is a difference between two stamps from ONE seat's hash chain (G4's install → teardown and delivery → teardown are both mac-dev's; the ceremony wall clocks are the compose host's t0 → its own row). The one cross-seat observation — the held client's exit on odin — is RECORDED with its seat named and never differenced against a mac-dev stamp. Audit timestamps are RFC 3339 with the Z suffix; the derivation reads them at millisecond resolution.",
    "Assert vs. pass: a shape that does not recompute from its raw rows, a run whose homelab tunnel was up, or a held client that exited cleanly REFUSES the derivation — there is no evidence to record. A gate's own predicate over the measured number is `pass`, and a red is a FINDING carried in the row (g3-flip.md: a red number is still the number). `survived` and `echoes_lost` ride the pass predicate for that reason: a flip command that failed leaves a small inter-echo gap, which a gap-only predicate would read as a pass.",
    "p50 / p95 / max are nearest-rank over each series, recomputed here from the retained raw rows; at N = 30 p95 is the 2nd-largest sample, at N = 5 it is the max. Nothing is asserted about a latency — the brackets are ratified or moved by hand at the close, from these numbers (the house rule).",
    "The tunnel-down rule (byzantion/1 M1.4): the Mac's proxd never runs with the homelab WireGuard tunnel up inside a measured window — a LAN route masks the CGNAT leg entirely. Every G3 context records `tunnel_down_verified`, and the derivation refuses a run without it.",
    "G3's flip mark is the flip COMMAND's exit, so every flip command blocks until its own effect is observable (`until ! ifconfig … status: active`, `pfctl -a com.apple/g3 -sr | grep -q`); a mark stamped early reads `first_echo_after_flip_ms` LOW, in the gate's favour. After any run the restoration signal is the summary's `actions[]` entry with `code: 0`, never the printed summary line.",
    "Assembled by tools/gortyn-m24/assemble-m24-record.mjs from the transcripts through the ONE derivation in m24-evidence.mjs; tools/gortyn-m24/validate-m24-evidence.mjs RE-DERIVES from the same committed files and compares this record field by field. Verdict computed mechanically over the partition (0 deferred row(s)): PASS = every evaluated row met; FINDINGS = every unmet row is a PROPOSED bracket (a \"[target N]\" the close ratifies or retains), carried as a finding in its row — here G3.flip_stall_mechanism_b, G5.cold_dial_direct_real_pair, G5.warm_stream_open_real_pair; FAIL = a hard gate unmet. The all-rows predicate jq -e '([.criteria[] | select(.status == \"evaluated\") | .pass] | all) and ([.criteria[] | select(.pass == null) | .status | startswith(\"deferred\")] | all) and ([.criteria[] | select(.pass == null)] | length == 0)' M2.4.jsonl FAILS on G3.flip_stall_mechanism_b, G5.cold_dial_direct_real_pair, G5.warm_stream_open_real_pair — a finding is not a pass, and the rows say so; the verdict's classification is derivation.bracket_unmet, round-tripped by the validator. A hand edit to any row must leave the verdict unchanged and re-run the validator (the 171a3c8 single-criterion-edit discipline)."
  ],
});

const STANDING_SIDECAR_MANIFEST = {
  "M2.4-s3-run.json": {
    leg: "s3-lan",
    started: "2026-08-29T23:19:23Z",
    ended: "2026-08-31T18:51:42Z",
    head: COLLECTION_HEAD,
    evidence_count: 42,
    seats: {
      thor: { os: "macos", probed: "local" },
      odin: { os: "linux", probed: "ssh" },
      frigg: { os: "linux", probed: "ssh" },
      fulla: { os: "macos", probed: "ssh" },
    },
  },
  "M2.4-s4-run.json": {
    leg: "s4-tethered",
    started: "2026-08-31T20:24:00Z",
    ended: "2026-08-31T21:06:54Z",
    head: COLLECTION_HEAD,
    evidence_count: 24,
    seats: {
      thor: { os: "macos", probed: "local" },
      odin: { os: "linux", probed: "ssh" },
    },
  },
  "M2.4-s5-run.json": {
    leg: "s5-ceremony2-flips",
    started: "2026-09-01T18:46:06Z",
    ended: "2026-09-01T19:56:22Z",
    head: COLLECTION_HEAD,
    evidence_count: 29,
    seats: {
      thor: { os: "macos", probed: "local" },
      odin: { os: "linux", probed: "ssh" },
      frigg: { os: "linux", probed: "ssh" },
      fulla: { os: "macos", probed: "ssh" },
    },
  },
};

class UsageError extends Error {}

export function parseConfig(options) {
  requireOptions(options, [], ["transcripts", "record", "narrative", "allow-dirty", "self-test"]);
  const cfg = {
    transcripts: options.transcripts ?? COMMITTED_TRANSCRIPTS,
    record: options.record ?? COMMITTED_RECORD,
    narrative: options.narrative ?? COMMITTED_NARRATIVE,
    allowDirty: options["allow-dirty"] === true,
  };
  if (cfg.allowDirty) {
    const inside = workTreePaths([
      ["--transcripts", cfg.transcripts],
      ["--record", cfg.record],
      ["--narrative", cfg.narrative],
    ]);
    if (inside.length > 0) {
      throw new UsageError(`--allow-dirty requires paths outside every git work tree for ${inside.join(", ")}`);
    }
  }
  return cfg;
}

function readOneJsonLine(path) {
  const lines = readFileSync(path, "utf8").split(/\r?\n/).filter((l) => l.trim() !== "");
  assert.equal(lines.length, 1, `${path} must contain exactly one JSONL record`);
  return JSON.parse(lines[0]);
}

/** Canonical identity closes symlink aliases around the standing boundary. */
export function standingPathIdentity(cfg) {
  return {
    record: realpathSync(cfg.record) === realpathSync(COMMITTED_RECORD),
    transcripts: realpathSync(cfg.transcripts) === realpathSync(COMMITTED_TRANSCRIPTS),
  };
}

/**
 * Refuse a standing-record disagreement before its self-declared derivation
 * options can authorize the changed value. Scratch records never call this.
 */
export function checkStandingRecord(record) {
  assert(record != null && typeof record === "object" && !Array.isArray(record), "the standing record is not an object");
  assert.deepEqual(
    Object.keys(record),
    Object.keys(STANDING_RECORD),
    "standing record: top-level fields/order disagree with the independent literal",
  );
  for (const field of ["hypothesis", "run_id", "host", "pin", "verdict"]) {
    assert.deepEqual(record[field], STANDING_RECORD[field], `standing record.${field} disagrees with the independent literal`);
  }

  assert(
    record.derivation != null && typeof record.derivation === "object" && !Array.isArray(record.derivation),
    "standing record.derivation is not an object",
  );
  assert.deepEqual(
    Object.keys(record.derivation),
    Object.keys(STANDING_DERIVATION),
    "standing record.derivation fields/order disagree with the independent literal",
  );
  for (const [field, expected] of Object.entries(STANDING_DERIVATION)) {
    assert.deepEqual(
      record.derivation[field],
      expected,
      `standing record.derivation.${field} disagrees with the independent literal`,
    );
  }

  assert(Array.isArray(record.criteria), "standing record.criteria is not a list");
  assert.equal(record.criteria.length, STANDING_RECORD.criteria.length, "standing record.criteria length disagrees with the independent literal");
  for (const [index, expected] of STANDING_RECORD.criteria.entries()) {
    const criterion = record.criteria[index];
    assert(criterion != null && typeof criterion === "object" && !Array.isArray(criterion), `standing criterion ${index + 1} is not an object`);
    assert.deepEqual(
      Object.keys(criterion),
      Object.keys(expected),
      `standing criterion ${index + 1} fields/order disagree with the independent literal`,
    );
    for (const [field, value] of Object.entries(expected)) {
      assert.deepEqual(
        criterion[field],
        value,
        `standing criterion ${expected.id}: ${field} disagrees with the independent literal`,
      );
    }
  }

  assert(Array.isArray(record.notes), "standing record.notes is not a list");
  assert.equal(record.notes.length, STANDING_RECORD.notes.length, "standing record.notes length disagrees with the independent literal");
  for (const [index, expected] of STANDING_RECORD.notes.entries()) {
    assert.equal(record.notes[index], expected, `standing record.notes[${index}] disagrees with the independent literal`);
  }
}

/**
 * Parsed-object equality cannot see duplicate JSON keys because JSON.parse
 * keeps only the last value, and a comparison against the file's OWN parse
 * cannot see a reordered nested object either (deepEqual is order-blind
 * inside objects). The standing record therefore pins its raw one-line
 * serialization against the independent literal; scratch records
 * deliberately retain format freedom.
 */
export function checkStandingRecordSerialization(path) {
  assert.equal(
    readFileSync(path, "utf8"),
    `${JSON.stringify(STANDING_RECORD)}\n`,
    "standing record must use canonical one-line JSON (duplicate keys, whitespace, and alternate escaping are forbidden)",
  );
}

function assertClosedObject(value, fields, label) {
  assert(value != null && typeof value === "object" && !Array.isArray(value), `${label} must be an object`);
  assert.deepEqual(Object.keys(value).sort(), [...fields].sort(), `${label}: fields`);
}

function assertNonemptyString(value, label) {
  assert(typeof value === "string" && value.trim() !== "", `${label} must be a non-empty string`);
}

function assertStringList(value, label, allowEmpty = false) {
  assert(Array.isArray(value), `${label} must be a list`);
  assert(allowEmpty || value.length > 0, `${label} must not be empty`);
  for (const [index, item] of value.entries()) assertNonemptyString(item, `${label}[${index}]`);
  assert.equal(new Set(value).size, value.length, `${label} must not contain duplicates`);
}

/** Values remain parameterized for scratch rounds, but their record shape and types do not. */
export function checkRecordSchema(record) {
  assertClosedObject(record, RECORD_FIELDS, "record");
  for (const field of ["hypothesis", "run_id", "host", "pin"]) {
    assertNonemptyString(record[field], `record.${field}`);
  }
  assert(["PASS", "FINDINGS", "FAIL"].includes(record.verdict), "record.verdict must be PASS, FINDINGS, or FAIL");

  const d = record.derivation;
  assertClosedObject(d, DERIVATION_FIELDS, "record.derivation");
  for (const field of ["module", "assembler", "validator", "defer_gate"]) {
    assertNonemptyString(d[field], `record.derivation.${field}`);
  }
  for (const field of ["g3_target_s", "g4_target_ms", "g5_cold_target_ms", "g5_warm_target_us", "allowance_tb"]) {
    assert(
      typeof d[field] === "number" && Number.isFinite(d[field]) && d[field] > 0,
      `record.derivation.${field} must be a positive finite number`,
    );
  }
  assertIso(d.cert_not_after, "record.derivation.cert_not_after");
  assertStringList(d.e20_seats, "record.derivation.e20_seats");
  assertStringList(d.e21_seats, "record.derivation.e21_seats");
  assertStringList(d.g5_hosts, "record.derivation.g5_hosts");
  assertStringList(d.bracket_unmet, "record.derivation.bracket_unmet", true);
  for (const id of d.bracket_unmet) {
    assert(CRITERIA_IDS.includes(id), `record.derivation.bracket_unmet names unknown criterion ${id}`);
  }
  assert(d.deferred != null && typeof d.deferred === "object" && !Array.isArray(d.deferred), "record.derivation.deferred must be an object");
  for (const [id, reason] of Object.entries(d.deferred)) {
    assert(CRITERIA_IDS.includes(id), `record.derivation.deferred names unknown criterion ${id}`);
    assertNonemptyString(reason, `record.derivation.deferred.${id}`);
  }
  assertClosedObject(d.usage_profile, USAGE_PROFILE_FIELDS, "record.derivation.usage_profile");
  for (const field of USAGE_PROFILE_FIELDS) {
    assert(
      Number.isSafeInteger(d.usage_profile[field]) && d.usage_profile[field] > 0,
      `record.derivation.usage_profile.${field} must be a positive safe integer`,
    );
  }

  assert(Array.isArray(record.criteria), "record.criteria must be a list");
  assert.equal(record.criteria.length, CRITERIA_IDS.length, "record.criteria must contain the exact M2.4 criterion count");
  for (const [index, criterion] of record.criteria.entries()) {
    const label = `record.criteria[${index}]`;
    const deferred = criterion != null && criterion.pass === null;
    assertClosedObject(criterion, deferred ? DEFERRED_CRITERION_FIELDS : EVALUATED_CRITERION_FIELDS, label);
    for (const field of ["id", "expected", "actual", "status"]) {
      assertNonemptyString(criterion[field], `${label}.${field}`);
    }
    if (deferred) {
      assert(
        criterion.status.startsWith("deferred (") && criterion.status.endsWith(")"),
        `${label}.status must be deferred (<reason>) when pass is null`,
      );
      assertNonemptyString(criterion.gate, `${label}.gate`);
    } else {
      assert.equal(typeof criterion.pass, "boolean", `${label}.pass must be boolean when evaluated`);
      assert.equal(criterion.status, "evaluated", `${label}.status must be evaluated when pass is boolean`);
    }
  }

  assert(Array.isArray(record.notes), "record.notes must be a list");
  assert(record.notes.length > 0, "record.notes must not be empty");
  for (const [index, note] of record.notes.entries()) assertNonemptyString(note, `record.notes[${index}]`);
}

/** The derivation parameters the record was written with, read off the record. */
export function optionsFromRecord(committed, allowDirty) {
  const d = committed.derivation;
  assert(
    d != null && typeof d === "object",
    "the record has no `derivation` block: it was not written by assemble-m24-record.mjs, so its parameters are unknown",
  );
  for (const field of [
    "g3_target_s", "g4_target_ms", "g5_cold_target_ms", "g5_warm_target_us", "allowance_tb",
    "cert_not_after", "e20_seats", "e21_seats", "g5_hosts", "defer_gate", "bracket_unmet",
  ]) {
    assert(
      d[field] != null,
      `the record's derivation block has no ${field}: the re-derivation would silently fall back to a default`,
    );
  }
  return {
    allowDirty,
    g3TargetS: d.g3_target_s,
    g4TargetMs: d.g4_target_ms,
    g5ColdTargetMs: d.g5_cold_target_ms,
    g5WarmTargetUs: d.g5_warm_target_us,
    allowanceTb: d.allowance_tb,
    usageProfile: d.usage_profile,
    certNotAfter: d.cert_not_after,
    e20Seats: d.e20_seats,
    e21Seats: d.e21_seats,
    g5Hosts: d.g5_hosts,
    defer: d.deferred ?? {},
    deferGate: d.defer_gate,
  };
}

/** Field-by-field, so a mismatch names the row and the field, never "objects differ". */
export function compareRecords(derived, committed) {
  // Criteria first: a changed transcript shows up as the ROW that moved, not
  // as a bare verdict mismatch further up the record.
  assert.deepEqual(
    committed.criteria.map((c) => c.id),
    derived.criteria.map((c) => c.id),
    "the criterion ids (or their order) do not match",
  );
  for (const [i, want] of derived.criteria.entries()) {
    const got = committed.criteria[i];
    for (const field of ["expected", "actual", "pass", "status"]) {
      assert.deepEqual(got[field], want[field], `criterion ${want.id}: ${field} does not match the re-derivation`);
    }
    assert.equal(
      Object.hasOwn(got, "gate"),
      Object.hasOwn(want, "gate"),
      `criterion ${want.id}: a \`gate\` key belongs on deferred rows only`,
    );
    if (Object.hasOwn(want, "gate")) assert.equal(got.gate, want.gate, `criterion ${want.id}: gate`);
  }
  for (const field of ["hypothesis", "run_id", "host", "pin", "verdict"]) {
    assert.equal(committed[field], derived[field], `record.${field} does not match the re-derivation`);
  }
  assert.deepEqual(committed.derivation, derived.derivation, "record.derivation does not round-trip");
  assert.deepEqual(committed.notes, derived.notes, "record.notes do not match the re-derivation");
}

/** The M1.1-d partition, checked here so a hand edit cannot fall out of both halves. */
export function checkPartition(record) {
  const evaluated = record.criteria.filter((c) => c.status === "evaluated");
  const deferred = record.criteria.filter((c) => c.pass == null);
  assert.equal(
    evaluated.length + deferred.length,
    record.criteria.length,
    "a criterion is in neither partition: `status` must be exactly \"evaluated\" or \"deferred (<reason>)\"",
  );
  assert(evaluated.every((c) => typeof c.pass === "boolean"), "an evaluated row has no boolean pass");
  assert(deferred.every((c) => c.status.startsWith("deferred")), "a pass-null row is not marked deferred");
  assert(deferred.every((c) => Object.hasOwn(c, "gate")), "a deferred row names no follow-up gate");
  assert(evaluated.every((c) => !Object.hasOwn(c, "gate")), "an evaluated row still carries its `gate` key");
  assert.equal(new Set(record.criteria.map((c) => c.id)).size, record.criteria.length, "duplicate criterion ids");
  assert.deepEqual(record.criteria.map((c) => c.id), CRITERIA_IDS, "the record's criteria are not the M2.4 set");
  const failed = evaluated.filter((c) => c.pass === false).map((c) => c.id);
  // The third verdict value rides derivation.bracket_unmet — the rows unmet
  // on a PROPOSED bracket alone. It must name failed rows only (a hand edit
  // that "reclassifies" a passing or a hard-failed row is refused here, and
  // its content is round-tripped against the re-derivation by compareRecords).
  const bracketUnmet = record.derivation?.bracket_unmet ?? [];
  assert(Array.isArray(bracketUnmet), "derivation.bracket_unmet is not a list");
  assert(
    bracketUnmet.every((id) => failed.includes(id)),
    `derivation.bracket_unmet names a row that did not fail (${bracketUnmet.filter((id) => !failed.includes(id)).join(", ")})`,
  );
  const hard = failed.filter((id) => !bracketUnmet.includes(id));
  assert.equal(
    record.verdict,
    hard.length ? "FAIL" : failed.length ? "FINDINGS" : "PASS",
    `the verdict contradicts the rows (${failed.length ? `unmet: ${failed.join(", ")}; bracket-only: ${bracketUnmet.join(", ") || "none"}` : "none unmet"})`,
  );
  return { evaluated: evaluated.length, deferred: deferred.length, failed, bracketUnmet, hard };
}

/** Every M2.4 directory entry is a regular file, with exactly three sidecars. */
export function inspectEvidenceDirectory(dir) {
  const names = readdirSync(dir).filter((name) => name.startsWith("M2.4-")).sort();
  assert(names.length > 0, `${dir}: no M2.4 evidence files`);
  for (const name of names) {
    const stat = lstatSync(join(dir, name));
    assert(stat.isFile() && !stat.isSymbolicLink(), `${name}: M2.4 evidence must be a regular file, never a symlink`);
  }
  const sidecarSet = new Set(SIDECARS);
  const diskSidecars = names.filter((name) => /^M2\.4-s[0-9]+-run\.json$/.test(name));
  assert.deepEqual(diskSidecars, [...SIDECARS].sort(), "the on-disk M2.4 sidecars are not the exact three-session set");
  return {
    names,
    payloads: names.filter((name) => !sidecarSet.has(name)),
  };
}

/**
 * One root over the exact file set. Hashing each file before framing its
 * basename makes the boundary unambiguous without loading all 98 files into
 * one buffer; sorted names make it platform-independent.
 */
export function evidenceContentRoot(dir, names) {
  const root = createHash("sha256");
  for (const name of [...names].sort()) {
    const fileHash = createHash("sha256").update(readFileSync(join(dir, name))).digest("hex");
    root.update(name);
    root.update("\0");
    root.update(fileHash);
    root.update("\n");
  }
  return root.digest("hex");
}

export function checkEvidenceContentRoot(dir, names, expected) {
  const actual = evidenceContentRoot(dir, names);
  assert.equal(actual, expected, "the canonical M2.4 evidence content root changed");
  return actual;
}

function sidecarManifest(sidecars) {
  return Object.fromEntries(SIDECARS.map((name) => {
    const sidecar = sidecars[name];
    assert(sidecar != null, `missing standing sidecar ${name}`);
    return [name, {
      leg: sidecar.leg,
      started: sidecar.started,
      ended: sidecar.ended,
      head: sidecar.tools.head,
      evidence_count: sidecar.evidence_files.length,
      seats: Object.fromEntries(Object.entries(sidecar.seats).map(([seat, value]) => [
        seat,
        { os: value.os, probed: value.probed },
      ])),
    }];
  }));
}

export function checkSidecarManifest(sidecars, expected = STANDING_SIDECAR_MANIFEST) {
  assert.deepEqual(sidecarManifest(sidecars), expected, "the standing fleet-session manifest changed");
}

/** Apply the immutable manifest/root only to the canonical transcript set. */
export function evidenceRootForValidation(
  dir,
  inventory,
  sidecars,
  standingTranscripts,
  expectedRoot = COMMITTED_EVIDENCE_ROOT,
) {
  let contentRoot = evidenceContentRoot(dir, inventory.names);
  if (standingTranscripts) {
    checkSidecarManifest(sidecars);
    contentRoot = checkEvidenceContentRoot(dir, inventory.names, expectedRoot);
  }
  return contentRoot;
}

/**
 * Every payload on disk is claimed by exactly ONE sidecar. A session
 * legitimately produces evidence the derivation does not parse — the phone
 * screenshots and offline verify JSON — but it is still part of the exact
 * disk/claim partition and the independent content root.
 */
export function checkEvidencePartition(files, sidecars, dir, inventory = inspectEvidenceDirectory(dir)) {
  const owners = new Map();
  for (const [name, sidecar] of Object.entries(sidecars)) {
    for (const file of sidecar.evidence_files) {
      const seen = owners.get(file);
      assert(seen == null, `${file} is listed by both ${seen} and ${name}: a transcript belongs to ONE fleet session`);
      owners.set(file, name);
      assert(existsSync(join(dir, file)), `${name} lists ${file} in evidence_files, but no such file is committed`);
    }
  }
  const unlisted = files.filter((f) => !owners.has(f));
  assert.equal(unlisted.length, 0, `read but listed in no sidecar's evidence_files: ${unlisted.join(", ")}`);
  const unclaimed = inventory.payloads.filter((file) => !owners.has(file));
  assert.equal(unclaimed.length, 0, `M2.4 payload on disk but claimed by no sidecar: ${unclaimed.join(", ")}`);
  const notPayload = [...owners.keys()].filter((file) => !inventory.payloads.includes(file));
  assert.equal(notPayload.length, 0, `sidecar claim is not an on-disk M2.4 payload: ${notPayload.join(", ")}`);
  assert.equal(owners.size, inventory.payloads.length, "the M2.4 disk/sidecar payload partition is not exact");
  return owners.size;
}

export function runValidation(cfg) {
  const committed = readOneJsonLine(cfg.record);
  const standing = standingPathIdentity(cfg);
  if (standing.record || standing.transcripts) {
    checkStandingRecord(committed);
    checkStandingRecordSerialization(cfg.record);
  }
  checkRecordSchema(committed);
  const inventory = inspectEvidenceDirectory(cfg.transcripts);
  const options = optionsFromRecord(committed, cfg.allowDirty);
  const { record, files, sidecars } = deriveRecord(cfg.transcripts, options);
  compareRecords(record, committed);
  const partition = checkPartition(committed);
  const claimedPayloads = checkEvidencePartition(files, sidecars, cfg.transcripts, inventory);
  const head = Object.values(sidecars)[0].tools.head;
  assert(committed.pin.includes(head), "the record's pin does not name the collection HEAD");
  const contentRoot = evidenceRootForValidation(
    cfg.transcripts,
    inventory,
    sidecars,
    standing.transcripts,
  );
  const narrative = readFileSync(cfg.narrative, "utf8");
  assert(narrative.includes("assemble-m24-record.mjs"), "the narrative names the assembler (assembly provenance)");
  assert(narrative.includes("M2.4.jsonl"), "the narrative points at the record");
  return (
    `M2.4 evidence validation: ${committed.criteria.length} criteria ` +
    `(${partition.evaluated} evaluated, ${partition.deferred} deferred, ${partition.failed.length} unmet: ` +
    `${partition.bracketUnmet.length} proposed bracket(s) retained as findings, ${partition.hard.length} hard; verdict ${committed.verdict}), ` +
    `${files.length} derived transcript(s) from ${claimedPayloads} payload(s) across ` +
    `${Object.keys(sidecars).length} sidecars on ${head.slice(0, 7)}, content root ${contentRoot.slice(0, 12)}, ` +
    `re-derived and byte-equal to the committed record\n`
  );
}

// ---- the self-test: derive over a synthetic fixture, then mutate it ----
function runSelfTest() {
  const root = mkdtempSync(join(tmpdir(), "validate-m24-self-test."));
  let checks = 0;
  try {
    const build = (extra = {}) => {
      const dir = mkdtempSync(join(root, "case."));
      const transcripts = join(dir, "transcripts");
      mkdirSync(transcripts);
      const { usageProfile } = writeSyntheticFixture(transcripts, writeFileSync);
      const { record } = deriveRecord(transcripts, { usageProfile, ...extra });
      const recordPath = join(dir, "M2.4.jsonl");
      const narrativePath = join(dir, "M2.4-real-fleet.md");
      writeFileSync(recordPath, `${JSON.stringify(record)}\n`);
      writeFileSync(
        narrativePath,
        "# M2.4 — the real fleet\n\nAssembled by tools/gortyn-m24/assemble-m24-record.mjs into M2.4.jsonl.\n",
      );
      return { dir, cfg: { transcripts, record: recordPath, narrative: narrativePath, allowDirty: false } };
    };
    const edit = (cfg, name, fn) => {
      const path = join(cfg.transcripts, name);
      const value = readJson(path);
      fn(value);
      writeFileSync(path, `${JSON.stringify(value, null, 2)}\n`);
    };
    const editJsonl = (cfg, name, fn) => {
      const path = join(cfg.transcripts, name);
      const rows = readFileSync(path, "utf8").trim().split("\n").map((line) => JSON.parse(line));
      fn(rows);
      writeFileSync(path, `${rows.map((row) => JSON.stringify(row)).join("\n")}\n`);
    };
    const deriveOnly = (cfg) => deriveRecord(
      cfg.transcripts,
      optionsFromRecord(readOneJsonLine(cfg.record), false),
    );
    const g1Case = (mutate, tag = "M2.4-g1-lan") => {
      const fixture = build();
      edit(fixture.cfg, `${tag}-g1.json`, mutate);
      return fixture;
    };
    const g2Case = (mutate) => {
      const fixture = build();
      let scan;
      edit(fixture.cfg, "M2.4-g2-scan-gate.json", (value) => {
        mutate(value);
        scan = value;
      });
      writeFileSync(join(fixture.cfg.transcripts, "M2.4-g2-scan-gate.txt"), expectedScanText(scan));
      return fixture;
    };
    const g3Case = (mutate) => {
      const fixture = build();
      mutate(fixture.cfg);
      return fixture;
    };
    const g4Case = (mutate) => {
      const fixture = build();
      mutate(fixture.cfg);
      return fixture;
    };
    const editG4InstallPair = (cfg, mutate) => {
      for (const name of ["M2.4-g4-set-installed-mac-dev.jsonl", "M2.4-e21-set-installed-mac-dev.jsonl"]) {
        editJsonl(cfg, name, (rows) => mutate(rows[0]));
      }
    };
    const loseLastG3Sample = (cfg, clearTimestamps) => {
      let rawStats;
      editJsonl(cfg, "M2.4-g3-a-samples.jsonl", (rows) => {
        const last = rows.at(-1);
        last.rtt_ms = null;
        if (clearTimestamps) {
          last.unix_ms = null;
          last.mono_ms = null;
        }
        rawStats = stats(rows.filter((row) => row.rtt_ms != null).map((row) => row.rtt_ms));
      });
      let endNote;
      edit(cfg, "M2.4-g3-a.json", (summary) => {
        summary.echoed--;
        summary.echoes_lost++;
        summary.rtt_ms = rawStats;
        summary.max_sample_rtt_ms = rawStats.max;
        summary.survived = false;
        endNote = `keystrokes ${summary.keystrokes} echoed ${summary.echoed}`;
        summary.marks.find((phase) => phase.mark === "end").note = endNote;
      });
      editJsonl(cfg, "M2.4-g3-a-phases.jsonl", (phases) => {
        phases.find((phase) => phase.mark === "end").note = endNote;
      });
      edit(cfg, "M2.4-g3-a-context.json", (context) => { context.survived = false; });
    };
    const g5ShapeCase = (leg, mutate) => {
      const fixture = build();
      let retainedSeqs;
      let retainedIndices;
      edit(fixture.cfg, `M2.4-g5-${leg}-g5.json`, (g5) => {
        const original = [...g5.samples];
        mutate(g5);
        const cold = g5.samples.filter((sample) => sample.kind === "dial" && sample.expected_dial_kind === "cold");
        const warm = g5.samples.filter((sample) => sample.kind === "dial" && sample.expected_dial_kind === "warm");
        const client = g5.samples.filter((sample) => sample.kind === "ssh");
        g5.cold.spawn_to_first_byte_ms = stats(cold.map((sample) => sample.spawn_to_first_byte_ms));
        g5.cold.dial_us = stats(cold.map((sample) => sample.dial_us));
        g5.warm.spawn_to_first_byte_ms = stats(warm.map((sample) => sample.spawn_to_first_byte_ms));
        g5.warm.dial_us = stats(warm.map((sample) => sample.dial_us));
        g5.client_warm.spawn_to_exit_ms = stats(client.map((sample) => sample.spawn_to_exit_ms));
        g5.client_warm.dial_us = stats(client.map((sample) => sample.dial_us));
        g5.gaps = g5.samples.filter((sample) => sample.kind === "gap").map((gap) => ({
          gap_s: gap.gap_s,
          dial_kind: gap.dial_kind,
          dial_us: gap.dial_us,
          spawn_to_first_byte_ms: gap.spawn_to_first_byte_ms,
        }));
        retainedSeqs = new Set(g5.samples.map((sample) => sample.row_seq));
        retainedIndices = new Set(original.map((sample, i) => retainedSeqs.has(sample.row_seq) ? i : null).filter((i) => i != null));
      });
      editJsonl(fixture.cfg, `M2.4-g5-${leg}-g5-rows.jsonl`, (rows) => {
        rows.splice(0, rows.length, ...rows.filter((row) => retainedSeqs.has(row.sequence)));
      });
      const path = join(fixture.cfg.transcripts, `M2.4-g5-${leg}-g5-log-lines.txt`);
      const lines = readFileSync(path, "utf8").trimEnd().split("\n");
      const kept = lines.filter((_, i) => retainedIndices.has(i));
      writeFileSync(path, `${kept.join("\n")}\n`);
      return fixture;
    };
    const relayShapeCase = (mutate) => g5ShapeCase("relay-odin", mutate);

    // A mark that is not the paired restore after `end` is an observation
    // outside the window and refuses; the restore triple itself (the
    // mechanism-B fixture) does not.
    const late = build();
    const latePhase = {
      mark: "flip-start",
      unix: Date.parse("2026-09-05T10:04:00.000Z") / 1000,
      iso: "2026-09-05T10:04:00.000Z",
      mono_ms: 240_000,
      note: "a second flip outside the measured window",
    };
    edit(late.cfg, "M2.4-g3-b.json", (summary) => { summary.marks.push(latePhase); });
    appendFileSync(join(late.cfg.transcripts, "M2.4-g3-b-phases.jsonl"), `${JSON.stringify(latePhase)}\n`);
    assert.throws(() => runValidation(late.cfg), /flip has exactly one start phase/);
    checks++;

    // The third verdict value: a proposed bracket unmet alone is FINDINGS and
    // validates green, naming the row; a hand edit that promotes the verdict
    // to PASS, or that lists a passing row as bracket-only, is refused.
    const findings = build({ g5ColdTargetMs: 0.001 });
    const findingsRecord = readOneJsonLine(findings.cfg.record);
    assert.equal(findingsRecord.verdict, "FINDINGS");
    assert.deepEqual(findingsRecord.derivation.bracket_unmet, ["G5.cold_dial_direct_real_pair"]);
    assert.match(runValidation(findings.cfg), /1 unmet: 1 proposed bracket\(s\) retained as findings, 0 hard; verdict FINDINGS/);
    // …promoted by hand: the round-trip refuses first (record.verdict), and
    // the partition rule refuses on its own when asked directly.
    const promoted = build({ g5ColdTargetMs: 0.001 });
    const promotedRecord = readOneJsonLine(promoted.cfg.record);
    promotedRecord.verdict = "PASS";
    writeFileSync(promoted.cfg.record, `${JSON.stringify(promotedRecord)}\n`);
    assert.throws(() => runValidation(promoted.cfg), /record\.verdict does not match the re-derivation/);
    assert.throws(
      () => checkPartition(promotedRecord),
      /the verdict contradicts the rows \(unmet: G5\.cold_dial_direct_real_pair; bracket-only: G5\.cold_dial_direct_real_pair\)/,
    );
    // …reclassified by hand: a passing row listed as bracket-only.
    const reclassified = build();
    const reclassifiedRecord = readOneJsonLine(reclassified.cfg.record);
    reclassifiedRecord.derivation.bracket_unmet = ["G4.revocation_teardown_real_fleet"];
    writeFileSync(reclassified.cfg.record, `${JSON.stringify(reclassifiedRecord)}\n`);
    assert.throws(() => runValidation(reclassified.cfg), /record\.derivation does not round-trip/);
    assert.throws(() => checkPartition(reclassifiedRecord), /bracket_unmet names a row that did not fail \(G4\.revocation_teardown_real_fleet\)/);
    // …and a hard failure beside a bracket finding is FAIL, not FINDINGS.
    const hardRecord = readOneJsonLine(build({ g5ColdTargetMs: 0.001 }).cfg.record);
    hardRecord.criteria.find((c) => c.id === "G2.loopback_only_fleet_gate").pass = false;
    assert.throws(() => checkPartition(hardRecord), /the verdict contradicts the rows \(unmet: G2\.loopback_only_fleet_gate, G5\.cold_dial_direct_real_pair; bracket-only: G5\.cold_dial_direct_real_pair\)/);
    hardRecord.verdict = "FAIL";
    assert.deepEqual(checkPartition(hardRecord).hard, ["G2.loopback_only_fleet_gate"]);
    checks++;

    // The positive control: an untouched fixture validates.
    const clean = build();
    const line = runValidation(clean.cfg);
    assert.match(line, /16 criteria \(16 evaluated, 0 deferred, 0 unmet: 0 proposed bracket\(s\) retained as findings, 0 hard; verdict PASS\)/);
    assert.match(line, /byte-equal to the committed record/);
    checks++;

    // The two ceremonies are closed structured bundles. These mutations
    // reach deriveRecord directly: record comparison and the standing
    // content root cannot be the accidental reason they turn red.
    for (const [mutate, error] of [
      [(cfg) => {
        const path = join(cfg.transcripts, "M2.4-e20-ceremony.txt");
        appendFileSync(path, "t0=2026-08-29T23:19:23Z\n");
      }, /expected exactly one 't0=<ISO>' line, got 2/],
      [(cfg) => edit(cfg, "M2.4-e20-tag98-after-fulla.json", (tag98) => { tag98.alternate_epoch = 20; }), /tag98: fields/],
      [(cfg) => edit(cfg, "M2.4-e21-dump-epoch21.json", (dump) => { dump.alternate_count = dump.member_count; }), /offline dump: fields/],
      [(cfg) => edit(cfg, "M2.4-e20-verify-snapshot-20.txt", (verified) => { verified.alternate_policy = verified.policy; }), /verify-snapshot: fields/],
      [(cfg) => edit(cfg, "M2.4-e21-verify-set-3.json", (verified) => { verified.records[0].alternate_class = verified.records[0].class; }), /grant header 1: fields/],
      [(cfg) => editJsonl(cfg, "M2.4-e20-set-installed-mac-dev.jsonl", (rows) => {
        const older = structuredClone(rows[0]);
        older.id = "00000000-0000-7000-8000-000000034339";
        older.sequence--;
        older.timestamp = new Date(Date.parse(older.timestamp) - 1).toISOString();
        rows.unshift(older);
      }), /mac-dev: exact set harvest cardinality/],
      [(cfg) => editJsonl(cfg, "M2.4-e20-snapshot-installed-odin-dev.jsonl", (rows) => {
        const older = structuredClone(rows[0]);
        older.id = "00000000-0000-7000-8000-000000001831";
        older.sequence--;
        older.timestamp = new Date(Date.parse(older.timestamp) - 1).toISOString();
        rows.unshift(older);
      }), /odin-dev: exact snapshot harvest cardinality/],
    ]) {
      const fixture = build();
      mutate(fixture.cfg);
      assert.throws(() => deriveOnly(fixture.cfg), error);
    }
    checks++;

    // Offline dump, verifier admission and tag-98 read-backs must describe
    // the same membership; dump and tag also agree on key identities. A
    // later syntactically valid expiry is still not this ceremony's 30-day
    // refresh (the verifier emits no member key).
    for (const [mutate, error] of [
      [(cfg) => {
        const replacement = "aa".repeat(32);
        for (const name of [
          "M2.4-e20-tag98-before-mac-dev.json",
          "M2.4-e20-tag98-after-mac-dev.json",
          "M2.4-e20-tag98-after-fulla.json",
          "M2.4-e21-tag98-before-mac-dev.json",
          "M2.4-e21-tag98-after-mac-dev.json",
        ]) {
          edit(cfg, name, (tag98) => { tag98.members[0].capability_pubkey = replacement; });
        }
        for (const name of ["M2.4-e20-dump-epoch20.json", "M2.4-e21-dump-epoch21.json"]) {
          edit(cfg, name, (dump) => { dump.members[0].capability_pubkey = replacement; });
        }
      }, /standing dump membership\/key identities/],
      [(cfg) => edit(cfg, "M2.4-e20-dump-epoch20.json", (dump) => { dump.members[0].endpoint_id = "aa".repeat(32); }), /standing dump membership\/key identities/],
      [(cfg) => edit(cfg, "M2.4-e20-verify-snapshot-20.txt", (verified) => { verified.admitted[0].device_uuid = verified.admitted[1].device_uuid; }), /duplicate admitted member/],
      [(cfg) => edit(cfg, "M2.4-e20-tag98-after-fulla.json", (tag98) => { tag98.members[0].capability_pubkey = "aa".repeat(32); }), /tag membership does not join the offline dump/],
      [(cfg) => edit(cfg, "M2.4-e21-tag98-before-mac-dev.json", (tag98) => { tag98.members[0].endpoint_id = "aa".repeat(32); }), /tag membership does not join the offline dump/],
      [(cfg) => edit(cfg, "M2.4-e21-tag98-after-mac-dev.json", (tag98) => {
        for (const member of tag98.members) member.not_after = "2026-10-02T19:26:11Z";
      }), /exact refreshed expiry/],
    ]) {
      const fixture = build();
      mutate(fixture.cfg);
      assert.throws(() => deriveOnly(fixture.cfg), error);
    }
    checks++;

    // The fixed per-seat audit provenance and root are evidence, not filename
    // inference. Every install header is also joined to the offline verifier's
    // emitted header, including its null -> watcher normalization.
    for (const [mutate, error] of [
      [(cfg) => editJsonl(cfg, "M2.4-e20-set-installed-mac-dev.jsonl", (rows) => { rows[0].id = "00000000-0000-7000-8000-000000000001"; }), /standing audit id/],
      [(cfg) => editJsonl(cfg, "M2.4-e21-snapshot-installed-frigg.jsonl", (rows) => { rows[0].timestamp = "2026-09-01T19:28:42Z"; }), /standing audit timestamp/],
      [(cfg) => editJsonl(cfg, "M2.4-e20-set-installed-odin-dev.jsonl", (rows) => { rows[0].actor_user = "00000000-0000-4000-8000-000000000001"; }), /actor_user/],
      [(cfg) => editJsonl(cfg, "M2.4-e21-set-installed-fulla.jsonl", (rows) => { rows[0].payload.seat_device_uuid = rows[0].payload.seat_device_uuid.replace(/^./, "a"); }), /seat identity/],
      [(cfg) => editJsonl(cfg, "M2.4-e20-snapshot-installed-frigg.jsonl", (rows) => { rows[0].payload.source = "file"; }), /source/],
      [(cfg) => editJsonl(cfg, "M2.4-e21-snapshot-installed-odin-dev.jsonl", (rows) => { rows[0].payload.authority_key_hex = `04${"aa".repeat(64)}`; }), /authority root/],
      [(cfg) => editJsonl(cfg, "M2.4-e21-set-installed-frigg.jsonl", (rows) => { rows[0].payload.records_verified = 4; }), /record count joins verifier header/],
      [(cfg) => editJsonl(cfg, "M2.4-e20-set-installed-mac-dev.jsonl", (rows) => { rows[0].payload.refresh_interval_secs = null; }), /refresh normalization/],
      [(cfg) => editJsonl(cfg, "M2.4-e20-set-installed-fulla.jsonl", (rows) => { rows[0].payload.issued_at_unix++; }), /exact pre-existing fulla seq-1 install/],
    ]) {
      const fixture = build();
      mutate(fixture.cfg);
      assert.throws(() => deriveOnly(fixture.cfg), error);
    }
    checks++;

    // Seq 3 is a precise set transition over fields the verifier actually
    // emits: three carried headers, one removal, and two additions. No test
    // pretends that the absent dialer/target-service binding was decoded.
    for (const [mutate, error] of [
      [(cfg) => edit(cfg, "M2.4-e20-verify-set-2.json", (verified) => { verified.records[0].subject_user = "00000000-0000-4000-8000-000000000001"; }), /exact verifier-emitted grant headers\/order/],
      [(cfg) => edit(cfg, "M2.4-e21-verify-set-3.json", (verified) => { verified.records[1].expires_at_unix++; }), /exact verifier-emitted grant headers\/order/],
      [(cfg) => edit(cfg, "M2.4-e21-verify-set-3.json", (verified) => { verified.records[2].grant_id = "another-added-id"; }), /exact verifier-emitted grant headers\/order/],
      [(cfg) => editJsonl(cfg, "M2.4-e21-set-installed-odin-dev.jsonl", (rows) => { rows[0].payload.revoked_grant_ids.push("another-id"); }), /exact revoked grant ids/],
      [(cfg) => edit(cfg, "M2.4-e21-verify-set-3.json", (verified) => {
        verified.record_count--;
        verified.records.splice(2, 1);
      }), /grant record_count/],
    ]) {
      const fixture = build();
      mutate(fixture.cfg);
      assert.throws(() => deriveOnly(fixture.cfg), error);
    }
    checks++;

    // One run owns each structured ceremony bundle, and every emitted stamp
    // must fall in that run's window. Untimestamped tag/dump/verifier files
    // receive provenance from ownership only, never an invented capture time.
    const splitCeremony = build();
    edit(splitCeremony.cfg, "M2.4-s3-run.json", (sidecar) => {
      sidecar.evidence_files = sidecar.evidence_files.filter((name) => name !== "M2.4-e20-tag98-after-fulla.json");
    });
    edit(splitCeremony.cfg, "M2.4-s4-run.json", (sidecar) => { sidecar.evidence_files.push("M2.4-e20-tag98-after-fulla.json"); });
    assert.throws(() => deriveOnly(splitCeremony.cfg), /E20: ceremony bundle is split across fleet sidecars/);
    const outsideCeremony = build();
    edit(outsideCeremony.cfg, "M2.4-s3-run.json", (sidecar) => { sidecar.started = "2026-08-29T23:20:00.000Z"; });
    assert.throws(() => deriveOnly(outsideCeremony.cfg), /E20: timestamp 1 is outside owning sidecar M2\.4-s3-run\.json's window/);
    checks++;

    // Record-declared roster/cutoff inputs remain assembler parameters. The
    // standing validator pins their committed values separately; the generic
    // derivation reads exactly the configured seat rows and renders that set.
    const subsetCeremony = build();
    const subsetRecord = readOneJsonLine(subsetCeremony.cfg.record);
    subsetRecord.derivation.e20_seats = ["mac-dev"];
    writeFileSync(subsetCeremony.cfg.record, `${JSON.stringify(subsetRecord)}\n`);
    const subsetE20 = deriveOnly(subsetCeremony.cfg).record.criteria.find((criterion) => criterion.id === "E20.validity_refresh_fulla_join_seq2");
    assert.match(subsetE20.actual, /seq 2 on 1 seats \(mac-dev\)/);
    const changedCutoff = build();
    const cutoffRecord = readOneJsonLine(changedCutoff.cfg.record);
    cutoffRecord.derivation.cert_not_after = "2026-09-16T23:49:32Z";
    writeFileSync(changedCutoff.cfg.record, `${JSON.stringify(cutoffRecord)}\n`);
    edit(changedCutoff.cfg, "M2.4-e20-tag98-before-mac-dev.json", (tag98) => {
      for (const member of tag98.members) member.not_after = cutoffRecord.derivation.cert_not_after;
    });
    assert.equal(deriveOnly(changedCutoff.cfg).record.criteria.find((criterion) => criterion.id === "E20.validity_refresh_fulla_join_seq2").pass, true);
    checks++;

    // E21's continuity proof reads E20's raw dump/tag/verifier headers. A
    // deferral must declare that dependency instead of silently reading a
    // deferred row's bundle. G4 independently shares the E21 mac install,
    // so full prefix exclusion honestly requires deferring that row too.
    const e20Id = "E20.validity_refresh_fulla_join_seq2";
    const e21Id = "E21.seq3_ceremony_wall_clock";
    const g4Id = "G4.revocation_teardown_real_fleet";
    const e20OnlyDeferred = build();
    const e20OnlyRecord = readOneJsonLine(e20OnlyDeferred.cfg.record);
    e20OnlyRecord.derivation.deferred = { [e20Id]: "synthetic dependency check" };
    writeFileSync(e20OnlyDeferred.cfg.record, `${JSON.stringify(e20OnlyRecord)}\n`);
    assert.throws(
      () => deriveOnly(e20OnlyDeferred.cfg),
      /E21 depends on E20's raw member\/grant continuity; defer both E20 and E21/,
    );

    const e21OnlyDeferred = build({ defer: { [e21Id]: "synthetic E21-only deferral" } });
    const e21OnlyDerived = deriveOnly(e21OnlyDeferred.cfg);
    assert.equal(e21OnlyDerived.record.criteria.find((criterion) => criterion.id === e20Id).status, "evaluated");
    assert.match(e21OnlyDerived.record.criteria.find((criterion) => criterion.id === e21Id).status, /^deferred/);
    assert(e21OnlyDerived.files.includes("M2.4-e20-dump-epoch20.json"));

    const bothCeremoniesDeferred = build({
      defer: { [e20Id]: "synthetic paired deferral", [e21Id]: "synthetic paired deferral" },
    });
    const bothCeremoniesDerived = deriveOnly(bothCeremoniesDeferred.cfg);
    assert.deepEqual(
      bothCeremoniesDerived.files.filter((name) => name.startsWith("M2.4-e20-") || name.startsWith("M2.4-e21-")),
      ["M2.4-e21-set-installed-mac-dev.jsonl"],
      "only G4's explicitly shared E21 install remains when both ceremony rows are deferred",
    );

    const allDependentsDeferred = build({
      defer: {
        [e20Id]: "synthetic dependency closure",
        [e21Id]: "synthetic dependency closure",
        [g4Id]: "synthetic dependency closure",
      },
    });
    for (const name of readdirSync(allDependentsDeferred.cfg.transcripts).filter(
      (name) => name.startsWith("M2.4-e20-") || name.startsWith("M2.4-e21-"),
    )) {
      rmSync(join(allDependentsDeferred.cfg.transcripts, name));
    }
    const allDependentsDerived = deriveOnly(allDependentsDeferred.cfg);
    assert.equal(
      allDependentsDerived.files.some((name) => name.startsWith("M2.4-e20-") || name.startsWith("M2.4-e21-")),
      false,
      "the dependency-closed deferral reads no ceremony file",
    );
    checks++;

    // G2 is the standing port-22 gate over a fixed fleet, not an arbitrary
    // internally consistent scan. Rewrite both JSON and its rendered text so
    // each refusal is driven by the fleet contract itself.
    for (const [mutate, error] of [
      [(scan) => { scan.alternate_mode = "gate"; }, /G2: scan: fields/],
      [(scan) => { scan.seats.pop(); }, /exact standing six-seat roster/],
      [(scan) => { scan.port = 2222; }, /specifically the SSH port-22 scan/],
      [(scan) => { scan.seats.find((seat) => seat.name === "odin").name = "loki"; }, /exact standing six-seat roster and OS mapping/],
      [(scan) => { scan.seats.find((seat) => seat.name === "odin").os = "macos"; }, /exact standing six-seat roster and OS mapping/],
      [(scan) => { scan.seats.find((seat) => seat.name === "odin").alternate_class = "loopback"; }, /G2: seat odin: fields/],
      [(scan) => { scan.seats.find((seat) => seat.name === "mjolnir").external_v4 = "banana"; }, /mjolnir external_v4 must be open\|closed\|absent\|unresolved\|error/],
      [(scan) => { scan.seats.find((seat) => seat.name === "odin").on_node_class = "banana"; }, /odin on_node_class must be loopback\|wildcard\|lan\|none\|no-listener-or-unreachable\|error/],
      [(scan) => { scan.seats.find((seat) => seat.name === "odin").on_node_class = "n\/a-windows"; }, /n\/a-windows belongs only to Windows/],
      [(scan) => { scan.seats.find((seat) => seat.name === "mjolnir").on_node_class = "loopback"; }, /mjolnir is the Windows carve-out/],
    ]) {
      assert.throws(() => deriveOnly(g2Case(mutate).cfg), error);
    }
    // `absent` is meaningful for one address family only when the other was
    // actually tested. A coherent absent/absent hand edit used to satisfy the
    // loopback predicate even though the external leg reached no address.
    const addressless = g2Case((scan) => {
      const odin = scan.seats.find((seat) => seat.name === "odin");
      odin.external_v4 = "absent";
      odin.external_v6 = "absent";
    });
    const addresslessRecord = deriveOnly(addressless.cfg).record;
    assert.equal(addresslessRecord.criteria.find((c) => c.id === "G2.loopback_only_fleet_gate").pass, false);
    assert.equal(addresslessRecord.verdict, "FAIL");
    checks++;

    // The run's largest gap need not straddle the flip: a restore that
    // stalls longer is an observation the sentence renders, never a refusal.
    const restoreStall = g3Case((cfg) => {
      let gap;
      editJsonl(cfg, "M2.4-g3-a-samples.jsonl", (rows) => {
        for (const row of rows.slice(9)) {
          row.mono_ms = Math.round((row.mono_ms + 1500) * 1000) / 1000;
          row.unix_ms += 1500;
        }
        gap = Math.round((rows[9].mono_ms - rows[8].mono_ms) * 1000) / 1000;
      });
      edit(cfg, "M2.4-g3-a.json", (summary) => { summary.max_inter_echo_gap_ms = gap; });
      edit(cfg, "M2.4-g3-a-context.json", (context) => { context.max_inter_echo_gap_ms = gap; });
    });
    deriveOnly(restoreStall.cfg);
    checks++;

    // The dialed close row is appended by the audit pump when the
    // ProxyCommand stream drops, on either side of the probe's `end` stamp:
    // a row 1 ms before `end` is that close, a row 3 s before is not.
    const closeBeforeEnd = (deltaMs) => g3Case((cfg) => {
      const phases = readFileSync(join(cfg.transcripts, "M2.4-g3-a-phases.jsonl"), "utf8").trim().split("\n").map((line) => JSON.parse(line));
      const target = Date.parse(phases.find((phase) => phase.mark === "end").iso) - deltaMs;
      editJsonl(cfg, "M2.4-g3-a-rows.jsonl", (rows) => {
        rows.find((row) => row.payload.direction === "dialed").timestamp = new Date(target).toISOString();
      });
    });
    deriveOnly(closeBeforeEnd(1).cfg);
    assert.throws(() => deriveOnly(closeBeforeEnd(3_000).cfg), /dialed close is not the measured phase-window close/);
    checks++;

    // Every G3 layer has a closed collector schema. Extra fields cannot hide
    // an alternate value beside the one the derivation reads.
    for (const [mutate, error] of [
      [(cfg) => edit(cfg, "M2.4-g3-a.json", (summary) => { summary.alternate_survived = true; }), /M2\.4-g3-a: summary: fields/],
      [(cfg) => editJsonl(cfg, "M2.4-g3-a-samples.jsonl", (rows) => { rows[0].alternate_rtt_ms = 0; }), /M2\.4-g3-a: sample 0: fields/],
      [(cfg) => editJsonl(cfg, "M2.4-g3-a-phases.jsonl", (phases) => { phases[0].alternate_mark = "start"; }), /M2\.4-g3-a: phase 0: fields/],
      [(cfg) => edit(cfg, "M2.4-g3-a.json", (summary) => { summary.actions[0].alternate_code = 0; }), /M2\.4-g3-a: flip action: fields/],
      [(cfg) => editJsonl(cfg, "M2.4-g3-a-rows.jsonl", (rows) => { rows[0].alternate_id = rows[0].id; }), /M2\.4-g3-a: audit row 1: fields/],
      [(cfg) => editJsonl(cfg, "M2.4-g3-a-rows.jsonl", (rows) => { rows[0].payload.alternate_path_kind = "direct"; }), /M2\.4-g3-a: audit row 1 payload: fields/],
      [(cfg) => edit(cfg, "M2.4-g3-a-context.json", (context) => { context.alternate_mechanism = "A"; }), /M2\.4-g3-a: context: fields/],
    ]) {
      assert.throws(() => deriveOnly(g3Case(mutate).cfg), error);
    }
    checks++;

    // The sample summary is recomputed from indexed, clock-bound raw rows.
    // Each mutation leaves the old percentile/gap-only checks green.
    for (const [mutate, error] of [
      [(cfg) => editJsonl(cfg, "M2.4-g3-a-samples.jsonl", (rows) => { rows[0].i = 7; }), /sample indices are contiguous from zero/],
      [(cfg) => editJsonl(cfg, "M2.4-g3-a-samples.jsonl", (rows) => { rows[0].unix_ms += 100; }), /wall and monotonic timestamps do not share the summary's origin/],
      [(cfg) => {
        let rawStats;
        editJsonl(cfg, "M2.4-g3-a-samples.jsonl", (rows) => {
          rows[0].rtt_ms = -1;
          rawStats = stats(rows.map((row) => row.rtt_ms));
        });
        edit(cfg, "M2.4-g3-a.json", (summary) => {
          summary.rtt_ms = rawStats;
          summary.max_sample_rtt_ms = rawStats.max;
        });
      }, /sample 0 rtt_ms/],
      [(cfg) => loseLastG3Sample(cfg, false), /lost sample 11 unix_ms/],
      [(cfg) => edit(cfg, "M2.4-g3-a.json", (summary) => { summary.keystrokes++; }), /one raw row per attempted keystroke/],
      [(cfg) => edit(cfg, "M2.4-g3-a.json", (summary) => { summary.rtt_ms.p95 = 1; }), /rtt_ms\.p95: 1 != recomputed/],
      [(cfg) => {
        edit(cfg, "M2.4-g3-a.json", (summary) => { summary.max_inter_echo_gap_ms = 1; });
        edit(cfg, "M2.4-g3-a-context.json", (context) => { context.max_inter_echo_gap_ms = 1; });
      }, /max_inter_echo_gap_ms 1 != recomputed/],
      [(cfg) => edit(cfg, "M2.4-g3-a.json", (summary) => { summary.max_sample_rtt_ms = 1; }), /max_sample_rtt_ms does not recompute/],
      [(cfg) => {
        edit(cfg, "M2.4-g3-a.json", (summary) => { summary.first_echo_after_flip_ms = 1; });
        edit(cfg, "M2.4-g3-a-context.json", (context) => { context.first_echo_after_flip_ms = 1; });
      }, /first_echo_after_flip_ms 1 != recomputed/],
      [(cfg) => edit(cfg, "M2.4-g3-a.json", (summary) => { summary.exit.code = 1; }), /survived does not recompute from the raw run outcome/],
    ]) {
      assert.throws(() => deriveOnly(g3Case(mutate).cfg), error);
    }
    // A well-shaped lost row remains a derivable hard failure; stricter
    // evidence validation must not turn an honestly failed run into a parse
    // refusal.
    const validLoss = g3Case((cfg) => loseLastG3Sample(cfg, true));
    const validLossRecord = deriveOnly(validLoss.cfg).record;
    assert.equal(validLossRecord.criteria.find((c) => c.id === "G3.flip_stall_mechanism_a").pass, false);
    assert.equal(validLossRecord.verdict, "FAIL");
    checks++;

    // Phase rows, action results and the sampled window are one causal
    // timeline, not three independently editable descriptions.
    for (const [mutate, error] of [
      [(cfg) => edit(cfg, "M2.4-g3-a.json", (summary) => { summary.actions[0].effect_mono_ms++; }), /flip action effect does not join its phase/],
      [(cfg) => edit(cfg, "M2.4-g3-a.json", (summary) => { summary.actions.push({ ...summary.actions[1] }); }), /one flip and one paired restore action/],
      [(cfg) => {
        edit(cfg, "M2.4-g3-a.json", (summary) => { summary.marks[1].note = "a different flip command"; });
      }, /summary marks do not match the raw phase rows/],
      [(cfg) => {
        edit(cfg, "M2.4-g3-a.json", (summary) => {
          [summary.marks[1], summary.marks[2]] = [summary.marks[2], summary.marks[1]];
        });
        editJsonl(cfg, "M2.4-g3-a-phases.jsonl", (phases) => {
          [phases[1], phases[2]] = [phases[2], phases[1]];
        });
      }, /phase mono_ms is not ordered|phase order for mechanism A/],
      [(cfg) => {
        edit(cfg, "M2.4-g3-a.json", (summary) => { summary.marks[0].unix++; });
        editJsonl(cfg, "M2.4-g3-a-phases.jsonl", (phases) => { phases[0].unix++; });
      }, /phase 0 unix and iso disagree/],
      [(cfg) => {
        edit(cfg, "M2.4-g3-a.json", (summary) => { summary.marks.at(-1).note = "different counts"; });
        editJsonl(cfg, "M2.4-g3-a-phases.jsonl", (phases) => { phases.at(-1).note = "different counts"; });
      }, /end phase counts/],
    ]) {
      assert.throws(() => deriveOnly(g3Case(mutate).cfg), error);
    }
    const shortWindow = g3Case((cfg) => {
      edit(cfg, "M2.4-g3-a.json", (summary) => { summary.marks.at(-1).mono_ms = 179_999; });
      editJsonl(cfg, "M2.4-g3-a-phases.jsonl", (phases) => { phases.at(-1).mono_ms = 179_999; });
    });
    const shortWindowRecord = deriveOnly(shortWindow.cfg).record;
    assert.equal(shortWindowRecord.criteria.find((c) => c.id === "G3.flip_stall_mechanism_a").pass, false);
    assert.equal(shortWindowRecord.verdict, "FAIL");
    checks++;

    // The two audit rows are the reciprocal close of this exact measured
    // stream. Unrelated, duplicated, relabelled or time-shifted rows cannot
    // supply the migration proof.
    for (const [mutate, error] of [
      [(cfg) => editJsonl(cfg, "M2.4-g3-a-rows.jsonl", (rows) => {
        rows.push({ ...rows[1], id: "00000000-0000-7000-8000-000000999999", sequence: 999 });
      }), /exactly one dialed and one served row/],
      [(cfg) => editJsonl(cfg, "M2.4-g3-a-rows.jsonl", (rows) => { rows[1].payload.bytes_down++; }), /two ends disagree on bytes_down/],
      [(cfg) => editJsonl(cfg, "M2.4-g3-a-rows.jsonl", (rows) => { rows[0].payload.target_service = "other"; }), /audit row 1 target_service/],
      [(cfg) => editJsonl(cfg, "M2.4-g3-a-rows.jsonl", (rows) => { rows[1].payload.peer_device_uuid = rows[0].payload.peer_device_uuid; }), /served peer is mac-dev/],
      [(cfg) => editJsonl(cfg, "M2.4-g3-a-rows.jsonl", (rows) => { rows[1].timestamp = "2027-01-01T00:00:00.000Z"; }), /served close is not the measured phase-window close/],
      [(cfg) => editJsonl(cfg, "M2.4-g3-a-rows.jsonl", (rows) => { rows[1].payload.clean = false; }), /survived session closes cleanly at the target/],
      [(cfg) => editJsonl(cfg, "M2.4-g3-a-rows.jsonl", (rows) => { rows[0].id = "not-an-audit-id"; }), /audit row 1 id/],
      [(cfg) => editJsonl(cfg, "M2.4-g3-a-rows.jsonl", (rows) => { rows[1].actor_session = rows[0].actor_session; }), /served actor_session/],
    ]) {
      assert.throws(() => deriveOnly(g3Case(mutate).cfg), error);
    }
    // A coherent mechanism-B target row that stayed direct is evidence of a
    // hard gate failure, not malformed evidence and never a bracket finding.
    const noMigration = g3Case((cfg) => {
      editJsonl(cfg, "M2.4-g3-b-rows.jsonl", (rows) => { rows[1].payload.path_kind = "direct"; });
    });
    const noMigrationRecord = deriveOnly(noMigration.cfg).record;
    const noMigrationRow = noMigrationRecord.criteria.find((c) => c.id === "G3.flip_stall_mechanism_b");
    assert.equal(noMigrationRow.pass, false);
    assert.match(noMigrationRow.actual, /direct-path block did not prove migration/);
    assert.equal(noMigrationRecord.verdict, "FAIL");
    checks++;

    // Operator context duplicates are consistency locks only. They must name
    // this pair and these files and repeat, rather than replace, raw results.
    for (const [mutate, error] of [
      [(cfg) => edit(cfg, "M2.4-g3-a-context.json", (context) => { context.max_inter_echo_gap_ms++; }), /context max_inter_echo_gap_ms/],
      [(cfg) => edit(cfg, "M2.4-g3-a-context.json", (context) => { context.survived = false; }), /context survived/],
      [(cfg) => edit(cfg, "M2.4-g3-a-context.json", (context) => { context.rows_file = "some-other-rows.jsonl"; }), /context rows_file/],
      [(cfg) => edit(cfg, "M2.4-g3-a-context.json", (context) => { context.dialer = "some other seat"; }), /context dialer/],
      [(cfg) => edit(cfg, "M2.4-g3-a-context.json", (context) => { context.target = "some other seat"; }), /context target/],
    ]) {
      assert.throws(() => deriveOnly(g3Case(mutate).cfg), error);
    }
    checks++;

    // G4 is a closed five-file causal bundle, not "the newest row" from two
    // open-ended harvests. Each mutation reaches the derivation directly, so
    // the new shape/cardinality guard—not record byte comparison—is what
    // discriminates it.
    for (const [mutate, error] of [
      [(cfg) => edit(cfg, "M2.4-g4-context.json", (context) => { context.alternate_t_drop = context.t_drop; }), /G4: context: fields/],
      [(cfg) => editG4InstallPair(cfg, (row) => { row.alternate_id = row.id; }), /E21 mac-dev: set row 1: fields/],
      [(cfg) => editG4InstallPair(cfg, (row) => { row.payload.alternate_seq = row.payload.seq; }), /E21 mac-dev: set row 1: payload: fields/],
      [(cfg) => editJsonl(cfg, "M2.4-g4-served-mac-dev.jsonl", (rows) => { rows[3].alternate_id = rows[3].id; }), /G4: close row 4: fields/],
      [(cfg) => editJsonl(cfg, "M2.4-g4-served-mac-dev.jsonl", (rows) => { rows[3].payload.alternate_clean = false; }), /G4: close row 4 payload: fields/],
      [(cfg) => edit(cfg, "M2.4-g4-tag98-held.json", (tag98) => { tag98.alternate_epoch = tag98.installed_epoch; }), /tag98: fields/],
      [(cfg) => edit(cfg, "M2.4-g4-tag98-held.json", (tag98) => { tag98.peers[0].alternate_presence = tag98.peers[0].presence; }), /peer 1: fields/],
      [(cfg) => editJsonl(cfg, "M2.4-g4-set-installed-mac-dev.jsonl", (rows) => { rows.push({ ...rows[0] }); }), /set harvest contains exactly one row/],
      [(cfg) => editJsonl(cfg, "M2.4-e21-set-installed-mac-dev.jsonl", (rows) => {
        const duplicate = { ...rows[0], sequence: rows[0].sequence + 1, id: "00000000-0000-7000-8000-000000000401" };
        duplicate.timestamp = new Date(Date.parse(rows[0].timestamp) + 1).toISOString();
        rows.push(duplicate);
      }), /E21 mac-dev: exact set harvest cardinality/],
      [(cfg) => editJsonl(cfg, "M2.4-g4-set-installed-mac-dev.jsonl", (rows) => { rows[0].payload.issued_at_unix++; }), /not field-for-field the E21 mac-dev install row/],
      [(cfg) => editJsonl(cfg, "M2.4-g4-served-mac-dev.jsonl", (rows) => { rows.pop(); }), /close harvest contains exactly three dialed rows and one served row/],
      [(cfg) => editJsonl(cfg, "M2.4-g4-served-mac-dev.jsonl", (rows) => { rows.push({ ...rows[3] }); }), /close harvest contains exactly three dialed rows and one served row/],
      [(cfg) => rmSync(join(cfg.transcripts, "M2.4-g4-tag98-held.json")), /missing transcript: M2\.4-g4-tag98-held\.json/],
    ]) {
      assert.throws(() => deriveOnly(g4Case(mutate).cfg), error);
    }
    checks++;

    // The install and four close rows bind every actor, identity and payload
    // field needed to identify this exact held odin→mac stream. A coherent
    // peer/topology relabel is still the wrong pair and must refuse.
    for (const [mutate, error] of [
      [(cfg) => editG4InstallPair(cfg, (row) => { row.id = "not-an-audit-id"; }), /standing audit id/],
      [(cfg) => editG4InstallPair(cfg, (row) => { row.payload.seat_device_uuid = "00000003-0000-4000-8000-000000000003"; }), /seat identity/],
      [(cfg) => editG4InstallPair(cfg, (row) => { row.payload.records_verified = 4; }), /record count joins verifier header/],
      [(cfg) => editG4InstallPair(cfg, (row) => { row.payload.revoked_grant_ids.push("other"); }), /exact revoked grant ids/],
      [(cfg) => editJsonl(cfg, "M2.4-g4-served-mac-dev.jsonl", (rows) => { rows[1].payload.direction = "served"; }), /close row directions\/order/],
      [(cfg) => editJsonl(cfg, "M2.4-g4-served-mac-dev.jsonl", (rows) => { rows[0].actor_user = "00000007-0000-4000-8000-000000000007"; }), /three dialed rows have different actor_user/],
      [(cfg) => editJsonl(cfg, "M2.4-g4-served-mac-dev.jsonl", (rows) => { rows[1].actor_session = rows[0].actor_session; }), /three dialed rows reuse an actor_session/],
      [(cfg) => editJsonl(cfg, "M2.4-g4-served-mac-dev.jsonl", (rows) => { rows[3].actor_session = "00000007-0000-4000-8000-000000000007"; }), /close row 4 actor_session/],
      [(cfg) => editJsonl(cfg, "M2.4-g4-served-mac-dev.jsonl", (rows) => { rows[2].payload.target_service = "other"; }), /close row 3 target_service/],
      [(cfg) => editJsonl(cfg, "M2.4-g4-served-mac-dev.jsonl", (rows) => { rows[2].payload.path_kind = "relay"; }), /close row 3 path_kind/],
      [(cfg) => editJsonl(cfg, "M2.4-g4-served-mac-dev.jsonl", (rows) => { rows[3].payload.clean = true; }), /close row 4 clean/],
      [(cfg) => editJsonl(cfg, "M2.4-g4-served-mac-dev.jsonl", (rows) => { rows[3].payload.bytes_up++; }), /context bytes_up does not join the served row/],
      [(cfg) => editJsonl(cfg, "M2.4-g4-served-mac-dev.jsonl", (rows) => { rows[3].payload.duration_ms = 1; }), /duration does not reach before t_drop/],
      [(cfg) => editJsonl(cfg, "M2.4-g4-served-mac-dev.jsonl", (rows) => { rows[2].sequence = 69133; }), /prior close sequence does not precede the install append/],
      [(cfg) => editJsonl(cfg, "M2.4-g4-served-mac-dev.jsonl", (rows) => { rows[3].sequence++; }), /not sequence-adjacent/],
      [(cfg) => editJsonl(cfg, "M2.4-g4-served-mac-dev.jsonl", (rows) => { rows[3].id = "01a05e71-e8f0-7682-bc90-54d8196e71ad"; }), /install and close rows reuse an audit id/],
      [(cfg) => edit(cfg, "M2.4-g4-context.json", (context) => { context.client_exit_code = 256; }), /exit code is an integer in 1\.\.255/],
      [(cfg) => edit(cfg, "M2.4-g4-context.json", (context) => { context.client_stderr = "not the bridge close line"; }), /client_stderr is not the bridge close line/],
    ]) {
      assert.throws(() => deriveOnly(g4Case(mutate).cfg), error);
    }
    const relabelledPeer = g4Case((cfg) => {
      const replacement = "9b412944-0cff-47cc-a1d8-9da529b81d41";
      editJsonl(cfg, "M2.4-g4-served-mac-dev.jsonl", (rows) => {
        for (const row of rows) row.payload.peer_device_uuid = replacement;
      });
      edit(cfg, "M2.4-g4-tag98-held.json", (tag98) => {
        const oldHeld = tag98.peers.find((peer) => peer.path_kind === "direct");
        Object.assign(oldHeld, { last_transition_at: null, path_kind: null, presence: "gone", relay_url: null, rtt_ms: null });
        const replacementPeer = tag98.peers.find((peer) => peer.device_uuid === replacement);
        Object.assign(replacementPeer, {
          last_transition_at: "2026-09-05T12:20:00.000Z", path_kind: "direct", presence: "up",
          relay_url: "https://relay.example.invalid/", rtt_ms: 5,
        });
      });
    });
    assert.throws(
      () => deriveOnly(relabelledPeer.cfg),
      /held client identity is odin-dev/,
      "G4 binds the held stream to the standing odin-dev client identity",
    );
    checks++;

    // Fraction-preserving arithmetic catches edits which Date.parse floors
    // into an apparent tie. A different still-positive spacing remains an
    // observation; the standing content root pins this record's raw 0.527 ms
    // while its generated row retains the historical 1.00-ms rendering.
    const reversedFraction = g4Case((cfg) => {
      editJsonl(cfg, "M2.4-g4-served-mac-dev.jsonl", (rows) => {
        rows[3].timestamp = "2026-09-01T19:28:38.640500Z";
      });
    });
    assert.throws(
      () => deriveOnly(reversedFraction.cfg),
      /served-close append does not follow the install append/,
      "G4 exact fractional ordering rejects a reversed sub-millisecond pair",
    );
    const changedFraction = g4Case((cfg) => {
      editJsonl(cfg, "M2.4-g4-served-mac-dev.jsonl", (rows) => {
        rows[3].timestamp = rows[3].timestamp.replace("101Z", "102Z");
      });
    });
    assert.equal(
      deriveOnly(changedFraction.cfg).record.criteria.find((criterion) => criterion.id === "G4.revocation_teardown_real_fleet").pass,
      true,
    );
    const baselineG4 = deriveOnly(build().cfg).record.criteria.find((criterion) => criterion.id === "G4.revocation_teardown_real_fleet");
    assert.match(baselineG4.actual, /install → teardown 1\.00 ms/);
    checks++;

    // Tag 98 is only corroborating topology. Its endpoint identities and
    // direct/up state are joined, while RTT/inference metadata cannot be
    // promoted into an SSH stream identity.
    for (const [mutate, error] of [
      [(cfg) => edit(cfg, "M2.4-g4-tag98-held.json", (tag98) => { tag98.peers.pop(); }), /exact eight remote peers/],
      [(cfg) => edit(cfg, "M2.4-g4-tag98-held.json", (tag98) => {
        tag98.peers.find((peer) => peer.path_kind === "direct").endpoint_id = "33".repeat(32);
      }), /held peer member endpoint/],
      [(cfg) => edit(cfg, "M2.4-g4-tag98-held.json", (tag98) => { tag98.endpoint_id = "33".repeat(32); }), /target member endpoint/],
      [(cfg) => edit(cfg, "M2.4-g4-tag98-held.json", (tag98) => {
        tag98.peers.find((peer) => peer.path_kind === "direct").path_kind = "relay";
      }), /held peer topology is direct/],
    ]) {
      assert.throws(() => deriveOnly(g4Case(mutate).cfg), error);
    }
    const topologyOnly = g4Case((cfg) => {
      edit(cfg, "M2.4-g4-tag98-held.json", (tag98) => {
        const held = tag98.peers.find((peer) => peer.path_kind === "direct");
        held.advertises_inference = !held.advertises_inference;
        held.rtt_ms = 999;
      });
      const context = readJson(join(cfg.transcripts, "M2.4-g4-context.json"));
      edit(cfg, "M2.4-g4-context.json", (value) => {
        value.t_exit = new Date(Date.parse(context.t_drop) - 1).toISOString();
      });
    });
    assert.equal(deriveOnly(topologyOnly.cfg).record.criteria.find((criterion) => criterion.id === "G4.revocation_teardown_real_fleet").pass, true);
    checks++;

    // Every G4 layer belongs to one fleet session, and every available stamp
    // lies inside that owner's declared collection window.
    const splitOwner = g4Case((cfg) => {
      edit(cfg, "M2.4-s5-run.json", (sidecar) => {
        sidecar.evidence_files = sidecar.evidence_files.filter((name) => name !== "M2.4-g4-tag98-held.json");
      });
      edit(cfg, "M2.4-s4-run.json", (sidecar) => { sidecar.evidence_files.push("M2.4-g4-tag98-held.json"); });
    });
    assert.throws(
      () => deriveOnly(splitOwner.cfg),
      /G4: its causal files are split across fleet sidecars/,
      "G4 causal files have one fleet-sidecar owner",
    );
    const outsideWindow = g4Case((cfg) => {
      edit(cfg, "M2.4-g4-context.json", (context) => { context.t_drop = "2026-09-01T17:59:59.000Z"; });
      editJsonl(cfg, "M2.4-g4-served-mac-dev.jsonl", (rows) => { rows[3].payload.duration_ms = 6_000_000; });
    });
    assert.throws(() => deriveOnly(outsideWindow.cfg), /timestamp 1 is outside owning sidecar M2\.4-s5-run\.json's window/);
    checks++;

    // G1 is exactly six ordered steps with closed evidence fields. These are
    // driven at the derivation so a changed generated sentence cannot be the
    // accidental reason a validator case goes red.
    for (const [mutate, error] of [
      [(g1) => g1.legs.pop(), /the six required legs, in collection order/],
      [(g1) => { g1.legs.at(-1).leg = "ssh-true"; }, /the six required legs, in collection order/],
      [(g1) => { g1.legs[0].status = "mystery"; }, /status must be pass\|fail\|skipped/],
      [(g1) => { g1.legs[0].exit_code = 7; }, /a passing leg exits 0/],
      [(g1) => { g1.legs[0].status = "fail"; g1.legs[0].exit_code = "1"; }, /a failed leg has an integer or null exit code/],
      [(g1) => { g1.legs[0].status = "skipped"; g1.legs[0].exit_code = null; delete g1.legs[0].ms; }, /only rsync may be skipped/],
      [(g1) => { g1.legs[4].status = "skipped"; g1.legs[4].exit_code = null; delete g1.legs[4].bytes; }, /this outcome has no elapsed-time field/],
      [(g1) => { g1.legs[1].bytes = 0; }, /successful bytes must equal size_bytes/],
      [(g1) => { g1.legs[0].bytes = g1.size_bytes; }, /bytes, when present, must be the transferred size_bytes/],
      [(g1) => { g1.legs[0].ms = -1; }, /ms must be finite and nonnegative/],
      [(g1) => { g1.legs[0].detail = null; }, /detail must be a string/],
      [(g1) => { g1.size_bytes = 0; }, /size_bytes must be a positive safe integer/],
      [(g1) => { g1.payload_sha256 = "NOT-A-DIGEST"; }, /payload_sha256 must be lowercase sha256 hex/],
      [(g1) => { g1.ended = "2020-01-01T00:00:00Z"; }, /ended precedes started/],
      [(g1) => { g1.tag = "some-other-tag"; }, /M2\.4-g1-lan: tag/],
      [(g1) => { g1.alias = "some-other-seat"; }, /M2\.4-g1-lan: alias/],
      [(g1) => { g1.clients.ssh = ""; }, /ssh client version/],
      [(g1) => { g1.clients.rsync = null; }, /exercised rsync has no client version/],
      [(g1) => { g1.all_passed = false; }, /all_passed false contradicts/],
      [(g1) => { g1.skipped = ["rsync-up-down"]; }, /skipped list does not match/],
    ]) {
      assert.throws(() => deriveOnly(g1Case(mutate).cfg), error);
    }
    checks++;

    // The collector's own failure shapes are evidence, not malformed input:
    // a sha mismatch is `fail` with exit 0 and a signal-killed client is
    // `fail` with a null exit. Both derive a FAIL row, never a refusal.
    for (const exitCode of [0, null]) {
      const shaMismatch = g1Case((g1) => {
        const leg = g1.legs[1];
        leg.status = "fail";
        leg.exit_code = exitCode;
        leg.detail = "sha mismatch after the round trip";
        delete leg.bytes;
        g1.all_passed = false;
      });
      const derived = deriveOnly(shaMismatch.cfg).record;
      const row = derived.criteria.find((c) => c.id === "G1.client_matrix_mac_dev_to_odin_dev");
      assert.equal(row.pass, false, `a sha-mismatch leg (exit ${exitCode}) is an unmet G1 gate`);
      assert.equal(derived.verdict, "FAIL", `a sha-mismatch leg (exit ${exitCode}) is a FAIL verdict`);
    }
    checks++;

    // The last close row races the collector's `ended` stamp: the next
    // millisecond is the same close, three seconds later is another session.
    const lateCloseRow = (deltaMs) => g1Case((g1) => {
      g1.audit.rows.at(-1).timestamp = new Date(Date.parse(g1.ended) + deltaMs).toISOString();
    });
    deriveOnly(lateCloseRow(1).cfg);
    assert.throws(() => deriveOnly(lateCloseRow(3_000).cfg), /audit row 8 timestamp is outside the matrix window/);
    checks++;

    // A missing required client is a valid observation but an unmet hard
    // gate, not a malformed transcript and never a pass.
    const skippedRsync = g1Case((g1) => {
      const rsync = g1.legs.find((leg) => leg.leg === "rsync-up-down");
      rsync.status = "skipped";
      rsync.exit_code = null;
      rsync.detail = "rsync not installed on this client";
      delete rsync.ms;
      delete rsync.bytes;
      g1.clients.rsync = null;
      g1.skipped = ["rsync-up-down"];
      g1.all_passed = false;
      g1.audit.rows = g1.audit.rows.slice(0, 6);
      g1.audit.dialed_rows = g1.audit.rows.length;
      g1.audit.path_kinds = { direct: g1.audit.rows.length };
      g1.audit.dial_kinds = g1.audit.rows.map((row) => row.payload.dial_kind);
      g1.audit.bytes_up_total = g1.audit.rows.reduce((sum, row) => sum + row.payload.bytes_up, 0);
      g1.audit.bytes_down_total = g1.audit.rows.reduce((sum, row) => sum + row.payload.bytes_down, 0);
    });
    const skippedRecord = deriveOnly(skippedRsync.cfg).record;
    const skippedRow = skippedRecord.criteria.find((c) => c.id === "G1.client_matrix_mac_dev_to_odin_dev");
    assert.equal(skippedRow.pass, false);
    assert.match(skippedRow.actual, /1 skipped and NAMED \(rsync-up-down\).*never a pass/);
    assert.equal(skippedRecord.verdict, "FAIL");
    checks++;

    // LAN and CGNAT require the authenticated-via-proxy line, and its UUID
    // is joined to the same run's audit peer rather than accepted as prose.
    const noVscode = build();
    rmSync(join(noVscode.cfg.transcripts, "M2.4-g1-lan-vscode.txt"));
    assert.throws(() => deriveOnly(noVscode.cfg), /missing transcript: M2\.4-g1-lan-vscode\.txt/);
    const noProof = build();
    writeFileSync(join(noProof.cfg.transcripts, "M2.4-g1-lan-vscode.txt"), "a successful-looking editor transcript without an authenticated proxy line\n");
    assert.throws(() => deriveOnly(noProof.cfg), /no 'Authenticated to <uuid>\.mesh \(via proxy\)' proof line/);
    const wrongVscode = build();
    const vscodePath = join(wrongVscode.cfg.transcripts, "M2.4-g1-cgnat-vscode.txt");
    writeFileSync(
      vscodePath,
      readFileSync(vscodePath, "utf8").replace("00000001-0000-4000-8000-000000000001", "00000002-0000-4000-8000-000000000002"),
    );
    assert.throws(() => deriveOnly(wrongVscode.cfg), /VS Code authenticated peer does not match the matrix audit peer/);
    checks++;

    // Every future G1 matrix requires a matrix-scoped audit read-back. The
    // one immutable null in M2.4 is named exactly and disclosed in derived
    // prose; making any other tag null is a refusal.
    const missingAudit = g1Case((g1) => { g1.audit = null; }, "M2.4-g1-frigg");
    assert.throws(() => deriveOnly(missingAudit.cfg), /audit read-back is required; only the immutable M2\.4-g1-frigg-odin artifact/);
    const grandfathered = deriveOnly(build().cfg).record.criteria.find((c) => c.id === "G1.frigg_target_smoke");
    assert.match(grandfathered.actual, /M2\.4-only ratification item: the derivation accepted a null without a deferral/);
    assert.match(grandfathered.actual, /lack matrix-scoped hash-chain target\/path binding/);
    checks++;

    // Present audit summaries are recomputed from fully checked raw rows,
    // including the run window, peer, path, byte totals and completed-run
    // count. These mutations target each layer directly.
    for (const [mutate, error] of [
      [(g1) => { g1.audit.dialed_rows--; }, /audit dialed_rows does not match rows/],
      [(g1) => { g1.audit.path_kinds.direct--; }, /audit path_kinds does not recompute from rows/],
      [(g1) => { g1.audit.dial_kinds[0] = "warm"; }, /audit dial_kinds does not recompute from rows/],
      [(g1) => { g1.audit.bytes_up_total++; }, /audit bytes_up_total does not recompute from rows/],
      [(g1) => { g1.audit.rows[0].payload.direction = "served"; }, /audit row 1 direction/],
      [(g1) => { g1.audit.rows[0].timestamp = "2020-01-01T00:00:00Z"; }, /audit row 1 timestamp is outside the matrix window/],
      [(g1) => { g1.audit.rows[0].payload.bytes_down = -1; }, /audit row 1 bytes_down/],
      [(g1) => { g1.audit.rows[1].payload.peer_device_uuid = "00000009-0000-4000-8000-000000000009"; }, /matrix audit rows name more than one peer/],
      [(g1) => {
        const row = g1.audit.rows.pop();
        g1.audit.dialed_rows--;
        g1.audit.path_kinds[row.payload.path_kind]--;
        g1.audit.dial_kinds.pop();
        g1.audit.bytes_up_total -= row.payload.bytes_up;
        g1.audit.bytes_down_total -= row.payload.bytes_down;
      }, /completed matrix audit row count/],
    ]) {
      assert.throws(() => deriveOnly(g1Case(mutate).cfg), error);
    }
    checks++;

    // (1) a raw file deleted — the derivation refuses by name.
    const gone = build();
    rmSync(join(gone.cfg.transcripts, "M2.4-g6-direct-g6-rtt-samples.jsonl"));
    assert.throws(() => runValidation(gone.cfg), /missing transcript: M2\.4-g6-direct-g6-rtt-samples\.jsonl/);
    checks++;

    // (2) a stored p95, a raw row, or a retained tracing line moved — each
    // layer is independently joined, so leaving the other two untouched is
    // not enough to make a hand edit self-consistent.
    const p95 = build();
    edit(p95.cfg, "M2.4-g5-direct-thor-g5.json", (g5) => {
      g5.cold.spawn_to_first_byte_ms.p95 = 1;
    });
    assert.throws(() => runValidation(p95.cfg), /cold\.spawn_to_first_byte_ms\.p95: 1 != recomputed/);
    const rawG5 = build();
    editJsonl(rawG5.cfg, "M2.4-g5-direct-thor-g5-rows.jsonl", (rows) => {
      rows[0].payload.bytes_down++;
    });
    assert.throws(() => runValidation(rawG5.cfg), /tracing\/raw bytes_down/);
    const traceG5 = build();
    const tracePath = join(traceG5.cfg.transcripts, "M2.4-g5-direct-thor-g5-log-lines.txt");
    writeFileSync(tracePath, readFileSync(tracePath, "utf8").replace("dial_us=90001", "dial_us=999999"));
    assert.throws(() => runValidation(traceG5.cfg), /summary sample does not rejoin from its raw row and tracing line/);
    checks++;

    // Every configured direct host must contribute an idle-gap series. Make
    // Odin's document, raw rows, and log mutually consistent without one:
    // the old builder silently used Thor alone and still returned a row.
    const missingGap = build();
    let missingGapSeq;
    edit(missingGap.cfg, "M2.4-g5-direct-odin-g5.json", (g5) => {
      const sample = g5.samples.at(-1);
      assert.equal(sample.kind, "gap");
      missingGapSeq = sample.row_seq;
      g5.samples.pop();
      g5.gaps.pop();
    });
    editJsonl(missingGap.cfg, "M2.4-g5-direct-odin-g5-rows.jsonl", (rows) => {
      assert.equal(rows.at(-1).sequence, missingGapSeq);
      rows.pop();
    });
    {
      const path = join(missingGap.cfg.transcripts, "M2.4-g5-direct-odin-g5-log-lines.txt");
      const lines = readFileSync(path, "utf8").trimEnd().split("\n");
      lines.pop();
      writeFileSync(path, `${lines.join("\n")}\n`);
    }
    assert.throws(() => deriveOnly(missingGap.cfg), /G5 idle: missing gap series for configured host\(s\): odin/);
    checks++;

    // A cold post-gap row remains a recorded observation, but the conclusion
    // must describe it instead of retaining the all-warm causal claim.
    const coldGap = build();
    edit(coldGap.cfg, "M2.4-g5-direct-thor-g5.json", (g5) => {
      g5.samples.at(-1).dial_kind = "cold";
      g5.samples.at(-1).log_line = g5.samples.at(-1).log_line.replace('dial_kind="warm"', 'dial_kind="cold"');
      g5.gaps.at(-1).dial_kind = "cold";
    });
    editJsonl(coldGap.cfg, "M2.4-g5-direct-thor-g5-rows.jsonl", (rows) => {
      rows.at(-1).payload.dial_kind = "cold";
    });
    {
      const path = join(coldGap.cfg.transcripts, "M2.4-g5-direct-thor-g5-log-lines.txt");
      const lines = readFileSync(path, "utf8").trimEnd().split("\n");
      lines[lines.length - 1] = lines.at(-1).replace('dial_kind="warm"', 'dial_kind="cold"');
      writeFileSync(path, `${lines.join("\n")}\n`);
    }
    const coldGapRow = deriveOnly(coldGap.cfg).record.criteria.find((c) => c.id === "G5.idle_close_edge");
    assert.equal(coldGapRow.pass, true);
    assert.match(coldGapRow.actual, /1 post-gap dial\(s\) were COLD \(thor 5s\)/);
    assert.doesNotMatch(coldGapRow.actual, /every post-gap dial is WARM|RESTART and nothing else/);
    checks++;

    // Gap duration and classification are closed evidence fields, not prose
    // inputs that can take arbitrary values.
    for (const [field, value, error] of [
      ["gap_s", 0, /gap_s must be a positive finite number/],
      ["dial_kind", "mystery", /gap dial_kind must be "cold" or "warm"/],
    ]) {
      const invalid = build();
      edit(invalid.cfg, "M2.4-g5-direct-thor-g5.json", (g5) => {
        g5.samples.at(-1)[field] = value;
        g5.gaps.at(-1)[field] = value;
        if (field === "dial_kind") {
          g5.samples.at(-1).log_line = g5.samples.at(-1).log_line.replace('dial_kind="warm"', `dial_kind="${value}"`);
        }
      });
      if (field === "dial_kind") {
        editJsonl(invalid.cfg, "M2.4-g5-direct-thor-g5-rows.jsonl", (rows) => {
          rows.at(-1).payload.dial_kind = value;
        });
        const path = join(invalid.cfg.transcripts, "M2.4-g5-direct-thor-g5-log-lines.txt");
        const lines = readFileSync(path, "utf8").trimEnd().split("\n");
        lines[lines.length - 1] = lines.at(-1).replace('dial_kind="warm"', `dial_kind="${value}"`);
        writeFileSync(path, `${lines.join("\n")}\n`);
      }
      assert.throws(() => deriveOnly(invalid.cfg), error);
    }
    checks++;

    // The second relay direction is a required derivation input. A summary
    // edit that leaves its raw inputs unchanged must now refuse.
    const relayOdin = build();
    edit(relayOdin.cfg, "M2.4-g5-relay-odin-g5.json", (g5) => {
      g5.cold.spawn_to_first_byte_ms.p95++;
    });
    assert.throws(() => deriveOnly(relayOdin.cfg), /M2\.4-g5-relay-odin\.cold\.spawn_to_first_byte_ms\.p95: .* != recomputed/);

    // Both relay directions must also describe every cohort count rendered
    // by the canonical row. Each mutation is internally coherent, leaving
    // only the cross-host shape assertion to reject it.
    const relayBoots = relayShapeCase((g5) => {
      g5.boots = 1;
      g5.settle_ms = g5.settle_ms.slice(0, 1);
      g5.samples = g5.samples.filter((sample) => sample.boot === 1 || sample.kind === "gap");
      g5.samples.find((sample) => sample.kind === "gap").boot = 1;
    });
    assert.throws(() => deriveOnly(relayBoots.cfg), /G5 relay boots across configured hosts/);
    // The direct rows render the cohort shape from the first host too; the
    // same coherent rewrite of the other host must refuse there as well.
    const directBoots = g5ShapeCase("direct-odin", (g5) => {
      g5.boots = 1;
      g5.settle_ms = g5.settle_ms.slice(0, 1);
      g5.samples = g5.samples.filter((sample) => sample.boot === 1 || sample.kind === "gap");
      g5.samples.find((sample) => sample.kind === "gap").boot = 1;
    });
    assert.throws(() => deriveOnly(directBoots.cfg), /G5 direct boots across configured hosts/);
    const relayWarm = relayShapeCase((g5) => {
      g5.warm_per_boot = 2;
      g5.samples = g5.samples.filter((sample) => !(sample.kind === "dial" && sample.i === 4));
    });
    assert.throws(() => deriveOnly(relayWarm.cfg), /G5 relay warm dials per boot across configured hosts/);
    const relayClient = relayShapeCase((g5) => {
      g5.client_warm_per_boot = 1;
      g5.samples = g5.samples.filter((sample) => !(sample.kind === "ssh" && sample.i === 2));
    });
    assert.throws(() => deriveOnly(relayClient.cfg), /G5 relay client dials per boot across configured hosts/);
    checks++;

    // (3) G6's TARGET path proof comes from raw served rows. A raw-only edit
    // refuses at the summary join; a coherent non-relay observation remains a
    // valid hard red rather than being laundered into the summary's claim.
    const rawPath = build();
    editJsonl(rawPath.cfg, "M2.4-g6-relay-g6-rows.jsonl", (rows) => {
      rows[3].payload.path_kind = "direct";
    });
    assert.throws(() => deriveOnly(rawPath.cfg), /served_path_kinds do not join the raw rows/);
    const path = build();
    editJsonl(path.cfg, "M2.4-g6-relay-g6-rows.jsonl", (rows) => {
      for (const row of rows) row.payload.path_kind = "direct";
    });
    edit(path.cfg, "M2.4-g6-relay-g6.json", (g6) => {
      g6.path_kind = "direct";
      g6.served_path_kinds = ["direct", "direct"];
    });
    const flipped = deriveOnly(path.cfg);
    assert.equal(flipped.record.criteria.find((c) => c.id === "G6.relay_rtt_real_pair").pass, false);
    assert.equal(flipped.record.verdict, "FAIL");
    checks++;

    // G6 retains one exact row per attempted keystroke. Loss is a semantic
    // hard red only when the null row, the summary counts/stats and phase note
    // all agree; a false zero-loss summary is malformed evidence.
    const loseLastG6Sample = (cfg, reportedLost) => {
      let rawStats;
      editJsonl(cfg, "M2.4-g6-direct-g6-rtt-samples.jsonl", (rows) => {
        const last = rows.at(-1);
        last.unix_ms = null;
        last.mono_ms = null;
        last.rtt_ms = null;
        rawStats = stats(rows.filter((row) => row.rtt_ms != null).map((row) => row.rtt_ms));
      });
      let endNote;
      edit(cfg, "M2.4-g6-direct-g6.json", (g6) => {
        g6.echoed--;
        g6.echoes_lost = reportedLost;
        g6.rtt = { median_ms: rawStats.p50, p95_ms: rawStats.p95, max_ms: rawStats.max, n: rawStats.n };
        endNote = `keystrokes ${g6.keystrokes} echoed ${g6.echoed}`;
      });
      editJsonl(cfg, "M2.4-g6-direct-g6-rtt-phases.jsonl", (phases) => {
        phases[1].note = endNote;
      });
    };
    const falseLoss = build();
    loseLastG6Sample(falseLoss.cfg, 0);
    assert.throws(() => deriveOnly(falseLoss.cfg), /lost rows/);
    const honestLoss = build();
    loseLastG6Sample(honestLoss.cfg, 1);
    const lost = deriveOnly(honestLoss.cfg);
    assert.equal(lost.record.criteria.find((c) => c.id === "G6.direct_rtt_real_pair").pass, false);
    assert.equal(lost.record.verdict, "FAIL");
    checks++;

    // Sample/phase/audit layers have closed schemas and clocks. These direct
    // raw mutations used to survive because deriveG6 only counted the rows.
    for (const [name, mutate, error] of [
      ["summary-field", (cfg) => edit(cfg, "M2.4-g6-direct-g6.json", (g6) => { g6.invented = true; }), /summary: fields/],
      ["summary-stat", (cfg) => edit(cfg, "M2.4-g6-direct-g6.json", (g6) => { g6.rtt.p95_ms++; }), /rtt\.p95/],
      ["summary-gap", (cfg) => edit(cfg, "M2.4-g6-direct-g6.json", (g6) => { g6.max_inter_echo_gap_ms++; }), /max_inter_echo_gap_ms .* != recomputed/],
      ["summary-raw-name", (cfg) => edit(cfg, "M2.4-g6-direct-g6.json", (g6) => { g6.raw_samples_file = "some-other-file.jsonl"; }), /raw_samples_file/],
      ["summary-row-seq", (cfg) => edit(cfg, "M2.4-g6-direct-g6.json", (g6) => { g6.control_row_seq++; }), /control_row_seq does not join/],
      ["summary-duration", (cfg) => edit(cfg, "M2.4-g6-direct-g6.json", (g6) => { g6.stream_duration_ms++; }), /stream_duration_ms does not join/],
      ["summary-marginal", (cfg) => edit(cfg, "M2.4-g6-direct-g6.json", (g6) => { g6.marginal_bytes_per_keystroke_up++; }), /marginal up coefficient/],
      ["sample-index", (cfg) => editJsonl(cfg, "M2.4-g6-direct-g6-rtt-samples.jsonl", (rows) => { rows[0].i = 99; }), /sample indices are contiguous/],
      ["sample-field", (cfg) => editJsonl(cfg, "M2.4-g6-direct-g6-rtt-samples.jsonl", (rows) => { rows[0].invented = true; }), /sample 0: fields/],
      ["sample-negative", (cfg) => editJsonl(cfg, "M2.4-g6-direct-g6-rtt-samples.jsonl", (rows) => { rows[0].rtt_ms = -1; }), /sample 0 rtt_ms/],
      ["sample-cadence", (cfg) => editJsonl(cfg, "M2.4-g6-direct-g6-rtt-samples.jsonl", (rows) => { rows[5].mono_ms += 50; rows[5].unix_ms += 50; }), /sample 5 send cadence/],
      ["phase-clock", (cfg) => editJsonl(cfg, "M2.4-g6-direct-g6-rtt-phases.jsonl", (phases) => { phases[0].unix += 10; }), /phase 0 unix and iso disagree/],
      ["phase-field", (cfg) => editJsonl(cfg, "M2.4-g6-direct-g6-rtt-phases.jsonl", (phases) => { phases[0].invented = true; }), /phase 0: fields/],
      ["phase-note", (cfg) => editJsonl(cfg, "M2.4-g6-direct-g6-rtt-phases.jsonl", (phases) => { phases[0].note = "ssh other cat"; }), /start phase does not name the collector's sampled command/],
      ["audit-byte", (cfg) => editJsonl(cfg, "M2.4-g6-direct-g6-rows.jsonl", (rows) => { rows[3].payload.bytes_up++; }), /sampled up bytes disagree between the two ends/],
      ["audit-field", (cfg) => editJsonl(cfg, "M2.4-g6-direct-g6-rows.jsonl", (rows) => { rows[0].invented = true; }), /audit row 1: fields/],
      ["audit-direction", (cfg) => editJsonl(cfg, "M2.4-g6-direct-g6-rows.jsonl", (rows) => { rows[0].payload.direction = "served"; }), /audit row 1 direction\/order/],
      ["audit-peer", (cfg) => editJsonl(cfg, "M2.4-g6-direct-g6-rows.jsonl", (rows) => { rows[0].payload.peer_device_uuid = "00000009-0000-4000-8000-000000000009"; }), /audit row 1 peer uuid/],
      ["audit-sequence", (cfg) => editJsonl(cfg, "M2.4-g6-direct-g6-rows.jsonl", (rows) => { rows[1].sequence = rows[0].sequence - 1; }), /dialed sequences do not advance/],
      ["audit-user", (cfg) => editJsonl(cfg, "M2.4-g6-direct-g6-rows.jsonl", (rows) => { rows[1].actor_user = "00000007-0000-4000-8000-000000000007"; }), /dialed control and sampled rows have different actor_user/],
      ["audit-session", (cfg) => editJsonl(cfg, "M2.4-g6-direct-g6-rows.jsonl", (rows) => { rows[1].actor_session = rows[0].actor_session; }), /dialed control and sampled rows reuse one actor_session/],
      ["audit-time", (cfg) => editJsonl(cfg, "M2.4-g6-direct-g6-rows.jsonl", (rows) => { rows[3].timestamp = "2026-09-05T10:30:00Z"; }), /audit row 4 closes outside the collector window/],
    ]) {
      const invalid = build();
      mutate(invalid.cfg);
      assert.throws(() => deriveOnly(invalid.cfg), error, name);
    }
    checks++;

    // The collector optionally renders one shell-quoted `-F` token. Preserve
    // that future path without accepting a changed alias/command, and compare
    // the exact rendered command across the direct/relay twins.
    const sshConfig = build();
    for (const tag of ["M2.4-g6-direct", "M2.4-g6-relay"]) {
      editJsonl(sshConfig.cfg, `${tag}-g6-rtt-phases.jsonl`, (phases) => {
        phases[0].note = "ssh -F '/tmp/ssh config' -o BatchMode=yes peer-alias cat";
      });
    }
    assert.equal(deriveOnly(sshConfig.cfg).record.criteria.find((c) => c.id === "G6.relay_rtt_real_pair").pass, true);
    checks++;

    // Restart is an instrument choice, not a path property: either path can
    // omit it, while a non-null settle stamp requires the resulting control
    // row to be cold.
    const restartShapes = build();
    edit(restartShapes.cfg, "M2.4-g6-direct-g6.json", (g6) => {
      g6.restart_settle_ms = null;
      g6.control_dial_kind = "warm";
    });
    editJsonl(restartShapes.cfg, "M2.4-g6-direct-g6-rows.jsonl", (rows) => { rows[0].payload.dial_kind = "warm"; });
    edit(restartShapes.cfg, "M2.4-g6-relay-g6.json", (g6) => {
      g6.restart_settle_ms = 1200;
      g6.control_dial_kind = "cold";
    });
    editJsonl(restartShapes.cfg, "M2.4-g6-relay-g6-rows.jsonl", (rows) => { rows[0].payload.dial_kind = "cold"; });
    const flexibleRestart = deriveOnly(restartShapes.cfg).record.criteria.filter((c) => c.id.startsWith("G6.") && c.id.endsWith("rtt_real_pair"));
    assert(flexibleRestart.every((criterion) => criterion.pass === true));
    const warmRestart = build();
    edit(warmRestart.cfg, "M2.4-g6-relay-g6.json", (g6) => { g6.restart_settle_ms = 1200; });
    assert.throws(() => deriveOnly(warmRestart.cfg), /a post-restart control must be the cold dial/);
    checks++;

    // target_audit_transport is mandatory for every new collection. Only the
    // two fixed tags under the immutable e02e0a5 session may use the old
    // absent-field schema; peer audit additionally binds every served row's
    // origin to the target UUID.
    const noTransport = build();
    edit(noTransport.cfg, "M2.4-g6-direct-g6.json", (g6) => { delete g6.target_audit_transport; });
    assert.throws(() => deriveOnly(noTransport.cfg), /target_audit_transport is required outside the exact immutable legacy collection/);
    const legacy = build();
    for (const sidecar of SIDECARS) edit(legacy.cfg, sidecar, (run) => { run.tools.head = COLLECTION_HEAD; });
    edit(legacy.cfg, "M2.4-g6-direct-g6.json", (g6) => { delete g6.target_audit_transport; });
    assert.equal(deriveOnly(legacy.cfg).record.criteria.find((c) => c.id === "G6.direct_rtt_real_pair").pass, true);
    const peerOrigin = build();
    edit(peerOrigin.cfg, "M2.4-g6-direct-g6.json", (g6) => { g6.target_audit_transport = "peer-audit"; });
    editJsonl(peerOrigin.cfg, "M2.4-g6-direct-g6-rows.jsonl", (rows) => {
      for (const row of rows.slice(2)) row.origin_device_uuid = "00000002-0000-4000-8000-000000000002";
      rows[3].origin_device_uuid = "00000001-0000-4000-8000-000000000001";
    });
    assert.throws(() => deriveOnly(peerOrigin.cfg), /audit row 4 peer-audit origin/);
    checks++;

    // The relay prose says twin because pair, command, cadence/count and fixed
    // control really are shared. Mutations stay internally coherent so only
    // the cross-leg contract can reject them.
    const wrongTwin = build();
    edit(wrongTwin.cfg, "M2.4-g6-relay-g6.json", (g6) => { g6.alias = "different-peer"; });
    editJsonl(wrongTwin.cfg, "M2.4-g6-relay-g6-rtt-phases.jsonl", (phases) => {
      phases[0].note = "ssh -o BatchMode=yes different-peer cat";
    });
    assert.throws(() => deriveOnly(wrongTwin.cfg), /G6 direct\/relay alias: the twin runs disagree/);
    const wrongFixed = build();
    edit(wrongFixed.cfg, "M2.4-g6-relay-g6.json", (g6) => {
      g6.zero_input_control_bytes_up++;
      g6.marginal_bytes_per_keystroke_up = Math.round(((g6.sampled_session_bytes_up - g6.zero_input_control_bytes_up) / g6.keystrokes) * 1000) / 1000;
    });
    editJsonl(wrongFixed.cfg, "M2.4-g6-relay-g6-rows.jsonl", (rows) => {
      rows[0].payload.bytes_up++;
      rows[2].payload.bytes_up++;
    });
    assert.throws(() => deriveOnly(wrongFixed.cfg), /G6 direct\/relay fixed control up: the twin runs disagree/);
    checks++;

    // All four causal layers belong to one fleet session. Moving one claim to
    // another otherwise-valid sidecar must refuse before it can borrow that
    // session's provenance or clock window.
    const splitG6 = build();
    edit(splitG6.cfg, "M2.4-s5-run.json", (run) => {
      run.evidence_files = run.evidence_files.filter((name) => name !== "M2.4-g6-direct-g6-rows.jsonl");
    });
    edit(splitG6.cfg, "M2.4-s4-run.json", (run) => {
      run.evidence_files.push("M2.4-g6-direct-g6-rows.jsonl");
    });
    assert.throws(() => deriveOnly(splitG6.cfg), /one G6 run is split across fleet sidecars/);
    checks++;

    // (4) a scan seat relabelled in the table alone — the text/JSON join refuses.
    const relabelled = build();
    writeFileSync(
      join(relabelled.cfg.transcripts, "M2.4-g2-scan-gate.txt"),
      readFileSync(join(relabelled.cfg.transcripts, "M2.4-g2-scan-gate.txt"), "utf8").replace("loopback", "wildcard"),
    );
    assert.throws(() => runValidation(relabelled.cfg), /the class-only scan text matches its JSON/);
    checks++;

    // (5) an unknown tree identity without --allow-dirty — refused.
    const dirty = build();
    const sidecar = join(dirty.cfg.transcripts, SIDECARS[0]);
    const s = readJson(sidecar);
    s.tools.tree_clean = "unknown";
    writeFileSync(sidecar, `${JSON.stringify(s, null, 2)}\n`);
    assert.throws(() => runValidation(dirty.cfg), /the collection tree must be clean/);
    checks++;

    // The evidence partition: a transcript no sidecar claims is a refusal,
    // and so is one two sidecars claim.
    const unlisted = build();
    const drop = readJson(join(unlisted.cfg.transcripts, SIDECARS[1]));
    const dropIndex = drop.evidence_files.findIndex((name) => !name.startsWith("M2.4-g6-"));
    const [dropped] = drop.evidence_files.splice(dropIndex, 1);
    writeFileSync(join(unlisted.cfg.transcripts, SIDECARS[1]), `${JSON.stringify(drop, null, 2)}\n`);
    assert.throws(() => runValidation(unlisted.cfg), new RegExp(`listed in no sidecar's evidence_files: ${dropped.replace(/\./g, "\\.")}`));
    const twice = build();
    const a = readJson(join(twice.cfg.transcripts, SIDECARS[0]));
    const b = readJson(join(twice.cfg.transcripts, SIDECARS[1]));
    b.evidence_files.push(a.evidence_files[0]);
    writeFileSync(join(twice.cfg.transcripts, SIDECARS[1]), `${JSON.stringify(b, null, 2)}\n`);
    assert.throws(() => runValidation(twice.cfg), /belongs to ONE fleet session/);
    checks++;

    // The partition is two-sided and path-safe: an orphan on disk, a path
    // escape in a sidecar, or a symlink masquerading as evidence all refuse
    // before a convenient subset can be re-derived.
    const orphan = build();
    writeFileSync(join(orphan.cfg.transcripts, "M2.4-orphan.json"), "{}\n");
    assert.throws(() => runValidation(orphan.cfg), /payload on disk but claimed by no sidecar: M2\.4-orphan\.json/);
    const escaped = build();
    const escapedSidecar = readJson(join(escaped.cfg.transcripts, SIDECARS[0]));
    escapedSidecar.evidence_files[0] = "../M2.4.jsonl";
    writeFileSync(join(escaped.cfg.transcripts, SIDECARS[0]), `${JSON.stringify(escapedSidecar, null, 2)}\n`);
    assert.throws(() => runValidation(escaped.cfg), /safe M2\.4 basename/);
    const linked = build();
    const linkedName = "M2.4-g2-scan-gate.txt";
    rmSync(join(linked.cfg.transcripts, linkedName));
    symlinkSync(linked.cfg.record, join(linked.cfg.transcripts, linkedName));
    assert.throws(() => runValidation(linked.cfg), /must be a regular file, never a symlink/);
    checks++;

    // A sidecar claiming a file nobody committed: a provenance claim with
    // nothing behind it. (Claimed-but-UNREAD is fine — the phone screenshots
    // and the offline verify JSON are evidence the derivation never parses.)
    const phantom = build();
    const claim = readJson(join(phantom.cfg.transcripts, SIDECARS[2]));
    claim.evidence_files.push("M2.4-e20-phone-approval.png");
    writeFileSync(join(phantom.cfg.transcripts, SIDECARS[2]), `${JSON.stringify(claim, null, 2)}\n`);
    assert.throws(() => runValidation(phantom.cfg), /lists M2\.4-e20-phone-approval\.png in evidence_files, but no such file is committed/);
    writeFileSync(join(phantom.cfg.transcripts, "M2.4-e20-phone-approval.png"), "not really a png\n");
    assert.match(runValidation(phantom.cfg), /byte-equal to the committed record/, "a committed but unparsed artifact is legitimate evidence");
    const phantomInventory = inspectEvidenceDirectory(phantom.cfg.transcripts);
    const phantomRoot = evidenceContentRoot(phantom.cfg.transcripts, phantomInventory.names);
    appendFileSync(join(phantom.cfg.transcripts, "M2.4-e20-phone-approval.png"), "changed underneath the record\n");
    assert.throws(
      () => checkEvidenceContentRoot(phantom.cfg.transcripts, phantomInventory.names, phantomRoot),
      /canonical M2\.4 evidence content root changed/,
    );
    checks++;

    // The standing manifest is independent of whatever internally coherent
    // values a sidecar presents. Swapping a session identity cannot rewrite
    // the expected leg/window/seat assignment along with itself.
    const manifestFixture = build();
    const manifestSidecars = Object.fromEntries(SIDECARS.map((name) => [
      name,
      readJson(join(manifestFixture.cfg.transcripts, name)),
    ]));
    const expectedManifest = sidecarManifest(manifestSidecars);
    checkSidecarManifest(manifestSidecars, expectedManifest);
    manifestSidecars[SIDECARS[0]].leg = manifestSidecars[SIDECARS[1]].leg;
    assert.throws(
      () => checkSidecarManifest(manifestSidecars, expectedManifest),
      /standing fleet-session manifest changed/,
    );
    checks++;

    // The standing record is an independent literal, not a set of parameters
    // the record can change coherently with its derived prose. Pin both its
    // full value surface and the object/row field order emitted by assembly.
    const standingRecord = readOneJsonLine(COMMITTED_RECORD);
    checkStandingRecord(standingRecord);
    const standingMutations = [
      [(record) => { record.host += " (edited)"; }, /standing record\.host/],
      [(record) => { record.pin += " (edited)"; }, /standing record\.pin/],
      [(record) => { record.derivation.cert_not_after = "2026-09-18T23:49:32Z"; }, /derivation\.cert_not_after/],
      [(record) => { record.derivation.bracket_unmet.pop(); }, /derivation\.bracket_unmet/],
      [(record) => { record.criteria[0].expected += " (edited)"; }, /validity_refresh_fulla_join_seq2: expected/],
      [(record) => { record.criteria[0].actual += " (edited)"; }, /validity_refresh_fulla_join_seq2: actual/],
      [(record) => { record.criteria[0].pass = false; }, /validity_refresh_fulla_join_seq2: pass/],
      [(record) => { record.notes[0] += " (edited)"; }, /standing record\.notes\[0\]/],
      [(record) => { record.unratified = true; }, /top-level fields\/order/],
      [(record) => { [record.criteria[0], record.criteria[1]] = [record.criteria[1], record.criteria[0]]; }, /standing criterion E20\.validity_refresh_fulla_join_seq2: id/],
      [(record) => {
        const { id, expected, actual, pass, status } = record.criteria[0];
        record.criteria[0] = { expected, id, actual, pass, status };
      }, /standing criterion 1 fields\/order/],
    ];
    for (const [mutate, message] of standingMutations) {
      const changed = structuredClone(standingRecord);
      mutate(changed);
      assert.throws(() => checkStandingRecord(changed), message);
    }
    const reorderedStanding = {
      run_id: standingRecord.run_id,
      hypothesis: standingRecord.hypothesis,
      ...Object.fromEntries(Object.entries(standingRecord).filter(([key]) => !["run_id", "hypothesis"].includes(key))),
    };
    assert.throws(() => checkStandingRecord(reorderedStanding), /top-level fields\/order/);
    checks++;

    // These are internally coherent candidate records: the old validator
    // re-read their own target/deferral and then derived the same object. A
    // canonical transcript path now makes the independent literal win first.
    const standingCandidate = (record, source = `${JSON.stringify(record)}\n`) => {
      const dir = mkdtempSync(join(root, "standing."));
      const recordPath = join(dir, "M2.4.jsonl");
      const narrativePath = join(dir, "M2.4-real-fleet.md");
      writeFileSync(recordPath, source);
      writeFileSync(
        narrativePath,
        "# M2.4\n\nAssembled by tools/gortyn-m24/assemble-m24-record.mjs into M2.4.jsonl.\n",
      );
      return { transcripts: COMMITTED_TRANSCRIPTS, record: recordPath, narrative: narrativePath, allowDirty: false };
    };
    const standingOptions = optionsFromRecord(standingRecord, false);
    const retargeted = deriveRecord(COMMITTED_TRANSCRIPTS, { ...standingOptions, g3TargetS: 6 });
    compareRecords(retargeted.record, retargeted.record);
    checkPartition(retargeted.record);
    assert.throws(
      () => runValidation(standingCandidate(retargeted.record)),
      /standing record\.derivation\.g3_target_s/,
    );
    const redeferred = deriveRecord(COMMITTED_TRANSCRIPTS, {
      ...standingOptions,
      defer: { "G1.frigg_target_smoke": "standing-lock self-test" },
    });
    compareRecords(redeferred.record, redeferred.record);
    checkPartition(redeferred.record);
    assert.throws(
      () => runValidation(standingCandidate(redeferred.record)),
      /standing record\.derivation\.deferred/,
    );
    const duplicateKeySource = `${JSON.stringify(standingRecord).replace(
      '{"hypothesis":"M2.4",',
      '{"hypothesis":"not-M2.4","hypothesis":"M2.4",',
    )}\n`;
    assert.throws(
      () => runValidation(standingCandidate(standingRecord, duplicateKeySource)),
      /standing record must use canonical one-line JSON/,
      "a duplicate key whose last value matches the literal must still refuse",
    );
    // A reordered nested object parses to the same values, so a comparison
    // against the file's own parse read it as byte-equal; the literal does not.
    const swappedKeysSource = `${JSON.stringify(standingRecord).replace(
      '"usage_profile":{"sessions":200,"keystrokes":400000}',
      '"usage_profile":{"keystrokes":400000,"sessions":200}',
    )}\n`;
    assert.notEqual(swappedKeysSource, `${JSON.stringify(standingRecord)}\n`, "the swapped-key fixture must differ in bytes");
    assert.throws(
      () => runValidation(standingCandidate(standingRecord, swappedKeysSource)),
      /standing record must use canonical one-line JSON/,
      "a reordered nested object that parses equal must still refuse",
    );
    const orderedRefusal = structuredClone(standingRecord);
    orderedRefusal.host += " (edited)";
    delete orderedRefusal.derivation.g5_hosts;
    assert.throws(
      () => runValidation(standingCandidate(orderedRefusal)),
      /standing record\.host/,
      "the standing literal must refuse before optionsFromRecord sees a missing parameter",
    );
    checks++;

    // Canonical identity is OR, not AND: either standing path closes the
    // boundary. realpath also recognizes both a final-component alias and an
    // alias to the parent directory.
    const identityScratch = build();
    assert.deepEqual(
      standingPathIdentity(identityScratch.cfg),
      { record: false, transcripts: false },
    );
    assert.deepEqual(
      standingPathIdentity({ record: COMMITTED_RECORD, transcripts: identityScratch.cfg.transcripts }),
      { record: true, transcripts: false },
    );
    assert.deepEqual(
      standingPathIdentity({ record: identityScratch.cfg.record, transcripts: COMMITTED_TRANSCRIPTS }),
      { record: false, transcripts: true },
    );
    assert.deepEqual(
      standingPathIdentity({ record: COMMITTED_RECORD, transcripts: COMMITTED_TRANSCRIPTS }),
      { record: true, transcripts: true },
    );
    const aliasDir = mkdtempSync(join(root, "aliases."));
    const recordAlias = join(aliasDir, "record.jsonl");
    const transcriptsAlias = join(aliasDir, "transcripts");
    symlinkSync(COMMITTED_RECORD, recordAlias);
    symlinkSync(COMMITTED_TRANSCRIPTS, transcriptsAlias);
    assert.deepEqual(
      standingPathIdentity({ record: recordAlias, transcripts: transcriptsAlias }),
      { record: true, transcripts: true },
    );
    const resultsAlias = join(aliasDir, "results");
    symlinkSync(RESULTS, resultsAlias);
    assert.deepEqual(
      standingPathIdentity({
        record: join(resultsAlias, "M2.4.jsonl"),
        transcripts: join(resultsAlias, "transcripts"),
      }),
      { record: true, transcripts: true },
    );
    checks++;

    // The content-root/manifest boundary follows the canonical transcript
    // identity too. A lexical-path comparison would skip this deliberate red.
    const aliasInventory = inspectEvidenceDirectory(transcriptsAlias);
    const aliasSidecars = Object.fromEntries(SIDECARS.map((name) => [
      name,
      readJson(join(transcriptsAlias, name)),
    ]));
    assert.throws(
      () => evidenceRootForValidation(
        transcriptsAlias,
        aliasInventory,
        aliasSidecars,
        standingPathIdentity({ record: identityScratch.cfg.record, transcripts: transcriptsAlias }).transcripts,
        "0".repeat(64),
      ),
      /canonical M2\.4 evidence content root changed/,
    );
    checks++;

    // Parameterized scratch records stay parameterized. In particular, the
    // standing integer bracket and empty deferral map are not global rules.
    const flexibleScratch = build({
      g3TargetS: 5.5,
      defer: { "G1.frigg_target_smoke": "scratch fixture" },
      deferGate: "future-gate",
    });
    assert.match(runValidation(flexibleScratch.cfg), /15 evaluated, 1 deferred/);
    checks++;

    // Scratch values remain parameterized, but a coherent record cannot add
    // an unvalidated field or use JavaScript coercion to launder the wrong
    // type. Prove each candidate still round-trips through the legacy checks
    // before asking the closed schema to refuse it.
    const coherentSchemaCandidate = (mutate, extra = {}) => {
      const fixture = build(extra);
      const candidate = readOneJsonLine(fixture.cfg.record);
      mutate(candidate);
      writeFileSync(fixture.cfg.record, `${JSON.stringify(candidate)}\n`);
      const { record: rederived } = deriveOnly(fixture.cfg);
      compareRecords(rederived, candidate);
      checkPartition(candidate);
      return fixture;
    };
    for (const [mutate, error, extra] of [
      [(record) => { record.unvalidated = "coherent"; }, /record: fields/],
      [(record) => { record.criteria[0].unvalidated = "coherent"; }, /record\.criteria\[0\]: fields/],
      [(record) => { record.derivation.usage_profile.unvalidated = 1; }, /record\.derivation\.usage_profile: fields/],
      [(record) => { record.derivation.g3_target_s = "5"; }, /g3_target_s must be a positive finite number/],
      [(record) => { record.derivation.defer_gate = 25; }, /defer_gate must be a non-empty string/],
      [() => {}, /cert_not_after must be an RFC 3339 UTC timestamp/, {
        certNotAfter: "not-a-timestamp",
        defer: {
          "E20.validity_refresh_fulla_join_seq2": "scratch fixture",
          "E21.seq3_ceremony_wall_clock": "scratch fixture",
        },
      }],
      [() => {}, /record\.derivation\.deferred\.G1\.frigg_target_smoke must be a non-empty string/, {
        defer: { "G1.frigg_target_smoke": "" },
      }],
      [() => {}, /usage_profile\.sessions must be a positive safe integer/, {
        usageProfile: { sessions: 40.5, keystrokes: 20_000 },
      }],
      [() => {}, /usage_profile must be an object/, {
        usageProfile: null,
        defer: { "G6.relay_cost_model_monthly": "scratch fixture without a usage profile" },
      }],
      [(record) => {
        record.criteria.find((criterion) => criterion.pass === null).unvalidated = "coherent";
      }, /record\.criteria\[[0-9]+\]: fields/, {
        defer: { "G1.frigg_target_smoke": "scratch fixture" },
      }],
    ]) {
      const fixture = coherentSchemaCandidate(mutate, extra);
      assert.throws(() => runValidation(fixture.cfg), error);
    }
    checks++;

    // A derivation parameter missing: the re-derivation would silently fall
    // back to a default. The closed schema now refuses it before options are
    // read; the option reader retains its specific diagnostic when isolated.
    const noParam = build();
    const rec0 = readOneJsonLine(noParam.cfg.record);
    delete rec0.derivation.g5_hosts;
    writeFileSync(noParam.cfg.record, `${JSON.stringify(rec0)}\n`);
    assert.throws(() => runValidation(noParam.cfg), /record\.derivation: fields/);
    assert.throws(() => optionsFromRecord(rec0, false), /derivation block has no g5_hosts/);
    checks++;

    // A hand edit to the committed record: the exact 2.4-flip mistakes the
    // M2.3 partition could not see.
    const handEdited = build();
    const rec = readOneJsonLine(handEdited.cfg.record);
    rec.criteria[0].actual = "it went fine";
    writeFileSync(handEdited.cfg.record, `${JSON.stringify(rec)}\n`);
    assert.throws(() => runValidation(handEdited.cfg), /E20\.validity_refresh_fulla_join_seq2: actual does not match/);
    const statusEdited = build();
    const rec2 = readOneJsonLine(statusEdited.cfg.record);
    rec2.criteria[1].status = "evaluated (2.4)";
    writeFileSync(statusEdited.cfg.record, `${JSON.stringify(rec2)}\n`);
    assert.throws(() => runValidation(statusEdited.cfg), /status must be evaluated/);
    checks++;

    // A record with no derivation block cannot be checked at all, and says so.
    const bare = build();
    const rec3 = readOneJsonLine(bare.cfg.record);
    delete rec3.derivation;
    writeFileSync(bare.cfg.record, `${JSON.stringify(rec3)}\n`);
    assert.throws(() => runValidation(bare.cfg), /record: fields/);
    assert.throws(() => optionsFromRecord(rec3, false), /no `derivation` block/);
    checks++;

    // The partition and verdict guards, over hand-built rows.
    assert.throws(
      () => checkPartition({ criteria: [{ id: "x", status: "evaluated (2.4)", pass: true }], verdict: "PASS" }),
      /neither partition/,
    );
    assert.throws(
      () => checkPartition({
        criteria: CRITERIA_IDS.map((id) => ({ id, status: "evaluated", pass: id !== CRITERIA_IDS[0] })),
        verdict: "PASS",
      }),
      /verdict contradicts the rows/,
    );
    assert.throws(
      () => checkPartition({
        criteria: CRITERIA_IDS.map((id) => ({ id, status: "evaluated", pass: true, ...(id === CRITERIA_IDS[0] ? { gate: "2.5" } : {}) })),
        verdict: "PASS",
      }),
      /still carries its `gate` key/,
    );
    checks++;

    // The narrative's provenance line.
    const noProvenance = build();
    writeFileSync(noProvenance.cfg.narrative, "# M2.4\n\nnumbers, no provenance\n");
    assert.throws(() => runValidation(noProvenance.cfg), /narrative names the assembler/);
    checks++;

    // --allow-dirty may never point at committed evidence.
    assert.throws(() => parseConfig({ "allow-dirty": true }), /outside every git work tree/);
    checks++;

    process.stdout.write(`${NAME} self-test: ${checks} checks, OK\n`);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

// Importable: the CLI runs only when this file IS the entry point (the
// other m24 tools' guard) — importing it must not validate anything.
if (process.argv[1] != null && fileURLToPath(import.meta.url) === process.argv[1]) {
  let cfg;
  try {
    const options = parseOptions(process.argv.slice(2), { flags: ["allow-dirty"] });
    if (options["self-test"]) {
      requireOptions(options, ["self-test"]);
      runSelfTest();
      cfg = null;
    } else {
      cfg = parseConfig(options);
    }
  } catch (error) {
    process.stderr.write(`${NAME}: ${error.message}\n`);
    if (error instanceof UsageError || /unknown option|is required|needs a value|unexpected argument/.test(error.message)) {
      process.stderr.write(
        "usage: validate-m24-evidence.mjs [--self-test] [--transcripts DIR] [--record FILE] [--narrative FILE] [--allow-dirty]\n",
      );
      process.exit(2);
    }
    process.exit(1);
  }
  if (cfg != null) {
    try {
      if (!existsSync(cfg.record)) {
        throw new Error(`${cfg.record} does not exist yet — the M2.4 record is written at the 2.4 collection (PR-4b)`);
      }
      process.stdout.write(runValidation(cfg));
    } catch (error) {
      process.stderr.write(`${NAME}: ${error.message}\n`);
      process.exitCode = 1;
    }
  }
}
