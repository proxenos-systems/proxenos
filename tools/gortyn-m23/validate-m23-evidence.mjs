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
// `--allow-dirty` requires every evidence path to live outside the repository;
// it can never weaken checks over the committed evidence.
//
// Exit 0 on success, 1 on a failed check, 2 on a usage error. Nothing in CI
// or the gate runs this; it is the re-assembly step's check, and the 2.4
// flips (one criterion each) re-run it after editing the deferred count.
// Zero-dependency; node >= 18 (`Array.prototype.at`), the rtt-probe floor.

import assert from "node:assert/strict";
import { readFileSync, realpathSync, statSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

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
const DEFERRED = 3;
const G5_IPC_SERIES = ["dial_us", "mint_us", "first_output_us", "echo_us", "session_us", "total_us"];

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
    const repositoryInputs = [
      ["--transcripts", o.transcripts],
      ["--record", o.record],
      ["--narrative", o.narrative],
    ].filter(([, actual]) => insideRepository(actual));
    if (repositoryInputs.length > 0) {
      throw new UsageError(
        `--allow-dirty requires non-repository paths for ${repositoryInputs.map(([flag]) => flag).join(", ")}`,
      );
    }
  }
  return o;
}
class UsageError extends Error {}

function canonicalPath(path) {
  const absolute = resolve(path);
  try {
    return realpathSync(absolute);
  } catch {
    try {
      return join(realpathSync(dirname(absolute)), basename(absolute));
    } catch {
      return absolute;
    }
  }
}

function insideRepository(path) {
  const candidate = canonicalPath(path);
  const repository = realpathSync(REPO);
  return candidate === repository || candidate.startsWith(repository + sep);
}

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
  const sorted = [...values].sort((a, b) => a - b);
  const rank = (p) => sorted[Math.max(1, Math.ceil(p * sorted.length)) - 1];
  return { p50: rank(0.5), p95: rank(0.95), max: sorted.at(-1), n: sorted.length };
}

function assertStats(actual, values, label, keys = { p50: "p50", p95: "p95", max: "max", n: "n" }) {
  const expected = nearestRank(values);
  if (keys.n) assert.equal(actual[keys.n], expected.n, `${label}.n`);
  for (const field of ["p50", "p95", "max"]) {
    assert(
      Math.abs(actual[keys[field]] - expected[field]) < 1e-9,
      `${label}.${keys[field]}: ${actual[keys[field]]} != recomputed ${expected[field]}`,
    );
  }
}

// G5: line k of a boot is 5 + k bytes up; the stand-in's 14-byte banner rides
// down ahead of the echo.
function assertG5Signature(row) {
  const expectedUp = row.index + 5;
  const expectedDown = expectedUp + 14;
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
function validateG4Run(document, host, samples, { wake, tickMs }) {
  assert.equal(document.n, samples, `${host} ${document.leg}: n`);
  assert.equal(document.wake, wake);
  assert.equal(document.tick_ms, tickMs);
  assert.equal(document.samples_us.length, samples);
  assert(document.dial_kinds.every((k) => k === "cold"), `${host} ${document.leg}: every re-dial cold`);
  assert(document.teardown_observed.every((t) => t === "error"), `${host} ${document.leg}: teardown as a reader error`);
  assertStats(document, document.samples_us.map((us) => us / 1000), `${host} ${document.leg}`, {
    p50: "p50_ms", p95: "p95_ms", max: "max_ms", n: null,
  });
  assert.equal(document.phase_targets_ms.length, samples);
  assert.equal(document.phase_offsets_ms.length, samples);
  if (!wake) {
    for (let k = 0; k < samples; k++) {
      assert(Math.abs(document.phase_targets_ms[k] - (tickMs * k) / samples) < 1e-6, `${host} run B: phase target ${k}`);
    }
  }
}

// The delivery leg: the summary recomputes from the rows; the causal facts;
// the anchor disclosure (F1 R1) present and its maximum recomputed.
function validateG4Delivery(document, host, samples) {
  assert.equal(document.host, host);
  assert.equal(document.leg, "g4-delivery-real-pair");
  assert.equal(document.n, samples);
  assert.equal(document.samples.length, samples);
  assertStats(document.delivery_to_client_exit, document.samples.map((s) => s.delivery_to_client_exit_ms), `${host}.delivery`);
  assert(document.samples.every((s) => s.client_exit_code === 255), `${host}: every held client exited 255`);
  assert(document.samples.every((s) => /relay closed:/.test(s.client_stderr)), `${host}: the one stderr line`);
  assert(document.samples.every((s) => typeof s.anchor_uncertainty_ms === "number" && s.anchor_uncertainty_ms >= 0), `${host}: every delivery row discloses its anchor uncertainty`);
  assert.equal(typeof document.anchor_poll_ms, "number");
  const anchorMax = Math.max(...document.samples.map((s) => s.anchor_uncertainty_ms));
  assert(Math.abs(anchorMax - document.anchor_uncertainty_max_ms) < 1e-9, `${host}: anchor_uncertainty_max_ms recomputes`);
  assert(anchorMax < document.snapshot_poll_secs * 1000, `${host}: the anchor is finer than the poll`);
  assert(document.dialed_rows.every((r) => r.dial_kind === "cold" && r.clean === false && r.path_kind === "direct"));
  assert.deepEqual(document.installed_seqs, Array.from({ length: 2 * samples }, (_, i) => i + 1));
}

// G6: the aggregate's RTT statistics recompute from the retained raw rows;
// the byte model's marginal coefficient recomputes from control and sample.
function validateG6(document, rawRows, phaseRows, host) {
  assert.equal(document.host, host);
  assert.equal(document.leg, "g6-local-direct");
  assert.equal(document.echoes_lost, 0);
  assert.equal(document.echoed, document.keystrokes);
  assert.equal(document.path_kind, "direct");
  assert.equal(document.dial_kind, "warm", `${host}: the sampled session rides the control's connection`);
  assert.equal(rawRows.length, document.keystrokes, `${host}: one raw row per keystroke`);
  const rtts = rawRows.map((r) => r.rtt_ms).filter((v) => typeof v === "number");
  assert.equal(rtts.length, document.echoed);
  assertStats(document.direct, rtts, `${host}.g6.direct`, { p50: "median_ms", p95: "p95_ms", max: "max_ms", n: "n" });
  assert.deepEqual(phaseRows.map((r) => r.mark), ["start", "end"], `${host}: the local twin has no flip`);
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
  const evaluated = record.criteria.filter((criterion) => criterion.status === "evaluated");
  assert(evaluated.every((criterion) => criterion.pass === true));
  const deferred = record.criteria.filter((criterion) => criterion.pass == null);
  assert.equal(deferred.length, DEFERRED);
  assert(deferred.every((criterion) => criterion.status.startsWith("deferred") && criterion.gate === "2.4"));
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
  const heads = [];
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
    validateG4Delivery(readJson(join(dir, `M2.3-${host}-g4-delivery.json`)), host, samples);
    validateG6(
      readJson(join(dir, `M2.3-${host}-g6-local.json`)),
      readJsonl(join(dir, `M2.3-${host}-g6-rtt-samples.jsonl`)),
      readJsonl(join(dir, `M2.3-${host}-g6-rtt-phases.jsonl`)),
      host,
    );
  }
  assert.equal(new Set(heads).size, 1, "every host collected on the same HEAD");
  assert(record.pin.includes(heads[0]), "the record's pin names the collection HEAD");
  const narrative = readFileSync(o.narrative, "utf8");
  assert(narrative.includes("assemble-m23-record.mjs"), "the narrative names the assembler (assembly provenance)");
  process.stdout.write(
    `M2.3 evidence validation: record (${CRITERIA} criteria, ${DEFERRED} deferred), ${o.hosts.length} sidecars on ${heads[0].slice(0, 7)}, and every leg transcript recomputed OK\n`,
  );
}

