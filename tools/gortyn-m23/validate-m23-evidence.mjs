#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Mechanical checks over the committed M2.3 evidence: the record's shape
// and verdict, both hosts' collection sidecars (clean trees, one HEAD, the
// runner's evidence list present and non-empty), and every leg transcript's
// own summaries RECOMPUTED from its raw rows (G5 client and IPC series, G4
// runs A/B and the delivery leg, G6 RTT from the retained raw samples and the
// fixed + marginal byte model). Structural, on the transcripts — it never
// parses a prose number and never blesses a latency target. The record is
// assembled by tools/gortyn-m23/assemble-m23-record.mjs (which re-derives
// the same facts at assembly); this is the standing check that the
// committed files still agree with each other.
//
//   node tools/gortyn-m23/validate-m23-evidence.mjs               # the repository's evidence
//   node tools/gortyn-m23/validate-m23-evidence.mjs --self-test   # hermetic checks of the helpers
//     [--transcripts DIR] [--record FILE] [--narrative FILE] [--hosts a,b] [--allow-dirty]   (dev seams)
// `--allow-dirty` requires every evidence path to live outside EVERY git work
// tree (tools/gortyn-m23/evidence-boundary.mjs); it can never weaken checks
// over the committed evidence.
//
// Exit 0 on success, 1 on a failed check, 2 on a usage error. Nothing in CI
// or scripts/gate.sh runs this (node is not a gate prerequisite); panoptest's
// `evidence` gate does, beside M2.4's validator. The 2.4 close flipped the
// three deferred rows in place (one criterion each) and re-counted DEFERRED
// to zero — `gate` keys are gone, and the partition must cover every row.
// Zero-dependency; node >= 18 (`Array.prototype.at`), the rtt-probe floor.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdtempSync, readFileSync, rmSync, statSync, symlinkSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

import { deepestExistingDirectory, insideWorkTree, workTreePaths } from "./evidence-boundary.mjs";

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO = join(HERE, "..", "..");
const RESULTS = join(REPO, "docs", "prds", "gortyn", "results");
const COMMITTED_TRANSCRIPTS = join(RESULTS, "transcripts");
const COMMITTED_RECORD = join(RESULTS, "M2.3.jsonl");
const COMMITTED_NARRATIVE = join(RESULTS, "M2.3-baselines.md");

// The runner's evidence list (tools/gortyn-m23/run-baselines.sh `expected`),
// as the sidecar records it.
const EVIDENCE_FILES = [
  "g5.json",
  "g4-delivery.json",
  "g4-run-a-install-wake.json",
  "g4-run-b-tick-backstop.json",
  "g6-local.json",
  "g6-rtt-samples.jsonl",
  "g6-rtt-phases.jsonl",
];
const CRITERIA = 11;
const DEFERRED = 0;
const CRITERIA_IDS = [
  "G2.external_scan_before",
  "G2.loopback_only_per_node",
  "G3.flip_stall",
  "G4.install_wake_teardown",
  "G4.tick_backstop_teardown",
  "G4.delivery_to_teardown_real_pair",
  "G5.cold_dial_direct",
  "G5.warm_stream_open",
  "G5.door_overhead_ipc",
  "G6.direct_rtt_local",
  "G6.relay_rtt",
];
// M2.3 is normally generated, but the 2.4 close deliberately hand-edited
// exactly these three rows under the single-criterion-edit discipline. Their
// literal row hashes are the independent standing lock: re-counting `null`
// rows alone would accept arbitrary replacement prose while still reporting
// that all 11 criteria pass.
const CLOSE_FLIP_SHA256 = new Map([
  ["G2.loopback_only_per_node", "5e89cdbc9a6bc85a9dbcc637325eaa03f6ce494451607546ce08dc99732cfa01"],
  ["G3.flip_stall", "363a09dbe6047cee414c1016c2d48fe36a8d4be6bee2d155ef08169bf997e68e"],
  ["G6.relay_rtt", "cc27059f8d22ea4a80b7a72d06969a8316a378b50b69a533703c88004b6e4780"],
]);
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
  const o = {
    selfTest: false,
    transcripts: COMMITTED_TRANSCRIPTS,
    record: COMMITTED_RECORD,
    narrative: COMMITTED_NARRATIVE,
    hosts: ["thor", "odin"],
    allowDirty: false,
  };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    const next = () => {
      if (i + 1 >= argv.length) throw new UsageError(`${a} needs a value`);
      return argv[++i];
    };
    if (a === "--self-test") o.selfTest = true;
    else if (a === "--allow-dirty") o.allowDirty = true;
    else if (a === "--transcripts") o.transcripts = next();
    else if (a === "--record") o.record = next();
    else if (a === "--narrative") o.narrative = next();
    else if (a === "--hosts") o.hosts = next().split(",").filter(Boolean);
    else throw new UsageError(`unknown argument: ${a}`);
  }
  if (o.hosts.length === 0) throw new UsageError("--hosts needs at least one host");
  if (o.allowDirty) {
    const inside = workTreePaths([
      ["--transcripts", o.transcripts],
      ["--record", o.record],
      ["--narrative", o.narrative],
    ]);
    if (inside.length > 0) {
      throw new UsageError(`--allow-dirty requires paths outside every git work tree for ${inside.join(", ")}`);
    }
  }
  return o;
}
class UsageError extends Error {}

