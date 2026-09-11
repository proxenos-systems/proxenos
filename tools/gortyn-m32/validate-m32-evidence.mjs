#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/3.2 S8 — the M3.2 record: assembled FROM the odin transcripts and
// checked AGAINST them.
//
// docs/prds/gortyn/results/M3.2.jsonl is prose ABOUT measurements (the G1
// rig's clone/push/refusal/revocation evidence, the G3 latency samples, the
// nextest transcript, the run sidecar, the S7 pins), so nothing in `cargo
// nextest` can check it. The record is DERIVED: `--assemble` builds the one
// JSON line from the transcripts, and the default mode rebuilds it the same
// way and refuses a committed record whose derived fields (including host
// and pin provenance) are not byte-equal to what the files say now. A
// hand edit to a number, a pass flag, or a criterion's prose is therefore a
// red here, as is a transcript that no longer supports the record.
//
// The G1 body, the nextest/sidecar checks, the pin witnesses and the record
// comparison live in `tools/gortyn-evidence/g1-criteria.mjs` since
// gortyn/3.3 (P3-32b), shared with the M3.3 validator; this file keeps
// what is M3.2's alone — the container-tier prefix and test names, the G3
// proposal, the S7 pin list, the record shape and the verdict prose. The
// committed record and the 90-mutation self-test are that extraction's
// oracle: both pass unchanged.
//
// Inputs (results/transcripts/<prefix>-*, prefix `M3.2-<host>` from the
// record's derivation, default M3.2-odin):
// - <prefix>-g1.json    the G1 rig's evidence (clone/push, `ssh -G`, the
//                       refusal, the held-connection revocation, the audit
//                       rows for that sandbox);
// - <prefix>-g3.json    the G3 samples (raw µs per leg; p95 recomputed
//                       nearest-rank here, never trusted from the file);
// - <prefix>-nextest.txt the teed `--no-capture` transcript (both tests
//                       PASS, no `skip:`, no `FAIL [`);
// - <prefix>-run.json   the collection sidecar (HEAD == the record's pin,
//                       tree clean, the samples knob);
// - M3.2-s7-pins.txt    `git log` bodies of the S7 network-path commits (every
//                       pinned sha and run id the record cites present).
//
//   node tools/gortyn-m32/validate-m32-evidence.mjs               # check the committed record
//   node tools/gortyn-m32/validate-m32-evidence.mjs --assemble    # print the derived record line
//   node tools/gortyn-m32/validate-m32-evidence.mjs --self-test   # hermetic
//     [--record FILE] [--transcripts DIR]
//
// Exit 0 on success, 1 on a failed check, 2 on a usage error. Not in gate.sh
// or CI (node is not a gate prerequisite); registered as the panoptest
// `m32-evidence` suite in the `evidence` gate so "did it run" is recorded.
// Zero-dependency; node >= 18.

import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import {
  G1_EVIDENCE_MUTATIONS, SHA, checkG1Evidence, checkNextestTranscript, checkPins, checkSidecar,
  compareRecord, g1Criteria, g1Derivation, nearestRank, readJson, readText, syntheticG1Evidence, us,
} from "../gortyn-evidence/g1-criteria.mjs";

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..");
const DEFAULTS = {
  record: join(REPO, "docs/prds/gortyn/results/M3.2.jsonl"),
  transcripts: join(REPO, "docs/prds/gortyn/results/transcripts"),
};
const PREFIX = "M3.2-odin";
// The S7 network-path commits (96e9c81..8a37ffa) the record pins, each with
// witnesses its own body records. The image-only commit has manual image
// observations instead of nextest discriminate run ids.
const S7_PINS = [
  { sha: "48004a3", item: "P3-19a admitting_protocol + the proxy's one policy read", proofs: ["3c5058b5", "eff62ee0", "38e8a9fd"] },
  { sha: "a2fa38d", item: "P3-19b --egress-connect", proofs: ["e377ed56", "91756fb8"] },
  { sha: "be74d84", item: "P3-19c the Containerfile drop-in", observations: [
    "verified in the rebuilt image on odin",
    "a missing include target is ignored:",
    "`ssh -g example.com` exits 0.",
    "with the stanza present, `ssh -g` reports",
  ] },
  { sha: "32eb4e4", item: "P3-19d ssh_plumbing (stanza + derived known_hosts)", proofs: ["c8c377ff", "a46e7059", "152de386"] },
  { sha: "f04cafe", item: "P3-19e the .ssh-bind WARN", proofs: ["2c24d817", "5e445092"] },
  { sha: "cc8235c", item: "P3-14b SandboxSummary.recipe_content_hash", proofs: ["2241857c", "81ce2241"] },
];
const G1_TEST = "ssh_e2e::g1::g1_container_clone_push_refusal_and_revocation";
const G3_TEST = "ssh_e2e::g1::g3_brokered_sign_latency_vs_direct_upstream";
const G3_BRACKET_US = 5000;
const G1_WORDING = { idPrefix: "G1.", sandbox: "a DnsAllowList youki sandbox" };
// M3.2 is evaluated as a whole: omission of a criterion cannot erase its duty.
const CRITERIA = [
  "G1.clone-push", "G1.plumbing", "G1.refusal", "G1.revocation",
  "G1.broker-audit", "G3.proposal", "P3-19.pins",
];

