#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Mechanical checks for the hand-assembled M2.3 record. This does not bless
// latency targets; it proves that structured collection artifacts support the
// record shape and makes the two frozen G5 errata explicit and non-silent.

import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const HERE = dirname(fileURLToPath(import.meta.url));
const REPO = join(HERE, "..", "..");
const RESULTS = join(REPO, "docs", "prds", "gortyn", "results");

function readJson(path) {
  return JSON.parse(readFileSync(path, "utf8"));
}

function readOneJsonLine(path) {
  const lines = readFileSync(path, "utf8")
    .split(/\r?\n/)
    .filter((line) => line.trim() !== "");
  assert.equal(lines.length, 1, `${path} must contain exactly one JSONL record`);
  return JSON.parse(lines[0]);
}

function nearestRank(values) {
  assert(values.length > 0);
  const sorted = [...values].sort((a, b) => a - b);
  const rank = (p) => sorted[Math.max(1, Math.ceil(p * sorted.length)) - 1];
  return { p50: rank(0.5), p95: rank(0.95), max: sorted.at(-1), n: sorted.length };
}

function assertStats(actual, values, label) {
  const expected = nearestRank(values);
  assert.equal(actual.n, expected.n, `${label}.n`);
  for (const field of ["p50", "p95", "max"]) {
    assert(
      Math.abs(actual[field] - expected[field]) < 1e-9,
      `${label}.${field}: ${actual[field]} != recomputed ${expected[field]}`,
    );
  }
}

function assertG5Signature(row, mode) {
  const expectedUp = mode === "frozen" ? 6 : row.index + 5;
  const expectedDown = expectedUp + 14;
  assert.equal(row.bytes_up, expectedUp, `boot ${row.boot} row ${row.index} bytes_up`);
  assert.equal(row.bytes_down, expectedDown, `boot ${row.boot} row ${row.index} bytes_down`);
}

function validateG5Transcript(document, host) {
  assert.equal(document.host, host);
  assert.equal(document.leg, "g5-warm-cold-direct");
  assert.equal(document.boots, 5);
  assert.equal(document.samples_per_boot, 30);
  assert.equal(document.samples.length, 155);
  const frozen = document.samples.every((row) => Object.hasOwn(row, "gap_since_prev_dial_ms"));
  const corrected = document.samples.every((row) =>
    Object.hasOwn(row, "spawn_to_previous_spawn_ms"),
  );
  assert(frozen !== corrected, `${host}: G5 transcript mixes or lacks gap schemas`);
  const mode = frozen ? "frozen" : "corrected";

  for (let boot = 0; boot < document.boots; boot++) {
    const rows = document.samples.filter((row) => row.boot === boot);
    assert.equal(rows.length, 31, `${host} boot ${boot}: row count`);
    for (let offset = 0; offset < rows.length; offset++) {
      const row = rows[offset];
      assert.equal(row.index, offset + 1, `${host} boot ${boot}: order`);
      assert.equal(row.source, offset < 30 ? "client" : "ipc");
      assert.equal(row.dial_kind, offset === 0 ? "cold" : "warm");
      assert.equal(row.path_kind, "direct");
      assertG5Signature(row, mode);
    }
  }

  const client = document.samples.filter((row) => row.source === "client");
  const cold = client.filter((row) => row.index === 1);
  const warm = client.filter((row) => row.index > 1);
  assertStats(
    document.client_cold,
    cold.map((row) => row.client_spawn_to_first_byte_ms),
    `${host}.client_cold`,
  );
  assertStats(
    document.client_cold_exit,
    cold.map((row) => row.client_spawn_to_exit_ms),
    `${host}.client_cold_exit`,
  );
  assertStats(
    document.client_warm,
    warm.map((row) => row.client_spawn_to_first_byte_ms),
    `${host}.client_warm`,
  );
  assertStats(
    document.client_warm_exit,
    warm.map((row) => row.client_spawn_to_exit_ms),
    `${host}.client_warm_exit`,
  );
  assert.deepEqual(document.ipc_dial_kinds, { warm: 5 });
  return mode;
}

function validateRecord(record) {
  assert.equal(record.hypothesis, "M2.3");
  assert.equal(record.verdict, "PASS");
  assert(Array.isArray(record.criteria));
  const ids = record.criteria.map((criterion) => criterion.id);
  assert.equal(new Set(ids).size, ids.length, "criterion ids must be unique");
  assert.equal(ids.length, 11, "M2.3 criterion count");
  const evaluated = record.criteria.filter((criterion) => criterion.status === "evaluated");
  assert(evaluated.every((criterion) => criterion.pass === true));
  const deferred = record.criteria.filter((criterion) => criterion.pass == null);
  assert.equal(deferred.length, 3);
  assert(deferred.every((criterion) => criterion.status.startsWith("deferred")));
  return new Map(record.criteria.map((criterion) => [criterion.id, criterion]));
}

