#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/3.1 P3-9 — the standing check over the committed G2 record.
//
// docs/prds/gortyn/results/M3.1.jsonl is prose ABOUT measurements (libFuzzer
// explore runs, seed counts, panoptest run ids, the driver invariants), so
// nothing in `cargo nextest` can check it. This re-derives every number the
// record cites from the committed files and refuses a record that no longer
// says what the files say:
//
// - each explore's `runs` / `cov` / `seconds` and its run id re-read from its
//   committed transcript (results/transcripts/M3.1-explore-<target>.txt —
//   libFuzzer's own INITED / DONE / `Done N runs` lines under a header naming
//   the panoptest run), and the same numbers present verbatim in the explore
//   criterion's `actual`;
// - the seed counts re-counted from fuzz/corpus/<target>/ (so an explore's
//   corpus growth left uncleaned, or a seed dropped, is a red here);
// - every invariant the record cites by name (I0–I4) still documented on
//   `assert_invariants` in generators.rs, in that form;
// - every panoptest run id in the record well-formed, every cited test file
//   present under tests/integration/;
// - all nine G2 criteria present exactly once, `evaluated` with `pass` true
//   (G2 has no deferred row; deleting a criterion must not hide it).
//
//   node tools/gortyn-m31/validate-m31-evidence.mjs               # the repo's evidence
//   node tools/gortyn-m31/validate-m31-evidence.mjs --self-test   # hermetic
//     [--record FILE] [--transcripts DIR] [--corpus DIR] [--generators FILE] [--tests DIR]
//
// Exit 0 on success, 1 on a failed check, 2 on a usage error. Not in gate.sh
// or CI (node is not a gate prerequisite); registered as the panoptest
// `m31-evidence` suite in the `evidence` gate so "did it run" is recorded.
// Zero-dependency; node >= 18.

import { existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync, mkdirSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..");
const DEFAULTS = {
  record: join(REPO, "docs/prds/gortyn/results/M3.1.jsonl"),
  transcripts: join(REPO, "docs/prds/gortyn/results/transcripts"),
  corpus: join(REPO, "crates/proxenos-ssh-agent-broker/fuzz/corpus"),
  generators: join(REPO, "crates/proxenos-ssh-agent-broker/src/generators.rs"),
  tests: join(REPO, "crates/proxenos-ssh-agent-broker/tests/integration"),
};
const RUN_ID = /^\d{8}-\d{6}Z-\d+-\d{6}$/;
const TARGETS = ["framing", "tbs", "session_bind"];
// G2 is evaluated as a whole: omission of a criterion cannot erase its duty.
const CRITERIA = [
  "G2.forbidden-types", "G2.framing-corpus", "G2.identities-filter",
  "G2.forwarding-taint", "G2.session-bind", "G2.in-gate-twins",
  "G2.fuzz-lane", "G2.explores", "G2.review",
];

function parseArgs(argv) {
  const opts = { ...DEFAULTS, selfTest: false };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--self-test") opts.selfTest = true;
    else if (a.startsWith("--") && a.slice(2) in DEFAULTS && i + 1 < argv.length) opts[a.slice(2)] = resolve(argv[++i]);
    else { console.error(`usage: validate-m31-evidence.mjs [--self-test] [--record F] [--transcripts D] [--corpus D] [--generators F] [--tests D]`); process.exit(2); }
  }
  return opts;
}

