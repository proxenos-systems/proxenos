#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/2.3 C11 — the M2.3 record assembler.
//
// Reads what tools/gortyn-m23/run-baselines.sh collected on each host (the
// five leg JSONs, the two raw G6 files, the two self-test transcripts, the
// nextest transcript, the run sidecar) plus the fleet scan, asserts the
// causal facts the record then states, derives EVERY number, and renders
// docs/prds/gortyn/results/M2.3.jsonl from the prose template held here.
// It also prints a digest (one line per number) from which the narrative
// (M2.3-baselines.md) and the PRD's dated annotation are written by hand.
//
// This is a COLLECTION-TIME generator, not a byte-equality claim: once the
// record is committed it is the hand-edited artifact — a 2.4 flip of a
// deferred criterion edits that ONE criterion (the 171a3c8 discipline) and
// re-counts, and this script is not re-run over it. (Done at the 2.4 close:
// G2.loopback_only_per_node, G3.flip_stall and G6.relay_rtt were hand-flipped
// in results/M2.3.jsonl; the template below still renders them deferred.)
// Nothing here asserts a
// latency; the asserts are the same causal ones the rigs make.
//
//   node tools/gortyn-m23/assemble-m23-record.mjs            # write M2.3.jsonl + print the digest
//   node tools/gortyn-m23/assemble-m23-record.mjs --digest   # print the digest only
//     [--transcripts DIR] [--hosts a,b] [--out FILE] [--allow-dirty]   (dev seams)
// `--allow-dirty` requires its inputs and any output to live outside EVERY
// git work tree (tools/gortyn-m23/evidence-boundary.mjs); it can never
// weaken checks over the committed evidence. Exit 0 on success, 1 on a
// failed check, 2 on a usage error.
//
// Zero-dependency; node >= 18 (`Object.hasOwn`), the rtt-probe floor.

import assert from "node:assert/strict";
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

import { workTreePaths } from "./evidence-boundary.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO = join(HERE, "..", "..");
const RESULTS = join(REPO, "docs", "prds", "gortyn", "results");
const COMMITTED_TRANSCRIPTS = join(RESULTS, "transcripts");
const COMMITTED_RECORD = join(RESULTS, "M2.3.jsonl");

const LEG_FILES = [
  "g5.json",
  "g4-delivery.json",
  "g4-run-a-install-wake.json",
  "g4-run-b-tick-backstop.json",
  "g6-local.json",
  "g6-rtt-samples.jsonl",
  "g6-rtt-phases.jsonl",
];
const TEXT_FILES = ["baselines-nextest.txt", "probe-self-test.txt", "scan-self-test.txt"];
const G5_IPC_SERIES = ["dial_us", "mint_us", "first_output_us", "echo_us", "session_us", "total_us"];
// G5's per-session byte signature: line k of a boot is 5 + k bytes up
// (crates/proxenos-daemon/tests/integration/ssh_e2e/baselines.rs `g5_line`)
// and the stand-in sshd's banner rides down ahead of every echo (rig.rs
// `STUB_BANNER`, 14 bytes). Both scripts hard-code the pair; a rig change
// moves them together.
const G5_LINE_BASE_BYTES = 5;
const G5_STUB_BANNER_BYTES = 14;
// The rigs place phases with `Duration::mul_f64` (nanosecond quantization,
// ≤ 0.5 ns per target); the committed evidence deviates ≤ 3.3e-7 ms. 1e-4 ms
// keeps a wide margin over that and still refuses a target off by a sample.
const PHASE_TARGET_TOLERANCE_MS = 1e-4;
const EXTERNAL_SCAN_STATES = new Set(["open", "closed", "absent", "unresolved", "error"]);
const ON_NODE_SCAN_CLASSES = new Set(["loopback", "wildcard", "lan", "none", "no-listener-or-unreachable", "error"]);

function parseArgs(argv) {
  const o = { digest: false, transcripts: COMMITTED_TRANSCRIPTS, hosts: ["thor", "odin"], out: COMMITTED_RECORD, allowDirty: false };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    const next = () => {
      if (i + 1 >= argv.length) throw new UsageError(`${a} needs a value`);
      return argv[++i];
    };
    if (a === "--digest") o.digest = true;
    else if (a === "--allow-dirty") o.allowDirty = true;
    else if (a === "--transcripts") o.transcripts = next();
    else if (a === "--hosts") o.hosts = next().split(",").filter(Boolean);
    else if (a === "--out") o.out = next();
    else throw new UsageError(`unknown argument: ${a}`);
  }
  if (o.hosts.length === 0) throw new UsageError("--hosts needs at least one host");
  if (o.allowDirty) {
    const pairs = [["--transcripts", o.transcripts]];
    if (!o.digest) pairs.push(["--out", o.out]);
    const inside = workTreePaths(pairs);
    if (inside.length > 0) {
      throw new UsageError(`--allow-dirty requires paths outside every git work tree for ${inside.join(", ")}`);
    }
  }
  return o;
}
class UsageError extends Error {}

