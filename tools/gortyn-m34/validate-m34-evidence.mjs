#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/3.4 S9b — the M3.4 validator: the committed record re-derives from
// its transcripts (default), `--assemble` derives the record line from the
// transcripts, `--self-test` proves the checks discriminate.
//
// M3.4 is the phase close's evidence: the fleet at grant seq 4 (F1), mac-dev
// armed `off → on` (ARM), the dogfood push through the brokered door on the
// AVF seat at `on` and the container seat at `off` (DOGFOOD.*), the one
// destination-shaped denial the plane refused at `on` (G4), the G3 latency
// bracket re-measured at both postures (D5), G1 per backend recorded from
// M3.2/M3.3 and ratified on the fleet, the S9a pins, and the Checkpoint's
// inputs recorded. Every fleet criterion is read from ONE paged all-kinds
// harvest per seat (`harvest-m34.mjs`, paged until a SHORT page — the reader
// appends rows of its own, so an empty page never comes) joined on CHAIN
// ORDER (`joins.mjs`):
// exec brackets by `argv_hash`, a verdict row by adjacency to the sign it
// judged, egress by `event_id`, the close row's request count — never a wall
// clock, never a cross-witness (the conjunction-across-queries trap: every
// conjunct of a criterion is read from the row it judges).
//
// Transcripts (`docs/prds/gortyn/results/transcripts/`, the `M3.4-` prefix):
//   g3 leg (odin, the rig):   M3.4-odin-g3.json · -g3-nextest.txt · -g3-run.json · -g3-host.txt
//   seat legs (thor = mac-dev at `on`, odin = odin-dev at `off`):
//     M3.4-<host>-audit.jsonl   the harvest (contiguous sequences, all kinds)
//     M3.4-<host>-driver.json   the `recipe launch --exec` record (one session)
//     M3.4-<host>-driver-delete.json  the delete's SECOND launch (one step): the
//                               host-side ls-remote falls between the push and
//                               the delete in chain order (the first sandbox's
//                               destroy precedes this one's create)
//     M3.4-<host>-recipe.json   `recipe get` of the launched recipe (it renders no
//                               content hash: the launches' recipe.launched rows
//                               bind it by id and carry the hash)
//     M3.4-<host>-facts.json    the operator-recorded facts (step roles, keys,
//                               the GitHub fps, the fresh G4 host fp, the
//                               host-side ls-remote sha, the branch)
//     M3.4-<host>-run.json      the seat sidecar (full head, proxd_current)
//     M3.4-thor-backends.json   the pre-arm `backend list`
//   f1 leg (imported from the ceremony session):
//     M3.4-f1-set-installed-mac-dev.jsonl · -posture-resolved-mac-dev.json ·
//     -verify-set-4.json · -github-meta.json · -tag98-after-mac-dev.json ·
//     -fingerprints.txt · -ceremony.txt · -run.json
//   pins: M3.4-pins.txt (git log %H + body of the S9a/S9b commits)
// Every `M3.4-*` payload on disk is claimed by exactly ONE sidecar
// (`*-run.json`), and the record carries a content root over the exact set.
//
// Verdict three-valued (M2.4's rule): FAIL when a hard criterion is unmet;
// FINDINGS when only the proposed G3 bracket is unmet (retained, never
// moved); PASS otherwise. CHECKPOINT.inputs is recorded, never gated.
//
// Zero-dependency; node >= 18.

import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, lstatSync, readFileSync, readdirSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import {
  SHA, SKIP_LINE, SKIPPING_LINE, checkNextestTranscript, checkPins, checkSidecar, nearestRank, readJson, readText,
} from "../gortyn-evidence/g1-criteria.mjs";
import { validate as validateM32 } from "../gortyn-m32/validate-m32-evidence.mjs";
import { validate as validateM33 } from "../gortyn-m33/validate-m33-evidence.mjs";
import {
  bindRow, bootBoundaries, connectChains, connections, execBrackets, orderedRows, pairGrantToSign,
  planeChangesBetween, rowsInside,
} from "./joins.mjs";

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..");
const DEFAULTS = {
  record: join(REPO, "docs/prds/gortyn/results/M3.4.jsonl"),
  transcripts: join(REPO, "docs/prds/gortyn/results/transcripts"),
};
const PREFIX = "M3.4";
const PINS_FILE = `${PREFIX}-pins.txt`;
const G3_TEST = "ssh_e2e::g1::g3_brokered_sign_latency_vs_direct_upstream";
/// D5: ratify `< 5 ms` iff the `on` delta p95 is under this.
export const G3_BRACKET_US = 5000;
/// F1: every cert must outlive the close window.
const F1_CERT_FLOOR = "2026-10-01T19:26:11Z";
const F1_SEQ = 4;
const F1_RECORDS = 6;
/// The local backend kinds (`backend_kind_str`): a seat whose every backend
/// is one of these needs no audit step before arming (lens 3).
const LOCAL_BACKEND_KINDS = ["mlx", "lemonade", "vllm", "lm_studio", "llama_cpp"];
const SSH_AGENTC_REQUEST_IDENTITIES = 11;
const SSH_AGENTC_SIGN_REQUEST = 13;

/// The seat legs: the host prefix, the seat the daemon names itself as,
/// the posture the leg claims, the launch kind the driver must answer.
const SEATS = {
  thor: { seat: "mac-dev", posture: "on", kind: "native_macos_vm", tier: "AVF" },
  odin: { seat: "odin-dev", posture: "off", kind: "native_linux", tier: "container" },
};
const SEAT_ORDER = ["thor", "odin"];
/// The four named m34 sidecars. Other `*-run.json` files are payloads
/// (the g3 rig's m23-shape sidecar), never additional partition owners.
const LEGS = ["thor", "odin", "g3", "f1"];
/// The step roles of a seat's first launch (indexes into its `steps[]`);
/// `g4` on the armed seat only.
const LAUNCH_ROLES = ["ssh_add", "clone", "harness", "head"];
/// The step roles of the second launch (`M3.4-<host>-driver-delete.json`).
/// `--exec` steps share ONE session, so a delete inside the first launch
/// would leave no point between the push and the delete for the host-side
/// `ls-remote`; a second launch puts one there, provable by chain order
/// (the first sandbox's `sandbox.destroyed` < this one's `sandbox.created`)
/// rather than by a wall-clock sleep.
const DELETE_ROLES = ["delete"];

/// The S9a/S9b commits the record leans on, with the witnesses their own
/// bodies carry (panoptest run ids and nextest run ids as whole tokens).
const PINS = [
  { sha: "a6898b0d", item: "S9a the fleet-shaped verdict-refusal door pin (+ the D2 decoration): a covered key, an uncovered proved destination, grant.denied beside the refused row, no upstream", proofs: ["20260915-043418Z-43183-000000"], observations: ["agent/tests.rs:1345"] },
  { sha: "6923c01b", item: "S9a the P3-10 upstream-socket startup line, probe-connecting" },
  { sha: "ca45fe90", item: "S9b the G3 rig at posture on beside off — the verdict's cost in one run", proofs: ["82245a93"], observations: ["two hand-splices, each red"] },
];

export const CRITERIA = [
  "F1.seq4_ceremony",
  "ARM.mac_dev_on",
  "DOGFOOD.avf_on",
  "G4.denied_uncovered_destination",
  "DOGFOOD.container_off",
  "G3.ratification",
  "G1.per_backend",
  "P3-34.pins",
  "CHECKPOINT.inputs",
];
/// The one criterion whose red is a FINDING, not a FAIL (a proposed bracket).
const BRACKET_ONLY = ["G3.ratification"];
const RECORDED_ONLY = ["CHECKPOINT.inputs"];

function parseArgs(argv) {
  const opts = { ...DEFAULTS, selfTest: false, assemble: false };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--self-test") opts.selfTest = true;
    else if (a === "--assemble") opts.assemble = true;
    else if (a.startsWith("--") && a.slice(2) in DEFAULTS && i + 1 < argv.length) opts[a.slice(2)] = resolve(argv[++i]);
    else { console.error("usage: validate-m34-evidence.mjs [--assemble | --self-test] [--record F] [--transcripts D]"); process.exit(2); }
  }
  return opts;
}

// --- small helpers -----------------------------------------------------------

const b64 = (s) => (typeof s === "string" ? Buffer.from(s, "base64").toString("utf8") : "");
const fp = (s) => (typeof s === "string" && s !== "" ? (s.startsWith("SHA256:") ? s : `SHA256:${s}`) : "");
const sameSet = (a, b) => a.length === b.length && [...a].sort().every((x, i) => x === [...b].sort()[i]);
const shortHead = (h) => h.slice(0, 7);
const dateOf = (iso) => (typeof iso === "string" ? iso.slice(0, 10) : "");

function readJsonl(path, fail, what) {
  if (!existsSync(path)) { fail(`${what} missing: ${path}`); return null; }
  const out = [];
  const lines = readFileSync(path, "utf8").split("\n").filter((l) => l.trim() !== "");
  for (let i = 0; i < lines.length; i++) {
    try { out.push(JSON.parse(lines[i])); } catch (e) { fail(`${what} line ${i + 1} is not JSON: ${e.message}`); return null; }
  }
  return out;
}

/// The seat sidecar (the m34 shape; the m23 tool's `--samples` and nextest
/// fields do not apply to a fleet harvest): a full head, the promoted
/// bundle's sha as its prefix, the toolchain strings, the window.
export function checkSeatSidecar(run, fail, label) {
  if (!run || typeof run !== "object") { fail(`${label} sidecar is not an object`); return { head: "" }; }
  const head = typeof run.head === "string" ? run.head : "";
  if (!SHA.test(head)) fail(`${label} sidecar head is not a full sha: ${JSON.stringify(run.head)}`);
  for (const key of ["leg", "host", "os", "kernel", "ssh", "proxd_current", "started", "ended"]) {
    if (typeof run[key] !== "string" || run[key] === "") fail(`${label} sidecar ${key} must be a non-empty string`);
  }
  if (typeof run.proxd_current === "string" && head && !(run.proxd_current.length >= 7 && head.startsWith(run.proxd_current))) {
    fail(`${label} sidecar proxd_current ${JSON.stringify(run.proxd_current)} is not a prefix (>= 7) of head ${head}`);
  }
  if (run.tree_clean !== true) fail(`${label} sidecar tree_clean is ${JSON.stringify(run.tree_clean)}, not true`);
  if (!Array.isArray(run.dirty) || run.dirty.length !== 0) fail(`${label} sidecar dirty must be an empty list`);
  if (!Array.isArray(run.evidence_files) || run.evidence_files.length === 0 || !run.evidence_files.every((f) => typeof f === "string" && /^M3\.4-[A-Za-z0-9][A-Za-z0-9._-]*$/.test(f))) {
    fail(`${label} sidecar evidence_files must be a non-empty list of M3.4-* names`);
  }
  return { head };
}

