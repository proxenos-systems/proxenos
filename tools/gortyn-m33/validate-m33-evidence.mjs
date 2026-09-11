#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/3.3 S8b (P3-32b) — the M3.3 record: assembled FROM the thor + odin
// transcripts and checked AGAINST them.
//
// docs/prds/gortyn/results/M3.3.jsonl is prose ABOUT measurements — G1 on
// the two VM tiers (the AVF leg collected on thor, the Firecracker leg on
// odin), each the G1 rig's clone/push/plumbing/refusal/revocation body run
// INSIDE a booted VM whose agent socket is the guest relay over 52007 and
// whose stanza + known_hosts arrived by the SshClientFiles frame — so
// nothing in `cargo nextest` can check it. The record is DERIVED the M3.2
// way: `--assemble` builds the one JSON line from the transcripts, the
// default mode rebuilds it and refuses a committed record that is not
// byte-equal to what the files say now. The G1 body is the shared module
// `tools/gortyn-evidence/g1-criteria.mjs` (extracted from the M3.2
// validator, whose record + self-test are the oracle); this file owns the
// two tier blocks, the holder instrument's checks, the 3.3 pin list, the
// record shape and the verdict prose.
//
// Inputs (results/transcripts/M3.3-<host>-*; the hosts are the record's
// derivation, default thor for AVF and odin for Firecracker):
// - M3.3-<host>-g1-avf.json / -g1-firecracker.json  the rig's evidence for
//                       the tier (`tier`, `launch_kind` — native_macos_vm /
//                       native_linux_vm — the M3.2 fields, plus
//                       `revocation.holder`: the in-guest holder's record
//                       with its vsock-hop observation);
// - M3.3-<host>-nextest.txt  the teed `--no-capture` transcript (the tier's
//                       test PASS, no `skip:` and no `skipping g1_` line, no
//                       `FAIL [`);
// - M3.3-<host>-run.json  the collection sidecar (a full-sha head, tree
//                       clean, the samples knob = the holder's observation
//                       count, the evidence file the runner required);
// - M3.3-pins.txt       `git log` bodies of the 3.3 code commits the rig
//                       leans on (every pinned sha, run id and observation
//                       the record cites present in its OWN body).
//
// The duty set is the UNION over both tiers: every `G1.avf.*` and
// `G1.firecracker.*` criterion plus `P3-29-32.pins` must be present and
// evaluated — omitting a tier's transcripts cannot erase its rows.
//
//   node tools/gortyn-m33/validate-m33-evidence.mjs               # check the committed record
//   node tools/gortyn-m33/validate-m33-evidence.mjs --assemble    # print the derived record line
//   node tools/gortyn-m33/validate-m33-evidence.mjs --self-test   # hermetic
//     [--record FILE] [--transcripts DIR]
//
// Exit 0 on success, 1 on a failed check, 2 on a usage error. Not in gate.sh
// or CI (node is not a gate prerequisite); registered as the panoptest
// `m33-evidence` suite in the `evidence` gate so "did it run" is recorded.
// Zero-dependency; node >= 18.