function validateTreeIdentity(sidecar, label) {
  assert(
    typeof sidecar.tree_clean === "boolean" || sidecar.tree_clean === "unknown",
    `${label}.tree_clean`,
  );
  assert(
    Array.isArray(sidecar.dirty) && sidecar.dirty.every((path) => typeof path === "string"),
    `${label}.dirty`,
  );
  if (typeof sidecar.tree_clean === "boolean") {
    assert.equal(
      sidecar.tree_clean,
      sidecar.dirty.length === 0,
      `${label}: tree_clean contradicts dirty paths`,
    );
  }
}

function validateSidecar(host) {
  const sidecar = readJson(join(RESULTS, "transcripts", `M2.3-${host}-run.json`));
  assert.equal(sidecar.host, host);
  assert.equal(sidecar.leg, "run");
  assert.equal(sidecar.knobs.PROXENOS_BASELINE_SAMPLES, 30);
  assert.equal(sidecar.knobs.PROXENOS_BASELINE_BOOTS, 5);
  assert.equal(sidecar.knobs.PROXENOS_LIVE_SSH_TESTS, "1");
  validateTreeIdentity(sidecar, host);
}

function runRepositoryValidation() {
  const record = readOneJsonLine(join(RESULTS, "M2.3.jsonl"));
  const criteria = validateRecord(record);
  const modes = [];
  for (const host of ["thor", "odin"]) {
    modes.push(
      validateG5Transcript(readJson(join(RESULTS, "transcripts", `M2.3-${host}-g5.json`)), host),
    );
    validateSidecar(host);
  }
  assert(modes.every((mode) => mode === modes[0]), "G5 hosts use different schemas");

  const narrative = readFileSync(join(RESULTS, "M2.3-baselines.md"), "utf8");
  const coldActual = criteria.get("G5.cold_dial_direct").actual;
  const warmActual = criteria.get("G5.warm_stream_open").actual;
  if (modes[0] === "frozen") {
    assert(coldActual.includes("6/6 byte signature"), "the allowlisted frozen mismatch moved");
    assert(warmActual.includes("gap_since_prev_dial_ms"), "the allowlisted frozen gap claim moved");
    assert(narrative.includes("6 B up / 20 B down"), "the G5 signature erratum is missing");
    assert(narrative.includes("not an inter-dial gap"), "the G5 gap erratum is missing");
  } else {
    assert(!coldActual.includes("6/6"), "corrected evidence still has the frozen signature claim");
    assert(
      !warmActual.includes("gap_since_prev_dial_ms"),
      "corrected evidence still has the frozen gap claim",
    );
  }
  assert(narrative.includes("was hand-assembled"), "assembly provenance is not disclosed");
  process.stdout.write(
    `M2.3 evidence validation: record, verdict, 2 sidecars, and 2 G5 transcripts OK (${modes[0]} schema; frozen schema has 2 documented errata)\n`,
  );
}

function runSelfTest() {
  let checks = 0;
  const frozen = { boot: 0, index: 1, bytes_up: 6, bytes_down: 20 };
  assertG5Signature(frozen, "frozen");
  checks++;
  assert.throws(() => assertG5Signature({ ...frozen, bytes_down: 6 }, "frozen"));
  checks++;
  assertG5Signature({ boot: 0, index: 2, bytes_up: 7, bytes_down: 21 }, "corrected");
  checks++;
  validateTreeIdentity({ tree_clean: true, dirty: [] }, "clean");
  checks++;
  validateTreeIdentity({ tree_clean: false, dirty: ["changed"] }, "dirty");
  checks++;
  validateTreeIdentity({ tree_clean: "unknown", dirty: [] }, "fallback");
  checks++;
  assert.throws(() => validateTreeIdentity({ tree_clean: true, dirty: ["changed"] }, "bad"));
  checks++;
  assert.throws(() => validateTreeIdentity({ tree_clean: false, dirty: [] }, "bad"));
  checks++;
  process.stdout.write(`validate-m23-evidence self-test: ${checks} checks, OK\n`);
}

try {
  if (process.argv.length === 3 && process.argv[2] === "--self-test") runSelfTest();
  else if (process.argv.length === 2) runRepositoryValidation();
  else throw new Error("usage: validate-m23-evidence.mjs [--self-test]");
} catch (error) {
  process.stderr.write(`validate-m23-evidence: ${error.message}\n`);
  process.exitCode = 1;
}