/// One root over the exact file set (the M2.4 rule): each file hashed before
/// its name is framed, sorted names, so the boundary is unambiguous and the
/// root platform-independent.
export function evidenceContentRoot(dir, names) {
  const root = createHash("sha256");
  for (const name of [...names].sort()) {
    const fileHash = createHash("sha256").update(readFileSync(join(dir, name))).digest("hex");
    root.update(name); root.update("\0"); root.update(fileHash); root.update("\n");
  }
  return root.digest("hex");
}

/// Every M3.4 payload on disk is claimed by exactly ONE sidecar; every
/// claim exists; no symlinks. The pins transcript is the record's own
/// witness file, read directly, and stands outside the partition; the g3
/// rig's m23-shape sidecar (`M3.4-odin-g3-run.json`, its `evidence_files`
/// the rig's bare names) is a PAYLOAD of the g3 leg's m34 sidecar. Returns
/// the sorted payload set.
export function checkPartition(dir, sidecars, fail) {
  const onDisk = readdirSync(dir).filter((f) => f.startsWith(`${PREFIX}-`) && f !== PINS_FILE).sort();
  for (const f of onDisk) {
    if (lstatSync(join(dir, f)).isSymbolicLink()) fail(`${f} is a symlink`);
  }
  const sidecarNames = new Set(Object.keys(sidecars));
  const payloads = onDisk.filter((f) => !sidecarNames.has(f));
  const payloadSet = new Set(payloads);
  const owners = new Map();
  for (const [name, sc] of Object.entries(sidecars)) {
    for (const f of Array.isArray(sc?.evidence_files) ? sc.evidence_files : []) {
      if (sidecarNames.has(f)) { fail(`${name} claims the sidecar ${f} as a payload`); continue; }
      if (!payloadSet.has(f)) fail(`${name} claims ${f}, which is outside the payload set`);
      if (owners.has(f)) fail(`${f} is claimed by both ${owners.get(f)} and ${name}`);
      owners.set(f, name);
      if (!existsSync(join(dir, f))) fail(`${name} claims ${f}, which is not on disk`);
    }
  }
  for (const f of payloads) if (!owners.has(f)) fail(`${f} is on disk but claimed by no sidecar`);
  return payloads;
}

// --- the g3 leg ---------------------------------------------------------------

function checkG3Series(series, label, n, fail) {
  const legs = {};
  if (!series || typeof series !== "object") { fail(`G3 ${label}: series missing`); return { legs, delta: NaN }; }
  const samples = series.samples_us ?? {};
  for (const leg of ["brokered", "direct"]) {
    const v = Array.isArray(samples[leg]) ? samples[leg] : (fail(`G3 ${label} ${leg} samples missing`), []);
    if (v.length !== series.n || v.length < 2) fail(`G3 ${label} ${leg}: ${v.length} samples, series n = ${series.n}`);
    if (n != null && series.n !== n) fail(`G3 ${label}: n ${series.n} != the off series' ${n}`);
    if (!v.every((x) => Number.isFinite(x) && x > 0)) fail(`G3 ${label} ${leg}: a sample is not a positive number`);
    legs[leg] = v.length ? { p50: nearestRank(v, 0.5), p95: nearestRank(v, 0.95), max: Math.max(...v), n: v.length } : null;
    if (legs[leg] && Math.abs(legs[leg].p95 - Number(series[leg]?.p95)) > 1e-6) fail(`G3 ${label} ${leg}: the file's p95 ${series[leg]?.p95} != nearest-rank over its samples ${legs[leg].p95}`);
  }
  if (series.posture !== label) fail(`G3 ${label}: posture is ${JSON.stringify(series.posture)}`);
  if (series.served_sshsig_rows !== series.n) fail(`G3 ${label}: served sshsig rows ${series.served_sshsig_rows} != n ${series.n}`);
  const delta = legs.brokered && legs.direct ? legs.brokered.p95 - legs.direct.p95 : NaN;
  if (Number.isFinite(delta) && Math.abs(delta - Number(series.delta_p95_us)) > 1e-6) fail(`G3 ${label}: delta ${series.delta_p95_us} != recomputed ${delta}`);
  return { legs, delta };
}

function deriveG3(transcripts, fail) {
  const prefix = `${PREFIX}-odin-g3`;
  const g3 = readJson(join(transcripts, `${prefix}.json`), fail, "G3 evidence");
  const run = readJson(join(transcripts, `${prefix}-run.json`), fail, "G3 run sidecar");
  const nextest = readText(join(transcripts, `${prefix}-nextest.txt`), fail, "G3 nextest transcript");
  const hostLine = readText(join(transcripts, `${prefix}-host.txt`), fail, "G3 host line").trim();
  if (!g3 || !run) return null;
  const nextestRunId = checkNextestTranscript(nextest, [G3_TEST], fail, [SKIP_LINE, SKIPPING_LINE]);
  const { head, samplesKnob } = checkSidecar(run, fail);
  if (!Array.isArray(run.evidence_files) || !run.evidence_files.includes("g3.json")) fail("G3 sidecar evidence_files does not list g3.json");
  if (hostLine === "") fail("G3 host line is empty (the image the numbers came from)");
  const off = checkG3Series(g3, "off", null, fail);
  const on = checkG3Series(g3.on, "on", g3.n, fail);
  if (samplesKnob !== undefined && samplesKnob !== g3.n) fail(`sidecar samples knob ${samplesKnob} != G3 n ${g3.n}`);
  if (g3.on) {
    if (g3.on.grant_allowed_rows !== g3.on.n) fail(`G3 on: grant.allowed rows ${g3.on.grant_allowed_rows} != n ${g3.on.n}`);
    if (g3.on.posture_resolved_rows !== 1) fail(`G3 on: ${g3.on.posture_resolved_rows} grant.posture_resolved rows, not 1`);
    if (typeof g3.on.grant_id !== "string" || g3.on.grant_id === "") fail("G3 on: no grant_id");
  }
  const cost = Number.isFinite(off.delta) && Number.isFinite(on.delta) ? on.delta - off.delta : NaN;
  if (Number.isFinite(cost) && Math.abs(cost - Number(g3.verdict_cost_p95_us)) > 1e-6) fail(`G3 verdict cost ${g3.verdict_cost_p95_us} != recomputed ${cost}`);
  const pass = Number.isFinite(on.delta) && on.delta < G3_BRACKET_US;
  return {
    head, nextestRunId, hostLine, date: dateOf(run.started),
    block: { evidence_prefix: prefix, nextest_run_id: nextestRunId, head, host_line: hostLine, n: g3.n, key_fingerprints: { off: g3.key_fingerprint, on: g3.on?.key_fingerprint ?? null }, off: { ...off.legs, delta_p95_us: off.delta }, on: { ...on.legs, delta_p95_us: on.delta, grant_id: g3.on?.grant_id ?? null, grant_allowed_rows: g3.on?.grant_allowed_rows ?? null }, verdict_cost_p95_us: cost, bracket_us: G3_BRACKET_US, percentile: "nearest-rank (baselines.rs stats)" },
    criterion: {
      id: "G3.ratification",
      expected: `the broker's added sign latency at posture on (brokered p95 − direct p95, the same raw client and SSHSIG request, both legs through the rig's relay to the real ssh-agent, the daemon armed as a one-seat dev-software mesh member with a seq-1 signing set) is under ${G3_BRACKET_US} µs; the off series is the M3.2 comparability anchor and on − off is the verdict's own cost; ratified < 5 ms iff met, else RETAINED with the finding (D5)`,
      actual: `off: brokered p95 ${Math.round(off.legs.brokered?.p95)} µs / direct p95 ${Math.round(off.legs.direct?.p95)} µs / delta ${Math.round(off.delta)} µs; on: brokered p95 ${Math.round(on.legs.brokered?.p95)} µs / direct p95 ${Math.round(on.legs.direct?.p95)} µs / delta ${Math.round(on.delta)} µs; verdict cost (on − off) ${Math.round(cost)} µs (N = ${g3.n} per leg, nearest-rank; ${g3.on?.grant_allowed_rows ?? "?"} grant.allowed rows for ${g3.on?.n ?? "?"} served signatures); host ${hostLine}`,
      pass,
      status: "evaluated",
    },
  };
}

// --- the seat legs --------------------------------------------------------------

function readSeat(transcripts, host, fail) {
  const prefix = `${PREFIX}-${host}`;
  const rows = readJsonl(join(transcripts, `${prefix}-audit.jsonl`), fail, `${host} audit harvest`);
  const driver = readJson(join(transcripts, `${prefix}-driver.json`), fail, `${host} driver record`);
  const driverDelete = readJson(join(transcripts, `${prefix}-driver-delete.json`), fail, `${host} delete driver record`);
  const recipe = readJson(join(transcripts, `${prefix}-recipe.json`), fail, `${host} recipe`);
  const facts = readJson(join(transcripts, `${prefix}-facts.json`), fail, `${host} facts`);
  const run = readJson(join(transcripts, `${prefix}-run.json`), fail, `${host} seat sidecar`);
  const backends = host === "thor" ? readJson(join(transcripts, `${prefix}-backends.json`), fail, "thor pre-arm backend list") : null;
  if (!rows || !driver || !driverDelete || !recipe || !facts || !run || (host === "thor" && !backends)) return null;
  return { prefix, rows, driver, driverDelete, recipe, facts, run, backends };
}