// ---- formatting: one rule for every number the record cites ----
// ms: 2 dp below 10, 1 dp below 100, 0 dp from 100; µs and bytes: integers.
function ms(x) {
  if (x < 10) return x.toFixed(2);
  if (x < 100) return x.toFixed(1);
  return x.toFixed(0);
}
function tri(s) {
  return `p50 ${ms(s.p50)} / p95 ${ms(s.p95)} / max ${ms(s.max)} ms`;
}
function triUs(s) {
  return `p50 ${s.p50.toFixed(0)} / p95 ${s.p95.toFixed(0)} / max ${s.max.toFixed(0)} µs`;
}
function nearestRank(values) {
  assert(values.length > 0, "a series has no samples");
  assert(values.every((value) => typeof value === "number" && Number.isFinite(value)), "a series contains a non-finite number");
  const sorted = [...values].sort((a, b) => a - b);
  const rank = (p) => sorted[Math.max(1, Math.ceil(p * sorted.length)) - 1];
  return { p50: rank(0.5), p95: rank(0.95), max: sorted[sorted.length - 1], n: sorted.length };
}
function recomputeStats(actual, values, label) {
  const expected = nearestRank(values);
  for (const field of ["p50", "p95", "max", "n"]) {
    assert(typeof actual[field] === "number" && Number.isFinite(actual[field]), `${label}.${field} is a finite number`);
    assert(Math.abs(actual[field] - expected[field]) < 1e-9, `${label}.${field} recomputes`);
  }
  return expected;
}
function same(values, label) {
  const set = new Set(values);
  assert.equal(set.size, 1, `${label}: expected one value, got ${JSON.stringify([...set])}`);
  return values[0];
}
function finiteNumber(value, label) {
  assert(typeof value === "number" && Number.isFinite(value), `${label}: expected a finite number`);
  return value;
}
function expectedScanText(scan) {
  const rows = scan.seats.map(
    (s) => `${s.name.padEnd(14)} ${s.os.padEnd(8)} external[v4=${s.external_v4} v6=${s.external_v6}]  on-node[${s.on_node_class}]`,
  );
  return `# ssh-exposure (port ${scan.port}, ${scan.mode})\n${rows.join("\n")}\n`;
}
function validateScan(scan) {
  assert.equal(scan.probe, "ssh-exposure");
  assert.equal(scan.mode, "record");
  assert(Number.isInteger(scan.port) && scan.port >= 1 && scan.port <= 65535, "scan port is in 1..65535");
  assert(Array.isArray(scan.seats) && scan.seats.length >= 1, "scan has at least one seat");
  assert.equal(new Set(scan.seats.map((s) => s.name)).size, scan.seats.length, "scan seat names are unique");
  for (const s of scan.seats) {
    assert(/^[A-Za-z0-9._-]+$/.test(s.name), "seat names only");
    assert(["linux", "macos", "windows"].includes(s.os), `${s.name}: known OS class`);
    assert(EXTERNAL_SCAN_STATES.has(s.external_v4), `${s.name}: known external v4 state`);
    assert(EXTERNAL_SCAN_STATES.has(s.external_v6), `${s.name}: known external v6 state`);
    if (s.os === "windows") assert.equal(s.on_node_class, "n/a-windows", `${s.name}: Windows carve-out`);
    else assert(ON_NODE_SCAN_CLASSES.has(s.on_node_class), `${s.name}: known on-node class`);
  }
}