import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import {
  G1_EVIDENCE_MUTATIONS, SHA, SKIP_LINE, SKIPPING_LINE, checkG1Evidence, checkNextestTranscript, checkPins,
  checkSidecar, compareRecord, g1Criteria, g1Derivation, nearestRank, readJson, readText, syntheticG1Evidence,
} from "../gortyn-evidence/g1-criteria.mjs";

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..");
const DEFAULTS = {
  record: join(REPO, "docs/prds/gortyn/results/M3.3.jsonl"),
  transcripts: join(REPO, "docs/prds/gortyn/results/transcripts"),
};
const PINS_FILE = "M3.3-pins.txt";
const HOLDER_KIND = "in-guest node holder over the workspace share";
const HOLDER_DIR = "/workspace/g1-holder";
// The two VM tiers, keyed by the `tier` label the rig records. `kind` is
// the backend kind the launch must have answered (the rig asserts it; the
// record re-checks it — a container-tier run cannot pose as a VM leg).
const TIERS = {
  avf: {
    host: "thor", kind: "native_macos_vm", evidence: "g1-avf.json",
    test: "ssh_e2e::g1_macos::g1_avf_clone_push_refusal_and_revocation",
    wording: { idPrefix: "G1.avf.", sandbox: "a DnsAllowList AVF micro-VM sandbox (launch kind native_macos_vm)", plumbingNote: "the two files reached the guest by the SshClientFiles control frame into the /run/proxenos tmpfs and the agent socket is the guest relay over vsock 52007" },
  },
  firecracker: {
    host: "odin", kind: "native_linux_vm", evidence: "g1-firecracker.json",
    test: "ssh_e2e::g1::g1_firecracker_clone_push_refusal_and_revocation",
    wording: { idPrefix: "G1.firecracker.", sandbox: "a DnsAllowList Firecracker micro-VM sandbox (launch kind native_linux_vm)", plumbingNote: "the two files reached the guest by the SshClientFiles control frame into the /run/proxenos tmpfs and the agent socket is the guest relay over the v.sock_52007 mux" },
  },
};
const TIER_ORDER = ["avf", "firecracker"];
// The 3.3 commits the rig leans on (P3-29a..P3-32a on gortyn/3.3-vm-backends),
// each with the witnesses its own body records: nextest run ids of the
// Linux-only tests proved to RUN on odin, or the phrases of a local splice
// proof / an in-VM observation.
const PINS = [
  { sha: "4533dfd", item: "P3-29a the guest SSH-agent relay arm (vsock 52007)", proofs: ["13b2f3c3"] },
  { sha: "e087bf1", item: "P3-29b the SshClientFiles frame (tag 17) + the guest handler", proofs: ["7786f4df"] },
  { sha: "fd5a2aa", item: "P3-30d one SSH-agent broker for every Unix backend; the Windows-only registry door", observations: ["two local splices, each red", "the door made platform-blind (`requested.then(..)`) → the registry table fails on macos"] },
  { sha: "c31d8b1", item: "P3-30a the AVF listener (52007) behind the create-plan seam", observations: ["three local splices, each red", "the 52007 push removed from `listener_ports()` → the listener-set and gate tables fail"] },
  { sha: "e0d4d5a", item: "P3-30b the Firecracker mux (v.sock_52007) + the landlock RW run dir", proofs: ["3c75bda3"] },
  { sha: "50e9184", item: "P3-30c the /run/proxenos tmpfs + plan_plumbing on both VM tiers + the frame at step 5b", proofs: ["298495f1", "06dbc44b"] },
  { sha: "33b5b23", item: "P3-31 both VM images (openssh-client, the Include, the entrypoint symlink, the AVF run-dir mountpoint)", proofs: ["ecc4c146", "d0b7b078"], observations: ["`scripts/gate.sh avf` green on the rebuilt image", "inside a booted avf vm on thor", "inside a booted firecracker vm on odin"] },
  { sha: "621a2e3", item: "P3-32a the tier-parameterized G1 rig + the in-guest holder", proofs: ["ecc4c146", "d0b7b078", "209be50a", "c23fc812"] },
];
// M3.3 is evaluated as a whole: the union over both tiers plus the pins.
const CRITERIA = [
  ...TIER_ORDER.flatMap((t) => ["clone-push", "plumbing", "refusal", "revocation", "broker-audit"].map((c) => `${TIERS[t].wording.idPrefix}${c}`)),
  "P3-29-32.pins",
];

function parseArgs(argv) {
  const opts = { ...DEFAULTS, selfTest: false, assemble: false };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--self-test") opts.selfTest = true;
    else if (a === "--assemble") opts.assemble = true;
    else if (a.startsWith("--") && a.slice(2) in DEFAULTS && i + 1 < argv.length) opts[a.slice(2)] = resolve(argv[++i]);
    else { console.error("usage: validate-m33-evidence.mjs [--assemble | --self-test] [--record F] [--transcripts D]"); process.exit(2); }
  }
  return opts;
}