/// The facts a seat leg's criteria are read against — the shape is closed
/// so a missing conjunct is a red, never an undefined that compares equal.
function checkFacts(facts, host, fail) {
  const spec = SEATS[host];
  if (facts.seat !== spec.seat) fail(`${host} facts: seat ${JSON.stringify(facts.seat)}, not ${spec.seat}`);
  if (facts.posture !== spec.posture) fail(`${host} facts: posture ${JSON.stringify(facts.posture)}, not ${spec.posture}`);
  if (!/^SHA256:[A-Za-z0-9+/]{43}$/.test(facts.key_fingerprint ?? "")) fail(`${host} facts: key_fingerprint is not an OpenSSH SHA256 fingerprint`);
  if (!Array.isArray(facts.github_fingerprints) || facts.github_fingerprints.length !== 3 || !facts.github_fingerprints.every((f) => /^SHA256:[A-Za-z0-9+/]{43}$/.test(f))) fail(`${host} facts: github_fingerprints must be GitHub's three SHA256 fingerprints`);
  if (typeof facts.branch !== "string" || !facts.branch.startsWith(`m34/${spec.seat}-`)) fail(`${host} facts: branch ${JSON.stringify(facts.branch)} is not m34/${spec.seat}-<run_id>`);
  if (!SHA.test(facts.ls_remote_sha ?? "")) fail(`${host} facts: ls_remote_sha is not a full sha`);
  const roles = facts.steps ?? {};
  const wanted = [...LAUNCH_ROLES, ...(host === "thor" ? ["g4"] : []), ...DELETE_ROLES];
  for (const r of wanted) if (!Number.isSafeInteger(roles[r])) fail(`${host} facts: steps.${r} is not a step index`);
  const deleteDriver = `${PREFIX}-${host}-driver-delete.json`;
  if (facts.delete_driver !== deleteDriver) fail(`${host} facts: delete_driver ${JSON.stringify(facts.delete_driver)} is not ${deleteDriver}`);
  if (host === "thor") {
    if (!/^SHA256:[A-Za-z0-9+/]{43}$/.test(facts.g4_host_key_fingerprint ?? "")) fail("thor facts: g4_host_key_fingerprint is not a SHA256 fingerprint");
    if ((facts.github_fingerprints ?? []).includes(facts.g4_host_key_fingerprint)) fail("thor facts: the G4 host key is one of GitHub's — not uncovered by construction");
    if (typeof facts.grant_id !== "string" || facts.grant_id === "") fail("thor facts: grant_id (the seq-4 signing grant) missing");
    if (typeof facts.audit_step !== "boolean") fail("thor facts: audit_step must be a boolean");
    if (typeof facts.f1_issued_at_unix !== "number") fail("thor facts: f1_issued_at_unix missing (the seq-4 set's issued_at)");
  } else if (Object.hasOwn(roles, "g4")) fail("odin facts: a g4 step on the off seat (G4 exists only at on)");
  const launchRoles = Object.fromEntries(Object.entries(roles).filter(([r]) => !DELETE_ROLES.includes(r)));
  const deleteRoles = Object.fromEntries(Object.entries(roles).filter(([r]) => DELETE_ROLES.includes(r)));
  return { roles, launchRoles, deleteRoles };
}

function checkRecipe(recipe, host, fail) {
  if (recipe.agent_brokering !== true) fail(`${host} recipe: agent_brokering is not true`);
  const policy = recipe.network_policy ?? {};
  if (policy.allow_http !== false) fail(`${host} recipe: allow_http is not false`);
  if (policy.mitm_enabled === true) fail(`${host} recipe: mitm_enabled`);
  const dests = Array.isArray(policy.allowed_destinations) ? policy.allowed_destinations : [];
  const has = (h, p) => dests.some((d) => d.host === h && JSON.stringify(d.protocols) === '["ssh"]' && (p == null ? (d.ports ?? []).length === 0 : JSON.stringify(d.ports) === JSON.stringify([p])));
  if (!has("github.com", null)) fail(`${host} recipe: no {github.com, ssh} destination`);
  if (host === "thor" && !has("localhost", 2222)) fail("thor recipe: no {localhost:2222, ssh} destination (the G4 sshd)");
  if (host === "odin" && dests.some((d) => d.host === "localhost")) fail("odin recipe: a localhost destination on the off seat");
  if (typeof recipe.id !== "string" || recipe.id === "") fail(`${host} recipe: no id`);
  return { destinations: dests.map((d) => `${d.host}${(d.ports ?? []).length ? `:${d.ports.join(",")}` : ""}/${(d.protocols ?? []).join(",")}`), content_hash: null };
}

function checkDriver(driver, host, roles, fail, { label = "driver", exactSteps = null } = {}) {
  const spec = SEATS[host];
  const launch = driver.launch ?? {};
  if (typeof launch.sandbox_id !== "string" || launch.sandbox_id === "") fail(`${host} ${label}: no launch.sandbox_id`);
  if (launch.kind !== spec.kind) fail(`${host} ${label}: launch kind ${JSON.stringify(launch.kind)}, not ${spec.kind}`);
  const steps = Array.isArray(driver.steps) ? driver.steps : (fail(`${host} ${label}: no steps`), []);
  if (exactSteps != null && steps.length !== exactSteps) fail(`${host} ${label}: ${steps.length} steps, not exactly ${exactSteps === 1 ? "one" : exactSteps}`);
  const indexes = Object.values(roles);
  if (new Set(indexes).size !== indexes.length) fail(`${host} facts: two roles name the same step`);
  for (const [role, i] of Object.entries(roles)) {
    const s = steps[i];
    if (!s) { fail(`${host} ${label}: step ${i} (${role}) missing`); continue; }
    if (!Array.isArray(s.argv) || s.argv[0] !== "/bin/sh" || s.argv[1] !== "-c" || s.argv.length !== 3) fail(`${host} ${label}: step ${i} (${role}) argv is not [/bin/sh, -c, STEP]`);
    if (s.error != null) fail(`${host} ${label}: step ${i} (${role}) carries a transport error: ${s.error}`);
    const wantExit = role === "g4" ? 255 : 0;
    if (s.exit_code !== wantExit) fail(`${host} ${label}: step ${i} (${role}) exited ${s.exit_code}, not ${wantExit}`);
  }
  if (driver.destroyed !== true || driver.kept !== false) fail(`${host} ${label}: the sandbox was not destroyed at the end (destroyed ${driver.destroyed}, kept ${driver.kept})`);
  return { sandbox_id: launch.sandbox_id, kind: launch.kind, steps };
}

/// A served userauth SIGN row's conjuncts, all read from the row itself.
function servedSignConjuncts(r, facts, posture, fail, label) {
  const p = r.payload;
  if (p.outcome !== "served") fail(`${label}: outcome ${p.outcome}`);
  if (p.sign_kind !== "userauth") fail(`${label}: sign_kind ${p.sign_kind}`);
  if (p.key_fingerprint !== facts.key_fingerprint) fail(`${label}: key ${p.key_fingerprint}, not ${facts.key_fingerprint}`);
  if (p.user !== "git") fail(`${label}: user ${JSON.stringify(p.user)}, not git`);
  if (!facts.github_fingerprints.includes(p.destination_fingerprint)) fail(`${label}: destination ${p.destination_fingerprint} is not one of GitHub's`);
  if (p.posture !== posture) fail(`${label}: posture ${p.posture}, not ${posture}`);
  // `bound_by` is NOT a conjunct here: plan §D4 demotes `bound_by ≠ none` to an
  // OBSERVATION on an ordinary served sign, because it follows from reason +
  // posture + destination. It stays a CRITERION where §D4 makes it one — G4's
  // `bound_by == both` and the control equality that proves the controls differ
  // from G4 in destination alone. The histogram is in `observations`.
}