// ---- one host's collection ----
function readHost(dir, host, allowDirty) {
  const p = (name) => join(dir, `M2.3-${host}-${name}`);
  const j = (name) => JSON.parse(readFileSync(p(name), "utf8"));
  const run = j("run.json");
  assert.equal(run.host, host, `${host}: sidecar host`);
  assert.equal(run.leg, "run");
  assert.deepEqual(run.evidence_files, LEG_FILES, `${host}: the sidecar's evidence_files is the runner's list`);
  if (!allowDirty) {
    assert.equal(run.tree_clean, true, `${host}: the collection tree must be clean (tree_clean)`);
    assert.deepEqual(run.dirty, [], `${host}: the collection tree must be clean (dirty)`);
  }
  const samples = run.knobs.PROXENOS_BASELINE_SAMPLES;
  const boots = run.knobs.PROXENOS_BASELINE_BOOTS;
  assert.equal(run.knobs.PROXENOS_LIVE_SSH_TESTS, "1", `${host}: the G6 twin was opted in`);
  const nextestText = readFileSync(p("baselines-nextest.txt"), "utf8");
  assert(!/skip:/.test(nextestText), `${host}: a leg self-skipped inside the collection`);
  const summary = /(\d+) tests run: (\d+) passed/.exec(run.nextest_summary);
  assert(summary && summary[1] === summary[2], `${host}: every test passed: ${run.nextest_summary}`);

  // G5
  const g5 = j("g5.json");
  assert.equal(g5.host, host);
  assert.equal(g5.leg, "g5-warm-cold-direct");
  assert.equal(g5.boots, boots);
  assert.equal(g5.samples_per_boot, samples);
  assert.equal(g5.samples.length, boots * (samples + 1), `${host}: G5 rows = boots × (samples + 1)`);
  for (let boot = 0; boot < boots; boot++) {
    const bootRows = g5.samples.filter((row) => row.boot === boot);
    assert.equal(bootRows.length, samples + 1, `${host} boot ${boot}: row count`);
    for (let offset = 0; offset < bootRows.length; offset++) {
      const row = bootRows[offset];
      assert(Object.hasOwn(row, "spawn_to_previous_spawn_ms"), `${host}: G5 rows carry the corrected start-to-start gap`);
      assert.equal(row.index, offset + 1, `${host} boot ${boot}: order`);
      assert.equal(row.source, offset < samples ? "client" : "ipc");
      assert.equal(row.path_kind, "direct");
      assert.equal(row.dial_kind, offset === 0 ? "cold" : "warm", `${host}: G5 cohort by position`);
      assert.equal(row.bytes_up, row.index + G5_LINE_BASE_BYTES, `${host} boot ${boot} row ${row.index}: bytes_up signature`);
      assert.equal(
        row.bytes_down,
        row.index + G5_LINE_BASE_BYTES + G5_STUB_BANNER_BYTES,
        `${host} boot ${boot} row ${row.index}: bytes_down signature`,
      );
    }
  }
  const client = g5.samples.filter((r) => r.source === "client");
  const ipc = g5.samples.filter((r) => r.source === "ipc");
  assert.equal(client.length, boots * samples);
  assert.equal(ipc.length, boots);
  assert.deepEqual(g5.ipc_dial_kinds, { warm: boots });
  const cold = client.filter((r) => r.index === 1);
  const warm = client.filter((r) => r.index > 1);
  const coldFirst = recomputeStats(g5.client_cold, cold.map((r) => r.client_spawn_to_first_byte_ms), `${host}: G5 client_cold`);
  const coldExit = recomputeStats(g5.client_cold_exit, cold.map((r) => r.client_spawn_to_exit_ms), `${host}: G5 client_cold_exit`);
  const warmFirst = recomputeStats(g5.client_warm, warm.map((r) => r.client_spawn_to_first_byte_ms), `${host}: G5 client_warm`);
  const warmExit = recomputeStats(g5.client_warm_exit, warm.map((r) => r.client_spawn_to_exit_ms), `${host}: G5 client_warm_exit`);
  const ipcStats = Object.fromEntries(
    G5_IPC_SERIES.map((field) => [
      field,
      recomputeStats(g5.ipc[field], ipc.map((r) => r[`ipc_${field}`]), `${host}: G5 ipc.${field}`),
    ]),
  );
  const gaps = client.filter((r) => r.index > 1).map((r) => r.spawn_to_previous_spawn_ms);
  const gapMax = Math.max(...gaps);

  // G4 A / B
  const g4a = j("g4-run-a-install-wake.json");
  const g4b = j("g4-run-b-tick-backstop.json");
  for (const [label, g, wake, tickMs] of [
    ["run A", g4a, true, 3_600_000],
    ["run B", g4b, false, 500],
  ]) {
    assert.equal(g.leg, wake ? "g4-run-a-install-wake" : "g4-run-b-tick-backstop");
    assert.equal(g.n, samples, `${host}: G4 ${label} n`);
    assert.equal(g.wake, wake);
    assert.equal(g.tick_ms, tickMs);
    assert.equal(g.samples_us.length, samples);
    assert.equal(g.dial_kinds.length, samples);
    assert.equal(g.teardown_observed.length, samples);
    assert.equal(g.phase_targets_ms.length, samples);
    assert.equal(g.phase_offsets_ms.length, samples);
    assert(g.dial_kinds.every((k) => k === "cold"), `${host}: G4 ${label} every re-dial cold`);
    assert(g.teardown_observed.every((t) => t === "error"), `${host}: G4 ${label} teardown observed as a reader error`);
    for (let k = 0; k < samples; k++) {
      assert(finiteNumber(g.samples_us[k], `${host}: G4 ${label} sample ${k + 1}`) >= 0);
      const target = finiteNumber(g.phase_targets_ms[k], `${host}: G4 ${label} phase target ${k + 1}`);
      const offset = finiteNumber(g.phase_offsets_ms[k], `${host}: G4 ${label} phase offset ${k + 1}`);
      const expectedTarget = wake ? 0 : (tickMs * k) / samples;
      assert(Math.abs(target - expectedTarget) < PHASE_TARGET_TOLERANCE_MS, `${host}: G4 ${label} phase target ${k + 1} is stratified`);
      assert(offset >= 0 && offset < tickMs, `${host}: G4 ${label} phase offset ${k + 1} is within the tick`);
      if (wake) assert.equal(offset, 0, `${host}: G4 ${label} has no phase placement`);
    }
    const rec = nearestRank(g.samples_us.map((us) => us / 1000));
    for (const f of ["p50", "p95", "max"]) {
      const actual = finiteNumber(g[`${f}_ms`], `${host}: G4 ${label} ${f}`);
      assert(Math.abs(rec[f] - actual) < 1e-6, `${host}: G4 ${label} ${f} recomputes`);
    }
  }

  // G4 delivery
  const gd = j("g4-delivery.json");
  assert.equal(gd.host, host);
  assert.equal(gd.leg, "g4-delivery-real-pair");
  assert.equal(gd.n, samples);
  assert.equal(gd.samples.length, samples);
  assert.equal(gd.dialed_rows.length, samples);
  assert.equal(gd.served_clean.length, samples);
  const pollMs = finiteNumber(gd.snapshot_poll_secs, `${host}: G4 delivery snapshot poll`) * 1000;
  assert(pollMs > 0);
  assert(finiteNumber(gd.anchor_poll_ms, `${host}: G4 delivery anchor poll`) > 0);
  for (let offset = 0; offset < samples; offset++) {
    const row = gd.samples[offset];
    const k = offset + 1;
    assert.equal(row.index, k, `${host}: G4 delivery row order`);
    assert.equal(row.grant_seq, 2 * k - 1, `${host}: G4 delivery grant sequence`);
    assert.equal(row.revoke_seq, 2 * k, `${host}: G4 delivery revoke sequence`);
    const target = finiteNumber(row.phase_target_ms, `${host}: G4 delivery phase target ${k}`);
    const phase = finiteNumber(row.phase_offset_ms, `${host}: G4 delivery phase offset ${k}`);
    assert(Math.abs(target - (pollMs * offset) / samples) < PHASE_TARGET_TOLERANCE_MS, `${host}: G4 delivery phase target ${k} is stratified`);
    assert(phase >= 0 && phase < pollMs, `${host}: G4 delivery phase offset ${k} is within the poll`);
    assert(finiteNumber(row.delivery_to_client_exit_ms, `${host}: G4 delivery latency ${k}`) >= 0);
    assert(finiteNumber(row.anchor_uncertainty_ms, `${host}: G4 delivery anchor uncertainty ${k}`) >= 0);
    assert(typeof row.client_stderr === "string" && !/[\r\n]/.test(row.client_stderr), `${host}: G4 delivery row ${k} has exactly one stderr line`);
  }
  assert(gd.samples.every((s) => s.client_exit_code === 255), `${host}: every held client exited 255`);
  const stderrLine = same(gd.samples.map((s) => s.client_stderr), `${host}: the one stderr line`);
  assert(/relay closed:/.test(stderrLine));
  assert(gd.dialed_rows.every((r) => r.dial_kind === "cold" && r.clean === false && r.path_kind === "direct"));
  assert(gd.served_clean.every((c) => typeof c === "boolean"), `${host}: served clean flags are booleans`);
  const servedFalseN = gd.served_clean.filter((c) => c === false).length;
  const anchorMax = Math.max(...gd.samples.map((s) => s.anchor_uncertainty_ms));
  assert(Math.abs(anchorMax - finiteNumber(gd.anchor_uncertainty_max_ms, `${host}: anchor uncertainty maximum`)) < 1e-9, `${host}: anchor_uncertainty_max_ms recomputes`);
  assert(anchorMax < pollMs, `${host}: the anchor is finer than the snapshot poll`);
  const deliveryRec = nearestRank(gd.samples.map((s) => s.delivery_to_client_exit_ms));
  for (const f of ["p50", "p95", "max"]) {
    const actual = finiteNumber(gd.delivery_to_client_exit[f], `${host}: delivery ${f}`);
    assert(Math.abs(deliveryRec[f] - actual) < 1e-9, `${host}: delivery ${f} recomputes`);
  }
  assert.deepEqual(gd.installed_seqs, Array.from({ length: 2 * samples }, (_, i) => i + 1));

  // G6
  const g6 = j("g6-local.json");
  assert.equal(g6.echoes_lost, 0);
  assert.equal(g6.echoed, g6.keystrokes);
  assert.equal(g6.path_kind, "direct");
  assert.equal(g6.dial_kind, "warm", `${host}: the sampled session rides the control's connection`);
  assert.equal(g6.control_dial_kind, "cold", `${host}: the control session establishes the connection`);
  assert.equal(g6.raw_samples_file, "g6-rtt-samples.jsonl");
  assert.equal(g6.raw_phases_file, "g6-rtt-phases.jsonl");
  const rawRows = readFileSync(p("g6-rtt-samples.jsonl"), "utf8").trim().split("\n").map((l) => JSON.parse(l));
  assert(Number.isInteger(g6.keystrokes) && g6.keystrokes > 0, `${host}: positive G6 keystroke count`);
  assert(finiteNumber(g6.interval_ms, `${host}: G6 interval`) > 0);
  assert.equal(rawRows.length, g6.keystrokes, `${host}: one raw RTT row per keystroke`);
  for (let i = 0; i < rawRows.length; i++) {
    const row = rawRows[i];
    assert.equal(row.i, i, `${host}: G6 raw row order`);
    assert(finiteNumber(row.unix_ms, `${host}: G6 raw row ${i} unix_ms`) > 0);
    assert(finiteNumber(row.mono_ms, `${host}: G6 raw row ${i} mono_ms`) >= 0);
    assert(finiteNumber(row.rtt_ms, `${host}: G6 raw row ${i} rtt_ms`) >= 0);
    if (i > 0) assert(row.mono_ms >= rawRows[i - 1].mono_ms, `${host}: G6 raw rows are monotonic`);
  }
  const rtts = rawRows.map((r) => r.rtt_ms);
  assert.equal(rtts.length, g6.echoed);
  const rttRec = nearestRank(rtts);
  assert(
    Math.abs(rttRec.p50 - finiteNumber(g6.direct.median_ms, `${host}: G6 median`)) < 1e-9 &&
      Math.abs(rttRec.p95 - finiteNumber(g6.direct.p95_ms, `${host}: G6 p95`)) < 1e-9 &&
      Math.abs(rttRec.max - finiteNumber(g6.direct.max_ms, `${host}: G6 max`)) < 1e-9,
    `${host}: G6 RTT stats recompute from the raw rows`,
  );
  const phaseRows = readFileSync(p("g6-rtt-phases.jsonl"), "utf8").trim().split("\n").map((l) => JSON.parse(l));
  assert.deepEqual(phaseRows.map((r) => r.mark), ["start", "end"], `${host}: the local twin has no flip`);
  for (const [index, row] of phaseRows.entries()) {
    assert(finiteNumber(row.unix, `${host}: G6 phase ${index} unix`) > 0);
    assert(finiteNumber(row.mono_ms, `${host}: G6 phase ${index} mono_ms`) >= 0);
  }
  assert(phaseRows[0].mono_ms <= rawRows[0].mono_ms && rawRows.at(-1).mono_ms <= phaseRows[1].mono_ms, `${host}: G6 raw rows fall inside the phase marks`);
  for (const dir of ["up", "down"]) {
    const control = g6[`zero_input_control_bytes_${dir}`];
    const sampled = g6[`sampled_session_bytes_${dir}`];
    assert(Number.isInteger(control) && Number.isInteger(sampled) && control < sampled, `${host}: G6 control ${dir} < sampled`);
    const marginal = (sampled - control) / g6.keystrokes;
    assert(Math.abs(marginal - g6[`marginal_bytes_per_keystroke_${dir}`]) < 1e-6, `${host}: G6 marginal ${dir} recomputes`);
    assert.equal(g6[`served_sampled_bytes_${dir}`], sampled, `${host}: served pairs the sampled session ${dir}`);
  }

  // The two self-tests
  const probeLine = readFileSync(p("probe-self-test.txt"), "utf8").split("\n").find((l) => l.startsWith("{"));
  assert(probeLine, `${host}: the probe self-test printed its summary`);
  const probe = JSON.parse(probeLine);
  assert(probe.survived === true && probe.echoes_lost === 0 && probe.max_inter_echo_gap_ms >= 300, `${host}: the probe's injected stall was seen`);
  const scanTail = readFileSync(p("scan-self-test.txt"), "utf8").trim().split("\n").pop();
  const scan = /scan-ssh-exposure self-test: (\d+) checks \((\d+) skipped\), OK$/.exec(scanTail);
  assert(scan, `${host}: the scanner self-test summary line: ${scanTail}`);

  return {
    host, run, samples, boots,
    g5: { cold: coldFirst, coldExit, warm: warmFirst, warmExit, ipc: ipcStats, gapMax, coldN: coldFirst.n, warmN: warmFirst.n, sshVersion: g5.ssh_version },
    g4a, g4b, gd: { ...gd, stderrLine, anchorMax, servedFalseN },
    g6: { ...g6, rttN: rtts.length },
    probe: { gap: probe.max_inter_echo_gap_ms, keystrokes: probe.keystrokes, echoed: probe.echoed, runtime: probe.runtime },
    scan: { checks: Number(scan[1]), skipped: Number(scan[2]) },
  };
}