/// The in-guest holder's record: the instrument that held the connection
/// across the revoke (its four facts are the shared body's `revocation`
/// fields), plus its timed SSHSIG loop — an OBSERVATION of the relay + the
/// vsock hop, recomputed here so the recorded percentiles are honest, never
/// a criterion (G3 stays the container-tier proposal until 3.4).
function checkHolder(tier, g1, samplesKnob, fail) {
  const holder = g1.revocation?.holder;
  if (!holder || typeof holder !== "object") { fail(`${tier}: revocation.holder missing (the VM tiers hold the connection from inside the guest)`); return null; }
  if (holder.kind !== HOLDER_KIND) fail(`${tier}: holder kind ${JSON.stringify(holder.kind)}, not ${JSON.stringify(HOLDER_KIND)}`);
  if (holder.guest_dir !== HOLDER_DIR) fail(`${tier}: holder guest_dir ${JSON.stringify(holder.guest_dir)}, not ${HOLDER_DIR}`);
  const obs = holder.g3_observation;
  if (!obs || typeof obs !== "object") { fail(`${tier}: holder g3_observation missing`); return null; }
  const v = Array.isArray(obs.samples_us) ? obs.samples_us : (fail(`${tier}: holder observation samples missing`), []);
  if (!Number.isInteger(obs.n) || obs.n < 1 || v.length !== obs.n) fail(`${tier}: holder observation has ${v.length} samples, n = ${obs.n}`);
  if (!v.every((x) => Number.isFinite(x) && x > 0)) fail(`${tier}: a holder observation sample is not a positive number`);
  const stats = v.length ? { p50_us: nearestRank(v, 0.5), p95_us: nearestRank(v, 0.95), max_us: Math.max(...v) } : null;
  if (stats) for (const k of ["p50_us", "p95_us", "max_us"]) {
    if (!Number.isFinite(obs[k]) || Math.abs(stats[k] - obs[k]) > 1e-6) fail(`${tier}: the holder's ${k} ${obs[k]} != nearest-rank over its samples ${stats[k]}`);
  }
  if (samplesKnob !== obs.n) fail(`${tier}: sidecar samples knob ${samplesKnob} != the holder's observation count ${obs.n}`);
  return { kind: holder.kind, guest_dir: holder.guest_dir, g3_observation: { n: obs.n, ...stats, percentile: "nearest-rank (recomputed)", note: "the in-guest relay + the vsock hop + the broker per SSHSIG; an observation, not a criterion" } };
}

// One tier's leg: the evidence, the nextest transcript, the sidecar.
function deriveTier(tier, transcripts, host, fail) {
  const spec = TIERS[tier];
  const prefix = `M3.3-${host}`;
  const g1 = readJson(join(transcripts, `${prefix}-${spec.evidence}`), fail, `${tier} G1 evidence`);
  const run = readJson(join(transcripts, `${prefix}-run.json`), fail, `${tier} run sidecar`);
  const nextest = readText(join(transcripts, `${prefix}-nextest.txt`), fail, `${tier} nextest transcript`);
  if (!g1 || !run) return null;
  if (g1.tier !== tier) fail(`${tier}: the evidence records tier ${JSON.stringify(g1.tier)}`);
  if (g1.launch_kind !== spec.kind) fail(`${tier}: launch kind ${JSON.stringify(g1.launch_kind)}, not ${spec.kind} (a ${spec.kind} launch is the tier)`);
  const nextestRunId = checkNextestTranscript(nextest, [spec.test], fail, [SKIP_LINE, SKIPPING_LINE]);
  const { head, samplesKnob } = checkSidecar(run, fail);
  if (!(Array.isArray(run.evidence_files) && run.evidence_files.includes(spec.evidence))) fail(`${tier}: sidecar evidence_files ${JSON.stringify(run.evidence_files)} does not name ${spec.evidence}`);
  const facts = checkG1Evidence(g1, fail);
  const holder = checkHolder(tier, g1, samplesKnob, fail);
  return {
    block: {
      host: run.host, evidence_prefix: prefix,
      evidence_files: [`${prefix}-${spec.evidence}`, `${prefix}-nextest.txt`, `${prefix}-run.json`],
      nextest_run_id: nextestRunId, head, test: spec.test, launch_kind: g1.launch_kind,
      sandbox: { id: g1.sandbox_id, recipe_content_hash: g1.recipe_content_hash },
      g1: g1Derivation(g1, facts),
      holder,
    },
    hostLine: `${tier === "avf" ? "AVF" : "Firecracker"}: ${run.host} (${run.os}, ${run.kernel}); ${run.rustc}; ${run.cargo_nextest}; ${run.ssh}; collection ${run.started} → ${run.ended}`,
    pinClause: `the ${tier === "avf" ? "AVF" : "Firecracker"} leg at ${head} (nextest ${nextestRunId}; the tree the sidecar records, clean)`,
    criteria: g1Criteria(g1, facts, spec.wording),
    date: String(run.started ?? "").slice(0, 10),
    shortHead: head.slice(0, 7),
  };
}