// Every check pushes a line to `problems`; an empty list is the pass.
export function validate(opts) {
  const problems = [];
  const fail = (m) => problems.push(m);
  if (!existsSync(opts.record)) return [`record missing: ${opts.record}`];
  const lines = readFileSync(opts.record, "utf8").split("\n").filter((l) => l.trim() !== "");
  if (lines.length !== 1) fail(`record must be exactly one JSON line (found ${lines.length})`);
  let rec;
  try { rec = JSON.parse(lines[0] ?? ""); } catch (e) { return [`record is not JSON: ${e.message}`]; }
  if (rec.hypothesis !== "M3.1") fail(`hypothesis is ${JSON.stringify(rec.hypothesis)}, not "M3.1"`);
  for (const k of ["run_id", "host", "pin", "derivation", "criteria"]) if (!(k in rec)) fail(`record lacks ${k}`);
  const d = rec.derivation ?? {};
  const criteria = Array.isArray(rec.criteria) ? rec.criteria : [];

  // Run ids: every id-shaped token in the record must be well-formed.
  for (const tok of lines[0].match(/\d{8}-\d{6}Z-[\w…-]+/g) ?? []) {
    if (!RUN_ID.test(tok) && !/…/.test(tok)) fail(`malformed panoptest run id: ${tok}`);
  }

  // Criteria: the complete G2 duty set, evaluated, passing, unique ids.
  const seen = new Set();
  for (const c of criteria) {
    for (const k of ["id", "expected", "actual", "pass", "status"]) if (!(k in c)) fail(`criterion ${c.id ?? "?"} lacks ${k}`);
    if (seen.has(c.id)) fail(`duplicate criterion id ${c.id}`);
    if (!CRITERIA.includes(c.id)) fail(`unknown criterion id ${c.id}`);
    seen.add(c.id);
    if (c.status !== "evaluated") fail(`criterion ${c.id} status is ${c.status}, not evaluated`);
    if (c.pass !== true) fail(`criterion ${c.id} pass is ${c.pass}`);
  }
  for (const id of CRITERIA) if (!seen.has(id)) fail(`missing required criterion ${id}`);

  // Explores: transcript ↔ record ↔ criterion prose.
  const explores = Array.isArray(d.explores) ? d.explores : (fail("derivation.explores missing"), []);
  const exploreCrit = criteria.find((c) => c.id === d.explore_criterion);
  if (!exploreCrit) fail(`derivation.explore_criterion ${JSON.stringify(d.explore_criterion)} names no criterion`);
  const exploreTargets = new Set();
  for (const e of explores) {
    exploreTargets.add(e.target);
    if (!TARGETS.includes(e.target)) fail(`explore target ${e.target} is not one of ${TARGETS.join("/")}`);
    if (!RUN_ID.test(e.run_id ?? "")) fail(`explore ${e.target}: malformed run id ${e.run_id}`);
    const path = join(opts.transcripts, e.transcript ?? "");
    if (!e.transcript || !existsSync(path)) { fail(`explore ${e.target}: transcript missing (${e.transcript})`); continue; }
    const t = readFileSync(path, "utf8");
    const head = t.split("\n")[0] ?? "";
    if (!head.includes(e.run_id)) fail(`explore ${e.target}: transcript header does not name run ${e.run_id}`);
    if (!head.includes(`explore ${e.target} `)) fail(`explore ${e.target}: transcript header does not name the target`);
    const done = t.match(/^Done (\d+) runs in (\d+) second\(s\)$/m);
    if (!done) fail(`explore ${e.target}: no 'Done N runs in S second(s)' line`);
    else {
      if (Number(done[1]) !== e.runs) fail(`explore ${e.target}: transcript says ${done[1]} runs, record says ${e.runs}`);
      if (Number(done[2]) < e.seconds) fail(`explore ${e.target}: transcript ran ${done[2]} s, record asks ${e.seconds}`);
    }
    const doneCov = t.match(/^#\d+\s+DONE\s+cov: (\d+) ft: (\d+) corp: (\d+)\//m);
    if (!doneCov) fail(`explore ${e.target}: no libFuzzer DONE line`);
    else if (Number(doneCov[1]) !== e.cov) fail(`explore ${e.target}: transcript DONE cov ${doneCov[1]}, record says ${e.cov}`);
    if (/^==\d+==ERROR|^panicked at|^SUMMARY: |artifact_prefix.*Test unit written/m.test(t)) fail(`explore ${e.target}: transcript carries a finding, the record claims clean`);
    if (exploreCrit) {
      const phrase = `${e.target}: ${e.runs} runs, cov ${e.cov}`;
      if (!String(exploreCrit.actual).includes(phrase)) fail(`criterion ${exploreCrit.id}: actual lacks "${phrase}"`);
    }
  }
  for (const t of TARGETS) if (!exploreTargets.has(t)) fail(`no explore recorded for ${t}`);

  // Seed counts ↔ the corpus directories.
  const seeds = d.seed_counts ?? (fail("derivation.seed_counts missing"), {});
  for (const t of TARGETS) {
    const dir = join(opts.corpus, t);
    if (!existsSync(dir)) { fail(`corpus dir missing: ${dir}`); continue; }
    const n = readdirSync(dir).filter((f) => statSync(join(dir, f)).isFile()).length;
    if (seeds[t] !== n) fail(`seed count for ${t}: corpus has ${n}, record says ${seeds[t]}`);
  }

  // Invariants ↔ the assert_invariants doc.
  const inv = Array.isArray(d.invariants) ? d.invariants : (fail("derivation.invariants missing"), []);
  const gen = existsSync(opts.generators) ? readFileSync(opts.generators, "utf8") : (fail(`generators missing: ${opts.generators}`), "");
  const docIdx = gen.indexOf("pub fn assert_invariants(");
  const doc = docIdx < 0 ? (fail("generators.rs has no assert_invariants"), "") : gen.slice(Math.max(0, docIdx - 4000), docIdx);
  for (const name of inv) {
    if (!/^I[0-4]$/.test(name)) fail(`invariant ${name} is not I0–I4`);
    else if (!new RegExp(`^/// - ${name}: `, "m").test(doc)) fail(`invariant ${name} is not documented on assert_invariants`);
  }
  for (const name of ["I1", "I2", "I3", "I4"]) if (!inv.includes(name)) fail(`record does not cite ${name}`);

  // Cited test files.
  for (const f of Array.isArray(d.pins) ? d.pins : (fail("derivation.pins missing"), [])) {
    if (!existsSync(join(opts.tests, `${f}.rs`))) fail(`cited test file ${f}.rs is not under ${opts.tests}`);
  }
  return problems;
}

// Hermetic: a synthetic fixture that passes, then one mutation per check that
// must fail — the validator proves it discriminates before it is trusted.
function selfTest() {
  const root = mkdtempSync(join(tmpdir(), "m31-"));
  const w = (p, s) => { mkdirSync(dirname(join(root, p)), { recursive: true }); writeFileSync(join(root, p), s); };
  const transcript = (t, id, runs, cov) => `# panoptest run ${id} — scripts/fuzz.sh explore ${t} 600 — HEAD 0000000\nINFO: seed corpus: files: 2 min: 1b max: 2b total: 3b rss: 1Mb\n#3\tINITED cov: 5 ft: 5 corp: 2/3b exec/s: 0 rss: 1Mb\n#${runs}\tDONE   cov: ${cov} ft: 9 corp: 4/8b lim: 4096 exec/s: 1 rss: 1Mb\nDone ${runs} runs in 601 second(s)\n`;
  const explores = [
    { target: "framing", run_id: "20260906-063434Z-84191-000000", transcript: "M3.1-explore-framing.txt", runs: 100, cov: 10, seconds: 600 },
    { target: "tbs", run_id: "20260906-064435Z-84191-000000", transcript: "M3.1-explore-tbs.txt", runs: 200, cov: 20, seconds: 600 },
    { target: "session_bind", run_id: "20260906-065436Z-84191-000000", transcript: "M3.1-explore-session_bind.txt", runs: 300, cov: 30, seconds: 600 },
  ];
  const criteria = () => CRITERIA.map((id) => ({
    id, expected: "e", pass: true, status: "evaluated",
    actual: id === "G2.explores" ? explores.map((e) => `${e.target}: ${e.runs} runs, cov ${e.cov}`).join("; ") : "measured",
  }));
  const record = (over = {}) => JSON.stringify({
    hypothesis: "M3.1", run_id: "x", host: "h", pin: "p",
    derivation: { explores, explore_criterion: "G2.explores", seed_counts: { framing: 2, tbs: 2, session_bind: 2 }, invariants: ["I0", "I1", "I2", "I3", "I4"], pins: ["driver_table"], ...over.derivation },
    criteria: over.criteria ?? criteria(),
  }) + "\n";
  const base = () => {
    // Each mutation starts from the same clean fixture, including the corpus.
    for (const name of readdirSync(root)) rmSync(join(root, name), { recursive: true, force: true });
    w("record.jsonl", record());
    for (const e of explores) w(`t/${e.transcript}`, transcript(e.target, e.run_id, e.runs, e.cov));
    for (const t of TARGETS) { w(`c/${t}/a`, "a"); w(`c/${t}/b`, "bb"); }
    w("generators.rs", ["I0", "I1", "I2", "I3", "I4"].map((i) => `/// - ${i}: doc`).join("\n") + "\npub fn assert_invariants(records: &[Record], rig: &Rig) {}\n");
    w("tests/driver_table.rs", "");
  };
  const opts = { record: join(root, "record.jsonl"), transcripts: join(root, "t"), corpus: join(root, "c"), generators: join(root, "generators.rs"), tests: join(root, "tests") };
  const run = () => validate(opts);
  const expectFail = (label, needle) => { const p = run(); if (!p.some((m) => m.includes(needle))) throw new Error(`self-test: ${label} was not refused (problems: ${JSON.stringify(p)})`); };
  try {
    base();
    const p0 = run();
    if (p0.length) throw new Error(`self-test: the clean fixture failed: ${JSON.stringify(p0)}`);
    for (const id of CRITERIA) {
      base(); w("record.jsonl", record({ criteria: criteria().filter((c) => c.id !== id) }));
      expectFail(`criterion ${id} deleted`, `missing required criterion ${id}`);
    }
    base(); w("record.jsonl", record({ criteria: [] })); expectFail("all criteria deleted", "missing required criterion");
    base(); w("record.jsonl", record({ criteria: criteria().map((c, i) => i === 0 ? { ...c, id: "G2.replacement" } : c) })); expectFail("a required criterion replaced", "unknown criterion id G2.replacement");
    base(); w("t/M3.1-explore-tbs.txt", transcript("tbs", explores[1].run_id, 201, 20)); expectFail("a runs number edited in the transcript", "transcript says 201 runs");
    base(); w("t/M3.1-explore-tbs.txt", transcript("tbs", explores[1].run_id, 200, 21)); expectFail("a cov number edited in the transcript", "DONE cov 21");
    base(); w("t/M3.1-explore-tbs.txt", transcript("tbs", "20260906-000000Z-1-000000", 200, 20)); expectFail("a transcript under another run id", "does not name run");
    base(); w("t/M3.1-explore-tbs.txt", transcript("tbs", explores[1].run_id, 200, 20) + "==1==ERROR: AddressSanitizer: heap-buffer-overflow\n"); expectFail("a finding in the transcript", "carries a finding");
    base(); w("record.jsonl", record({ criteria: [{ id: "G2.explores", expected: "e", actual: "framing: 100 runs, cov 10; tbs: 999 runs, cov 20; session_bind: 300 runs, cov 30", pass: true, status: "evaluated" }] })); expectFail("prose disagreeing with the derivation", 'actual lacks "tbs: 200 runs, cov 20"');
    base(); w("c/tbs/c", "ccc"); expectFail("an uncleaned corpus growth file", "corpus has 3, record says 2");
    base(); w("generators.rs", ["I0", "I1", "I2", "I4"].map((i) => `/// - ${i}: doc`).join("\n") + "\npub fn assert_invariants(records: &[Record], rig: &Rig) {}\n"); expectFail("an invariant no longer documented", "I3 is not documented");
    base(); w("record.jsonl", record({ derivation: { pins: ["no_such_table"] } })); expectFail("a cited test file that does not exist", "no_such_table.rs is not under");
    base(); w("record.jsonl", record({ criteria: [{ id: "G2.explores", expected: "e", actual: explores.map((e) => `${e.target}: ${e.runs} runs, cov ${e.cov}`).join("; "), pass: false, status: "evaluated" }] })); expectFail("a failing criterion", "pass is false");
    base(); w("record.jsonl", record().replace("20260906-064435Z-84191-000000", "20260906-064435Z-84191-00000")); expectFail("a malformed run id", "malformed");
    console.log("self-test: the clean fixture passes and 21 mutations are refused");
  } finally { rmSync(root, { recursive: true, force: true }); }
}

const isMain = process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) {
  const opts = parseArgs(process.argv.slice(2));
  if (opts.selfTest) { selfTest(); process.exit(0); }
  const problems = validate(opts);
  if (problems.length) { for (const p of problems) console.error(`FAIL: ${p}`); process.exit(1); }
  console.log(`M3.1 evidence: ${opts.record} agrees with its transcripts, the corpus, generators.rs and the test files`);
}