function readScan(dir) {
  const scan = JSON.parse(readFileSync(join(dir, "M2.3-g2-scan-before.json"), "utf8"));
  validateScan(scan);
  assert.equal(
    readFileSync(join(dir, "M2.3-g2-scan-before.txt"), "utf8"),
    expectedScanText(scan),
    "the class-only scan text matches its JSON",
  );
  return scan;
}

// ---- the record ----
function assemble(hosts, scan) {
  const H = (fn) => hosts.map((h) => `${h.host} ${fn(h)}`).join("; ");
  const N = same(hosts.map((h) => h.samples), "SAMPLES across hosts");
  const B = same(hosts.map((h) => h.boots), "BOOTS across hosts");
  const head = same(hosts.map((h) => h.run.head), "HEAD across hosts");
  // The record prints ONE stderr line for every host: it must be one line.
  const stderrLine = same(hosts.map((h) => h.gd.stderrLine), "the client stderr line across hosts");
  const names = hosts.map((h) => h.host).join(",");
  const scanRows = scan.seats.map((s) => `${s.name} external v4=${s.external_v4} v6=${s.external_v6} / on-node ${s.on_node_class}`).join("; ");
  const wildcard = scan.seats.filter((s) => s.on_node_class === "wildcard").map((s) => s.name);
  const externallyOpen = scan.seats.filter((s) => s.external_v4 === "open" || s.external_v6 === "open").map((s) => s.name);
  const p95Note = N >= 20 ? `at N = ${N}, p95 is the ${Math.ceil(0.95 * N) === N ? "largest" : `${N - Math.ceil(0.95 * N) + 1}${N - Math.ceil(0.95 * N) + 1 === 2 ? "nd" : "th"}-largest`} sample` : `at N = ${N} p95 is the max`;

  const criteria = [
    {
      id: "G2.external_scan_before",
      expected: "the fleet's ssh-exposure BEFORE picture, recorded not gated: each seat's sshd reachability from off the box (v4 AND v6) and, for Linux/macOS seats, its on-node binding class — seat names only; the Windows carve-out stated in the output",
      actual: `tools/fleet/scan-ssh-exposure.sh from thor, port ${scan.port}, record mode (transcripts/M2.3-g2-scan-before.txt + .json): ${scanRows}. ${wildcard.length} seat(s) bind WILDCARD (${wildcard.join(", ")}) and ${externallyOpen.length} answer from off the box (${externallyOpen.join(", ")}) — that is what P2-16 flips; a \`closed\` leg is ECONNREFUSED on every address (a non-refusal failure reads \`error\`, never closed). Self-test ${H((h) => `${h.scan.checks} checks (${h.scan.skipped} skipped)`)}. The macOS on-node leg is netstat (unprivileged lsof is blind to the launchd-held listener — found on a live seat during the first collection and proved to discriminate in b155ae2)`,
      pass: true, status: "evaluated",
    },
    {
      id: "G2.loopback_only_per_node",
      expected: "no listening :22 on any Linux/macOS seat from off the box; loopback-only sshd verified per node (the PRD's G2)",
      actual: "not attempted in 2.3 by design — the rollout staging keeps every LAN sshd reachable until the bridge is proven on that seat (P2-16 is the per-seat flip). The 2.4 gate is the SAME scanner in --expect-loopback mode: exit 1 on any external open or any non-loopback class, and an inconclusive leg (unresolved/error) FAILS rather than reading as not-exposed",
      pass: null, status: "deferred (2.4, P2-16: after the per-seat loopback flip)", gate: "2.4",
    },
    {
      id: "G3.flip_stall",
      expected: "a mid-session network flip survives with stall ≤ [target 5] s via QUIC migration",
      actual: `no local network flip exists; the instrument is built and proved on both hosts — tools/gortyn-m23/rtt-probe.mjs (+ g3-flip.md, the 2.4 tethered odin-dev ↔ mac-dev procedure, whose flip commands must BLOCK until their effect is observable because the flip mark is the command's exit): a 300 ms SIGSTOP injected from OUTSIDE the sampler reads as max_inter_echo_gap_ms ${H((h) => `${h.probe.gap.toFixed(1)} (node ${h.probe.runtime.split(" ").pop()})`)}, survived=true, ${H((h) => `${h.probe.echoed}/${h.probe.keystrokes} echoes`)} (transcripts/M2.3-{${names}}-probe-self-test.txt). The number is 2.4's`,
      pass: null, status: "deferred (2.4: the tethered real-pair run)", gate: "2.4",
    },
    {
      id: "G4.install_wake_teardown",
      expected: `grant-set install → the target's install-triggered sweep closes the live spliced QUIC connection → the dialer's reader observes it; N = ${N} with the target's tick PARKED (3600 s) so the wake is the only path; the fixture's signing sits OUTSIDE the clock`,
      actual: `grants::spike::g4_sampled_install_wake_teardown (TwoSeatRig, a real in-process iroh pair, EnforcePosture::On): ${H((h) => tri({ p50: h.g4a.p50_ms, p95: h.g4a.p95_ms, max: h.g4a.max_ms }))} (transcripts/M2.3-{${names}}-g4-run-a-install-wake.json). Every re-dial after a revocation is \`cold\` by the audit row (${N}/${N} on every host — the dead-connection re-dial, a supervisor-driven pin of dial_kind); the teardown is observed as a reader ERROR, not a clean EOF, on every sample. Three orders of magnitude inside the old [target 2] s`,
      pass: true, status: "evaluated",
    },
    {
      id: "G4.tick_backstop_teardown",
      expected: "no wake: the every-tick sweep alone carries the teardown; the revoking install placed at stratified phases (k−1)·tick/N of the OBSERVED tick cadence (a calibration teardown anchors it; each sample re-anchors on its own observed teardown), never one point of it",
      actual: `grants::spike::g4_sampled_tick_backstop_teardown, ${hosts[0].g4b.tick_ms} ms target tick, no wake: ${H((h) => tri({ p50: h.g4b.p50_ms, p95: h.g4b.p95_ms, max: h.g4b.max_ms }))} — the series spans [sweep cost, tick + sweep cost] as designed (phase_targets_ms 0 → ${Math.max(...hosts[0].g4b.phase_targets_ms).toFixed(0)}, the observed phase_offsets_ms beside them, in transcripts/M2.3-{${names}}-g4-run-b-tick-backstop.json). At the fleet default 5 s tick the backstop bound is ≤ ~5 s from install. Un-stratified, the first cut clustered every sample at the tick bound (the loop is phase-locked to the event it measures) — recorded in C5`,
      pass: true, status: "evaluated",
    },
    {
      id: "G4.delivery_to_teardown_real_pair",
      expected: `the phase the in-process runs exclude: a revoking grant set WRITTEN to the target's grant-set file → the real poller installs it → wake → sweep → the HELD proxenos-ssh client exits; N = ${N} on ONE two-proxd pair, the write placed at stratified phases of the file-poll cadence observed over tag 99`,
      actual: `ssh_e2e::baselines::g4_a_file_delivered_revocation_ends_a_held_client_session (two real proxd over loopback iroh, snapshot_poll_secs = ${hosts[0].gd.snapshot_poll_secs}, grants at seq 2k−1 / revocations at 2k up to seq ${2 * N}): ${H((h) => tri(h.gd.delivery_to_client_exit))} (transcripts/M2.3-{${names}}-g4-delivery.json). Every client exit 255 with exactly one stderr line \`${stderrLine}\`; every dialed row cold + clean=false; served rows happened to record clean=false ${H((h) => `${h.gd.servedFalseN}/${h.gd.served_clean.length}`)} (observed, not required). The phase anchor is a tag-99 OBSERVATION of the install, polled every ${hosts[0].gd.anchor_poll_ms} ms: the true phase is at most anchor_uncertainty_ms LATER than recorded (the interval from the START of the last tag-99 query that returned negative, or of the file delivery itself, to the positive response — a strict bound) — ${H((h) => `max ${ms(h.gd.anchorMax)} ms`)} of a ${hosts[0].gd.snapshot_poll_secs * 1000} ms phase space. Poll-bound by construction: ≈ uniform over [0, poll] + install→teardown + process exit. At the fleet default poll (5 s) THIS PHASE ALONE exceeds the old [target 2] s — the bracket splits (notes)`,
      pass: true, status: "evaluated",
    },
    {
      id: "G5.cold_dial_direct",
      expected: `a cold dial through the REAL door and client: dial #1 after a fresh pair boot (no connection to the peer can exist), client spawn → first byte, direct path; N = boots = ${B}; every session carries its own byte signature so a shifted join cannot pass`,
      actual: `ssh_e2e::baselines::g5_warm_and_cold_dials_through_the_real_door_and_client, ${B} boots × (${N} client dials + 1 IPC dial): client_cold spawn → first byte ${H((h) => tri(h.g5.cold))} (N = ${hosts[0].g5.coldN}; spawn → exit p50 ${H((h) => ms(h.g5.coldExit.p50))} ms). Dial #1 \`cold\` and every later dial \`warm\` by the audit row on every boot (the rig REQUIRES that cohort shape — a reconnect fails the run instead of relabelling), every row \`direct\`, every row joined to its sample by order AND a per-session byte signature (line k = 5+k bytes up, +14 for the stand-in's banner down) (transcripts/M2.3-{${names}}-g5.json). LOOPBACK iroh: this is the FLOOR of the chain (process spawn + IPC + mint + dial + handshake + the stand-in's banner), not an estimate of a fleet cold dial — discovery and path setup are 2.4's real-pair number`,
      pass: true, status: "evaluated",
    },
    {
      id: "G5.warm_stream_open",
      expected: `a stream opened on the already-live cached ssh connection, through the real door and client: dials #2..${N} per boot, labelled warm BY the audit row and required to be so`,
      actual: `client_warm spawn → first byte ${H((h) => tri(h.g5.warm))} (N = ${hosts[0].g5.warmN}; spawn → exit p50 ${H((h) => ms(h.g5.warmExit.p50))} ms); ${hosts[0].g5.warmN}/${hosts[0].g5.warmN} rows warm on every host. The cold − warm p50 delta (${H((h) => `${ms(h.g5.cold.p50 - h.g5.warm.p50)} ms`)}) is the dial's own cost at loopback. Recorded honestly: spawn_to_previous_spawn_ms (start-to-start) was ≤ ${H((h) => `${ms(h.g5.gapMax)} ms`)} — the series measures the back-to-back case only; the cache's idle-close edge is unmeasured (2.3 has no gap knob)`,
      pass: true, status: "evaluated",
    },
    {
      id: "G5.door_overhead_ipc",
      expected: "the door's own cost, phased at the wire from a second IPC connection of the test process: connect → OpenSession → IssueCapability(SshDial) → tag 102 → SshDialResponse (= dial complete) → one stdin chunk → first OutputChunk → closed{eof}",
      actual: `ipc.* (N = ${B}, one per boot, every IPC dial \`warm\`): dial_us (tag 102 → SshDialResponse) ${H((h) => triUs(h.g5.ipc.dial_us))}; mint_us p50 ${H((h) => h.g5.ipc.mint_us.p50.toFixed(0))} µs; first_output_us p50 ${H((h) => h.g5.ipc.first_output_us.p50.toFixed(0))} µs; total_us (connect → closed) p50 ${H((h) => ms(h.g5.ipc.total_us.p50 / 1000))} ms. The warm stream-open OVERHEAD the PRD's G5 names is this dial_us: ${H((h) => `${ms(h.g5.ipc.dial_us.p95 / 1000)} ms p95`)}, inside [target 10] ms`,
      pass: true, status: "evaluated",
    },
    {
      id: "G6.direct_rtt_local",
      expected: "keystroke RTT and the SSH byte model over the REAL ProxyCommand on the local pair, DIRECT only, with the raw per-keystroke samples retained: fixed session bytes from a zero-input control session + a marginal per-keystroke coefficient from the sampled session; the relay column is 2.4's",
      actual: `ssh_e2e::baselines::g6_rtt_probe_over_the_local_pair (a real unprivileged sshd, the enable-derived include, a zero-input \`ssh -F <cfg> target cat\` control session THEN rtt-probe.mjs at ${hosts[0].g6.keystrokes} keystrokes / ${hosts[0].g6.interval_ms} ms through the same command): RTT ${H((h) => `median ${ms(h.g6.direct.median_ms)} / p95 ${ms(h.g6.direct.p95_ms)} / max ${ms(h.g6.direct.max_ms)} ms`)}, recomputed from the retained raw rows (transcripts/M2.3-{${names}}-g6-rtt-samples.jsonl, ${hosts[0].g6.rttN} rows each); ${H((h) => `${h.g6.echoed}/${h.g6.keystrokes} echoed, ${h.g6.echoes_lost} lost`)}. Bytes at the door: the control (fixed KEX + session setup) ${H((h) => `${h.g6.zero_input_control_bytes_up} up / ${h.g6.zero_input_control_bytes_down} down`)} B; the sampled session ${H((h) => `${h.g6.sampled_session_bytes_up} / ${h.g6.sampled_session_bytes_down}`)} B; MARGINAL per keystroke ${H((h) => `${h.g6.marginal_bytes_per_keystroke_up.toFixed(1)} up / ${h.g6.marginal_bytes_per_keystroke_down.toFixed(1)} down`)} B (the served rows pair the sampled session's bytes exactly; \`control_dial_kind\` cold / \`dial_kind\` warm by the audit rows, both structured). The cost-model hook: relay-carried bytes per session ≈ control + keystrokes × (marginal up + down); the relay's budget is the provider allowance (ADR 0028, H3c) — 2.4 fills the relay column on the real pair`,
      pass: true, status: "evaluated",
    },
    {
      id: "G6.relay_rtt",
      expected: "relay-path interactive RTT overhead against direct on the real pair through fsn1, published into the relay cost model",
      actual: "no relay exists locally (a forced-relay rig stands up its own relay — a 2.4 cost with no 2.3 payoff); the harness and its JSONL shape are fixed here: direct/relay pair-stats, the fixed + marginal byte model, `relay: managed|none` (never a URL)",
      pass: null, status: "deferred (2.4: the real pair through fsn1)", gate: "2.4",
    },
  ];
  const deferred = criteria.filter((c) => c.pass == null).length;
  const notes = [
    "Phase numbering: phase-2's G4 (revocation → teardown) IS phase-1's G3 — the g3-run-* files beside these transcripts are M1.1-d's, the same install→teardown property at one sample each; the C5 evidence says so in its `gate` field. The G-numbers here are the phase-2 PRD §Increments and gates'.",
    `p50/p95/max are nearest-rank over each series: ${p95Note}; at N = ${B} it is the max. Nothing here is asserted — every rig's asserts are causal (row counts, the cold-first/warm-rest cohort shape, every row direct, the per-session byte signature, the non-zero client exit within PATIENCE, the zero-input control below the sampled session) or instrument-validity bounds (the phase anchor finer than the poll); latency is measured and recorded (house rule).`,
    "Posture: the in-process rig (spike.rs TwoSeatRig) runs EnforcePosture::On as a fixture; the two-proxd pair runs the daemon default (`off`), where enforcement holds by construction — the poller installs in every posture and the sweep is grant-gated (PRD posture caveat). Never `audit`, where the gates are meaningless because retention never tears down.",
    "Deviation, recorded: the G2 scanner is NOT wrapped in tools/fleet/fleet-lock.sh (one ss/netstat per seat; the README's never-wrap-light-commands rule) — against the phase kickoff's blanket 'take the lock' line. The odin collection run itself WAS lock-wrapped (a cargo build + two minutes of tests).",
    "dial_us is a tracing-line datum on the dialing seat (`ssh_stream_closed_dialed`), deliberately NOT an audit field (the reversibility read: appending to the hash-chained row is forever); the rigs time the dial themselves. dial_kind (SshStreamClosedPayload field 9, warm|cold, dialed rows only) is the ONLY proto append of 2.3.",
    `The headline finding — the G4 bracket must SPLIT: (a) install→teardown, the sweep's own cost, ${H((h) => `p95 ${ms(h.g4a.p95_ms)} ms`)} via the wake and ≤ one tick + that via the backstop; (b) delivery→teardown, poll/push-bound — uniform over [0, snapshot_poll_secs] plus (a) plus process exit, ${H((h) => `p95 ${ms(h.gd.delivery_to_client_exit.p95 / 1000)} s`)} at a ${hosts[0].gd.snapshot_poll_secs} s poll and ≤ ~6 s at the fleet default 5 s. The old single \`≤ [target 2] s\` conflated them and is unmeetable at the default poll by (b) alone; only coordinator carriage (push) changes (b). Proposals: results/M2.3-baselines.md and the PRD's dated annotation (ratified or moved at the 2.4 close).`,
    "Teardown reaches the dialer as a reader ERROR, never a clean EOF, on every in-process sample and every real-pair sample (the target closes the QUIC connection `grant-revoked`; the client's one stderr line reads `relay closed: error`); every real ssh session's dialed row is likewise `clean: false` (the client tears the connection down under its ProxyCommand) — recorded facts of the mechanism, required nowhere.",
    `Collection provenance: the first M2.3 numbers (collected on d9f9df0 + the C10 tree, committed as b155ae2/81a99d3) were INVALIDATED by the review round — the G4 clocks included fixture signing and the phase placement was not cadence-aligned, the G5 join had no per-session signature, and the G6 byte quotients mixed fixed session setup into a per-keystroke figure — and are superseded by THIS collection on ${head} with clean trees (both sidecars: tree_clean true, dirty []), the same knobs on ${names}. The superseded numbers survive only in git history.`,
    "A run whose cohort shape breaks (a warm dial that reconnected cold) FAILS before its evidence file is written — by design; the teed nextest transcript carries the failing row, and the runner deletes its staging on failure regardless.",
    `Assembled by tools/gortyn-m23/assemble-m23-record.mjs from the transcripts (every number derived, every causal fact re-asserted at assembly); the prose is that script's template. Verdict computed mechanically, deferred-aware (${deferred} deferred rows): jq -e '([.criteria[] | select(.status == "evaluated") | .pass] | all) and ([.criteria[] | select(.pass == null) | .status | startswith("deferred")] | all) and ([.criteria[] | select(.pass == null)] | length == ${deferred})' M2.3.jsonl — PASSES at assembly. When 2.4 flips a deferred row, edit that ONE criterion (the 171a3c8 single-criterion-edit discipline) and re-count the last conjunct; the assembler is not re-run over a hand-edited record.`,
  ];
  const record = {
    hypothesis: "M2.3",
    run_id: `${hosts[0].run.started.slice(0, 10).replaceAll("-", "")}-gate-baselines`,
    host: hosts.map((h) => `${h.host} (${h.run.os}, ${h.run.kernel}, ${h.run.ssh}, node ${h.run.js_runtime.split(" ")[0]})`).join(" and ") + " for every rig leg; the G2 scan from thor over the fleet seats",
    pin: `tools/gortyn-m23/run-baselines.sh at PROXENOS_BASELINE_SAMPLES=${N} / PROXENOS_BASELINE_BOOTS=${B}, ${same(hosts.map((h) => h.run.rustc), "rustc across hosts")} on every host; collected on ${head} (clean trees); transcripts/M2.3-{${names}}-{${LEG_FILES.map((f) => f.replace(/\.jsonl?$/, "")).join(",")},run}.{json,jsonl}, -{${TEXT_FILES.map((f) => f.replace(/\.txt$/, "")).join(",")}}.txt; transcripts/M2.3-g2-scan-before.{txt,json}`,
    criteria,
    verdict: "PASS",
    notes,
  };
  return record;
}

