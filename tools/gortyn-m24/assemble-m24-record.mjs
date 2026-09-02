#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/2.4 C7 — the M2.4 record assembler.
//
// Reads the committed real-fleet transcripts through the ONE derivation
// (tools/gortyn-m24/m24-evidence.mjs), writes
// docs/prds/gortyn/results/M2.4.jsonl, and prints a digest — one line per
// number — from which M2.4-real-fleet.md and the PRD's dated close
// annotations are written by hand.
//
// This is a COLLECTION-TIME generator, not a byte-equality claim: once the
// record is committed it is the hand-edited artifact, and a later flip of a
// deferred criterion edits that ONE criterion (the 171a3c8 discipline)
// rather than re-running this. The standing check is
// validate-m24-evidence.mjs, which re-derives from the same transcripts and
// compares to the committed file.
//
//   node tools/gortyn-m24/assemble-m24-record.mjs \
//     --usage-profile sessions=40,keystrokes=20000
//   node tools/gortyn-m24/assemble-m24-record.mjs --digest        # print only
//   node tools/gortyn-m24/assemble-m24-record.mjs --self-test     # hermetic
//     [--transcripts DIR] [--out FILE] [--allow-dirty] [--registry FILE]
//     [--defer 'ID=reason']... [--defer-gate LABEL]
//     [--g3-target-s N] [--g4-target-ms N] [--g5-cold-target-ms N]
//     [--g5-warm-target-us N] [--allowance-tb N]
//     [--e20-seats a,b] [--e21-seats a,b] [--g5-hosts a,b]
//
// The bracket flags carry the values the close RATIFIES; they are recorded
// in the record's `derivation` block so the validator re-derives under
// exactly the parameters the record was written with (and so a moved
// bracket is visible in the committed diff, never implicit in a rerun).
//
// Zero-dependency; node >= 18. Exit 0 on success, 2 on any refusal.