function parseArgs(argv) {
  const opts = { ...DEFAULTS, selfTest: false, assemble: false };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--self-test") opts.selfTest = true;
    else if (a === "--assemble") opts.assemble = true;
    else if (a.startsWith("--") && a.slice(2) in DEFAULTS && i + 1 < argv.length) opts[a.slice(2)] = resolve(argv[++i]);
    else { console.error("usage: validate-m32-evidence.mjs [--assemble | --self-test] [--record F] [--transcripts D]"); process.exit(2); }
  }
  return opts;
}

// Derive everything the record says from the transcripts. Every check pushes
// a line to `problems`; the derived `record` is meaningful only when the list
// stays empty.
export function derive(transcripts, prefix = PREFIX) {
  const problems = [];
  const fail = (m) => problems.push(m);
  const g1 = readJson(join(transcripts, `${prefix}-g1.json`), fail, "G1 evidence");
  const g3 = readJson(join(transcripts, `${prefix}-g3.json`), fail, "G3 evidence");
  const run = readJson(join(transcripts, `${prefix}-run.json`), fail, "run sidecar");
  const nextest = readText(join(transcripts, `${prefix}-nextest.txt`), fail, "nextest transcript");
  const pins = readText(join(transcripts, "M3.2-s7-pins.txt"), fail, "S7 pins transcript");
  if (!g1 || !g3 || !run) return { problems, record: null };

  // The nextest transcript: both legs PASS, nothing skipped, nothing failed.
  const nextestRunId = checkNextestTranscript(nextest, [G1_TEST, G3_TEST], fail);
  // The sidecar: the tree the numbers came from.
  const { head, samplesKnob } = checkSidecar(run, fail);
  // G1: the shared body.
  const facts = checkG1Evidence(g1, fail);

  // G3.proposal: p95 recomputed from the raw samples, never read from the file.
  const samples = g3.samples_us ?? {};
  const legs = {};
  for (const leg of ["brokered", "direct"]) {
    const v = Array.isArray(samples[leg]) ? samples[leg] : (fail(`G3 ${leg} samples missing`), []);
    if (v.length !== g3.n || v.length < 2) fail(`G3 ${leg}: ${v.length} samples, record n = ${g3.n}`);
    if (!v.every((x) => Number.isFinite(x) && x > 0)) fail(`G3 ${leg}: a sample is not a positive number`);
    legs[leg] = v.length ? { p50: nearestRank(v, 0.5), p95: nearestRank(v, 0.95), max: Math.max(...v), n: v.length } : null;
    if (legs[leg] && Math.abs(legs[leg].p95 - Number(g3[leg]?.p95)) > 1e-6) fail(`G3 ${leg}: the file's p95 ${g3[leg]?.p95} != nearest-rank over its samples ${legs[leg].p95}`);
  }
  if (g3.posture !== "off") fail(`G3 posture ${g3.posture}, not off`);
  if (g3.served_sshsig_rows !== g3.n) fail(`G3 served sshsig rows ${g3.served_sshsig_rows} != n ${g3.n}`);
  if (samplesKnob !== undefined && samplesKnob !== g3.n) fail(`sidecar samples knob ${samplesKnob} != G3 n ${g3.n}`);
  const delta = legs.brokered && legs.direct ? legs.brokered.p95 - legs.direct.p95 : NaN;
  if (Number.isFinite(delta) && Math.abs(delta - Number(g3.delta_p95_us)) > 1e-6) fail(`G3 delta ${g3.delta_p95_us} != recomputed ${delta}`);
  const g3Pass = Number.isFinite(delta) && delta < G3_BRACKET_US;

  // P3-19.pins: witnesses bound to their own commit body.
  const pinsFound = checkPins(pins, S7_PINS, fail, "S7 pin");

  const shortHead = head.slice(0, 7);
  const date = String(run.started ?? "").slice(0, 10);
  const record = {
    hypothesis: "M3.2",
    run_id: `M3.2-${date}-${shortHead}`,
    host: `${run.host} (${run.os}, ${run.kernel}); ${run.rustc}; ${run.cargo_nextest}; ${run.ssh}; collection ${run.started} → ${run.ended}, samples knob ${samplesKnob}`,
    pin: `The 3.2 daemon door + network path at ${head} (nextest ${nextestRunId}; the tree the sidecar records, clean). The G1/G3 unit halves are the S7 pins listed under P3-19.pins.`,
    derivation: {
      validator: "tools/gortyn-m32/validate-m32-evidence.mjs (--assemble derives this line; the default mode re-derives and compares)",
      evidence_prefix: prefix,
      evidence_files: [`${prefix}-g1.json`, `${prefix}-g3.json`, `${prefix}-nextest.txt`, `${prefix}-run.json`, "M3.2-s7-pins.txt"],
      nextest_run_id: nextestRunId,
      head,
      sandbox: { g1: g1.sandbox_id, g3: g3.sandbox_id, recipe_content_hash: { g1: g1.recipe_content_hash, g3: g3.recipe_content_hash } },
      g1: g1Derivation(g1, facts),
      g3: { n: g3.n, posture: g3.posture, brokered: legs.brokered, direct: legs.direct, delta_p95_us: delta, bracket_us: G3_BRACKET_US, percentile: "nearest-rank (baselines.rs stats)" },
      s7_pins: pinsFound,
    },
    criteria: [
      ...g1Criteria(g1, facts, G1_WORDING),
      { id: "G3.proposal", expected: `PROPOSAL, not a ratified gate: the broker's added sign latency (brokered p95 − direct p95, the same raw client and SSHSIG request, both legs through the rig's relay to the real ssh-agent) is under ${G3_BRACKET_US} µs at posture off; a red is a FINDING carried here, the bracket stays UNRATIFIED until the fleet at 3.4`, actual: `brokered p95 ${us(legs.brokered?.p95)} / direct p95 ${us(legs.direct?.p95)} / delta ${us(delta)} (N = ${g3.n} per leg, nearest-rank; p50 ${us(legs.brokered?.p50)} vs ${us(legs.direct?.p50)}, max ${us(legs.brokered?.max)} vs ${us(legs.direct?.max)}); posture off — the on-posture verdict cost is unmeasured until 3.4`, pass: g3Pass, status: "evaluated" },
      { id: "P3-19.pins", expected: "the S7 network-path commits the rig leans on are on the branch with their discriminate proofs in their bodies", actual: pinsFound.map((p) => `${p.sha.slice(0, 7)} ${p.item}`).join("; "), pass: true, status: "evaluated" },
    ],
    verdict: g3Pass
      ? "MET — G1 evaluated on the container tier (the VM tiers are 3.3's rows); G3 proposed with the numbers above, bracket unratified"
      : "FINDINGS — G1 evaluated on the container tier; G3's proposal bracket is NOT met at this cut (retained as a finding, never moved)",
  };
  return { problems, record };
}