function deriveSeat(transcripts, host, fail) {
  const spec = SEATS[host];
  const t = readSeat(transcripts, host, fail);
  if (!t) return null;
  const { rows, driver, driverDelete, recipe, facts, run, backends } = t;
  const { head } = checkSeatSidecar(run, fail, host);
  if (run.leg !== host) fail(`${host} sidecar leg is ${JSON.stringify(run.leg)}`);
  const { roles, launchRoles, deleteRoles } = checkFacts(facts, host, fail);
  const recipeFacts = checkRecipe(recipe, host, fail);
  const d = checkDriver(driver, host, launchRoles, fail);
  const dd = checkDriver(driverDelete, host, deleteRoles, fail, { label: "delete driver", exactSteps: 1 });
  if (d.sandbox_id && d.sandbox_id === dd.sandbox_id) fail(`${host}: the delete launch reuses the first launch's sandbox ${d.sandbox_id} — it must be a second launch`);
  let observations = {};
  const derived = { evidence_prefix: t.prefix, head, seat: spec.seat, posture: spec.posture, sandbox_id: d.sandbox_id, delete_sandbox_id: dd.sandbox_id, launch_kind: d.kind, recipe: recipeFacts, harvest: { rows: rows.length, first_seq: rows[0]?.sequence ?? null, last_seq: rows.at(-1)?.sequence ?? null } };
  const out = { derived, observations, facts, criteria: {} };
  try { orderedRows(rows); } catch (e) { fail(`${host} harvest: ${e.message}`); return out; }
  for (let i = 1; i < rows.length; i++) if (rows[i].sequence !== rows[i - 1].sequence + 1) { fail(`${host} harvest: gap between ${rows[i - 1].sequence} and ${rows[i].sequence}`); return out; }
  const wantedRoles = host === "thor" ? [...LAUNCH_ROLES, "g4"] : LAUNCH_ROLES;
  if (!d.sandbox_id || !dd.sandbox_id || d.sandbox_id === dd.sandbox_id || wantedRoles.some((r) => !d.steps[roles[r]]) || DELETE_ROLES.some((r) => !dd.steps[roles[r]])) return out;

  // The joins, per launch. A throw is the criterion's red, reported once.
  let brackets, conns, delBrackets, delConns;
  try {
    brackets = execBrackets(rows, d.sandbox_id, d.steps);
    conns = connections(rows, d.sandbox_id);
    delBrackets = execBrackets(rows, dd.sandbox_id, dd.steps);
    delConns = connections(rows, dd.sandbox_id);
  } catch (e) { fail(`${host}: ${e.message}`); return out; }
  // The driver and daemon are independent witnesses of each step's result.
  // Merely finding matching argv hashes must not certify a successful audit
  // completion as the driver's expected refusal (or vice versa).
  for (const [label, joined, steps] of [["first", brackets, d.steps], ["delete", delBrackets, dd.steps]]) {
    for (const b of joined) {
      const exit = steps[b.index].exit_code;
      if (!Number.isSafeInteger(exit) || b.exit_code !== exit || b.outcome !== (exit === 0 ? "completed" : "failed")) {
        fail(`${host} ${label} step ${b.index}: audit outcome disagrees with driver (${b.outcome}, exit ${b.exit_code}; driver exit ${exit})`);
      }
    }
  }
  const bracketOf = (role) => (DELETE_ROLES.includes(role) ? delBrackets : brackets)[roles[role]];
  const sandboxIds = [d.sandbox_id, dd.sandbox_id];
  const lifecycle = (kind, id) => rows.find((r) => r.event_kind === kind && r.payload.sandbox_id === id);
  const created = lifecycle("sandbox.created", d.sandbox_id);
  const destroyed = lifecycle("sandbox.destroyed", d.sandbox_id);
  const delCreated = lifecycle("sandbox.created", dd.sandbox_id);
  const delDestroyed = lifecycle("sandbox.destroyed", dd.sandbox_id);
  if (!created) fail(`${host}: no sandbox.created for ${d.sandbox_id}`);
  if (!destroyed) fail(`${host}: no sandbox.destroyed for ${d.sandbox_id}`);
  if (!delCreated) fail(`${host}: no sandbox.created for the delete launch ${dd.sandbox_id}`);
  if (!delDestroyed) fail(`${host}: no sandbox.destroyed for the delete launch ${dd.sandbox_id}`);
  // The ordering the second launch exists for: the first sandbox is gone
  // before the delete's sandbox exists, so the host-side ls-remote taken
  // between the two launches saw the pushed branch and nothing after it.
  if (destroyed && delCreated && !(delCreated.sequence > destroyed.sequence)) fail(`${host}: the delete launch's sandbox.created (${delCreated.sequence}) precedes the first launch's sandbox.destroyed (${destroyed.sequence}) — no point between the push and the delete for the host-side ls-remote`);
  // The recipe on file is the one both launches ran. `recipe get` renders no
  // content hash, so the binding is the daemon's own rows: each launch's
  // recipe.launched names the recipe id and carries the hash its
  // sandbox.created also carries, and the two launches agree.
  const hashes = [];
  for (const [label, id, cr] of [["first", d.sandbox_id, created], ["delete", dd.sandbox_id, delCreated]]) {
    const launched = lifecycle("recipe.launched", id);
    if (!launched) { fail(`${host}: no recipe.launched for the ${label} launch ${id}`); continue; }
    if (launched.payload.recipe_id !== recipe.id) fail(`${host}: the ${label} launch ran recipe ${launched.payload.recipe_id}, not the recipe on file ${recipe.id}`);
    const h = launched.payload.recipe_content_hash;
    if (typeof h !== "string" || h === "") fail(`${host}: the ${label} launch's recipe.launched carries no recipe_content_hash`);
    if (cr && cr.payload.recipe_content_hash !== h) fail(`${host}: the ${label} launch's sandbox.created hash ${JSON.stringify(cr.payload.recipe_content_hash)} != its recipe.launched hash ${JSON.stringify(h)}`);
    hashes.push(h);
  }
  if (hashes.length === 2 && hashes[0] !== hashes[1]) fail(`${host}: the two launches ran different recipe contents (${hashes[0]} vs ${hashes[1]})`);
  recipeFacts.content_hash = hashes[0] ?? null;
  const bootsAcross = created && delDestroyed ? bootBoundaries(rows).filter((r) => r.sequence > created.sequence && r.sequence < delDestroyed.sequence) : [];
  if (bootsAcross.length) fail(`${host}: a boot between the two launches (grant.posture_resolved at ${bootsAcross.map((r) => r.sequence).join(", ")}) — the push and the delete must share one daemon lifetime`);
  const agentRows = rows.filter((r) => r.event_kind === "agent.request" && sandboxIds.includes(r.payload.sandbox_id));
  const servedSigns = agentRows.filter((r) => r.payload.message_type === SSH_AGENTC_SIGN_REQUEST && r.payload.outcome === "served");
  const identities = agentRows.filter((r) => r.payload.message_type === SSH_AGENTC_REQUEST_IDENTITIES);
  const pairsByConn = new Map();
  for (const c of [...conns, ...delConns]) { try { pairsByConn.set(c.connection_id, pairGrantToSign(rows, c)); } catch (e) { fail(`${host}: ${e.message}`); } }
  const pairOf = (sign) => [...pairsByConn.values()].flat().find((p) => p.sign.sequence === sign.sequence) ?? null;

  // ssh-add -l inside: exactly the leg's key.
  const sshAddOut = b64(d.steps[roles.ssh_add].stdout_base64).trim().split("\n").filter((l) => l !== "");
  if (sshAddOut.length !== 1 || !sshAddOut[0].includes(facts.key_fingerprint)) fail(`${host}: ssh-add -l inside lists ${sshAddOut.length} key(s), not exactly ${facts.key_fingerprint}: ${JSON.stringify(sshAddOut)}`);
  // The head step: the sandbox HEAD is what the host saw on the remote.
  const headOut = b64(d.steps[roles.head].stdout_base64).trim();
  if (headOut !== facts.ls_remote_sha) fail(`${host}: the sandbox HEAD ${headOut} != the host-side ls-remote sha ${facts.ls_remote_sha}`);

  // Every served sign of both launches, conjunct by conjunct, from its own row.
  for (const r of servedSigns) servedSignConjuncts(r, facts, spec.posture, fail, `${host} served sign ${r.sequence}`);
  // The clone and the delete each signed at least once; the harness bracket's
  // github.com:22 SIGN count == its CONNECT count (a fetch/dry-run must not
  // read as FINDINGS); zero github.com:443 anywhere for the sandbox.
  const signsIn = (role) => rowsInside(rows, bracketOf(role), (r) => servedSigns.includes(r));
  if (signsIn("clone").length < 1) fail(`${host}: no served sign inside the clone bracket`);
  if (signsIn("delete").length < 1) fail(`${host}: no served sign inside the delete bracket`);
  const harnessSigns = signsIn("harness");
  let ghChains = [];
  try { ghChains = connectChains(rows, d.sandbox_id, "github.com", 22).filter((c) => c.attempted_seq > bracketOf("harness").start_seq && c.attempted_seq < bracketOf("harness").end_seq); } catch (e) { fail(`${host}: ${e.message}`); }
  if (harnessSigns.length < 1) fail(`${host}: no served sign inside the harness bracket (the harness never pushed through the door)`);
  if (ghChains.length !== harnessSigns.length) fail(`${host}: ${harnessSigns.length} served github.com:22 signs inside the harness bracket vs ${ghChains.length} CONNECT chains`);
  // The chain's verdict, not its close: S9b's dry run showed a github.com:22
  // chain whose `network.connection_closed` never landed inside the sandbox's
  // window (the client hung up after "successfully authenticated"), while
  // the VERIFIED bind inside it had already proved the destination.
  for (const c of ghChains) if (c.verdict !== "allowed") fail(`${host}: github chain ${c.event_id} ${c.verdict ?? "unjudged"}, closed ${c.closed_seq}`);
  const https = rows.filter((r) => r.event_kind === "network.connection_attempted" && sandboxIds.includes(r.payload.sandbox_id) && r.payload.destination_host === "github.com" && r.payload.destination_port === 443);
  if (https.length !== 0) fail(`${host}: ${https.length} github.com:443 attempt(s) — the push must ride the brokered ssh channel only`);
  // Every identities answer on this sandbox lists exactly the leg's one key.
  for (const r of identities) if (r.payload.outcome === "served" && r.payload.identities_answered !== 1) fail(`${host}: identities row ${r.sequence} answered ${r.payload.identities_answered}, not 1`);

  const boots = bootBoundaries(rows);
  const lastBootBefore = boots.filter((r) => created && r.sequence < created.sequence).at(-1) ?? null;
  observations = {
    key_covered: { absent: agentRows.filter((r) => r.payload.key_covered == null).length, true: agentRows.filter((r) => r.payload.key_covered === true).length, false: agentRows.filter((r) => r.payload.key_covered === false).length },
    client_capability: Object.fromEntries([...new Set(servedSigns.map((r) => r.payload.client_capability))].map((k) => [k, servedSigns.filter((r) => r.payload.client_capability === k).length])),
    bound_by_per_destination: Object.fromEntries([...new Set(servedSigns.map((r) => r.payload.destination_fingerprint))].map((dst) => [dst, [...new Set(servedSigns.filter((r) => r.payload.destination_fingerprint === dst).map((r) => r.payload.bound_by))]])),
    derived_device_uuid_empty: agentRows.filter((r) => (r.payload.derived_device_uuid ?? "") === "").length,
    set_aging_rows: rows.filter((r) => r.event_kind === "grant.set_aging").length,
    served_sign_duration_us: servedSigns.length ? { p50: nearestRank(servedSigns.map((r) => r.payload.duration_us), 0.5), p95: nearestRank(servedSigns.map((r) => r.payload.duration_us), 0.95), n: servedSigns.length } : null,
    boots_in_harvest: boots.length,
  };
  out.observations = observations;
  Object.assign(derived, { brackets: brackets.map((b) => ({ index: b.index, start_seq: b.start_seq, end_seq: b.end_seq, outcome: b.outcome, exit_code: b.exit_code })), connections: conns.length, served_signs: servedSigns.length, harness_signs: harnessSigns.length, harness_github_chains: ghChains.length, delete_launch: { created_seq: delCreated?.sequence ?? null, destroyed_seq: delDestroyed?.sequence ?? null, first_destroyed_seq: destroyed?.sequence ?? null, brackets: delBrackets.map((b) => ({ index: b.index, start_seq: b.start_seq, end_seq: b.end_seq, outcome: b.outcome, exit_code: b.exit_code })), connections: delConns.length } });

  if (host === "thor") {
    // ARM.mac_dev_on — the pre-arm read, the one on-posture boot, seq 4 in that
    // boot with F1's issued_at, the positive control before G4.
    const kinds = Array.isArray(backends) ? backends.map((b) => b.kind) : (fail("thor backends: not a list"), []);
    const nonLocal = kinds.filter((k) => !LOCAL_BACKEND_KINDS.includes(k));
    if (nonLocal.length && facts.audit_step !== true) fail(`thor: pre-arm read shows non-local backends ${JSON.stringify(nonLocal)} and no audit step was taken`);
    const onBoots = boots.filter((r) => r.payload.posture === "on");
    if (onBoots.length !== 1) fail(`thor: ${onBoots.length} grant.posture_resolved{on} rows in the harvest, not exactly one`);
    if (!lastBootBefore || lastBootBefore.payload.posture !== "on") fail(`thor: the boot before the sandbox resolved posture ${JSON.stringify(lastBootBefore?.payload.posture)}, not on`);
    const armBoot = onBoots[0] ?? null;
    const nextBoot = armBoot ? boots.find((r) => r.sequence > armBoot.sequence) ?? null : null;
    const installs = rows.filter((r) => r.event_kind === "grant.set_installed" && armBoot && r.sequence > armBoot.sequence && (!nextBoot || r.sequence < nextBoot.sequence));
    const seq4 = installs.find((r) => r.payload.seq === F1_SEQ) ?? null;
    if (!seq4) fail(`thor: no grant.set_installed{seq ${F1_SEQ}} in the armed boot`);
    else if (seq4.payload.issued_at_unix !== facts.f1_issued_at_unix) fail(`thor: the armed boot's seq-${F1_SEQ} install has issued_at ${seq4.payload.issued_at_unix}, F1's is ${facts.f1_issued_at_unix}`);
    const positive = signsIn("clone")[0] ?? null;
    if (positive) {
      const pair = pairOf(positive);
      if (!pair?.grant || pair.grant.event_kind !== "grant.allowed" || pair.grant.payload.grant_id !== facts.grant_id || pair.grant.payload.advisory !== false) fail(`thor positive control ${positive.sequence}: no adjacent grant.allowed{${facts.grant_id}, advisory false} (${pair?.grant ? `${pair.grant.event_kind} ${pair.grant.payload.grant_id} advisory ${pair.grant.payload.advisory}` : "none"})`);
      if (positive.sequence >= bracketOf("g4").start_seq) fail("thor: the positive control is not before G4");
    }
    derived.arm = { backend_kinds: kinds, audit_step: facts.audit_step, arming_boot_seq: armBoot?.sequence ?? null, seq4_install_seq: seq4?.sequence ?? null, seq4_issued_at_unix: seq4?.payload.issued_at_unix ?? null, positive_control_seq: positive?.sequence ?? null };
    out.criteria["ARM.mac_dev_on"] = {
      expected: "mac-dev armed off → on with the seat's every backend local (or the runbook's audit step recorded); exactly one grant.posture_resolved{on} in the harvest, the boot before the dogfood sandbox; that boot installed the seq-4 set with F1's issued_at; the positive control — one served SIGN with K, advisory false, identities_answered 1 — precedes G4",
      actual: `backends ${JSON.stringify(kinds)} (audit step ${facts.audit_step}); posture_resolved{on} at ${armBoot?.sequence ?? "none"} (${onBoots.length} in the harvest); seq-${F1_SEQ} install at ${seq4?.sequence ?? "none"} issued_at ${seq4?.payload.issued_at_unix ?? "?"} (F1 ${facts.f1_issued_at_unix}); positive control served at ${positive?.sequence ?? "none"} with ${facts.grant_id}, G4 bracket starts ${bracketOf("g4").start_seq}`,
    };

    // DOGFOOD.avf_on — every served sign at on has its adjacent allowed row.
    for (const r of servedSigns) {
      const pair = pairOf(r);
      if (!pair?.grant || pair.grant.event_kind !== "grant.allowed" || pair.grant.payload.grant_id !== facts.grant_id || pair.grant.payload.advisory !== false || pair.grant.payload.enforcement_point !== "ssh_signing") fail(`thor served sign ${r.sequence}: no adjacent grant.allowed{${facts.grant_id}, ssh_signing, advisory false}`);
      if (r.payload.grant_id !== facts.grant_id) fail(`thor served sign ${r.sequence}: grant_id ${JSON.stringify(r.payload.grant_id)}`);
      // NOT `key_covered`: §D4 demotes it to an OBSERVATION on this criterion —
      // the adjacent `grant.allowed` above already proves the verdict ran and
      // allowed, which is what coverage would have been standing in for. It
      // remains a criterion under `G4.denied_uncovered_destination` (the
      // refusal is the verdict's, not the pre-check's) and under
      // `DOGFOOD.container_off` (absent, because no coverage check runs at off).
    }
    out.criteria["DOGFOOD.avf_on"] = {
      expected: "inside the claude -p bracket on the AVF seat at on: the github.com:22 SIGN count equals the CONNECT chain count, each SIGN with K, user git, destination one of GitHub's three host keys, posture on, its adjacent grant.allowed{G, advisory false}; zero github.com:443 attempts; ssh-add -l inside lists only K; the sandbox HEAD equals the host-side ls-remote sha of the pushed branch; the delete rides a second launch whose sandbox.created follows the first sandbox's sandbox.destroyed in one daemon lifetime (the ls-remote falls between, in chain order) and signs with K",
      actual: `${harnessSigns.length} served github.com:22 signs / ${ghChains.length} CONNECT chains in the harness bracket (${bracketOf("harness").start_seq}..${bracketOf("harness").end_seq}); ${servedSigns.length} served signs across the two launches, each K ${facts.key_fingerprint} / git / a GitHub host key / posture on / grant ${facts.grant_id}; ${https.length} github.com:443 attempts; ssh-add -l inside: ${sshAddOut.length} key; HEAD ${headOut.slice(0, 12)} == ls-remote ${facts.ls_remote_sha.slice(0, 12)} on ${facts.branch}; the delete launch ${delCreated?.sequence ?? "?"}..${delDestroyed?.sequence ?? "?"} after the first sandbox's destroy at ${destroyed?.sequence ?? "?"}`,
    };

    // G4.denied_uncovered_destination — the one destination-shaped denial.
    const g4b = bracketOf("g4");
    const g4Signs = rowsInside(rows, g4b, (r) => agentRows.includes(r) && r.payload.message_type === SSH_AGENTC_SIGN_REQUEST);
    const refused = g4Signs.filter((r) => r.payload.outcome === "refused");
    if (g4Signs.length !== 1 || refused.length !== 1) fail(`thor G4: ${g4Signs.length} sign row(s) in the bracket, ${refused.length} refused — expected exactly one refused userauth SIGN`);
    const g4 = refused[0] ?? null;
    const stderr = b64(d.steps[roles.g4].stderr_base64);
    const fresh = facts.g4_host_key_fingerprint;
    if (!stderr.includes(`Server host key: ssh-ed25519 ${fresh}`)) fail("thor G4: the client's stderr does not name the fresh host key as the Server host key");
    if (!/Server accepts key/.test(stderr)) fail("thor G4: no PK_OK (Server accepts key) in the client's stderr");
    if (!/agent refused operation/.test(stderr)) fail("thor G4: no 'agent refused operation' in the client's stderr");
    const beforeG4 = rows.filter((r) => r.sequence < g4b.start_seq && r.event_kind === "agent.request" && r.payload.destination_fingerprint === fresh);
    if (beforeG4.length) fail(`thor G4: the fresh host key already appears in ${beforeG4.length} row(s) before the bracket — not fresh`);
    let ctrlBefore = null, ctrlAfter = null, pair = null, conn = null, bind = null, evaluation = null;
    if (g4) {
      const p = g4.payload;
      if (p.sign_kind !== "userauth") fail(`thor G4: sign_kind ${p.sign_kind}`);
      if (p.reason !== "no_matching_grant") fail(`thor G4: reason ${JSON.stringify(p.reason)}, not no_matching_grant`);
      if (p.posture !== "on") fail(`thor G4: posture ${p.posture}`);
      if (p.key_fingerprint !== facts.key_fingerprint) fail(`thor G4: key ${p.key_fingerprint}, not K`);
      if (p.key_covered !== true) fail(`thor G4: key_covered ${JSON.stringify(p.key_covered)} — the refusal must be the verdict's, not the pre-check's`);
      if (p.bound_by !== "both") fail(`thor G4: bound_by ${JSON.stringify(p.bound_by)}, not both (a hostbound key with no bind passes unweighed)`);
      if (p.destination_fingerprint !== fresh) fail(`thor G4: destination ${p.destination_fingerprint} is not the fresh host key ${fresh}`);
      if (p.user !== "git") fail(`thor G4: user ${JSON.stringify(p.user)}`);
      conn = conns.find((c) => c.connection_id === p.connection_id) ?? null;
      bind = conn ? bindRow(conn) : null;
      if (!bind) fail("thor G4: no served type-27 bind row on the refused sign's connection");
      else {
        if (bind.payload.destination_fingerprint !== fresh) fail(`thor G4: the bind row names ${bind.payload.destination_fingerprint}, not the fresh host key`);
        if (bind.payload.bind_attempt !== "verified") fail(`thor G4: bind_attempt ${JSON.stringify(bind.payload.bind_attempt)}, not verified`);
      }
      pair = pairOf(g4);
      if (!pair?.grant || pair.grant.event_kind !== "grant.denied") fail("thor G4: no ADJACENT grant.denied — a pre-check refusal writes no grant row, so this is what proves the VERDICT refused it");
      else {
        const g = pair.grant.payload;
        if (g.reason !== "no_matching_grant" || g.class !== "ssh-signing" || g.enforcement_point !== "ssh_signing" || g.advisory !== false) fail(`thor G4: grant.denied{${g.reason}, ${g.class}, ${g.enforcement_point}, advisory ${g.advisory}}`);
      }
      // The served controls immediately before and after, in ONE quiet boot,
      // differing from G4 ONLY in the destination.
      ctrlBefore = servedSigns.filter((r) => r.sequence < g4.sequence).at(-1) ?? null;
      ctrlAfter = servedSigns.find((r) => r.sequence > g4.sequence) ?? null;
      if (!ctrlBefore || !ctrlAfter) fail("thor G4: no served sign both before and after the denial");
      else {
        const quiet = planeChangesBetween(rows, ctrlBefore.sequence, ctrlAfter.sequence);
        if (quiet.length) fail(`thor G4: plane-changing rows between the controls: ${quiet.map((r) => `${r.event_kind}@${r.sequence}`).join(", ")}`);
        for (const [label, c] of [["before", ctrlBefore], ["after", ctrlAfter]]) {
          for (const k of ["key_fingerprint", "user", "sign_kind", "posture", "bound_by", "key_covered", "service", "client_capability"]) {
            if (c.payload[k] !== p[k]) fail(`thor G4: the control ${label} differs from G4 in ${k} (${JSON.stringify(c.payload[k])} vs ${JSON.stringify(p[k])}), not only in destination_fingerprint`);
          }
          if (c.payload.destination_fingerprint === p.destination_fingerprint) fail(`thor G4: the control ${label} has the same destination as G4`);
        }
      }
      // Re-evaluate the decoded seq-4 binding against EVERY input of each
      // judged row: the controls pass, G4 fails on dest_ok alone.
      const binding = facts.seq4_binding ?? null;
      if (!binding) fail("thor facts: seq4_binding (the decoded ssh-signing binding) missing");
      else {
        const ev = (r) => ({
          key_ok: binding.key_fingerprints.includes(r.payload.key_fingerprint),
          kind_ok: binding.kinds.includes(r.payload.sign_kind),
          user_ok: binding.any_user === true || binding.users.includes(r.payload.user),
          dest_ok: binding.any_destination === true || binding.dest_hostkey_fingerprints.includes(r.payload.destination_fingerprint),
          requester_ok: binding.allow_self_requester === true,
        });
        evaluation = { g4: ev(g4), before: ctrlBefore ? ev(ctrlBefore) : null, after: ctrlAfter ? ev(ctrlAfter) : null };
        const allBut = (e, k) => Object.entries(e).every(([kk, v]) => kk === k || v === true);
        if (!allBut(evaluation.g4, "dest_ok") || evaluation.g4.dest_ok !== false) fail(`thor G4: re-evaluation of the seq-4 binding over the judged row is ${JSON.stringify(evaluation.g4)} — every conjunct must hold except dest_ok`);
        for (const [label, e] of [["before", evaluation.before], ["after", evaluation.after]]) if (e && !Object.values(e).every((v) => v === true)) fail(`thor G4: the control ${label} does not satisfy the seq-4 binding: ${JSON.stringify(e)}`);
      }
    }
    derived.g4 = { bracket: { start_seq: g4b.start_seq, end_seq: g4b.end_seq, exit_code: g4b.exit_code }, refused_seq: g4?.sequence ?? null, connection_id: g4?.payload.connection_id ?? null, bind_seq: bind?.sequence ?? null, denied_seq: pair?.grant?.sequence ?? null, fresh_host_key: fresh, controls: { before: ctrlBefore?.sequence ?? null, after: ctrlAfter?.sequence ?? null }, evaluation };
    out.criteria["G4.denied_uncovered_destination"] = {
      expected: "in the G4 bracket (ssh -v -T -p 2222 git@localhost against a throwaway sshd with a fresh host key): PK_OK then 'agent refused operation'; exactly one REFUSED userauth SIGN with reason no_matching_grant and an ADJACENT grant.denied{ssh-signing, advisory false} (the pre-check writes no grant row); bound_by both with a served type-27 bind row on the same connection naming the fresh key, bind_attempt verified; destination == the fresh host key == the client's Server host key, absent from every row before the bracket; the served controls immediately before and after in one quiet boot differ from G4 only in destination_fingerprint; the decoded seq-4 binding re-evaluated over each judged row holds on every conjunct but dest_ok",
      actual: `bracket ${g4b.start_seq}..${g4b.end_seq} (ssh exit ${g4b.exit_code}); refused sign at ${g4?.sequence ?? "none"} reason ${g4?.payload.reason ?? "?"} bound_by ${g4?.payload.bound_by ?? "?"} key_covered ${JSON.stringify(g4?.payload.key_covered ?? null)} destination ${g4?.payload.destination_fingerprint ?? "?"}; bind row ${bind?.sequence ?? "none"} (${bind?.payload.bind_attempt ?? "?"}) on connection ${g4?.payload.connection_id ?? "?"}; grant.denied at ${pair?.grant?.sequence ?? "none"}; fresh host key ${fresh}, ${beforeG4.length} earlier rows; controls ${ctrlBefore?.sequence ?? "none"} / ${ctrlAfter?.sequence ?? "none"}; re-evaluation ${JSON.stringify(evaluation?.g4 ?? null)}`,
    };
  } else {
    // DOGFOOD.container_off — the odin push at off: transport + the GitHub
    // channel + the row shape, and nothing a verdict could claim.
    // The claim is about the SIGNING door: no ssh-signing verdict at off. A
    // serving seat's ssh ADMISSION enforces at every posture, so the
    // operator's own mesh sessions into odin-dev during the leg write
    // grant.allowed{ssh-admission} rows (S9c: 16 in the window); those are
    // recorded by class, never judged here. Any other grant.* kind this
    // list does not name is still a red.
    const bookkeeping = ["grant.set_installed", "grant.set_aging", "grant.posture_resolved", "grant.set_rejected"];
    const grantRows = rows.filter((r) => r.event_kind.startsWith("grant.") && !bookkeeping.includes(r.event_kind));
    const isVerdict = (r) => r.event_kind === "grant.allowed" || r.event_kind === "grant.denied";
    const signingVerdicts = grantRows.filter((r) => !isVerdict(r) || r.payload.class === "ssh-signing" || r.payload.enforcement_point === "ssh_signing");
    const otherVerdicts = {};
    for (const r of grantRows) if (!signingVerdicts.includes(r)) otherVerdicts[`${r.event_kind}{${r.payload.class}}`] = (otherVerdicts[`${r.event_kind}{${r.payload.class}}`] ?? 0) + 1;
    if (signingVerdicts.length) fail(`odin: ${signingVerdicts.length} ssh-signing verdict row(s) at off (${[...new Set(signingVerdicts.map((r) => `${r.event_kind}{${r.payload.class}, ${r.payload.enforcement_point}}`))].join(", ")})`);
    out.observations.other_class_grant_verdicts = otherVerdicts;
    for (const r of agentRows) if (r.payload.key_covered != null) fail(`odin row ${r.sequence}: key_covered is ${JSON.stringify(r.payload.key_covered)} — at off no coverage check runs, the field must be ABSENT`);
    if (!lastBootBefore || lastBootBefore.payload.posture !== "off") fail(`odin: the boot before the sandbox resolved posture ${JSON.stringify(lastBootBefore?.payload.posture)}, not off`);
    out.criteria["DOGFOOD.container_off"] = {
      expected: "the odin push at off claims transport, the GitHub channel and the row shape only: a dedicated agent holding ONLY K2 (ssh-add -l inside lists one key; every identities answer counts 1), every served SIGN with K2 / git / a GitHub host key / posture off, the harness bracket's SIGN count == its CONNECT count, zero github.com:443, the sandbox HEAD == the host-side ls-remote sha; the delete a second launch after the first sandbox's destroy in one daemon lifetime; key_covered ABSENT on every row and no ssh-signing verdict row — the door signs any key at off, so no verdict is claimed (other classes' verdicts, e.g. the operator's own mesh ssh-admission into the seat, which enforces at every posture, are recorded, not judged)",
      actual: `${harnessSigns.length} served github.com:22 signs / ${ghChains.length} CONNECT chains in the harness bracket; ${servedSigns.length} served signs, each K2 ${facts.key_fingerprint} / git / a GitHub host key / posture off; identities answered ${[...new Set(identities.map((r) => r.payload.identities_answered))].join(",")}; key_covered absent on ${observations.key_covered.absent}/${agentRows.length} rows; ${signingVerdicts.length} ssh-signing verdict rows (other classes recorded: ${JSON.stringify(otherVerdicts)}); ${https.length} github.com:443 attempts; HEAD ${headOut.slice(0, 12)} == ls-remote ${facts.ls_remote_sha.slice(0, 12)} on ${facts.branch}; the delete launch ${delCreated?.sequence ?? "?"}..${delDestroyed?.sequence ?? "?"} after the first sandbox's destroy at ${destroyed?.sequence ?? "?"}`,
    };
  }
  return out;
}