function digest(hosts, scan) {
  const lines = [];
  for (const h of hosts) {
    const L = (k, v) => lines.push(`${h.host.padEnd(6)} ${k.padEnd(44)} ${v}`);
    L("run.head / tree_clean / knobs", `${h.run.head.slice(0, 7)} / ${h.run.tree_clean} / ${h.samples}·${h.boots}`);
    L("run.toolchain", `${h.run.rustc}; ${h.run.cargo_nextest}; ${h.run.ssh}; ${h.run.js_runtime}; ${h.run.kernel}`);
    L("G5 client cold TTFB (N)", `${tri(h.g5.cold)} (${h.g5.coldN})`);
    L("G5 client cold exit", tri(h.g5.coldExit));
    L("G5 client warm TTFB (N)", `${tri(h.g5.warm)} (${h.g5.warmN})`);
    L("G5 client warm exit", tri(h.g5.warmExit));
    L("G5 cold − warm p50 delta", `${ms(h.g5.cold.p50 - h.g5.warm.p50)} ms`);
    L("G5 spawn_to_previous_spawn max", `${ms(h.g5.gapMax)} ms`);
    for (const k of ["dial_us", "mint_us", "first_output_us", "echo_us", "session_us", "total_us"]) L(`G5 ipc.${k}`, triUs(h.g5.ipc[k]));
    L("G4 A install wake → teardown", tri({ p50: h.g4a.p50_ms, p95: h.g4a.p95_ms, max: h.g4a.max_ms }));
    L("G4 B tick backstop (tick ms)", `${tri({ p50: h.g4b.p50_ms, p95: h.g4b.p95_ms, max: h.g4b.max_ms })} (${h.g4b.tick_ms})`);
    L("G4 B phase targets / offsets", `${h.g4b.phase_targets_ms.map((x) => x.toFixed(0)).join(",")} / ${h.g4b.phase_offsets_ms.map((x) => x.toFixed(0)).join(",")}`);
    L("G4 delivery → client exit (poll s)", `${tri(h.gd.delivery_to_client_exit)} (${h.gd.snapshot_poll_secs})`);
    L("G4 delivery anchor poll / uncertainty max", `${h.gd.anchor_poll_ms} ms / ${ms(h.gd.anchorMax)} ms`);
    L("G6 RTT median / p95 / max (N)", `${ms(h.g6.direct.median_ms)} / ${ms(h.g6.direct.p95_ms)} / ${ms(h.g6.direct.max_ms)} ms (${h.g6.rttN})`);
    L("G6 echoed / lost", `${h.g6.echoed} / ${h.g6.echoes_lost}`);
    L("G6 control bytes up / down", `${h.g6.zero_input_control_bytes_up} / ${h.g6.zero_input_control_bytes_down}`);
    L("G6 sampled bytes up / down", `${h.g6.sampled_session_bytes_up} / ${h.g6.sampled_session_bytes_down}`);
    L("G6 marginal B/keystroke up / down", `${h.g6.marginal_bytes_per_keystroke_up.toFixed(1)} / ${h.g6.marginal_bytes_per_keystroke_down.toFixed(1)}`);
    L("G6 dial_kind control / sampled", `${h.g6.control_dial_kind} / ${h.g6.dial_kind}`);
    L("G6 clean dialed(control,sampled) / served", `${h.g6.control_clean},${h.g6.clean} / ${h.g6.served_clean.join(",")}`);
    L("probe self-test gap / echoes / runtime", `${h.probe.gap.toFixed(1)} ms / ${h.probe.echoed}/${h.probe.keystrokes} / ${h.probe.runtime}`);
    L("scanner self-test", `${h.scan.checks} checks (${h.scan.skipped} skipped)`);
  }
  lines.push(`scan   port ${scan.port}: ${scan.seats.map((s) => `${s.name}=${s.external_v4}/${s.external_v6}/${s.on_node_class}`).join(" ")}`);
  return lines.join("\n") + "\n";
}

function main() {
  const o = parseArgs(process.argv.slice(2));
  const hosts = o.hosts.map((h) => readHost(o.transcripts, h, o.allowDirty));
  const scan = readScan(o.transcripts);
  process.stdout.write(digest(hosts, scan));
  if (o.digest) return;
  const record = assemble(hosts, scan);
  writeFileSync(o.out, JSON.stringify(record) + "\n");
  process.stdout.write(`wrote ${o.out}: ${record.criteria.length} criteria (${record.criteria.filter((c) => c.pass == null).length} deferred), ${record.notes.length} notes\n`);
}

try {
  main();
} catch (error) {
  process.stderr.write(`assemble-m23-record: ${error.message}\n`);
  if (error instanceof UsageError) {
    process.stderr.write("usage: assemble-m23-record.mjs [--digest] [--transcripts DIR] [--hosts a,b] [--out FILE] [--allow-dirty]\n");
  }
  process.exitCode = error instanceof UsageError ? 2 : 1;
}