// The committed record must be what derive() says now.
export function validate(opts) {
  if (!existsSync(opts.record)) return [`record missing: ${opts.record}`];
  const lines = readFileSync(opts.record, "utf8").split("\n").filter((l) => l.trim() !== "");
  if (lines.length !== 1) return [`record must be exactly one JSON line (found ${lines.length})`];
  let rec;
  try { rec = JSON.parse(lines[0]); } catch (e) { return [`record is not JSON: ${e.message}`]; }
  const prefix = rec?.derivation?.evidence_prefix ?? PREFIX;
  const { problems, record: want } = derive(opts.transcripts, prefix);
  if (!want) return problems;
  compareRecord(rec, want, "M3.2", CRITERIA, (m) => problems.push(m));
  return problems;
}

// Hermetic: a synthetic transcript set that assembles and validates, then one
// mutation per check that must fail — the validator proves it discriminates
// before it is trusted.
function selfTest() {
  const root = mkdtempSync(join(tmpdir(), "m32-"));
  const T = join(root, "t");
  const w = (p, s) => { mkdirSync(dirname(join(root, p)), { recursive: true }); writeFileSync(join(root, p), typeof s === "string" ? s : JSON.stringify(s)); };
  const HEAD = "0123456789abcdef0123456789abcdef01234567";
  const NEXTEST_ID = "c58409dd-5ae4-477d-b7c6-f2da53231918";
  const g1 = () => syntheticG1Evidence();
  const brokered = Array.from({ length: 30 }, (_, i) => 600 + i * 10);
  const direct = Array.from({ length: 30 }, (_, i) => 300 + i * 5);
  const g3 = () => ({ n: 30, posture: "off", sandbox_id: "sb-2", recipe_content_hash: "h1", served_sshsig_rows: 30, samples_us: { brokered: [...brokered], direct: [...direct] }, brokered: { p95: nearestRank(brokered, 0.95) }, direct: { p95: nearestRank(direct, 0.95) }, delta_p95_us: nearestRank(brokered, 0.95) - nearestRank(direct, 0.95) });
  const nextest = () => ` Nextest run ID ${NEXTEST_ID} with nextest profile: default\n        PASS [   7.073s] (1/2) proxenos-daemon::integration ${G1_TEST}\n        PASS [   6.642s] (2/2) proxenos-daemon::integration ${G3_TEST}\n     Summary [  13.7s] 2 tests run: 2 passed\n`;
  const run = (over = {}) => ({ head: HEAD, tree_clean: true, dirty: [], host: "odin", os: "linux", kernel: "Linux 7.1", rustc: "rustc 1.98.0", cargo_nextest: "cargo-nextest 0.9", ssh: "OpenSSH_10.2", started: "2026-09-08T09:00:00Z", ended: "2026-09-08T09:01:00Z", knobs: { PROXENOS_BASELINE_SAMPLES: 30 }, ...over });
  // Independent witnesses, not computed from the validator's requirement map.
  const pinBodies = [
    ["48004a3", "Discriminate proofs: 3c5058b5 eff62ee0 38e8a9fd"],
    ["a2fa38d", "Discriminate proofs: e377ed56 91756fb8"],
    ["be74d84", "Verified in the rebuilt image on odin. A missing Include target is ignored: `ssh -G example.com` exits 0. With the stanza present, `ssh -G` reports the injected keywords."],
    ["32eb4e4", "Discriminate proofs: c8c377ff a46e7059 152de386"],
    ["f04cafe", "Discriminate proofs: 2c24d817 5e445092"],
    ["cc8235c", "Discriminate proofs: 2241857c 81ce2241"],
  ];
  const pins = () => pinBodies.map(([sha, body]) => `${sha}${"0".repeat(33)}\n${body}\n----\n`).join("");
  const base = () => {
    rmSync(root, { recursive: true, force: true });
    w("t/M3.2-odin-g1.json", g1()); w("t/M3.2-odin-g3.json", g3()); w("t/M3.2-odin-nextest.txt", nextest()); w("t/M3.2-odin-run.json", run()); w("t/M3.2-s7-pins.txt", pins());
    const { problems, record } = derive(T);
    if (problems.length) throw new Error(`self-test: the clean fixture does not derive: ${JSON.stringify(problems)}`);
    w("record.jsonl", `${JSON.stringify(record)}\n`);
    return record;
  };
  const opts = { record: join(root, "record.jsonl"), transcripts: T };
  const expectFail = (label, needle) => { const p = validate(opts); if (!p.some((m) => m.includes(needle))) throw new Error(`self-test: ${label} was not refused (problems: ${JSON.stringify(p)})`); };
  const editRecord = (f) => { const r = JSON.parse(readFileSync(opts.record, "utf8")); w("record.jsonl", `${JSON.stringify(f(r) ?? r)}\n`); };
  try {
    const clean = base();
    const p0 = validate(opts);
    if (p0.length) throw new Error(`self-test: the clean fixture failed: ${JSON.stringify(p0)}`);
    if (clean.criteria.find((c) => c.id === "G3.proposal").pass !== true) throw new Error("self-test: the clean fixture's G3 does not pass");
    let mutations = 0;
    for (const id of CRITERIA) {
      base(); editRecord((r) => { r.criteria = r.criteria.filter((c) => c.id !== id); });
      expectFail(`criterion ${id} deleted`, `missing required criterion ${id}`); mutations++;
    }
    base(); editRecord((r) => { r.criteria = []; }); expectFail("all criteria deleted", "missing required criterion"); mutations++;
    base(); editRecord((r) => { r.criteria[0].id = "G1.replacement"; }); expectFail("a required criterion replaced", "unknown criterion id G1.replacement"); mutations++;
    base(); { const g = g3(); g.samples_us.brokered[28] = 9999; w("t/M3.2-odin-g3.json", g); } expectFail("the p95 sample edited (index 28: nearest-rank p95 at N = 30 is the second-largest)", "the file's p95"); mutations++;
    base(); w("t/M3.2-odin-nextest.txt", `${nextest()}skip: g3_brokered_sign_latency_vs_direct_upstream: no sshd\n`); expectFail("a skip: line in the log", "carries a skip: line"); mutations++;
    base(); w("t/M3.2-odin-nextest.txt", `${nextest()}        FAIL [   1.0s] (2/2) proxenos-daemon::integration x\n`); expectFail("a FAIL line in the log", "carries a FAIL line"); mutations++;
    base(); w("t/M3.2-odin-run.json", run({ head: "fedcba9876543210fedcba9876543210fedcba98" })); expectFail("sidecar HEAD != the record's pin", "run_id"); mutations++;
    base(); w("t/M3.2-odin-run.json", run({ head: [HEAD] })); expectFail("sidecar HEAD is an array", "sidecar head is not a full sha"); mutations++;
    for (const key of ["host", "os", "kernel", "rustc", "cargo_nextest", "ssh", "started", "ended"]) {
      base(); const r = run(); r[key] = [r[key]]; w("t/M3.2-odin-run.json", r); expectFail(`sidecar ${key} is an array`, `sidecar ${key} must be a string`); mutations++;
    }
    base(); w("t/M3.2-odin-run.json", run({ tree_clean: false })); expectFail("sidecar dirty", "tree_clean is false"); mutations++;
    base(); w("t/M3.2-odin-run.json", run({ dirty: ["crates/proxenos-daemon/src/agent.rs"] })); expectFail("sidecar clean flag over a dirty list", "sidecar dirty lists 1 path(s)"); mutations++;
    base(); { const r = run(); delete r.dirty; w("t/M3.2-odin-run.json", r); } expectFail("sidecar dirty list missing", "sidecar dirty is undefined, not a list"); mutations++;
    // The G1 body's mutations: the shared table, applied to this fixture.
    const g1Families = G1_EVIDENCE_MUTATIONS.slice(0, 4);
    for (const [label, edit, needle] of g1Families) {
      base(); const g = g1(); edit(g); w("t/M3.2-odin-g1.json", g); expectFail(label, needle); mutations++;
    }
    base(); editRecord((r) => { r.criteria.find((c) => c.id === "G3.proposal").pass = false; }); expectFail("G3 pass flipped", "pass is false, derived true"); mutations++;
    base(); w("t/M3.2-odin-nextest.txt", nextest().replace(NEXTEST_ID, "c58409dd-5ae4-477d-b7c6-f2da5323191")); expectFail("a malformed run id", "malformed nextest run id"); mutations++;
    base(); w("t/M3.2-odin-nextest.txt", nextest().replace(NEXTEST_ID, `${NEXTEST_ID}garbage`)); expectFail("a run id with trailing garbage", "malformed nextest run id"); mutations++;
    base(); rmSync(join(T, "M3.2-odin-g3.json")); expectFail("a missing evidence file", "G3 evidence missing"); mutations++;
    base(); editRecord((r) => { const c = r.criteria.find((x) => x.id === "G3.proposal"); c.actual = c.actual.replace(/brokered p95 \d+ µs/, "brokered p95 1 µs"); }); expectFail("prose disagreeing with the derivation", "G3.proposal actual disagrees"); mutations++;
    // Every case below used to leave the unchanged derived record green.
    for (const [label, edit, needle] of G1_EVIDENCE_MUTATIONS.slice(4)) {
      base(); const g = g1(); edit(g); w("t/M3.2-odin-g1.json", g); expectFail(label, needle); mutations++;
    }
    base(); editRecord((r) => { r.host = "Windows other-host, bogus time and toolchain"; }); expectFail("wrong host provenance", "host disagrees"); mutations++;
    base(); editRecord((r) => { r.pin += " The tree was dirty."; }); expectFail("pin prose contradicts the sidecar", "pin disagrees"); mutations++;
    for (const token of ["00000000-0000-0000-0000-3c5058b5", "3c5058b5-invalid", "3c5058b5-0000-4000-8000-000000000000-extra", "3c5058b5\u0301"]) {
      base(); w("t/M3.2-s7-pins.txt", pins().replace("3c5058b5", token)); expectFail(`proof prefix inside ${token}`, "48004a3 lacks proof run 3c5058b5"); mutations++;
    }
    base(); w("t/M3.2-s7-pins.txt", pins().split("\n").filter((line) => SHA.test(line)).join("\n")); expectFail("all S7 proof bodies missing", "lacks proof run"); mutations++;
    for (const proof of ["3c5058b5", "eff62ee0", "38e8a9fd", "e377ed56", "91756fb8", "c8c377ff", "a46e7059", "152de386", "2c24d817", "5e445092", "2241857c", "81ce2241"]) {
      base(); w("t/M3.2-s7-pins.txt", pins().replace(proof, "deleted")); expectFail(`S7 proof ${proof} missing`, `lacks proof run ${proof}`); mutations++;
    }
    base(); w("t/M3.2-s7-pins.txt", pins().replace("3c5058b5", "deleted") + "\n3c5058b5\n"); expectFail("S7 proof moved into another commit", "48004a3 lacks proof run 3c5058b5"); mutations++;
    base(); w("t/M3.2-s7-pins.txt", pins().replace("`ssh -G example.com` exits 0.", "`ssh -G example.com` exits 1.")); expectFail("image observation contradicted", "lacks image observation"); mutations++;
    if (mutations !== 90) throw new Error(`self-test: ${mutations} mutations, expected 90`);
    console.log(`self-test: the clean fixture assembles, validates, and ${mutations} mutations are refused`);
  } finally { rmSync(root, { recursive: true, force: true }); }
}

const isMain = process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) {
  const opts = parseArgs(process.argv.slice(2));
  if (opts.selfTest) { selfTest(); process.exit(0); }
  if (opts.assemble) {
    const { problems, record } = derive(opts.transcripts);
    if (problems.length) { for (const p of problems) console.error(`FAIL: ${p}`); process.exit(1); }
    process.stdout.write(`${JSON.stringify(record)}\n`);
    process.exit(0);
  }
  const problems = validate(opts);
  if (problems.length) { for (const p of problems) console.error(`FAIL: ${p}`); process.exit(1); }
  console.log(`M3.2 evidence: ${opts.record} re-derives from its transcripts`);
}