// --- the f1 leg -------------------------------------------------------------------

function deriveF1(transcripts, thorFacts, fail) {
  const p = `${PREFIX}-f1`;
  const installs = readJsonl(join(transcripts, `${p}-set-installed-mac-dev.jsonl`), fail, "F1 set-installed rows");
  const postures = readJson(join(transcripts, `${p}-posture-resolved-mac-dev.json`), fail, "F1 posture-resolved rows");
  const verify = readJson(join(transcripts, `${p}-verify-set-4.json`), fail, "F1 verify-set-4");
  const meta = readJson(join(transcripts, `${p}-github-meta.json`), fail, "F1 github meta");
  const tag98 = readJson(join(transcripts, `${p}-tag98-after-mac-dev.json`), fail, "F1 tag98 read-back");
  const run = readJson(join(transcripts, `${p}-run.json`), fail, "F1 sidecar");
  readText(join(transcripts, `${p}-fingerprints.txt`), fail, "F1 fingerprint transcript");
  readText(join(transcripts, `${p}-ceremony.txt`), fail, "F1 ceremony transcript");
  // Absence of boot evidence is not evidence of an uninterrupted daemon.
  // Old F1 decoders preserved only payload length, so validate the envelope
  // and kind here; boot attribution needs the sequence, not decoded fields.
  try { orderedRows(postures); } catch (e) { fail(`F1 posture inventory: ${e.message}`); return null; }
  if (postures.some((r) => r.event_kind !== "grant.posture_resolved")) fail("F1 posture inventory: non-posture row");
  if (!installs || !verify || !meta || !tag98 || !run) return null;
  const { head } = checkSeatSidecar(run, fail, "F1");
  if (run.leg !== "f1") fail(`F1 sidecar leg is ${JSON.stringify(run.leg)}`);
  const seq3 = installs.find((r) => r.event_kind === "grant.set_installed" && r.payload?.seq === F1_SEQ - 1) ?? null;
  const seq4 = installs.find((r) => r.event_kind === "grant.set_installed" && r.payload?.seq === F1_SEQ) ?? null;
  if (!seq3 || !seq4) fail(`F1: the install rows must carry seq ${F1_SEQ - 1} and seq ${F1_SEQ}`);
  if (seq3 && seq4 && !(seq3.sequence < seq4.sequence)) fail(`F1: seq ${F1_SEQ - 1} (${seq3.sequence}) does not precede seq ${F1_SEQ} (${seq4.sequence})`);
  const boots = bootBoundaries(postures);
  if (seq3 && !boots.some((r) => r.sequence < seq3.sequence)) fail("F1: no boot boundary before the seq-3 install");
  const bootsBetween = boots.filter((r) => seq3 && seq4 && r.sequence > seq3.sequence && r.sequence < seq4.sequence);
  if (bootsBetween.length) fail(`F1: ${bootsBetween.length} boot(s) between the seq-${F1_SEQ - 1} and seq-${F1_SEQ} installs — revoked [] would be a first-install artifact`);
  if (seq4 && seq4.payload.records_verified !== F1_RECORDS) fail(`F1: seq ${F1_SEQ} records_verified ${seq4.payload.records_verified}, not ${F1_RECORDS}`);
  if (seq4 && (!Array.isArray(seq4.payload.revoked_grant_ids) || seq4.payload.revoked_grant_ids.length !== 0)) fail("F1: the seq-4 install revoked something");
  if (verify.record_count !== F1_RECORDS) fail(`F1: verify-set-4 record_count ${verify.record_count}`);
  if (seq4 && verify.issued_at_unix !== seq4.payload.issued_at_unix) fail(`F1: verify-set-4 issued_at ${verify.issued_at_unix} != the install row's ${seq4.payload.issued_at_unix}`);
  if (thorFacts && seq4 && thorFacts.f1_issued_at_unix !== seq4.payload.issued_at_unix) fail(`F1: thor facts f1_issued_at_unix ${thorFacts.f1_issued_at_unix} != the install row's ${seq4.payload.issued_at_unix}`);
  const signing = (verify.records ?? []).filter((r) => r.class === "ssh-signing");
  if (signing.length !== 1) fail(`F1: ${signing.length} ssh-signing records in the seq-${F1_SEQ} set, not 1`);
  const rec = signing[0] ?? null;
  // The mechanical fingerprint check: the binding's destinations are
  // GitHub's published fingerprints (api.github.com/meta declares them
  // without the SHA256: prefix — normalised, never eyeballed).
  const declared = Object.values(meta.ssh_key_fingerprints ?? {}).map(fp);
  if (declared.length !== 3) fail(`F1: github meta declares ${declared.length} fingerprints`);
  if (rec && !sameSet(rec.binding?.dest_hostkey_fingerprints ?? [], declared)) fail(`F1: the signing record's destinations ${JSON.stringify(rec.binding?.dest_hostkey_fingerprints)} != GitHub's declared ${JSON.stringify(declared)}`);
  if (rec && thorFacts && !sameSet(rec.binding?.key_fingerprints ?? [], [thorFacts.key_fingerprint])) fail("F1: the signing record's key is not thor's K");
  if (rec && thorFacts && rec.grant_id !== thorFacts.grant_id) fail(`F1: the signing record is ${rec.grant_id}, thor facts name ${thorFacts.grant_id}`);
  if (rec && thorFacts && JSON.stringify(rec.binding) !== JSON.stringify(thorFacts.seq4_binding)) fail("F1: thor facts seq4_binding != the verified record's binding");
  if (rec && seq4 && rec.seat_device_uuid !== seq4.payload.seat_device_uuid) fail("F1: the signing record's seat is not the installing seat");
  if (tag98.installed_epoch !== 22) fail(`F1: tag 98 installed_epoch ${tag98.installed_epoch}, not 22`);
  const members = Array.isArray(tag98.members) ? tag98.members : [];
  if (members.length !== 9) fail(`F1: tag 98 lists ${members.length} members, not 9`);
  const expiring = members.filter((m) => !(typeof m.not_after === "string" && m.not_after > F1_CERT_FLOOR));
  if (expiring.length) fail(`F1: ${expiring.length} cert(s) not past ${F1_CERT_FLOOR}`);
  const notAfter = [...new Set(members.map((m) => m.not_after))];
  return {
    head, date: dateOf(run.started),
    block: { evidence_prefix: p, head, seq3_seq: seq3?.sequence ?? null, seq4_seq: seq4?.sequence ?? null, seq4_issued_at_unix: seq4?.payload.issued_at_unix ?? null, records_verified: seq4?.payload.records_verified ?? null, revoked: seq4?.payload.revoked_grant_ids ?? null, signing_grant_id: rec?.grant_id ?? null, destinations: rec?.binding?.dest_hostkey_fingerprints ?? null, github_declared: declared, installed_epoch: tag98.installed_epoch, members: members.length, cert_not_after: notAfter },
    criterion: {
      id: "F1.seq4_ceremony",
      expected: `the seq-${F1_SEQ} ceremony on the real fleet: a seq-${F1_SEQ - 1} install precedes seq ${F1_SEQ} in the same boot on mac-dev (revoked [] is real, not a first-install artifact); records_verified ${F1_RECORDS}; the one ssh-signing record covers K for user git with GitHub's three host keys, checked MECHANICALLY against api.github.com/meta (the SHA256: prefix normalised), never decoded == composed; every epoch-22 cert past ${F1_CERT_FLOOR}`,
      actual: `seq ${F1_SEQ - 1} at ${seq3?.sequence ?? "none"} < seq ${F1_SEQ} at ${seq4?.sequence ?? "none"} (${bootsBetween.length} boots between), records_verified ${seq4?.payload.records_verified ?? "?"}, revoked ${JSON.stringify(seq4?.payload.revoked_grant_ids ?? null)}, issued_at ${seq4?.payload.issued_at_unix ?? "?"}; ${rec?.grant_id ?? "no signing record"} → ${(rec?.binding?.dest_hostkey_fingerprints ?? []).length} destinations == GitHub's declared ${declared.length}; epoch ${tag98.installed_epoch}, ${members.length} members, not_after ${notAfter.join("/")}`,
      pass: true,
      status: "evaluated",
    },
  };
}