function readJson(path) {
  return JSON.parse(readFileSync(path, "utf8"));
}

function readJsonl(path) {
  return readFileSync(path, "utf8")
    .split(/\r?\n/)
    .filter((line) => line.trim() !== "")
    .map((line) => JSON.parse(line));
}

function readOneJsonLine(path) {
  const lines = readJsonl(path);
  assert.equal(lines.length, 1, `${path} must contain exactly one JSONL record`);
  return lines[0];
}

function nearestRank(values) {
  assert(values.length > 0);
  assert(values.every((value) => typeof value === "number" && Number.isFinite(value)), "a series contains a non-finite number");
  const sorted = [...values].sort((a, b) => a - b);
  const rank = (p) => sorted[Math.max(1, Math.ceil(p * sorted.length)) - 1];
  return { p50: rank(0.5), p95: rank(0.95), max: sorted.at(-1), n: sorted.length };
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

function validateScan(scan, text) {
  assert.equal(scan.probe, "ssh-exposure");
  assert.equal(scan.mode, "record");
  assert(Number.isInteger(scan.port) && scan.port >= 1 && scan.port <= 65535, "scan port is in 1..65535");
  assert(Array.isArray(scan.seats) && scan.seats.length >= 1, "scan has at least one seat");
  assert.equal(new Set(scan.seats.map((seat) => seat.name)).size, scan.seats.length, "scan seat names are unique");
  for (const seat of scan.seats) {
    assert(/^[A-Za-z0-9._-]+$/.test(seat.name), "seat names only");
    assert(["linux", "macos", "windows"].includes(seat.os), `${seat.name}: known OS class`);
    assert(EXTERNAL_SCAN_STATES.has(seat.external_v4), `${seat.name}: known external v4 state`);
    assert(EXTERNAL_SCAN_STATES.has(seat.external_v6), `${seat.name}: known external v6 state`);
    if (seat.os === "windows") assert.equal(seat.on_node_class, "n/a-windows", `${seat.name}: Windows carve-out`);
    else assert(ON_NODE_SCAN_CLASSES.has(seat.on_node_class), `${seat.name}: known on-node class`);
  }
  assert.equal(text, expectedScanText(scan), "the class-only scan text matches its JSON");
}

function assertStats(actual, values, label, keys = { p50: "p50", p95: "p95", max: "max", n: "n" }) {
  const expected = nearestRank(values);
  if (keys.n) {
    assert(Number.isInteger(actual[keys.n]), `${label}.${keys.n} is an integer`);
    assert.equal(actual[keys.n], expected.n, `${label}.n`);
  }
  for (const field of ["p50", "p95", "max"]) {
    assert(
      typeof actual[keys[field]] === "number" && Number.isFinite(actual[keys[field]]),
      `${label}.${keys[field]} is a finite number`,
    );
    assert(
      Math.abs(actual[keys[field]] - expected[field]) < 1e-9,
      `${label}.${keys[field]}: ${actual[keys[field]]} != recomputed ${expected[field]}`,
    );
  }
}

function assertG5Signature(row) {
  const expectedUp = row.index + G5_LINE_BASE_BYTES;
  const expectedDown = expectedUp + G5_STUB_BANNER_BYTES;
  assert.equal(row.bytes_up, expectedUp, `boot ${row.boot} row ${row.index} bytes_up`);
  assert.equal(row.bytes_down, expectedDown, `boot ${row.boot} row ${row.index} bytes_down`);
}

function validateG5Transcript(document, host, samples, boots) {
  assert.equal(document.host, host);
  assert.equal(document.leg, "g5-warm-cold-direct");
  assert.equal(document.boots, boots);
  assert.equal(document.samples_per_boot, samples);
  assert.equal(document.samples.length, boots * (samples + 1));
  assert(
    document.samples.every((row) => Object.hasOwn(row, "spawn_to_previous_spawn_ms")),
    `${host}: G5 rows carry the start-to-start gap`,
  );
  for (let boot = 0; boot < boots; boot++) {
    const rows = document.samples.filter((row) => row.boot === boot);
    assert.equal(rows.length, samples + 1, `${host} boot ${boot}: row count`);
    for (let offset = 0; offset < rows.length; offset++) {
      const row = rows[offset];
      assert.equal(row.index, offset + 1, `${host} boot ${boot}: order`);
      assert.equal(row.source, offset < samples ? "client" : "ipc");
      assert.equal(row.dial_kind, offset === 0 ? "cold" : "warm");
      assert.equal(row.path_kind, "direct");
      assertG5Signature(row);
    }
  }
  const client = document.samples.filter((row) => row.source === "client");
  const cold = client.filter((row) => row.index === 1);
  const warm = client.filter((row) => row.index > 1);
  assertStats(document.client_cold, cold.map((r) => r.client_spawn_to_first_byte_ms), `${host}.client_cold`);
  assertStats(document.client_cold_exit, cold.map((r) => r.client_spawn_to_exit_ms), `${host}.client_cold_exit`);
  assertStats(document.client_warm, warm.map((r) => r.client_spawn_to_first_byte_ms), `${host}.client_warm`);
  assertStats(document.client_warm_exit, warm.map((r) => r.client_spawn_to_exit_ms), `${host}.client_warm_exit`);
  const ipc = document.samples.filter((row) => row.source === "ipc");
  for (const field of G5_IPC_SERIES) {
    assertStats(document.ipc[field], ipc.map((row) => row[`ipc_${field}`]), `${host}.ipc.${field}`);
  }
  assert.deepEqual(document.ipc_dial_kinds, { warm: boots });
}

// G4 runs A and B: the ms summaries are nearest-rank over samples_us; every
// re-dial cold; every teardown a reader error; run B's phases stratified.
/** One value across `what` (the samples of a leg, the hosts of a record). */
function sameAcrossValues(values, label, what) {
  assert.equal(new Set(values).size, 1, `${label} is the same across ${what}, got ${JSON.stringify([...new Set(values)])}`);
  return values[0];
}

function validateG4Run(document, host, samples, { wake, tickMs }) {
  assert.equal(document.leg, wake ? "g4-run-a-install-wake" : "g4-run-b-tick-backstop");
  assert.equal(document.n, samples, `${host} ${document.leg}: n`);
  assert.equal(document.wake, wake);
  assert.equal(document.tick_ms, tickMs);
  assert.equal(document.samples_us.length, samples, `${host} ${document.leg}: samples_us length`);
  assert.equal(document.dial_kinds.length, samples, `${host} ${document.leg}: dial_kinds length`);
  assert.equal(document.teardown_observed.length, samples, `${host} ${document.leg}: teardown_observed length`);
  assert(document.dial_kinds.every((k) => k === "cold"), `${host} ${document.leg}: every re-dial cold`);
  assert(document.teardown_observed.every((t) => t === "error"), `${host} ${document.leg}: teardown as a reader error`);
  assertStats(document, document.samples_us.map((us) => us / 1000), `${host} ${document.leg}`, {
    p50: "p50_ms", p95: "p95_ms", max: "max_ms", n: null,
  });
  assert.equal(document.phase_targets_ms.length, samples, `${host} ${document.leg}: phase_targets_ms length`);
  assert.equal(document.phase_offsets_ms.length, samples, `${host} ${document.leg}: phase_offsets_ms length`);
  for (let k = 0; k < samples; k++) {
    assert(finiteNumber(document.samples_us[k], `${host} ${document.leg}: sample ${k + 1}`) >= 0);
    const target = finiteNumber(document.phase_targets_ms[k], `${host} ${document.leg}: phase target ${k + 1}`);
    const offset = finiteNumber(document.phase_offsets_ms[k], `${host} ${document.leg}: phase offset ${k + 1}`);
    const expectedTarget = wake ? 0 : (tickMs * k) / samples;
    assert(Math.abs(target - expectedTarget) < PHASE_TARGET_TOLERANCE_MS, `${host} ${document.leg}: phase target ${k + 1} is stratified`);
    assert(offset >= 0 && offset < tickMs, `${host} ${document.leg}: phase offset ${k + 1} is within the tick`);
    if (wake) assert.equal(offset, 0, `${host} ${document.leg}: no phase placement`);
  }
}

// The delivery leg: the summary recomputes from the rows; the causal facts;
// the anchor disclosure (F1 R1) present and its maximum recomputed.
function validateG4Delivery(document, host, samples) {
  assert.equal(document.host, host);
  assert.equal(document.leg, "g4-delivery-real-pair");
  assert.equal(document.n, samples);
  assert.equal(document.samples.length, samples);
  assert.equal(document.dialed_rows.length, samples);
  assert.equal(document.served_clean.length, samples);
  const pollMs = finiteNumber(document.snapshot_poll_secs, `${host}: snapshot poll`) * 1000;
  assert(pollMs > 0);
  assert(finiteNumber(document.anchor_poll_ms, `${host}: anchor poll`) > 0);
  for (let offset = 0; offset < samples; offset++) {
    const row = document.samples[offset];
    const k = offset + 1;
    assert.equal(row.index, k, `${host}: delivery row order`);
    assert.equal(row.grant_seq, 2 * k - 1, `${host}: delivery grant sequence`);
    assert.equal(row.revoke_seq, 2 * k, `${host}: delivery revoke sequence`);
    const target = finiteNumber(row.phase_target_ms, `${host}: delivery phase target ${k}`);
    const phase = finiteNumber(row.phase_offset_ms, `${host}: delivery phase offset ${k}`);
    assert(Math.abs(target - (pollMs * offset) / samples) < PHASE_TARGET_TOLERANCE_MS, `${host}: delivery phase target ${k} is stratified`);
    assert(phase >= 0 && phase < pollMs, `${host}: delivery phase offset ${k} is within the poll`);
    assert(finiteNumber(row.delivery_to_client_exit_ms, `${host}: delivery latency ${k}`) >= 0);
    assert(finiteNumber(row.anchor_uncertainty_ms, `${host}: delivery anchor uncertainty ${k}`) >= 0);
    assert(typeof row.client_stderr === "string" && !/[\r\n]/.test(row.client_stderr), `${host}: delivery row ${k} has exactly one stderr line`);
  }
  assertStats(document.delivery_to_client_exit, document.samples.map((s) => s.delivery_to_client_exit_ms), `${host}.delivery`);
  assert(document.samples.every((s) => s.client_exit_code === 255), `${host}: every held client exited 255`);
  assert(document.samples.every((s) => /relay closed:/.test(s.client_stderr)), `${host}: stderr names the relay close`);
  const stderrLine = sameAcrossValues(document.samples.map((s) => s.client_stderr), `${host}: the stderr line`, "samples");
  assert(document.samples.every((s) => typeof s.anchor_uncertainty_ms === "number" && s.anchor_uncertainty_ms >= 0), `${host}: every delivery row discloses its anchor uncertainty`);
  const anchorMax = Math.max(...document.samples.map((s) => s.anchor_uncertainty_ms));
  assert(Math.abs(anchorMax - document.anchor_uncertainty_max_ms) < 1e-9, `${host}: anchor_uncertainty_max_ms recomputes`);
  assert(anchorMax < pollMs, `${host}: the anchor is finer than the poll`);
  assert(document.dialed_rows.every((r) => r.dial_kind === "cold" && r.clean === false && r.path_kind === "direct"));
  assert(document.served_clean.every((clean) => typeof clean === "boolean"), `${host}: served clean flags are observations`);
  assert.deepEqual(document.installed_seqs, Array.from({ length: 2 * samples }, (_, i) => i + 1));
  return stderrLine;
}

// G6: the aggregate's RTT statistics recompute from the retained raw rows;
// the byte model's marginal coefficient recomputes from control and sample.
function validateG6(document, rawRows, phaseRows, host) {
  assert.equal(document.host, host);
  assert.equal(document.leg, "g6-local-direct");
  assert.equal(document.raw_samples_file, "g6-rtt-samples.jsonl");
  assert.equal(document.raw_phases_file, "g6-rtt-phases.jsonl");
  assert(Number.isInteger(document.keystrokes) && document.keystrokes > 0, `${host}: positive keystroke count`);
  assert(finiteNumber(document.interval_ms, `${host}: interval`) > 0);
  assert.equal(document.echoes_lost, 0);
  assert.equal(document.echoed, document.keystrokes);
  assert.equal(document.path_kind, "direct");
  assert.equal(document.dial_kind, "warm", `${host}: the sampled session rides the control's connection`);
  assert.equal(document.control_dial_kind, "cold", `${host}: the control session establishes the connection`);
  assert.equal(rawRows.length, document.keystrokes, `${host}: one raw row per keystroke`);
  for (let i = 0; i < rawRows.length; i++) {
    const row = rawRows[i];
    assert.equal(row.i, i, `${host}: raw RTT row order`);
    assert(finiteNumber(row.unix_ms, `${host}: raw RTT row ${i} unix_ms`) > 0);
    assert(finiteNumber(row.mono_ms, `${host}: raw RTT row ${i} mono_ms`) >= 0);
    assert(finiteNumber(row.rtt_ms, `${host}: raw RTT row ${i} rtt_ms`) >= 0);
    if (i > 0) assert(row.mono_ms >= rawRows[i - 1].mono_ms, `${host}: raw RTT rows are monotonic`);
  }
  const rtts = rawRows.map((r) => r.rtt_ms);
  assert.equal(rtts.length, document.echoed);
  assertStats(document.direct, rtts, `${host}.g6.direct`, { p50: "median_ms", p95: "p95_ms", max: "max_ms", n: "n" });
  assert.deepEqual(phaseRows.map((r) => r.mark), ["start", "end"], `${host}: the local twin has no flip`);
  for (const [index, row] of phaseRows.entries()) {
    assert(finiteNumber(row.unix, `${host}: phase ${index} unix`) > 0);
    assert(finiteNumber(row.mono_ms, `${host}: phase ${index} mono_ms`) >= 0);
  }
  assert(phaseRows[0].mono_ms <= rawRows[0].mono_ms && rawRows.at(-1).mono_ms <= phaseRows[1].mono_ms, `${host}: raw RTT rows fall inside the phase marks`);
  for (const dir of ["up", "down"]) {
    const control = document[`zero_input_control_bytes_${dir}`];
    const sampled = document[`sampled_session_bytes_${dir}`];
    assert(Number.isInteger(control) && Number.isInteger(sampled) && control < sampled, `${host}: control ${dir} < sampled`);
    assert(
      Math.abs((sampled - control) / document.keystrokes - document[`marginal_bytes_per_keystroke_${dir}`]) < 1e-6,
      `${host}: marginal ${dir} recomputes`,
    );
    assert.equal(document[`served_sampled_bytes_${dir}`], sampled, `${host}: served pairs the sampled session ${dir}`);
  }
}

function validateRecord(record) {
  assert.equal(record.hypothesis, "M2.3");
  assert.equal(record.verdict, "PASS");
  assert(Array.isArray(record.criteria));
  const ids = record.criteria.map((criterion) => criterion.id);
  assert.equal(new Set(ids).size, ids.length, "criterion ids must be unique");
  assert.equal(ids.length, CRITERIA, "M2.3 criterion count");
  assert.deepEqual(ids, CRITERIA_IDS, "M2.3 criterion roster and order");
  for (const criterion of record.criteria) {
    assert.deepEqual(
      Object.keys(criterion),
      ["id", "expected", "actual", "pass", "status"],
      `${criterion.id}: exact closed-row schema`,
    );
    const expectedHash = CLOSE_FLIP_SHA256.get(criterion.id);
    if (expectedHash != null) {
      const actualHash = createHash("sha256").update(JSON.stringify(criterion)).digest("hex");
      assert.equal(
        actualHash,
        expectedHash,
        `${criterion.id}: the literal 2.4 close flip changed; update the independent lock only after reviewing that one row`,
      );
    }
  }
  const evaluated = record.criteria.filter((criterion) => criterion.status === "evaluated");
  assert(evaluated.every((criterion) => criterion.pass === true));
  const deferred = record.criteria.filter((criterion) => criterion.pass == null);
  assert.equal(deferred.length, DEFERRED);
  // Vacuous at DEFERRED = 0 — kept so a row that regresses to `pass: null`
  // is still held to the deferred shape.
  assert(deferred.every((criterion) => criterion.status.startsWith("deferred") && criterion.gate === "2.4"));
  // The two halves cover the whole record: a status like "evaluated (2.4)"
  // would fall out of BOTH filters and be counted by neither.
  assert.equal(evaluated.length + deferred.length, CRITERIA, "every criterion is either evaluated or deferred");
  // A flipped row sheds its `gate` key; none is left to point at a milestone.
  assert(record.criteria.every((criterion) => !Object.hasOwn(criterion, "gate")), "no criterion carries a gate key after the 2.4 flips");
  return record;
}

function validateTreeIdentity(sidecar, label, allowDirty) {
  assert(typeof sidecar.head === "string" && /^[0-9a-f]{40}$/.test(sidecar.head), `${label}.head is a full sha`);
  assert(
    typeof sidecar.tree_clean === "boolean" || sidecar.tree_clean === "unknown",
    `${label}.tree_clean`,
  );
  assert(
    Array.isArray(sidecar.dirty) && sidecar.dirty.every((path) => typeof path === "string"),
    `${label}.dirty`,
  );
  if (typeof sidecar.tree_clean === "boolean") {
    assert.equal(sidecar.tree_clean, sidecar.dirty.length === 0, `${label}: tree_clean contradicts dirty paths`);
  }
  if (!allowDirty) {
    // This record's standard: the numbers were collected on a committed tree.
    assert.equal(sidecar.tree_clean, true, `${label}: the collection tree must be clean`);
  }
}

function validateSidecar(sidecar, host, dir, allowDirty) {
  assert.equal(sidecar.host, host);
  assert.equal(sidecar.leg, "run");
  assert.equal(sidecar.knobs.PROXENOS_BASELINE_SAMPLES, 30);
  assert.equal(sidecar.knobs.PROXENOS_BASELINE_BOOTS, 5);
  assert.equal(sidecar.knobs.PROXENOS_LIVE_SSH_TESTS, "1");
  validateTreeIdentity(sidecar, host, allowDirty);
  assert.deepEqual(sidecar.evidence_files, EVIDENCE_FILES, `${host}: evidence_files is the runner's list`);
  for (const name of [...EVIDENCE_FILES, "baselines-nextest.txt", "probe-self-test.txt", "scan-self-test.txt"]) {
    const path = join(dir, `M2.3-${host}-${name}`);
    assert(statSync(path).size > 0, `${host}: ${name} present and non-empty`);
  }
  for (const field of ["rustc", "cargo_nextest", "ssh", "js_runtime", "kernel"]) {
    assert(typeof sidecar[field] === "string" && sidecar[field].trim() !== "" && !/[\r\n]/.test(sidecar[field]), `${host}.${field} is one non-empty line`);
  }
  assert(!/skip:/.test(readFileSync(join(dir, `M2.3-${host}-baselines-nextest.txt`), "utf8")), `${host}: no leg self-skipped`);
}

function runRepositoryValidation(o) {
  const record = validateRecord(readOneJsonLine(o.record));
  const scanJsonPath = join(o.transcripts, "M2.3-g2-scan-before.json");
  const scanTextPath = join(o.transcripts, "M2.3-g2-scan-before.txt");
  assert(statSync(scanJsonPath).size > 0 && statSync(scanTextPath).size > 0, "fleet scan artifacts are present and non-empty");
  validateScan(readJson(scanJsonPath), readFileSync(scanTextPath, "utf8"));
  const heads = [];
  const stderrLines = [];
  for (const host of o.hosts) {
    const dir = o.transcripts;
    const sidecar = readJson(join(dir, `M2.3-${host}-run.json`));
    validateSidecar(sidecar, host, dir, o.allowDirty);
    heads.push(sidecar.head);
    const samples = sidecar.knobs.PROXENOS_BASELINE_SAMPLES;
    const boots = sidecar.knobs.PROXENOS_BASELINE_BOOTS;
    validateG5Transcript(readJson(join(dir, `M2.3-${host}-g5.json`)), host, samples, boots);
    validateG4Run(readJson(join(dir, `M2.3-${host}-g4-run-a-install-wake.json`)), host, samples, { wake: true, tickMs: 3_600_000 });
    validateG4Run(readJson(join(dir, `M2.3-${host}-g4-run-b-tick-backstop.json`)), host, samples, { wake: false, tickMs: 500 });
    stderrLines.push(validateG4Delivery(readJson(join(dir, `M2.3-${host}-g4-delivery.json`)), host, samples));
    validateG6(
      readJson(join(dir, `M2.3-${host}-g6-local.json`)),
      readJsonl(join(dir, `M2.3-${host}-g6-rtt-samples.jsonl`)),
      readJsonl(join(dir, `M2.3-${host}-g6-rtt-phases.jsonl`)),
      host,
    );
  }
  assert.equal(new Set(heads).size, 1, "every host collected on the same HEAD");
  // The record prints ONE stderr line for every host (assemble-m23-record.mjs).
  sameAcrossValues(stderrLines, "the client stderr line", "hosts");
  assert(record.pin.includes(heads[0]), "the record's pin names the collection HEAD");
  const narrative = readFileSync(o.narrative, "utf8");
  assert(narrative.includes("assemble-m23-record.mjs"), "the narrative names the assembler (assembly provenance)");
  process.stdout.write(
    `M2.3 evidence validation: record (${CRITERIA} criteria, ${DEFERRED} deferred), ${o.hosts.length} sidecars on ${heads[0].slice(0, 7)}, and every leg transcript recomputed OK\n`,
  );
}

function runSelfTest() {
  let checks = 0;
  const skipped = [];
  assert.throws(() => parseArgs(["--hosts", ""]), UsageError);
  checks++;
  const closedRecord = readOneJsonLine(COMMITTED_RECORD);
  validateRecord(closedRecord);
  const changedFlip = structuredClone(closedRecord);
  changedFlip.criteria.find((criterion) => criterion.id === "G3.flip_stall").actual = "replacement prose";
  assert.throws(() => validateRecord(changedFlip), /literal 2\.4 close flip changed/);
  checks++;
  const changedRoster = structuredClone(closedRecord);
  changedRoster.criteria.reverse();
  assert.throws(() => validateRecord(changedRoster), /criterion roster and order/);
  checks++;
  assert.throws(() => parseArgs(["--allow-dirty"]), /outside every git work tree for --transcripts, --record, --narrative/);
  checks++;
  const devRoot = join(tmpdir(), "gortyn-dev-evidence");
  parseArgs([
    "--allow-dirty",
    "--transcripts", join(devRoot, "transcripts"),
    "--record", join(devRoot, "record.jsonl"),
    "--narrative", join(devRoot, "narrative.md"),
  ]);
  checks++;
  // The boundary is ANY work tree, after symlinks resolve — the two bypasses
  // of the string-prefix guard (a case-flipped root on a case-insensitive
  // filesystem; the main checkout beside a linked worktree) are exercised
  // where the host can, and reported as skipped where it cannot.
  const repoRoot = deepestExistingDirectory(REPO);
  assert(insideWorkTree(join(REPO, "docs", "prds")), "the checkout is inside its own work tree");
  checks++;
  const scratch = mkdtempSync(join(tmpdir(), "gortyn-boundary-"));
  try {
    symlinkSync(repoRoot, join(scratch, "repo-link"));
    assert(insideWorkTree(join(scratch, "repo-link", "docs", "prds")), "a symlink into the checkout is inside");
    assert(
      insideWorkTree(join(scratch, "repo-link", "no", "such", "dir", "record.jsonl")),
      "a missing path under a symlink into the checkout is inside",
    );
    assert(!insideWorkTree(scratch), "a scratch directory is outside");
    assert(!insideWorkTree(join(scratch, "no", "such", "dir", "record.jsonl")), "a missing path under scratch is outside");
  } finally {
    rmSync(scratch, { recursive: true, force: true });
  }
  checks++;
  const commonDir = spawnSync("git", ["-C", repoRoot, "rev-parse", "--git-common-dir"], { encoding: "utf8" });
  const mainCheckout = commonDir.status === 0 ? deepestExistingDirectory(dirname(resolve(repoRoot, commonDir.stdout.trim()))) : null;
  if (mainCheckout != null && mainCheckout !== repoRoot) {
    assert(insideWorkTree(join(mainCheckout, "docs", "prds")), "the main checkout beside a linked worktree is inside");
    checks++;
  } else {
    skipped.push("the main-checkout case (this checkout is not a linked worktree)");
  }
  const segments = repoRoot.split(sep);
  const first = segments.findIndex((segment) => segment.length > 0);
  const flippedRoot =
    first < 0
      ? null
      : segments
          .map((segment, i) => (i === first ? (segment === segment.toUpperCase() ? segment.toLowerCase() : segment.toUpperCase()) : segment))
          .join(sep);
  if (flippedRoot != null && flippedRoot !== repoRoot && existsSync(flippedRoot)) {
    assert(insideWorkTree(join(flippedRoot, "docs", "prds")), "a case-flipped root on a case-insensitive filesystem is inside");
    checks++;
  } else {
    skipped.push("the case-flipped-root case (a case-sensitive filesystem)");
  }
  assertG5Signature({ boot: 0, index: 1, bytes_up: 6, bytes_down: 20 });
  assertG5Signature({ boot: 0, index: 2, bytes_up: 7, bytes_down: 21 });
  checks++;
  assert.throws(() => assertG5Signature({ boot: 0, index: 1, bytes_up: 6, bytes_down: 6 }));
  checks++;
  const g5 = {
    host: "h", leg: "g5-warm-cold-direct", boots: 1, samples_per_boot: 2,
    samples: [
      { boot: 0, index: 1, source: "client", dial_kind: "cold", path_kind: "direct", bytes_up: 6, bytes_down: 20, spawn_to_previous_spawn_ms: null, client_spawn_to_first_byte_ms: 10, client_spawn_to_exit_ms: 11 },
      { boot: 0, index: 2, source: "client", dial_kind: "warm", path_kind: "direct", bytes_up: 7, bytes_down: 21, spawn_to_previous_spawn_ms: 11, client_spawn_to_first_byte_ms: 5, client_spawn_to_exit_ms: 6 },
      { boot: 0, index: 3, source: "ipc", dial_kind: "warm", path_kind: "direct", bytes_up: 8, bytes_down: 22, spawn_to_previous_spawn_ms: 7, ipc_dial_us: 100, ipc_mint_us: 200, ipc_first_output_us: 300, ipc_echo_us: 400, ipc_session_us: 500, ipc_total_us: 600 },
    ],
    client_cold: { p50: 10, p95: 10, max: 10, n: 1 },
    client_cold_exit: { p50: 11, p95: 11, max: 11, n: 1 },
    client_warm: { p50: 5, p95: 5, max: 5, n: 1 },
    client_warm_exit: { p50: 6, p95: 6, max: 6, n: 1 },
    ipc: Object.fromEntries(G5_IPC_SERIES.map((field, index) => [field, { p50: (index + 1) * 100, p95: (index + 1) * 100, max: (index + 1) * 100, n: 1 }])),
    ipc_dial_kinds: { warm: 1 },
  };
  validateG5Transcript(g5, "h", 2, 1);
  checks++;
  const badIpc = structuredClone(g5);
  badIpc.ipc.dial_us.p95 = 101;
  assert.throws(() => validateG5Transcript(badIpc, "h", 2, 1), /ipc\.dial_us\.p95/);
  checks++;
  validateTreeIdentity({ head: "a".repeat(40), tree_clean: true, dirty: [] }, "clean", false);
  checks++;
  validateTreeIdentity({ head: "a".repeat(40), tree_clean: false, dirty: ["changed"] }, "dirty", true);
  checks++;
  assert.throws(() => validateTreeIdentity({ head: "a".repeat(40), tree_clean: false, dirty: ["changed"] }, "dirty", false), /must be clean/);
  checks++;
  assert.throws(() => validateTreeIdentity({ head: "a".repeat(40), tree_clean: true, dirty: ["changed"] }, "bad", false), /contradicts/);
  checks++;
  assert.throws(() => validateTreeIdentity({ head: "short", tree_clean: true, dirty: [] }, "bad", false), /full sha/);
  checks++;
  const stats = nearestRank([5, 1, 3, 2, 4]);
  assert.deepEqual(stats, { p50: 3, p95: 5, max: 5, n: 5 });
  checks++;
  const scan = {
    probe: "ssh-exposure", port: 22, mode: "record",
    seats: [
      { name: "seat-l", os: "linux", external_v4: "closed", external_v6: "absent", on_node_class: "loopback" },
      { name: "seat-w", os: "windows", external_v4: "open", external_v6: "absent", on_node_class: "n/a-windows" },
    ],
  };
  validateScan(scan, expectedScanText(scan));
  checks++;
  const badScan = structuredClone(scan);
  badScan.seats[0].external_v4 = "192.0.2.1";
  assert.throws(() => validateScan(badScan, expectedScanText(badScan)), /known external v4 state/);
  checks++;
  // The text/JSON join: a table edited on its own (a class relabelled) no
  // longer renders from the JSON.
  const relabelled = structuredClone(scan);
  relabelled.seats[0].on_node_class = "wildcard";
  assert.throws(() => validateScan(scan, expectedScanText(relabelled)), /scan text matches its JSON/);
  checks++;
  const g4 = {
    leg: "g4-run-b-tick-backstop", n: 2, wake: false, tick_ms: 500,
    samples_us: [500_000, 250_000], p50_ms: 250, p95_ms: 500, max_ms: 500,
    dial_kinds: ["cold", "cold"], teardown_observed: ["error", "error"],
    phase_targets_ms: [0, 250], phase_offsets_ms: [1, 251],
  };
  validateG4Run(g4, "h", 2, { wake: false, tickMs: 500 });
  checks++;
  assert.throws(() => validateG4Run({ ...g4, dial_kinds: [] }, "h", 2, { wake: false, tickMs: 500 }), /dial_kinds length/);
  checks++;
  assert.throws(() => validateG4Run({ ...g4, phase_targets_ms: [0, 251] }, "h", 2, { wake: false, tickMs: 500 }), /is stratified/);
  checks++;
  // Run A (the wake): no phase placement — targets AND observed offsets are 0.
  const g4a = {
    ...g4, leg: "g4-run-a-install-wake", wake: true, tick_ms: 3_600_000,
    samples_us: [800, 900], p50_ms: 0.8, p95_ms: 0.9, max_ms: 0.9,
    phase_targets_ms: [0, 0], phase_offsets_ms: [0, 0],
  };
  validateG4Run(g4a, "h", 2, { wake: true, tickMs: 3_600_000 });
  checks++;
  assert.throws(() => validateG4Run({ ...g4a, phase_offsets_ms: [0, 5] }, "h", 2, { wake: true, tickMs: 3_600_000 }), /no phase placement/);
  checks++;
  const g6 = {
    host: "h", leg: "g6-local-direct", echoes_lost: 0, echoed: 2, keystrokes: 2, path_kind: "direct", dial_kind: "warm", control_dial_kind: "cold",
    interval_ms: 100, raw_samples_file: "g6-rtt-samples.jsonl", raw_phases_file: "g6-rtt-phases.jsonl",
    direct: { median_ms: 1, p95_ms: 2, max_ms: 2, n: 2 },
    zero_input_control_bytes_up: 100, sampled_session_bytes_up: 200, marginal_bytes_per_keystroke_up: 50, served_sampled_bytes_up: 200,
    zero_input_control_bytes_down: 100, sampled_session_bytes_down: 300, marginal_bytes_per_keystroke_down: 100, served_sampled_bytes_down: 300,
  };
  const raw = [
    { i: 0, unix_ms: 1_000, mono_ms: 10, rtt_ms: 1 },
    { i: 1, unix_ms: 1_100, mono_ms: 20, rtt_ms: 2 },
  ];
  const phases = [
    { mark: "start", unix: 1, mono_ms: 0 },
    { mark: "end", unix: 2, mono_ms: 30 },
  ];
  validateG6(g6, raw, phases, "h");
  checks++;
  assert.throws(() => validateG6({ ...g6, marginal_bytes_per_keystroke_up: 62.5 }, raw, phases, "h"), /marginal up recomputes/);
  checks++;
  assert.throws(() => validateG6({ ...g6, control_dial_kind: "warm" }, raw, phases, "h"), /control session establishes/);
  checks++;
  assert.throws(() => validateG6(g6, [raw[0]], phases, "h"), /one raw row per keystroke/);
  checks++;
  assert.throws(() => validateG6(g6, [raw[0], { ...raw[1], i: 0 }], phases, "h"), /raw RTT row order/);
  checks++;
  // A row past the end mark (the probe stamps `end` only once its child can
  // deliver no more echoes, so this is a corrupted file, not a late echo).
  assert.throws(() => validateG6(g6, raw, [phases[0], { ...phases[1], mono_ms: 15 }], "h"), /inside the phase marks/);
  checks++;
  const delivery = {
    host: "h", leg: "g4-delivery-real-pair", n: 1, snapshot_poll_secs: 1, anchor_poll_ms: 10, anchor_uncertainty_max_ms: 12,
    samples: [{ index: 1, grant_seq: 1, revoke_seq: 2, phase_target_ms: 0, phase_offset_ms: 1, delivery_to_client_exit_ms: 400, client_exit_code: 255, client_stderr: "proxenos-ssh: relay closed: error", anchor_uncertainty_ms: 12 }],
    delivery_to_client_exit: { p50: 400, p95: 400, max: 400, n: 1 },
    dialed_rows: [{ dial_kind: "cold", clean: false, path_kind: "direct" }], served_clean: [false], installed_seqs: [1, 2],
  };
  validateG4Delivery(delivery, "h", 1);
  checks++;
  assert.throws(() => validateG4Delivery({ ...delivery, samples: [{ ...delivery.samples[0], anchor_uncertainty_ms: undefined }] }, "h", 1), /anchor uncertainty/);
  checks++;
  assert.throws(() => validateG4Delivery({ ...delivery, samples: [{ ...delivery.samples[0], client_stderr: "proxenos-ssh: relay closed: error\nextra" }] }, "h", 1), /exactly one stderr line/);
  checks++;
  assert.throws(() => validateG4Delivery({ ...delivery, samples: [{ ...delivery.samples[0], revoke_seq: 4 }] }, "h", 1), /revoke sequence/);
  checks++;
  assert.throws(
    () => validateG4Delivery({ ...delivery, anchor_uncertainty_max_ms: 1200, samples: [{ ...delivery.samples[0], anchor_uncertainty_ms: 1200 }] }, "h", 1),
    /finer than the poll/,
  );
  checks++;
  assert.throws(() => sameAcrossValues(["relay closed: error", "relay closed: something else"], "the client stderr line", "hosts"), /same across hosts/);
  checks++;
  const skips = skipped.length ? ` (${skipped.length} skipped: ${skipped.join("; ")})` : "";
  process.stdout.write(`validate-m23-evidence self-test: ${checks} checks${skips}, OK\n`);
}

let options;
try {
  options = parseArgs(process.argv.slice(2));
} catch (error) {
  process.stderr.write(`validate-m23-evidence: ${error.message}\nusage: validate-m23-evidence.mjs [--self-test] [--transcripts DIR] [--record FILE] [--narrative FILE] [--hosts a,b] [--allow-dirty]\n`);
  process.exit(2);
}
try {
  if (options.selfTest) runSelfTest();
  else runRepositoryValidation(options);
} catch (error) {
  process.stderr.write(`validate-m23-evidence: ${error.message}\n`);
  process.exitCode = 1;
}