function runSelfTest() {
  let checks = 0;
  assert.throws(() => parseArgs(["--hosts", ""]), UsageError);
  checks++;
  assert.throws(() => parseArgs(["--allow-dirty"]), /non-repository paths/);
  checks++;
  const devRoot = join(tmpdir(), "gortyn-dev-evidence");
  parseArgs([
    "--allow-dirty",
    "--transcripts", join(devRoot, "transcripts"),
    "--record", join(devRoot, "record.jsonl"),
    "--narrative", join(devRoot, "narrative.md"),
  ]);
  checks++;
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
  const g6 = {
    host: "h", leg: "g6-local-direct", echoes_lost: 0, echoed: 2, keystrokes: 2, path_kind: "direct", dial_kind: "warm",
    direct: { median_ms: 1, p95_ms: 2, max_ms: 2, n: 2 },
    zero_input_control_bytes_up: 100, sampled_session_bytes_up: 200, marginal_bytes_per_keystroke_up: 50, served_sampled_bytes_up: 200,
    zero_input_control_bytes_down: 100, sampled_session_bytes_down: 300, marginal_bytes_per_keystroke_down: 100, served_sampled_bytes_down: 300,
  };
  const raw = [{ rtt_ms: 1 }, { rtt_ms: 2 }];
  const phases = [{ mark: "start" }, { mark: "end" }];
  validateG6(g6, raw, phases, "h");
  checks++;
  assert.throws(() => validateG6({ ...g6, marginal_bytes_per_keystroke_up: 62.5 }, raw, phases, "h"), /marginal up recomputes/);
  checks++;
  assert.throws(() => validateG6(g6, [{ rtt_ms: 1 }], phases, "h"), /one raw row per keystroke/);
  checks++;
  const delivery = {
    host: "h", leg: "g4-delivery-real-pair", n: 1, snapshot_poll_secs: 1, anchor_poll_ms: 10, anchor_uncertainty_max_ms: 12,
    samples: [{ delivery_to_client_exit_ms: 400, client_exit_code: 255, client_stderr: "proxenos-ssh: relay closed: error", anchor_uncertainty_ms: 12 }],
    delivery_to_client_exit: { p50: 400, p95: 400, max: 400, n: 1 },
    dialed_rows: [{ dial_kind: "cold", clean: false, path_kind: "direct" }], installed_seqs: [1, 2],
  };
  validateG4Delivery(delivery, "h", 1);
  checks++;
  assert.throws(() => validateG4Delivery({ ...delivery, samples: [{ ...delivery.samples[0], anchor_uncertainty_ms: undefined }] }, "h", 1), /anchor uncertainty/);
  checks++;
  process.stdout.write(`validate-m23-evidence self-test: ${checks} checks, OK\n`);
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