// --- derive + validate --------------------------------------------------------------

export function derive(transcripts) {
  const problems = [];
  const fail = (m) => problems.push(m);
  const g3 = deriveG3(transcripts, fail);
  const seats = {};
  for (const host of SEAT_ORDER) seats[host] = deriveSeat(transcripts, host, fail);
  const f1 = deriveF1(transcripts, seats.thor?.facts ?? null, fail);
  const pins = readText(join(transcripts, PINS_FILE), fail, "3.4 pins transcript");
  const missingLegs = Object.entries({ g3, f1, ...seats }).filter(([, leg]) => !leg).map(([name]) => name);
  if (missingLegs.length) {
    fail(`required evidence leg did not derive: ${missingLegs.join(", ")}`);
    return { problems, record: null };
  }
  const pinsFound = checkPins(pins, PINS, fail, "3.4 pin");

  // G1 per backend: the M3.2 and M3.3 records still re-derive, and the
  // fleet legs ratified the container (odin) and AVF (thor) tiers.
  const m32 = validateM32({ record: join(REPO, "docs/prds/gortyn/results/M3.2.jsonl"), transcripts: join(REPO, "docs/prds/gortyn/results/transcripts") });
  const m33 = validateM33({ record: join(REPO, "docs/prds/gortyn/results/M3.3.jsonl"), transcripts: join(REPO, "docs/prds/gortyn/results/transcripts") });
  for (const [k, p] of [["M3.2", m32], ["M3.3", m33]]) if (p.length) fail(`G1.per_backend: the ${k} record no longer re-derives: ${p[0]}`);
  const verdictOf = (f) => { try { return JSON.parse(readFileSync(join(REPO, "docs/prds/gortyn/results", f), "utf8").split("\n")[0]).verdict; } catch { return null; } };

  // The partition + the content root over the exact M3.4 file set.
  const sidecars = {};
  for (const leg of LEGS) {
    const name = `${PREFIX}-${leg}-run.json`;
    const sc = readJson(join(transcripts, name), fail, `sidecar ${name}`);
    checkSeatSidecar(sc, fail, leg);
    if (sc?.leg !== leg) fail(`${leg} sidecar leg is ${JSON.stringify(sc?.leg)}`);
    sidecars[name] = sc;
  }
  for (const f of readdirSync(transcripts).filter((f) => f.startsWith(`${PREFIX}-`) && f.endsWith("-run.json")).sort()) {
    if (Object.hasOwn(sidecars, f)) continue;
    const sc = readJson(join(transcripts, f), fail, `sidecar ${f}`);
    if (LEGS.includes(sc?.leg)) fail(`unexpected M3.4 sidecar ${f}: the partition has exactly four named legs`);
  }
  const payloads = checkPartition(transcripts, sidecars, fail);
  const contentRoot = evidenceContentRoot(transcripts, [...payloads, ...Object.keys(sidecars)]);

  // The Checkpoint's inputs: recorded from both seat harvests, never gated.
  const checkpoint = {};
  for (const host of SEAT_ORDER) {
    const rows = readJsonl(join(transcripts, `${PREFIX}-${host}-audit.jsonl`), () => {}, "") ?? [];
    const agent = rows.filter((r) => r.event_kind === "agent.request");
    const signs = agent.filter((r) => r.payload.message_type === SSH_AGENTC_SIGN_REQUEST);
    const served = signs.filter((r) => r.payload.outcome === "served");
    const denies = {};
    for (const r of signs.filter((r) => r.payload.outcome === "refused")) denies[r.payload.reason] = (denies[r.payload.reason] ?? 0) + 1;
    checkpoint[SEATS[host].seat] = { harvest: [rows[0]?.sequence ?? null, rows.at(-1)?.sequence ?? null], brokered_sign_ops: signs.length, served: served.length, unique_keys: new Set(signs.map((r) => r.payload.key_fingerprint)).size, denies_by_reason: denies, served_duration_us: served.length ? { p50: nearestRank(served.map((r) => r.payload.duration_us), 0.5), p95: nearestRank(served.map((r) => r.payload.duration_us), 0.95) } : null, bound_by_per_destination: seats[host]?.observations.bound_by_per_destination ?? null };
  }

  const dates = [g3.date, f1.date, ...SEAT_ORDER.map((h) => dateOf(seats[h].derived && readJson(join(transcripts, `${PREFIX}-${h}-run.json`), () => {}, "")?.started))].filter(Boolean).sort();
  const heads = { g3: g3.head, f1: f1.head, ...Object.fromEntries(SEAT_ORDER.map((h) => [h, seats[h].derived.head])) };
  const criteria = [
    f1.criterion,
    { id: "ARM.mac_dev_on", ...seats.thor.criteria["ARM.mac_dev_on"], pass: true, status: "evaluated" },
    { id: "DOGFOOD.avf_on", ...seats.thor.criteria["DOGFOOD.avf_on"], pass: true, status: "evaluated" },
    { id: "G4.denied_uncovered_destination", ...seats.thor.criteria["G4.denied_uncovered_destination"], pass: true, status: "evaluated" },
    { id: "DOGFOOD.container_off", ...seats.odin.criteria["DOGFOOD.container_off"], pass: true, status: "evaluated" },
    g3.criterion,
    { id: "G1.per_backend", expected: "G1 recorded per backend from M3.2 (container) and M3.3 (AVF, Firecracker) — their validators re-run green, verdicts cited — and ratified on the fleet for the container tier (odin-dev) and the AVF tier (mac-dev) by the dogfood legs' served signatures through the door; Firecracker's fleet line is the M3.3 rig record, stated as such", actual: `M3.2 re-derives (${JSON.stringify(verdictOf("M3.2.jsonl"))}); M3.3 re-derives (${JSON.stringify(verdictOf("M3.3.jsonl"))}); fleet: odin-dev ${seats.odin.derived.launch_kind} ${seats.odin.derived.served_signs} served signs, mac-dev ${seats.thor.derived.launch_kind} ${seats.thor.derived.served_signs} served signs; Firecracker = the M3.3 rig record`, pass: true, status: "evaluated" },
    { id: "P3-34.pins", expected: "the S9a/S9b commits the record leans on (the fleet-shaped door pin with its discriminate run, the P3-10 startup line, the two-posture G3 rig with its odin run and splices) are on the branch with their proofs in their own bodies", actual: pinsFound.map((p) => `${p.sha.slice(0, 7)} ${p.item}`).join("; "), pass: true, status: "evaluated" },
    { id: "CHECKPOINT.inputs", expected: "recorded, not gated: from mac-dev's and odin-dev's chains over the collection window — brokered sign ops, unique keys, deny counts by reason, served-sign duration_us, bound_by per destination; a second harvest at S10 feeds the keep/scale ruling on phase 4's sequencing", actual: JSON.stringify(checkpoint), pass: null, status: "recorded" },
  ];
  // The hard criteria pass iff nothing failed while deriving them; only the
  // G3 bracket carries its own boolean.
  const hard = criteria.filter((c) => !BRACKET_ONLY.includes(c.id) && !RECORDED_ONLY.includes(c.id));
  const verdict = problems.length ? "FAIL" : !g3.criterion.pass ? "FINDINGS" : "PASS";
  const record = {
    hypothesis: "M3.4",
    run_id: `${PREFIX}-${dates[dates.length - 1]}-thor@${shortHead(heads.thor)}+odin@${shortHead(heads.odin)}+g3@${shortHead(heads.g3)}`,
    host: `mac-dev: thor (${seats.thor.derived.launch_kind}, ${SEATS.thor.tier}, posture on) | odin-dev: odin (${seats.odin.derived.launch_kind}, ${SEATS.odin.tier}, posture off) | G3: odin rig at ${shortHead(heads.g3)} (${g3.hostLine}) | F1: the seq-4 ceremony at ${shortHead(heads.f1)}`,
    pin: `The 3.4 close on the real fleet: the dogfood legs at thor@${heads.thor} and odin@${heads.odin} (the promoted 3.4-branch bundles the sidecars record), the G3 rig at ${heads.g3} (nextest ${g3.nextestRunId}), the F1 ceremony session at ${heads.f1}; every fleet criterion joined on chain order from one paged all-kinds harvest per seat. The S9a/S9b unit halves are the pins listed under P3-34.pins.`,
    derivation: {
      validator: "tools/gortyn-m34/validate-m34-evidence.mjs (--assemble derives this line; the default mode re-derives and compares); joins by tools/gortyn-m34/joins.mjs, harvests by harvest-m34.mjs; the G1 halves by the M3.2/M3.3 validators re-run",
      pins_file: PINS_FILE,
      content_root: contentRoot,
      legs: { f1: f1.block, thor: seats.thor.derived, odin: seats.odin.derived, g3: g3.block },
      observations: { thor: seats.thor.observations, odin: seats.odin.observations },
      checkpoint,
      pins: pinsFound,
      hard_criteria: hard.map((c) => c.id),
    },
    criteria,
    verdict: verdict === "PASS"
      ? "PASS — every hard criterion met on the real fleet (F1, the arming, the AVF dogfood at on, the G4 denial, the container dogfood at off, G1 per backend, the pins); G3's on-posture bracket met — the < 5 ms proposal is RATIFIED, qualified to the instrument (container tier, the rig's relay + real ssh-agent, N = 30, both postures)"
      : verdict === "FINDINGS"
        ? "FINDINGS — every hard criterion met on the real fleet; G3's on-posture bracket NOT met at this cut — the < 5 ms proposal is RETAINED with the finding, never moved"
        : "FAIL — a hard criterion is unmet (the problems list names it)",
  };
  return { problems, record };
}