// Derive everything the record says from the transcripts. Every check pushes
// a line to `problems`; the derived `record` is meaningful only when the list
// stays empty.
export function derive(transcripts, hosts = {}) {
  const problems = [];
  const fail = (m) => problems.push(m);
  const legs = {};
  for (const tier of TIER_ORDER) legs[tier] = deriveTier(tier, transcripts, hosts[tier] ?? TIERS[tier].host, fail);
  const pins = readText(join(transcripts, PINS_FILE), fail, "3.3 pins transcript");
  if (TIER_ORDER.some((t) => !legs[t])) return { problems, record: null };
  const pinsFound = checkPins(pins, PINS, fail, "3.3 pin");

  const dates = TIER_ORDER.map((t) => legs[t].date).sort();
  const record = {
    hypothesis: "M3.3",
    run_id: `M3.3-${dates[dates.length - 1]}-${TIER_ORDER.map((t) => `${t}@${legs[t].shortHead}`).join("+")}`,
    host: TIER_ORDER.map((t) => legs[t].hostLine).join(" | "),
    pin: `The 3.3 VM backends (the guest relay arm, the SshClientFiles frame, the AVF 52007 listener, the Firecracker v.sock_52007 mux, the /run/proxenos tmpfs, both rebuilt images): ${TIER_ORDER.map((t) => legs[t].pinClause).join("; ")}. The unit halves are the 3.3 pins listed under P3-29-32.pins.`,
    derivation: {
      validator: "tools/gortyn-m33/validate-m33-evidence.mjs (--assemble derives this line; the default mode re-derives and compares); the G1 body is tools/gortyn-evidence/g1-criteria.mjs, shared with M3.2",
      pins_file: PINS_FILE,
      tiers: Object.fromEntries(TIER_ORDER.map((t) => [t, legs[t].block])),
      pins: pinsFound,
    },
    criteria: [
      ...TIER_ORDER.flatMap((t) => legs[t].criteria),
      { id: "P3-29-32.pins", expected: "the 3.3 commits the rig leans on (the guest relay arm, the frame, the daemon un-gate, both VM listeners, the run dir + delivery, both images, the tier-parameterized rig) are on the branch with their discriminate proofs or in-VM observations in their own bodies", actual: pinsFound.map((p) => `${p.sha.slice(0, 7)} ${p.item}`).join("; "), pass: true, status: "evaluated" },
    ],
    verdict: "MET — G1 evaluated on both VM tiers (AVF on thor, Firecracker on odin): the clone/push, the plumbing, the refusal, the per-request revocation on a held in-guest connection and the broker audit, each inside a booted VM through the guest relay and the frame-delivered client files; HCS refuses the directive typed; G3 stays the container-tier proposal (the in-guest observations are recorded, not judged)",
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
  const hosts = {};
  for (const t of TIER_ORDER) {
    const prefix = rec?.derivation?.tiers?.[t]?.evidence_prefix;
    if (typeof prefix === "string" && prefix.startsWith("M3.3-")) hosts[t] = prefix.slice("M3.3-".length);
  }
  const { problems, record: want } = derive(opts.transcripts, hosts);
  if (!want) return problems;
  compareRecord(rec, want, "M3.3", CRITERIA, (m) => problems.push(m));
  return problems;
}

// Hermetic: a synthetic two-tier transcript set that assembles and
// validates, then one mutation per check that must fail — the M3.2 families
// on each tier, plus the tier-omission, the kind mismatch, the tier label,
// the holder's record, the `skipping` self-skip shape and the sidecar's
// evidence list.
function selfTest() {
  const root = mkdtempSync(join(tmpdir(), "m33-"));
  const T = join(root, "t");
  const w = (p, s) => { mkdirSync(dirname(join(root, p)), { recursive: true }); writeFileSync(join(root, p), typeof s === "string" ? s : JSON.stringify(s)); };
  const HEADS = { avf: "0123456789abcdef0123456789abcdef01234567", firecracker: "89abcdef0123456789abcdef0123456789abcdef" };
  const IDS = { avf: "c58409dd-5ae4-477d-b7c6-f2da53231918", firecracker: "0f3a2b1c-1111-4222-8333-444455556666" };
  const samples = [900, 910, 920, 930, 940, 950, 960, 970, 980, 990];
  const holder = () => ({ kind: HOLDER_KIND, guest_dir: HOLDER_DIR, holder_log: "", g3_observation: { n: 10, p50_us: nearestRank(samples, 0.5), p95_us: nearestRank(samples, 0.95), max_us: Math.max(...samples), samples_us: [...samples], note: "observation" } });
  const g1 = (tier) => syntheticG1Evidence({ tier, launch_kind: TIERS[tier].kind, revocation: { ...syntheticG1Evidence().revocation, holder: holder() } });
  const nextest = (tier) => ` Nextest run ID ${IDS[tier]} with nextest profile: default\n        PASS [  11.275s] (1/1) proxenos-daemon::integration ${TIERS[tier].test}\n     Summary [  11.276s] 1 test run: 1 passed, 190 skipped\n`;
  const run = (tier, over = {}) => ({ head: HEADS[tier], tree_clean: true, dirty: [], host: TIERS[tier].host, os: tier === "avf" ? "macos" : "linux", kernel: tier === "avf" ? "Darwin 25.6.0" : "Linux 7.1", rustc: "rustc 1.98.0", cargo_nextest: "cargo-nextest 0.9", ssh: "OpenSSH_10.3", started: tier === "avf" ? "2026-09-09T18:43:42Z" : "2026-09-09T20:00:00Z", ended: "2026-09-09T20:01:00Z", knobs: { PROXENOS_BASELINE_SAMPLES: 10 }, evidence_files: [TIERS[tier].evidence], ...over });
  // Independent witnesses, not computed from the validator's requirement map.
  const pinBodies = [
    ["4533dfd", "Tests proved to RUN on odin uncaptured, nextest run 13b2f3c3-875d-48d3-a9f4-6bab488b8b1f, 4/4 pass."],
    ["e087bf1", "Proof: the four frame tests RAN on odin (nextest run 7786f4df-2416-4e02-a8e9-ce129775bcf4)."],
    ["fd5a2aa", "Proof: two local splices, each red, the tree restored from the index:\nthe door made platform-blind (`requested.then(..)`) → the registry table\nfails on macOS."],
    ["c31d8b1", "Proof: three local splices, each red: the 52007 push removed from\n`listener_ports()` → the listener-set AND gate tables fail."],
    ["e0d4d5a", "The four pins proved to RUN on odin (nextest run `3c75bda3-008f-4fc1-b371-61db06cab312`, 4/4)."],
    ["50e9184", "The FC pins proved to RUN on odin (runs `298495f1-063f-48d0-b5c6-4eb5797ec59b` 2/2 and `06dbc44b-16e4-40c8-a69c-f2d5f1aaa1f6` 1/1)."],
    ["33b5b23", "`scripts/gate.sh avf` GREEN on the rebuilt image. Inside a BOOTED AVF VM on thor (nextest run ecc4c146-fed3-4f65-bf99-e8520ced058a). Inside a BOOTED Firecracker VM on odin (nextest run d0b7b078-aca5-4a78-95b5-6c0fb8b1e9bd)."],
    ["621a2e3", "thor, AVF (nextest ecc4c146-fed3-4f65-bf99-e8520ced058a); odin, Firecracker (nextest d0b7b078-aca5-4a78-95b5-6c0fb8b1e9bd; first green 209be50a-f9c8-452a-8308-01b7cd688314); the splice red on both (nextest c23fc812-0d97-4fde-a050-162ecf2d2d3c)."],
  ];
  const pins = () => pinBodies.map(([sha, body]) => `${sha}${"0".repeat(33)}\n${body}\n----\n`).join("");
  const file = (tier, what) => `t/M3.3-${TIERS[tier].host}-${what}`;
  const base = () => {
    rmSync(root, { recursive: true, force: true });
    for (const tier of TIER_ORDER) {
      w(file(tier, TIERS[tier].evidence), g1(tier)); w(file(tier, "nextest.txt"), nextest(tier)); w(file(tier, "run.json"), run(tier));
    }
    w(`t/${PINS_FILE}`, pins());
    const { problems, record } = derive(T);
    if (problems.length) throw new Error(`self-test: the clean fixture does not derive: ${JSON.stringify(problems)}`);
    w("record.jsonl", `${JSON.stringify(record)}\n`);
    return record;
  };
  const opts = { record: join(root, "record.jsonl"), transcripts: T };
  const expectFail = (label, needle) => { const p = validate(opts); if (!p.some((m) => m.includes(needle))) throw new Error(`self-test: ${label} was not refused (problems: ${JSON.stringify(p)})`); };
  const editRecord = (f) => { const r = JSON.parse(readFileSync(opts.record, "utf8")); w("record.jsonl", `${JSON.stringify(f(r) ?? r)}\n`); };
  const editG1 = (tier, edit) => { const g = g1(tier); edit(g); w(file(tier, TIERS[tier].evidence), g); };
  try {
    const clean = base();
    const p0 = validate(opts);
    if (p0.length) throw new Error(`self-test: the clean fixture failed: ${JSON.stringify(p0)}`);
    if (clean.criteria.length !== CRITERIA.length) throw new Error(`self-test: the clean record has ${clean.criteria.length} criteria, not ${CRITERIA.length}`);
    if (!clean.run_id.includes("avf@0123456") || !clean.run_id.includes("firecracker@89abcde")) throw new Error(`self-test: run_id does not name both heads: ${clean.run_id}`);
    let mutations = 0;
    for (const id of CRITERIA) {
      base(); editRecord((r) => { r.criteria = r.criteria.filter((c) => c.id !== id); });
      expectFail(`criterion ${id} deleted`, `missing required criterion ${id}`); mutations++;
    }
    base(); editRecord((r) => { r.criteria = []; }); expectFail("all criteria deleted", "missing required criterion"); mutations++;
    base(); editRecord((r) => { r.criteria[0].id = "G1.replacement"; }); expectFail("a required criterion replaced", "unknown criterion id G1.replacement"); mutations++;
    base(); editRecord((r) => { r.criteria.find((c) => c.id === "G1.firecracker.revocation").id = "G1.avf.revocation"; }); expectFail("a Firecracker row relabelled as AVF", "duplicate criterion id G1.avf.revocation"); mutations++;
    // Tier omission: a whole tier's transcripts gone cannot erase its rows.
    for (const tier of TIER_ORDER) {
      base(); rmSync(join(T, `M3.3-${TIERS[tier].host}-${TIERS[tier].evidence}`)); expectFail(`${tier} evidence omitted`, `${tier} G1 evidence missing`); mutations++;
      base(); rmSync(join(T, `M3.3-${TIERS[tier].host}-run.json`)); expectFail(`${tier} sidecar omitted`, `${tier} run sidecar missing`); mutations++;
      base(); rmSync(join(T, `M3.3-${TIERS[tier].host}-nextest.txt`)); expectFail(`${tier} nextest transcript omitted`, `${tier} nextest transcript missing`); mutations++;
    }
    base(); editRecord((r) => { delete r.derivation.tiers.firecracker; r.criteria = r.criteria.filter((c) => !c.id.startsWith("G1.firecracker.")); }); expectFail("the Firecracker block dropped from the record", "missing required criterion G1.firecracker.clone-push"); mutations++;
    // Kind / tier mismatch: a container-tier run posing as a VM leg.
    for (const tier of TIER_ORDER) {
      base(); editG1(tier, (g) => { g.launch_kind = "native_linux"; }); expectFail(`${tier} launch kind is the container's`, `${tier}: launch kind "native_linux"`); mutations++;
      base(); editG1(tier, (g) => { g.launch_kind = TIERS[tier === "avf" ? "firecracker" : "avf"].kind; }); expectFail(`${tier} launch kind is the other VM tier's`, `${tier}: launch kind`); mutations++;
      base(); editG1(tier, (g) => { g.tier = "container"; }); expectFail(`${tier} evidence labelled container`, `${tier}: the evidence records tier "container"`); mutations++;
    }
    // The holder's record.
    base(); editG1("avf", (g) => { delete g.revocation.holder; }); expectFail("holder missing", "revocation.holder missing"); mutations++;
    base(); editG1("firecracker", (g) => { g.revocation.holder.kind = "host-side raw client"; }); expectFail("holder is not the in-guest instrument", "holder kind"); mutations++;
    base(); editG1("avf", (g) => { g.revocation.holder.guest_dir = "/tmp/holder"; }); expectFail("holder rendezvous elsewhere", "holder guest_dir"); mutations++;
    base(); editG1("firecracker", (g) => { g.revocation.holder.g3_observation.samples_us[9] = 5000; }); expectFail("the observation's p95 sample edited (index 9: nearest-rank p95 at N = 10 is the largest)", "p95_us"); mutations++;
    for (const k of ["p50_us", "p95_us", "max_us"]) {
      base(); editG1("avf", (g) => { delete g.revocation.holder.g3_observation[k]; }); expectFail(`holder ${k} missing`, `holder's ${k}`); mutations++;
      base(); editG1("avf", (g) => { g.revocation.holder.g3_observation[k] = "not a number"; }); expectFail(`holder ${k} nonnumeric`, `holder's ${k}`); mutations++;
      base(); editG1("avf", (g) => { const obs = g.revocation.holder.g3_observation; obs[k] = String(obs[k]); }); expectFail(`holder ${k} is a numeric string`, `holder's ${k}`); mutations++;
    }
    base(); editG1("avf", (g) => { g.revocation.holder.g3_observation.n = 9; }); expectFail("the observation count disagrees with its samples", "samples, n = 9"); mutations++;
    base(); w(file("avf", "run.json"), run("avf", { knobs: {} })); expectFail("sidecar samples knob missing", "samples knob undefined != the holder's observation count 10"); mutations++;
    base(); { const r = run("firecracker"); delete r.knobs; w(file("firecracker", "run.json"), r); } expectFail("sidecar knobs missing", "samples knob undefined != the holder's observation count 10"); mutations++;
    base(); w(file("avf", "run.json"), run("avf", { knobs: { PROXENOS_BASELINE_SAMPLES: "10" } })); expectFail("sidecar samples knob is a numeric string", "samples knob 10 != the holder's observation count 10"); mutations++;
    base(); w(file("avf", "run.json"), run("avf", { knobs: { PROXENOS_BASELINE_SAMPLES: 30 } })); expectFail("the sidecar's samples knob != the holder's count", "samples knob 30 != the holder's observation count 10"); mutations++;
    base(); editG1("avf", (g) => { g.revocation.holder.g3_observation.samples_us[0] = -1; }); expectFail("a non-positive observation sample", "not a positive number"); mutations++;
    // The nextest transcript, both self-skip shapes.
    base(); w(file("avf", "nextest.txt"), `${nextest("avf")}skip: g1_avf_clone_push_refusal_and_revocation: PROXENOS_LIVE_AVF_TESTS not set\n`); expectFail("a skip: line in the AVF log", "carries a skip: line"); mutations++;
    base(); w(file("firecracker", "nextest.txt"), `${nextest("firecracker")}skipping g1_firecracker_clone_push_refusal_and_revocation: LaunchRecipe failed: unavailable\n`); expectFail("a skipping line in the Firecracker log", "carries a skipping line"); mutations++;
    base(); w(file("firecracker", "nextest.txt"), `${nextest("firecracker")}        FAIL [   1.0s] (1/1) proxenos-daemon::integration x\n`); expectFail("a FAIL line in the log", "carries a FAIL line"); mutations++;
    base(); w(file("avf", "nextest.txt"), nextest("avf").replace(TIERS.avf.test, TIERS.firecracker.test)); expectFail("the AVF log carries the Firecracker test's PASS line", `no PASS line for ${TIERS.avf.test}`); mutations++;
    base(); w(file("avf", "nextest.txt"), nextest("avf").replace(IDS.avf, "c58409dd-5ae4-477d-b7c6-f2da5323191")); expectFail("a malformed run id", "malformed nextest run id"); mutations++;
    base(); w(file("firecracker", "nextest.txt"), nextest("firecracker").replace(IDS.firecracker, `${IDS.firecracker}garbage`)); expectFail("a run id with trailing garbage", "malformed nextest run id"); mutations++;
    // The sidecars.
    base(); w(file("firecracker", "run.json"), run("firecracker", { head: "fedcba9876543210fedcba9876543210fedcba98" })); expectFail("sidecar HEAD != the record's pin", "run_id"); mutations++;
    base(); w(file("avf", "run.json"), run("avf", { head: [HEADS.avf] })); expectFail("sidecar HEAD is an array", "sidecar head is not a full sha"); mutations++;
    for (const key of ["host", "os", "kernel", "rustc", "cargo_nextest", "ssh", "started", "ended"]) {
      base(); const r = run("avf"); r[key] = [r[key]]; w(file("avf", "run.json"), r); expectFail(`sidecar ${key} is an array`, `sidecar ${key} must be a string`); mutations++;
    }
    base(); w(file("avf", "run.json"), run("avf", { tree_clean: false })); expectFail("sidecar dirty", "tree_clean is false"); mutations++;
    base(); w(file("firecracker", "run.json"), run("firecracker", { dirty: ["crates/proxenos-sandbox/src/lib.rs"] })); expectFail("sidecar clean flag over a dirty list", "sidecar dirty lists 1 path(s)"); mutations++;
    base(); { const r = run("avf"); delete r.dirty; w(file("avf", "run.json"), r); } expectFail("sidecar dirty list missing", "sidecar dirty is undefined, not a list"); mutations++;
    base(); w(file("avf", "run.json"), run("avf", { evidence_files: ["g1.json"] })); expectFail("the sidecar required the container evidence", "does not name g1-avf.json"); mutations++;
    // The G1 body's mutations, on each tier.
    for (const tier of TIER_ORDER) {
      for (const [label, edit, needle] of G1_EVIDENCE_MUTATIONS) {
        base(); editG1(tier, edit); expectFail(`${tier}: ${label}`, needle); mutations++;
      }
    }
    // The record's prose and provenance.
    base(); editRecord((r) => { const c = r.criteria.find((x) => x.id === "G1.firecracker.revocation"); c.actual = c.actual.replace("identical 13→5", "identical 13→14"); }); expectFail("prose disagreeing with the derivation", "G1.firecracker.revocation actual disagrees"); mutations++;
    base(); editRecord((r) => { r.criteria.find((x) => x.id === "G1.avf.clone-push").pass = false; }); expectFail("a pass flag flipped", "pass is false, derived true"); mutations++;
    base(); editRecord((r) => { r.host = "Windows other-host, bogus time and toolchain"; }); expectFail("wrong host provenance", "host disagrees"); mutations++;
    base(); editRecord((r) => { r.pin += " The tree was dirty."; }); expectFail("pin prose contradicts the sidecar", "pin disagrees"); mutations++;
    base(); editRecord((r) => { r.verdict = "MET — G1 evaluated on the container tier"; }); expectFail("the verdict reworded", "verdict"); mutations++;
    base(); editRecord((r) => { r.derivation.tiers.avf.launch_kind = "native_linux"; }); expectFail("the derivation's launch kind edited", "derivation disagrees"); mutations++;
    // The pins: witnesses bound to their own commit body.
    for (const token of ["00000000-0000-0000-0000-13b2f3c3", "13b2f3c3-invalid", "13b2f3c3-875d-48d3-a9f4-6bab488b8b1f-extra", "λ13b2f3c3-875d-48d3-a9f4-6bab488b8b1f"]) {
      base(); w(`t/${PINS_FILE}`, pins().replace("13b2f3c3-875d-48d3-a9f4-6bab488b8b1f", token)); expectFail(`proof prefix inside ${token}`, "4533dfd lacks proof run 13b2f3c3"); mutations++;
    }
    base(); w(`t/${PINS_FILE}`, pins().split("\n").filter((line) => SHA.test(line)).join("\n")); expectFail("all 3.3 proof bodies missing", "lacks proof run"); mutations++;
    for (const proof of ["13b2f3c3", "7786f4df", "3c75bda3", "298495f1", "06dbc44b", "ecc4c146", "d0b7b078", "209be50a", "c23fc812"]) {
      base(); w(`t/${PINS_FILE}`, pins().replaceAll(proof, "deleted")); expectFail(`3.3 proof ${proof} missing`, `lacks proof run ${proof}`); mutations++;
    }
    base(); w(`t/${PINS_FILE}`, pins().replace("13b2f3c3", "deleted") + "\n13b2f3c3\n"); expectFail("a 3.3 proof moved into another commit", "4533dfd lacks proof run 13b2f3c3"); mutations++;
    base(); w(`t/${PINS_FILE}`, pins().replace("the 52007 push removed from", "the 52007 push kept in")); expectFail("a local splice observation contradicted", "c31d8b1 lacks image observation"); mutations++;
    base(); w(`t/${PINS_FILE}`, pins().replace("Inside a BOOTED Firecracker VM on odin", "Inside a BOOTED Firecracker VM nowhere")); expectFail("an in-VM observation contradicted", "33b5b23 lacks image observation"); mutations++;
    base(); w(`t/${PINS_FILE}`, pins().replace(`621a2e3${"0".repeat(33)}`, `621a2e3${"1".repeat(33)}`) + pins()); expectFail("a pin occurring twice", "must occur exactly once"); mutations++;
    if (mutations !== 168) throw new Error(`self-test: ${mutations} mutations, expected 168`);
    console.log(`self-test: the clean two-tier fixture assembles, validates, and ${mutations} mutations are refused`);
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
  console.log(`M3.3 evidence: ${opts.record} re-derives from its transcripts`);
}
