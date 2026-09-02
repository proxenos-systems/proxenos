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
// What it does NOT do: bless a bracket. The derivation parameters (the
// ratified targets, the declared usage profile, any deferrals) are read from
// the record's own `derivation` block, so this proves the record is what the
// transcripts derive UNDER ITS DECLARED PARAMETERS. Moving a bracket is a
// visible change to that block and to the criterion's `expected` prose in the
// committed diff — a human ratification at the close, never a rerun.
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
  readdirSync,
  rmSync,
  symlinkSync,
  writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { parseOptions, readJson, requireOptions, stats } from "./common.mjs";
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
  const inventory = inspectEvidenceDirectory(cfg.transcripts);
  const committed = readOneJsonLine(cfg.record);
  const options = optionsFromRecord(committed, cfg.allowDirty);
  const { record, files, sidecars } = deriveRecord(cfg.transcripts, options);
  compareRecords(record, committed);
  const partition = checkPartition(committed);
  const claimedPayloads = checkEvidencePartition(files, sidecars, cfg.transcripts, inventory);
  const head = Object.values(sidecars)[0].tools.head;
  assert(committed.pin.includes(head), "the record's pin does not name the collection HEAD");
  let contentRoot = evidenceContentRoot(cfg.transcripts, inventory.names);
  if (resolve(cfg.transcripts) === resolve(COMMITTED_TRANSCRIPTS)) {
    checkSidecarManifest(sidecars);
    contentRoot = checkEvidenceContentRoot(
      cfg.transcripts,
      inventory.names,
      COMMITTED_EVIDENCE_ROOT,
    );
  }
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
    const relayShapeCase = (mutate) => {
      const fixture = build();
      let retainedSeqs;
      let retainedIndices;
      edit(fixture.cfg, "M2.4-g5-relay-odin-g5.json", (g5) => {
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
      editJsonl(fixture.cfg, "M2.4-g5-relay-odin-g5-rows.jsonl", (rows) => {
        rows.splice(0, rows.length, ...rows.filter((row) => retainedSeqs.has(row.sequence)));
      });
      const path = join(fixture.cfg.transcripts, "M2.4-g5-relay-odin-g5-log-lines.txt");
      const lines = readFileSync(path, "utf8").trimEnd().split("\n");
      const kept = lines.filter((_, i) => retainedIndices.has(i));
      writeFileSync(path, `${kept.join("\n")}\n`);
      return fixture;
    };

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
      [(g1) => { g1.legs[0].status = "fail"; }, /a failed leg has a nonzero integer exit code/],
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

    // A derivation parameter missing: the re-derivation would silently fall
    // back to a default, so it is refused instead.
    const noParam = build();
    const rec0 = readOneJsonLine(noParam.cfg.record);
    delete rec0.derivation.g5_hosts;
    writeFileSync(noParam.cfg.record, `${JSON.stringify(rec0)}\n`);
    assert.throws(() => runValidation(noParam.cfg), /derivation block has no g5_hosts/);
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
    assert.throws(() => runValidation(statusEdited.cfg), /status does not match/);
    checks++;

    // A record with no derivation block cannot be checked at all, and says so.
    const bare = build();
    const rec3 = readOneJsonLine(bare.cfg.record);
    delete rec3.derivation;
    writeFileSync(bare.cfg.record, `${JSON.stringify(rec3)}\n`);
    assert.throws(() => runValidation(bare.cfg), /no `derivation` block/);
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