/// The committed record against the derived one. A copy of
/// `compareRecord` that admits the one recorded-only row (`pass: null`,
/// `status: recorded`).
function compare(rec, want, fail) {
  if (rec.hypothesis !== "M3.4") fail(`hypothesis is ${JSON.stringify(rec.hypothesis)}, not "M3.4"`);
  for (const k of ["run_id", "host", "pin", "derivation", "criteria", "verdict"]) if (!(k in rec)) fail(`record lacks ${k}`);
  if (rec.run_id !== want.run_id) fail(`run_id ${rec.run_id} != derived ${want.run_id}`);
  if (rec.host !== want.host) fail("host disagrees with the derivation");
  if (rec.pin !== want.pin) fail("pin disagrees with the derivation");
  const seen = new Set();
  for (const c of Array.isArray(rec.criteria) ? rec.criteria : []) {
    if (seen.has(c.id)) fail(`duplicate criterion id ${c.id}`);
    if (!CRITERIA.includes(c.id)) fail(`unknown criterion id ${c.id}`);
    seen.add(c.id);
    const w = want.criteria.find((x) => x.id === c.id);
    if (!w) continue;
    if (c.status !== w.status) fail(`criterion ${c.id} status is ${c.status}, not ${w.status}`);
    if (c.pass !== w.pass) fail(`criterion ${c.id} pass is ${c.pass}, derived ${w.pass}`);
    for (const k of ["expected", "actual"]) if (c[k] !== w[k]) fail(`criterion ${c.id} ${k} disagrees with the derivation: ${JSON.stringify(c[k]).slice(0, 160)}`);
  }
  for (const id of CRITERIA) if (!seen.has(id)) fail(`missing required criterion ${id}`);
  if (JSON.stringify(rec.derivation) !== JSON.stringify(want.derivation)) fail("derivation disagrees with the transcripts (re-run --assemble and diff)");
  if (rec.verdict !== want.verdict) fail(`verdict ${JSON.stringify(rec.verdict)} != derived ${JSON.stringify(want.verdict)}`);
}