import assert from "node:assert/strict";
import { existsSync, mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { parseOptions, positiveInteger, requireOptions, runArgv, runMain } from "./common.mjs";
import { CRITERIA_IDS, deriveRecord, writeSyntheticFixture } from "./m24-evidence.mjs";
import { workTreePaths } from "../gortyn-m23/evidence-boundary.mjs";

const NAME = "assemble-m24-record";
const HERE = dirname(fileURLToPath(import.meta.url));
const RESULTS = join(HERE, "..", "..", "docs", "prds", "gortyn", "results");
export const COMMITTED_TRANSCRIPTS = join(RESULTS, "transcripts");
export const COMMITTED_RECORD = join(RESULTS, "M2.4.jsonl");
const PANOPTEST = join(HERE, "..", "..", "panoptest.toml");

/** `sessions=N,keystrokes=N` — the declared profile the monthly figure needs. */
export function parseUsageProfile(value) {
  const out = {};
  for (const part of value.split(",")) {
    const [key, raw] = part.split("=");
    if (!["sessions", "keystrokes"].includes(key) || raw == null) {
      throw new Error(`--usage-profile takes sessions=N,keystrokes=N (got ${JSON.stringify(part)})`);
    }
    out[key] = positiveInteger(raw, 1, `--usage-profile ${key}`);
  }
  if (out.sessions == null || out.keystrokes == null) {
    throw new Error("--usage-profile needs BOTH sessions=N and keystrokes=N (the figure is an extrapolation and declares its profile)");
  }
  return out;
}

/** `ID=reason` — the honest escape for a criterion the milestone did not evaluate. */
export function parseDefer(values) {
  const defer = {};
  for (const spec of values ?? []) {
    const at = spec.indexOf("=");
    if (at <= 0) throw new Error(`--defer takes 'ID=reason' (got ${JSON.stringify(spec)})`);
    const id = spec.slice(0, at);
    const reason = spec.slice(at + 1).trim();
    if (!CRITERIA_IDS.includes(id)) throw new Error(`--defer names ${id}, which is not an M2.4 criterion`);
    if (reason === "") throw new Error(`--defer ${id} needs a reason`);
    if (Object.hasOwn(defer, id)) throw new Error(`--defer repeats ${id}`);
    defer[id] = reason;
  }
  return defer;
}

export function parseConfig(options) {
  requireOptions(
    options,
    [],
    [
      "transcripts", "out", "digest", "allow-dirty", "registry", "usage-profile", "defer", "defer-gate",
      "g3-target-s", "g4-target-ms", "g5-cold-target-ms", "g5-warm-target-us", "allowance-tb",
      "e20-seats", "e21-seats", "g5-hosts", "self-test",
    ],
  );
  const list = (name) => (Object.hasOwn(options, name) ? options[name].split(",").filter(Boolean) : undefined);
  const num = (name, min) => (Object.hasOwn(options, name) ? positiveInteger(options[name], min, `--${name}`) : undefined);
  const cfg = {
    transcripts: options.transcripts ?? COMMITTED_TRANSCRIPTS,
    out: options.out ?? COMMITTED_RECORD,
    digestOnly: options.digest === true,
    // A dev seam for the self-test only: the panoptest registry the gate
    // check reads (the committed one lists m24-evidence since PR-4b).
    registry: options.registry ?? PANOPTEST,
    derive: {
      allowDirty: options["allow-dirty"] === true,
      defer: parseDefer(options.defer),
      usageProfile: Object.hasOwn(options, "usage-profile") ? parseUsageProfile(options["usage-profile"]) : null,
    },
  };
  if (Object.hasOwn(options, "defer-gate")) cfg.derive.deferGate = options["defer-gate"];
  for (const [flag, key, min] of [
    ["g3-target-s", "g3TargetS", 1],
    ["g4-target-ms", "g4TargetMs", 1],
    ["g5-cold-target-ms", "g5ColdTargetMs", 1],
    ["g5-warm-target-us", "g5WarmTargetUs", 1],
    ["allowance-tb", "allowanceTb", 1],
  ]) {
    const v = num(flag, min);
    if (v !== undefined) cfg.derive[key] = v;
  }
  for (const [flag, key] of [["e20-seats", "e20Seats"], ["e21-seats", "e21Seats"], ["g5-hosts", "g5Hosts"]]) {
    const v = list(flag);
    if (v !== undefined) {
      if (v.length === 0) throw new Error(`--${flag} needs at least one name`);
      cfg.derive[key] = v;
    }
  }
  // `--allow-dirty` may never weaken a check over the committed evidence.
  if (cfg.derive.allowDirty) {
    const pairs = [["--transcripts", cfg.transcripts]];
    if (!cfg.digestOnly) pairs.push(["--out", cfg.out]);
    const inside = workTreePaths(pairs);
    if (inside.length > 0) {
      throw new Error(`--allow-dirty requires paths outside every git work tree for ${inside.join(", ")}`);
    }
  }
  return cfg;
}

/**
 * `m24-evidence` was left out of panoptest's `[gate.evidence]` while its
 * record did not exist (an absent record exits 1, which is indistinguishable
 * from a real mismatch, and a known-red gate hides a genuine m23
 * regression). Writing the record is exactly the moment that stops being
 * true — so this refuses rather than leaving the re-arm to a comment and a
 * reviewer's memory. Skipped when writing somewhere other than the committed
 * path (a scratch collection is not the milestone's record).
 */
export function assertGateChecksTheRecord(out, registry = PANOPTEST) {
  if (resolve(out) !== resolve(COMMITTED_RECORD)) return;
  const toml = readFileSync(registry, "utf8");
  // Up to the next line that STARTS a table — `[^[]` would stop at the
  // opening bracket of the `suites = [...]` array on the very next line.
  const gate = /\[gate\.evidence\][\s\S]*?(?=\n\[[a-z]|$)/.exec(toml);
  if (gate == null) throw new Error(`${registry} has no [gate.evidence]`);
  if (!/suites\s*=\s*\[[^\]]*"m24-evidence"/.test(gate[0])) {
    throw new Error(
      `refusing to write ${out}: panoptest's [gate.evidence] does not list "m24-evidence". It was ` +
        "held out only while the record did not exist; writing the record is the moment to add it " +
        "back, or the gate silently checks M2.3 alone from here on.",
    );
  }
}

function runSelfTest() {
  const dir = mkdtempSync(join(tmpdir(), "assemble-m24-self-test."));
  let checks = 0;
  try {
    const transcripts = join(dir, "transcripts");
    mkdirSync(transcripts);
    const { usageProfile } = writeSyntheticFixture(transcripts, writeFileSync);
    const out = join(dir, "M2.4.jsonl");
    const { record, digest } = deriveRecord(transcripts, { usageProfile });
    writeFileSync(out, `${JSON.stringify(record)}\n`);

    assert.equal(record.hypothesis, "M2.4");
    assert.deepEqual(record.criteria.map((c) => c.id), CRITERIA_IDS);
    assert.equal(record.verdict, "PASS");
    assert(record.criteria.every((c) => c.status === "evaluated" && c.pass === true));
    assert(digest.includes("G4.revocation_teardown_real_fleet"));
    assert(/G4 raw append spacing\s+install append → served-close append \d+\.\d{3} ms/.test(digest), "the digest reproduces G4's raw append figures");
    assert(record.pin.includes("a".repeat(40)), "the pin names the collection HEAD");
    checks++;

    // The record is one JSONL line and round-trips.
    const reread = JSON.parse(readFileSync(out, "utf8"));
    assert.deepEqual(reread, record);
    checks++;

    // The verdict is three-valued and the classification structural: a
    // PROPOSED bracket unmet alone is FINDINGS (the row stays red, the id is
    // named in derivation.bracket_unmet); a hard gate unmet is FAIL.
    const findings = deriveRecord(transcripts, { usageProfile, g5ColdTargetMs: 0.001 }).record;
    assert.equal(findings.verdict, "FINDINGS");
    assert.deepEqual(findings.derivation.bracket_unmet, ["G5.cold_dial_direct_real_pair"]);
    assert.equal(findings.criteria.find((c) => c.id === "G5.cold_dial_direct_real_pair").pass, false);
    assert(findings.notes.at(-1).includes("here G5.cold_dial_direct_real_pair"), "the note names the bracket finding");
    const g1Path = join(transcripts, "M2.4-g1-lan-g1.json");
    const g1Text = readFileSync(g1Path, "utf8");
    const g1 = JSON.parse(g1Text);
    // A leg that failed, consistently (all_passed recomputes from the legs —
    // flipping the flag alone is a shape refusal, not a failed criterion).
    g1.legs[0].status = "fail";
    g1.legs[0].exit_code = 255;
    g1.all_passed = false;
    writeFileSync(g1Path, `${JSON.stringify(g1)}\n`);
    const hard = deriveRecord(transcripts, { usageProfile, g5ColdTargetMs: 0.001 }).record;
    assert.equal(hard.verdict, "FAIL", "an unmet hard gate is FAIL even beside a bracket finding");
    assert.deepEqual(hard.derivation.bracket_unmet, ["G5.cold_dial_direct_real_pair"]);
    writeFileSync(g1Path, g1Text);
    assert.equal(deriveRecord(transcripts, { usageProfile }).record.verdict, "PASS");
    checks++;

    // A deferred criterion reads none of its files: the whole G6 relay leg
    // is removed and the derivation still succeeds when it is deferred.
    for (const name of ["M2.4-g6-relay-g6.json", "M2.4-g6-relay-g6-rtt-samples.jsonl"]) {
      rmSync(join(transcripts, name));
    }
    assert.throws(() => deriveRecord(transcripts, { usageProfile }), /missing transcript: M2.4-g6-relay-g6\.json/);
    const deferredRun = deriveRecord(transcripts, {
      usageProfile,
      defer: {
        "G6.relay_rtt_real_pair": "the tethered window slipped",
        "G6.relay_cost_model_monthly": "no relay leg to model",
      },
    });
    const row = deferredRun.record.criteria.find((c) => c.id === "G6.relay_rtt_real_pair");
    assert.equal(row.pass, null);
    assert.equal(row.status, "deferred (the tethered window slipped)");
    assert.equal(row.gate, "2.5");
    assert(row.expected.includes("the relay column M2.3 could not fill"), "a deferred row keeps its real expected prose");
    assert.equal(deferredRun.record.verdict, "PASS", "deferred rows do not fail the verdict");
    checks++;

    // Option parsing: the profile, the defer spec, the boundary.
    assert.deepEqual(parseUsageProfile("sessions=40,keystrokes=20000"), { sessions: 40, keystrokes: 20_000 });
    assert.throws(() => parseUsageProfile("sessions=40"), /needs BOTH/);
    assert.throws(() => parseUsageProfile("sesions=40,keystrokes=1"), /sessions=N,keystrokes=N/);
    assert.throws(() => parseDefer(["G9.nope=x"]), /not an M2\.4 criterion/);
    assert.throws(() => parseDefer(["G5.idle_close_edge"]), /takes 'ID=reason'/);
    assert.throws(() => parseConfig({ "allow-dirty": true, transcripts: COMMITTED_TRANSCRIPTS }), /outside every git work tree/);
    checks++;

    // The gate re-arm is a mechanism, not a comment: writing the COMMITTED
    // record while panoptest's evidence gate does not list the suite that
    // checks it is refused. A scratch path is untouched.
    const registry = join(dir, "panoptest.toml");
    writeFileSync(registry, '[gate.evidence]\nsuites = ["m23-evidence"]\n');
    assert.throws(() => assertGateChecksTheRecord(COMMITTED_RECORD, registry), /does not list "m24-evidence"/);
    writeFileSync(registry, '[gate.evidence]\nsuites = ["m23-evidence", "m24-evidence"]\ndescription = "x"\n\n[gate.other]\n');
    assertGateChecksTheRecord(COMMITTED_RECORD, registry);
    assertGateChecksTheRecord(out, registry);
    writeFileSync(registry, "schema = 1\n");
    assert.throws(() => assertGateChecksTheRecord(COMMITTED_RECORD, registry), /no \[gate\.evidence\]/);
    checks++;

    // …and `main` WIRES it: the CLI aimed at the committed record refuses on
    // the gate BEFORE it reads a transcript. Run with a --transcripts path
    // that does not exist, so the two failures are distinguishable and
    // nothing can be written either way.
    writeFileSync(registry, "schema = 1\n[gate.evidence]\nsuites = [\"m23-evidence\"]\n");
    // The committed record exists since PR-4b; a refused run must leave it
    // byte-identical (before that it had to stay absent).
    const committedBefore = existsSync(COMMITTED_RECORD) ? readFileSync(COMMITTED_RECORD) : null;
    const cli = runArgv([process.execPath, fileURLToPath(import.meta.url),
      "--transcripts", join(dir, "no-such-dir"), "--out", COMMITTED_RECORD, "--registry", registry,
      "--usage-profile", "sessions=1,keystrokes=1"]);
    assert.equal(cli.status, 2);
    assert.match(cli.stderr, /does not list "m24-evidence"/, `main must check the gate first: ${cli.stderr}`);
    // …and with the committed registry (which lists m24-evidence since
    // PR-4b) the gate passes and the derivation is what refuses next.
    const past = runArgv([process.execPath, fileURLToPath(import.meta.url),
      "--transcripts", join(dir, "no-such-dir"), "--out", COMMITTED_RECORD,
      "--usage-profile", "sessions=1,keystrokes=1"]);
    assert.equal(past.status, 2);
    assert.match(past.stderr, /missing run sidecar/, `the committed registry must let the gate pass: ${past.stderr}`);
    if (committedBefore == null) assert.equal(existsSync(COMMITTED_RECORD), false, "nothing was written");
    else assert(committedBefore.equals(readFileSync(COMMITTED_RECORD)), "the committed record must be untouched by a refused run");
    checks++;

    // Without a declared usage profile the monthly figure refuses to exist.
    const bare = join(dir, "bare");
    mkdirSync(bare);
    writeSyntheticFixture(bare, writeFileSync);
    assert.throws(() => deriveRecord(bare, {}), /--usage-profile sessions=N,keystrokes=N/);
    checks++;

    process.stdout.write(`${NAME} self-test: ${checks} checks, OK\n`);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

function main() {
  const options = parseOptions(process.argv.slice(2), { repeatable: ["defer"], flags: ["digest", "allow-dirty"] });
  if (options["self-test"]) {
    requireOptions(options, ["self-test"]);
    runSelfTest();
    return;
  }
  const cfg = parseConfig(options);
  // BEFORE the derivation: a collection that would land the record while the
  // evidence gate does not check it should refuse at once, not after minutes
  // of reading transcripts.
  if (!cfg.digestOnly) assertGateChecksTheRecord(cfg.out, cfg.registry);
  const { record, digest } = deriveRecord(cfg.transcripts, cfg.derive);
  process.stdout.write(digest);
  if (cfg.digestOnly) return;
  writeFileSync(cfg.out, `${JSON.stringify(record)}\n`);
  const deferred = record.criteria.filter((c) => c.pass == null).length;
  const unmet = record.criteria.filter((c) => c.pass === false).length;
  const bracketUnmet = record.derivation.bracket_unmet.length;
  process.stdout.write(
    `wrote ${cfg.out}: ${record.criteria.length} criteria (${deferred} deferred, ${unmet} unmet: ` +
      `${bracketUnmet} proposed bracket(s) retained as findings, ${unmet - bracketUnmet} hard), ` +
      `${record.notes.length} notes, verdict ${record.verdict}\n`,
  );
}

if (process.argv[1] != null && fileURLToPath(import.meta.url) === process.argv[1]) {
  runMain(NAME, main);
}