export function validate(opts) {
  if (!existsSync(opts.record)) return [`record missing: ${opts.record}`];
  const lines = readFileSync(opts.record, "utf8").split("\n").filter((l) => l.trim() !== "");
  if (lines.length !== 1) return [`record must be exactly one JSON line (found ${lines.length})`];
  let rec;
  try { rec = JSON.parse(lines[0]); } catch (e) { return [`record is not JSON: ${e.message}`]; }
  const { problems, record: want } = derive(opts.transcripts);
  if (!want) return problems;
  compare(rec, want, (m) => problems.push(m));
  return problems;
}

// The self-test (the synthetic fixture + the mutation table) lives in
// `m34-selftest.mjs`, which imports this module — so `--self-test` runs it
// as its own process rather than through a cyclic import.
const isMain = process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) {
  const opts = parseArgs(process.argv.slice(2));
  if (opts.selfTest) {
    const r = spawnSync(process.execPath, [join(dirname(fileURLToPath(import.meta.url)), "m34-selftest.mjs")], { stdio: "inherit" });
    process.exit(r.status ?? 1);
  }
  if (opts.assemble) {
    const { problems, record } = derive(opts.transcripts);
    if (problems.length) { for (const p of problems) console.error(`FAIL: ${p}`); process.exit(1); }
    process.stdout.write(`${JSON.stringify(record)}\n`);
    process.exit(0);
  }
  const problems = validate(opts);
  if (problems.length) { for (const p of problems) console.error(`FAIL: ${p}`); process.exit(1); }
  console.log(`M3.4 evidence: ${opts.record} re-derives from its transcripts`);
}
