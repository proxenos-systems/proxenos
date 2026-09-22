#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/4.6 S7a — the M4.6 validator: the committed record's DERIVATION
// re-derives from its transcripts (default), `--assemble` derives the
// `{derivation}` line for the referenced-record stub, `--self-test` proves
// the checks discriminate.
//
// M4.6 is the phase-4 close on the REAL fleet: the G5 overhead bracket
// (P4-55a) and the non-requester refusal (P4-55b), the counted budget spent
// live (P4-57), the Checkpoint's SCHEDULED N across both tiers (P4-59), the
// joint demo (P4-58), and G6 in both orderings for omission (P4-56a) and
// device detach (P4-56b). The record is the REFERENCED form (`tools/evidence`
// scrapes the PRD close texts into `criteria[]`); THIS validator owns the
// `derivation` block — it re-derives, from the committed transcripts, every
// key under `derivation.legs.{g5,budget,checkpoint,demo,g6_omission,
// g6_detach}`, plus `derivation.frigg_flip`, `derivation.ceremonies`,
// `derivation.fleet_ops` and `derivation.content_root`, and compares each
// byte-for-byte (`JSON.stringify` per key, the m34 :824 rule). Every OTHER
// `derivation` key is author-sourced and passes through untouched. The
// verdict is three-valued (phase-2 rule): FAIL when a hard leg refuses;
// FINDINGS when only the G5 bracket is RETAINED (never a red); PASS
// otherwise.
//
// Cross-chain joins are on decision 8's (correlation_id, request_index),
// never a wall clock. The RTT term of the G5 bracket is modelled as the
// MEDIAN of R's `path_report` telemetry for K over the bracket (harvest rows
// carry no wall clock that is comparable across two chains, so a per-sample
// nearest-at-or-before join is not sound here — the median path RTT is the
// honest subtrahend, cross-checked against the independent ICMP series and
// recorded as `rtt_model`).
//
// Zero-dependency; node >= 18.

import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { readJson } from "../gortyn-evidence/g1-criteria.mjs";
import {
  ENDPOINT_HEX, PREFIX, SSH_AGENTC_SIGN_REQUEST,
  checkPartition, connEvents, evidenceContentRoot,
  joinRK, labelFor, nearestRank, pathReports, requireDecoded, streamOpens,
} from "./m46-common.mjs";

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..");
const DEFAULTS = {
  record: join(REPO, "docs/prds/gortyn/results/M4.6.jsonl"),
  transcripts: join(REPO, "docs/prds/gortyn/results/transcripts"),
};

/// D5-shaped: the G5 bracket ratifies `p95(added − path RTT) ≤ 5 ms`.
export const G5_BRACKET_US = 5000;
/// The bracket needs a warm cohort of at least this many samples.
export const G5_WARM_FLOOR = 30;
/// The Checkpoint's scheduled floor (P4-59; the PRD's ≥ 30 across both tiers).
export const CHECKPOINT_N_REQUIRED = 30;

/// The 15 close-text criteria (referenced from the PRD at the record's rev;
/// the ids the record's `criteria[]` must carry, in order).
export const CRITERIA = [
  "P4-55a", "P4-55b", "P4-56a", "P4-56b", "P4-57a", "P4-57b", "P4-57c",
  "P4-58", "P4-59", "P4-60a", "P4-60b", "P4-60c", "P4-60d", "P4-60e",
];
/// The re-derived derivation keys (everything else in `derivation` is
/// author-sourced and passes through untouched on compare).
export const DERIVED_KEYS = ["legs", "frigg_flip", "ceremonies", "fleet_ops", "content_root", "rtt_model", "hard_criteria"];
/// The witness files (M4.6-*) that stand OUTSIDE the sidecar partition — the
/// raw recordings and telemetry slices no sidecar claims. Everything else
/// M4.6-* is a partition payload owned by exactly one `*-run.json` sidecar.
const WITNESS_MATCHERS = [
  /-mesh-log-[a-z-]+\.txt$/,      // the windowed proxd.out.log slices
  /^M4\.6-g5-ping\.txt$/,          // the independent ICMP series
  /^M4\.6-demo\.cast$/,            // the asciinema recording
  /^M4\.6-demo-typescript\.txt$/,  // the rendered typescript
  /^M4\.6-demo-(probe|samples|phases|marks)\.[a-z]+$/, // the probe's raw output
];
const isWitness = (name) => WITNESS_MATCHERS.some((re) => re.test(name));

function parseArgs(argv) {
  const opts = { ...DEFAULTS, selfTest: false, assemble: false };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--self-test") opts.selfTest = true;
    else if (a === "--assemble") opts.assemble = true;
    else if (a.startsWith("--") && a.slice(2) in DEFAULTS && i + 1 < argv.length) opts[a.slice(2)] = resolve(argv[++i]);
    else { console.error("usage: validate-m46-evidence.mjs [--assemble | --self-test] [--record F] [--transcripts D]"); process.exit(2); }
  }
  return opts;
}

// --- small helpers -----------------------------------------------------------

function readJsonl(path, fail, what) {
  if (!existsSync(path)) { fail(`${what} missing: ${path}`); return null; }
  const out = [];
  const lines = readFileSync(path, "utf8").split("\n").filter((l) => l.trim() !== "");
  for (let i = 0; i < lines.length; i++) {
    try { out.push(JSON.parse(lines[i])); } catch (e) { fail(`${what} line ${i + 1} is not JSON: ${e.message}`); return null; }
  }
  return out;
}

const intUs = (v) => (v == null ? null : Math.round(v));

/// `requireDecoded` throws (a harvest read by a pre-4.6 client is unusable);
/// turn that throw into a leg problem rather than an uncaught fault.
function guardDecoded(rows, fail, label) {
  try { requireDecoded(rows); return true; } catch (e) { fail(`${label}: ${e.message}`); return false; }
}
const median = (xs) => (xs.length === 0 ? null : nearestRank(xs, 0.5));

/// The forwarded sign rows (type 13) of a harvest, in one direction.
function signRows(rows, direction) {
  return rows.filter(
    (r) => r.event_kind === "agent.request"
      && r.payload?.message_type === SSH_AGENTC_SIGN_REQUEST
      && r.payload?.direction === direction,
  );
}

/// The correlation ids in first-appearance order among a seat's dialed rows
/// (identities OR sign) — the stream OPEN order, to join to the log's
/// ordered `agent forwarding stream accepted` lines.
function streamOrder(dialedRows) {
  const seen = [];
  const set = new Set();
  for (const r of dialedRows) {
    const c = r.payload?.correlation_id;
    if (typeof c === "string" && c !== "" && !set.has(c)) { set.add(c); seen.push(c); }
  }
  return seen;
}

// --- the G5 leg (P4-55a) -----------------------------------------------------

function deriveG5(dir, facts, fail) {
  const driver = readJson(join(dir, `${PREFIX}-g5-driver.json`), fail, "g5 driver");
  const rRows = readJsonl(join(dir, `${PREFIX}-mac-dev-audit.jsonl`), fail, "R harvest (mac-dev)");
  const kRows = readJsonl(join(dir, `${PREFIX}-odin-dev-audit.jsonl`), fail, "K harvest (odin-dev)");
  const logPath = join(dir, `${PREFIX}-g5-mesh-log-mac-dev.txt`);
  const pingPath = join(dir, `${PREFIX}-g5-ping.txt`);
  if (!driver || !rRows || !kRows) return null;
  if (!existsSync(logPath)) { fail("g5: the mesh-log witness is missing"); return null; }
  if (!existsSync(pingPath)) { fail("g5: the ICMP ping witness is missing"); return null; }
  if (!guardDecoded(rRows, fail, "g5 R harvest") || !guardDecoded(kRows, fail, "g5 K harvest")) return null;

  const peerHex = driver.peer_hex;
  const peerUuid = driver.peer_uuid;
  const logText = readFileSync(logPath, "utf8");

  // The dialed vs served forwarded signs, joined on (correlation, index),
  // scoped to the driver's sequence window on R and to SERVED outcomes (so
  // the budget leg's relayed-refusal row cannot leak into the bracket).
  const [winLo, winHi] = Array.isArray(driver.dialer_sequence_window) ? driver.dialer_sequence_window : [0, Number.MAX_SAFE_INTEGER];
  const rDialed = rRows.filter((r) => r.event_kind === "agent.request" && r.payload?.direction === "dialed"
    && r.payload?.peer_device_uuid === peerUuid && r.sequence > winLo && r.sequence <= winHi);
  const dialedSigns = signRows(rDialed, "dialed").filter((r) => r.payload?.outcome === "served");
  const dialedCorr = new Set(dialedSigns.map((r) => r.payload.correlation_id));
  const servedSigns = signRows(kRows, "served").filter((r) => r.payload?.outcome === "served" && dialedCorr.has(r.payload?.correlation_id));
  let pairs;
  try {
    pairs = joinRK(dialedSigns.map((r) => ({ sequence: r.sequence, correlation_id: r.payload.correlation_id, request_index: r.payload.request_index, duration_us: r.payload.duration_us })),
      servedSigns.map((r) => ({ sequence: r.sequence, correlation_id: r.payload.correlation_id, request_index: r.payload.request_index, duration_us: r.payload.duration_us })));
  } catch (e) { fail(`g5: the sign join refused (an unmatched twin): ${e.message}`); return null; }

  // Stream labels: the ordered stream opens join to correlation ids by order.
  const opens = streamOpens(logText, peerUuid);
  const order = streamOrder(rDialed);
  if (opens.length !== order.length) { fail(`g5: ${opens.length} stream-open line(s) but ${order.length} distinct stream(s) — the open/stream join is off`); return null; }
  const reusedOf = new Map(order.map((c, i) => [c, opens[i].reused]));

  // Path telemetry over the bracket: only direct, else instrument fault.
  const reports = pathReports(logText, peerHex);
  if (reports.length === 0) { fail("g5: no path_report for K in the bracket"); return null; }
  const nonDirect = reports.filter((p) => p.path_kind !== "direct");
  if (nonDirect.length > 0) { fail(`g5: ${nonDirect.length} non-direct path_report(s) in the bracket (${nonDirect.map((p) => p.path_kind).join(",")}) — an instrument fault, not a ruling`); return null; }
  const rtts = reports.map((p) => p.rtt_ms).filter((v) => v != null);
  if (rtts.length === 0) { fail("g5: every path_report RTT was the `-` sentinel — no telemetry RTT"); return null; }
  const rttMedianMs = median(rtts);

  // The independent ICMP cross-check (standard `time=<ms>` output).
  const pings = [...readFileSync(pingPath, "utf8").matchAll(/time[=<]([0-9.]+)\s*ms/g)].map((m) => Number(m[1]));
  if (pings.length === 0) { fail("g5: the ping witness carries no time= samples"); return null; }
  const pingMedianMs = median(pings);
  const tolerance = Math.max(1.0, 0.25 * pingMedianMs);
  if (Math.abs(rttMedianMs - pingMedianMs) > tolerance) {
    fail(`g5: path_report RTT median ${rttMedianMs} ms disagrees with ping median ${pingMedianMs} ms beyond ${tolerance.toFixed(2)} ms — an instrument fault`);
    return null;
  }

  // The warm cohort is the SIGN pairs — each rides an already-accepted
  // stream, so its label is `accepted` and its request_index must be > 0; a
  // request_index 0 in the warm set is an instrument fault. The stream OPENS
  // (the index-0 identities) supply the cold/fresh counts, from their
  // `reused` flag alone (cold = the one dial after R's restart).
  const warm = [];
  for (const { dialed, served } of pairs) {
    if (reusedOf.get(dialed.correlation_id) == null) { fail(`g5: sign on ${dialed.correlation_id} has no stream-open line`); return null; }
    if (dialed.request_index === 0) { fail("g5: a request_index 0 row in the warm set"); return null; }
    if (labelFor(dialed.request_index, false) !== "accepted") { fail(`g5: a warm sign labelled ${labelFor(dialed.request_index, false)}`); return null; }
    warm.push({ index: dialed.request_index, added_us: dialed.duration_us - served.duration_us });
  }
  if (warm.length < G5_WARM_FLOOR) { fail(`g5: only ${warm.length} warm sample(s) (< ${G5_WARM_FLOOR}) — the bracket is unproven`); return null; }
  const coldCount = opens.filter((o) => !o.reused).length;
  const freshCount = opens.filter((o) => o.reused).length;

  const rttUs = Math.round(rttMedianMs * 1000);
  const nets = warm.map((s) => s.added_us - rttUs);
  const added_p95 = intUs(nearestRank(warm.map((s) => s.added_us), 0.95));
  const net_p95 = intUs(nearestRank(nets, 0.95));
  const verdict = net_p95 <= G5_BRACKET_US ? "RATIFIED" : "RETAINED";
  return {
    block: {
      warm_n: warm.length,
      cold: coldCount,
      fresh: freshCount,
      added_p95_us: added_p95,
      rtt_median_us: rttUs,
      net_p95_us: net_p95,
      bracket_us: G5_BRACKET_US,
      ping_median_ms: pingMedianMs,
      rtt_median_ms: rttMedianMs,
      rtt_tolerance_ms: Math.round(tolerance * 1000) / 1000,
      verdict,
    },
    bracketMet: verdict === "RATIFIED",
  };
}

// --- P4-55b: the non-requester refusal ---------------------------------------

function deriveNonRequester(dir, fail) {
  // X's own harvest carries the refused open; K's carries the grant.denied.
  const xRows = readJsonl(join(dir, `${PREFIX}-x-audit.jsonl`), fail, "X harvest");
  const kRows = readJsonl(join(dir, `${PREFIX}-odin-dev-audit.jsonl`), () => {}, "K harvest") ?? [];
  if (!xRows) return null;
  if (!guardDecoded(xRows, fail, "P4-55b X harvest")) return null;
  const refusedOpen = xRows.find(
    (r) => r.event_kind === "agent.request" && r.payload?.outcome === "refused"
      && r.payload?.reason === "no_matching_grant" && r.payload?.direction === "dialed",
  );
  const closed = xRows.find((r) => r.event_kind === "agent.connection_closed" && r.payload?.reason === "mesh_closed");
  const kDenied = kRows.find((r) => r.event_kind === "grant.denied" && r.payload?.reason === "no_matching_grant");
  if (!refusedOpen) fail("P4-55b: no X agent.request{refused, no_matching_grant, dialed}");
  if (!closed) fail("P4-55b: no X agent.connection_closed{mesh_closed}");
  return {
    x_refused_reason: refusedOpen?.payload?.reason ?? null,
    x_request_index: refusedOpen?.payload?.request_index ?? null,
    x_closed: closed != null,
    k_denied_reason: kDenied?.payload?.reason ?? null,
  };
}

// --- the budget leg (P4-57) --------------------------------------------------

function deriveBudget(dir, fail) {
  const driver = readJson(join(dir, `${PREFIX}-budget-driver.json`), fail, "budget driver");
  const kRows = readJsonl(join(dir, `${PREFIX}-odin-dev-audit.jsonl`), fail, "K harvest");
  const rRows = readJsonl(join(dir, `${PREFIX}-mac-dev-audit.jsonl`), fail, "R harvest");
  const logPath = join(dir, `${PREFIX}-budget-mesh-log-mac-dev.txt`);
  if (!driver || !kRows || !rRows) return null;
  if (!existsSync(logPath)) { fail("budget: the mesh-log witness is missing"); return null; }
  if (!guardDecoded(kRows, fail, "budget K harvest") || !guardDecoded(rRows, fail, "budget R harvest")) return null;

  const budget = driver.budget;
  const countedId = driver.counted_grant_id;
  // K's counted allows (counted:true, the counted grant) and the exhaustion.
  const countedAllows = kRows.filter((r) => r.event_kind === "grant.allowed" && r.payload?.counted === true && r.payload?.grant_id === countedId);
  const exhausted = kRows.find((r) => r.event_kind === "grant.denied" && r.payload?.reason === "budget_exhausted");
  // R's relayed refusal.
  const rRelayed = rRows.find((r) => r.event_kind === "agent.request" && r.payload?.outcome === "refused" && r.payload?.reason === "budget_exhausted" && r.payload?.direction === "dialed");
  if (countedAllows.length !== budget) fail(`budget: ${countedAllows.length} counted grant.allowed on K, expected ${budget}`);
  if (!exhausted) fail("budget: no K grant.denied{budget_exhausted}");
  if (!rRelayed) fail("budget: no R agent.request{refused, budget_exhausted, dialed} (the relayed reason)");

  // "Still up": no conn_closed/conn_registered for K between exhaustion and
  // the last control exit (read from the log witness). K's endpoint hex is
  // resolved from the driver's named key-holding seat.
  const kHex = ENDPOINT_HEX[driver.key_holder_seat];
  if (!kHex) { fail(`budget: unknown key-holding seat ${JSON.stringify(driver.key_holder_seat)}`); return null; }
  const events = connEvents(readFileSync(logPath, "utf8"), kHex);
  const disruptions = events.length;
  if (disruptions > 0) fail(`budget: ${disruptions} conn_registered/conn_closed for K during the leg — the connection did not stay up`);
  // The control series proves the connection survived exhaustion: every
  // control ssh the driver observed exited 0. A served-sign row carries no
  // `counted` flag (that is a grant.allowed field), so the connection's
  // survival is read from the driver's observed exits + the absence of any
  // conn event, not by re-labelling K's served signs.
  const controlExitsZero = Array.isArray(driver.control) ? driver.control.filter((c) => c.exit === 0).length : 0;
  if (controlExitsZero !== driver.control_n) fail(`budget: ${controlExitsZero}/${driver.control_n} control signs exited 0 — the connection did not survive exhaustion`);
  return {
    budget,
    counted_served: countedAllows.length,
    exhausted: exhausted != null,
    relayed_reason: rRelayed?.payload?.reason ?? null,
    connection_disruptions: disruptions,
    control_exits_zero: controlExitsZero,
    control_n: driver.control_n,
  };
}

// --- the Checkpoint leg (P4-59) ----------------------------------------------

function deriveCheckpoint(dir, fail) {
  const tiers = {};
  let total = 0;
  for (const tier of ["avf", "container"]) {
    const d = readJson(join(dir, `${PREFIX}-checkpoint-${tier}-driver.json`), fail, `checkpoint ${tier} driver`);
    if (!d) return null;
    tiers[tier] = { n_scheduled: d.n_scheduled, steps_exit_zero: d.steps_exit_zero, sandbox_id: d.sandbox_id, forward_seat: d.forward_seat };
    total += d.steps_exit_zero;
  }
  if (total < CHECKPOINT_N_REQUIRED) fail(`checkpoint: ${total} forwarded signs across both tiers, fewer than the scheduled ${CHECKPOINT_N_REQUIRED}`);
  return { n_required: CHECKPOINT_N_REQUIRED, total_forwarded_signs: total, tiers };
}

// --- the G6 legs (P4-56) -----------------------------------------------------

function deriveG6(dir, leg, expectReason, fail) {
  const hold = readJson(join(dir, `${PREFIX}-g6-${leg}-hold.json`), fail, `g6 ${leg} hold`);
  const dial = readJson(join(dir, `${PREFIX}-g6-${leg}-dial.json`), fail, `g6 ${leg} dial`);
  const twin = readJson(join(dir, `${PREFIX}-g6-${leg}-twin.json`), fail, `g6 ${leg} twin`);
  if (!hold || !dial || !twin) return null;
  if (dial.reason !== expectReason) fail(`g6 ${leg}: dial reason ${JSON.stringify(dial.reason)} != ${JSON.stringify(expectReason)}`);
  if (dial.close_observed !== true) fail(`g6 ${leg}: the attributed close was not observed`);
  if (dial.exit_255 !== true) fail(`g6 ${leg}: ssh did not exit 255`);
  if (dial.stderr_is_agent_refusal !== true) fail(`g6 ${leg}: ssh stderr was a timeout/banner, not an agent refusal`);
  // Stamp ordering on K (string compare on ISO stamps; cross-host never
  // differenced — R's dial stamps are recorded beside, never subtracted).
  if (!(hold.t_entered <= hold.t_install && hold.t_install <= hold.t_release)) {
    fail(`g6 ${leg}: hold stamp order violated (entered ${hold.t_entered} install ${hold.t_install} release ${hold.t_release})`);
  }
  const twinRefused = leg === "omission" ? twin.exit_255 === true : twin.exit_1 === true;
  if (!twinRefused) fail(`g6 ${leg}: the twin was not refused (${JSON.stringify(twin)})`);
  return {
    reason: dial.reason,
    close_observed: dial.close_observed,
    ssh_exit: dial.ssh_exit,
    t_entered: hold.t_entered,
    t_install: hold.t_install,
    t_release: hold.t_release,
    twin_exit: twin.exit,
  };
}

// --- the demo leg (P4-58) — structural, recorded ----------------------------

const DEMO_FILES = [
  "M4.6-demo.cast", "M4.6-demo-typescript.txt", "M4.6-demo-probe.json",
  "M4.6-demo-samples.jsonl", "M4.6-demo-phases.jsonl", "M4.6-demo-marks.jsonl",
  "M4.6-demo-context.json", "M4.6-demo-audit-mac-dev.jsonl",
  "M4.6-demo-audit-odin-dev.jsonl", "M4.6-demo-audit-frigg.jsonl",
  "M4.6-demo-mesh-log-mac-dev.txt", "M4.6-demo-rows.jsonl",
];

function deriveDemo(dir, fail) {
  const missing = DEMO_FILES.filter((f) => !existsSync(join(dir, f)));
  if (missing.length > 0) { fail(`demo: missing file(s): ${missing.join(", ")}`); return null; }
  const probe = readJson(join(dir, "M4.6-demo-probe.json"), fail, "demo probe");
  if (!probe) return null;
  return { survived: probe.survived === true, files: DEMO_FILES.length };
}

// --- the frigg-flip + ceremonies + fleet-ops (recorded) ----------------------

function deriveFriggFlip(dir, fail) {
  const phases = ["revert", "rearm", "scan"];
  const present = {};
  for (const p of phases) {
    const ok = existsSync(join(dir, `${PREFIX}-frigg-flip-${p}.txt`));
    if (!ok) fail(`frigg-flip: the ${p} transcript is missing`);
    present[p] = ok;
  }
  return present;
}

function deriveCeremonies(dir, fail) {
  const out = {};
  for (const which of ["a", "b"]) {
    const run = readJson(join(dir, `${PREFIX}-ceremonies-${which}-run.json`), fail, `ceremony ${which} run`);
    if (!run) continue;
    out[which] = { evidence_files: Array.isArray(run.evidence_files) ? run.evidence_files.length : 0 };
  }
  return out;
}

function deriveFleetOps(dir, fail) {
  const sidecar = readJson(join(dir, "M4-ops-sidecar.json"), fail, "fleet-ops sidecar");
  if (!sidecar) return null;
  // Lifted verbatim (the F1-rode-M3.4 pattern): the ops record is the
  // fleet-ops window's, not the M4.6 partition's.
  return sidecar.leg_block ?? null;
}

// --- the partition + content root -------------------------------------------

function deriveContentRoot(dir, fail) {
  const sidecarNames = readdirSync(dir).filter((f) => f.startsWith(`${PREFIX}-`) && f.endsWith("-run.json"));
  const sidecars = {};
  for (const name of sidecarNames) sidecars[name] = readJson(join(dir, name), fail, `sidecar ${name}`);
  const witnesses = readdirSync(dir).filter((f) => f.startsWith(`${PREFIX}-`) && isWitness(f));
  const payloads = checkPartition(dir, sidecars, witnesses, fail);
  return evidenceContentRoot(dir, [...payloads, ...Object.keys(sidecars)]);
}

// --- derive + validate -------------------------------------------------------

export function derive(transcriptsDir) {
  const problems = [];
  const fail = (m) => problems.push(m);

  const g5 = deriveG5(transcriptsDir, null, fail);
  const nonRequester = deriveNonRequester(transcriptsDir, fail);
  const budget = deriveBudget(transcriptsDir, fail);
  const checkpoint = deriveCheckpoint(transcriptsDir, fail);
  const g6Omission = deriveG6(transcriptsDir, "omission", "grant-revoked", fail);
  const g6Detach = deriveG6(transcriptsDir, "detach", "revoked", fail);
  const demo = deriveDemo(transcriptsDir, fail);
  const friggFlip = deriveFriggFlip(transcriptsDir, fail);
  const ceremonies = deriveCeremonies(transcriptsDir, fail);
  const fleetOps = deriveFleetOps(transcriptsDir, fail);
  let contentRoot = null;
  try { contentRoot = deriveContentRoot(transcriptsDir, fail); } catch (e) { fail(`content root: ${e.message}`); }

  const derivation = {
    validator: "tools/gortyn-m46/validate-m46-evidence.mjs (--assemble derives this block; the default mode re-derives and compares); joins by tools/gortyn-m46/m46-common.mjs, harvests by tools/gortyn-m34/harvest-m34.mjs",
    rtt_model: "the G5 RTT term is the median of R's path_report telemetry for K over the bracket (direct only), cross-checked against the independent ICMP median within tolerance",
    legs: {
      g5: g5?.block ?? null,
      g5_non_requester: nonRequester,
      budget,
      checkpoint,
      demo,
      g6_omission: g6Omission,
      g6_detach: g6Detach,
    },
    frigg_flip: friggFlip,
    ceremonies,
    fleet_ops: fleetOps,
    content_root: contentRoot,
    hard_criteria: ["P4-55a", "P4-55b", "P4-56a", "P4-56b", "P4-57a", "P4-57b", "P4-57c", "P4-59"],
  };

  // The verdict: FAIL on any problem deriving a hard leg; FINDINGS if only
  // the G5 bracket is RETAINED; PASS otherwise.
  const bracketRetained = g5 != null && g5.bracketMet === false;
  const verdict = problems.length ? "FAIL" : bracketRetained ? "FINDINGS" : "PASS";
  return { problems, derivation, verdict };
}

/// Compare a committed record's derivation to the re-derived one: every
/// re-derived key byte-equal (the m34 :824 rule), other keys ignored (they
/// are author-sourced), the verdict equal.
export function validate(opts) {
  if (!existsSync(opts.record)) return [`record missing: ${opts.record}`];
  const lines = readFileSync(opts.record, "utf8").split("\n").filter((l) => l.trim() !== "");
  if (lines.length !== 1) return [`record must be exactly one JSON line (found ${lines.length})`];
  let rec;
  try { rec = JSON.parse(lines[0]); } catch (e) { return [`record is not JSON: ${e.message}`]; }
  const { problems, derivation, verdict } = derive(opts.transcripts);
  if (problems.length) return problems;

  const out = [];
  if (rec.hypothesis !== "M4.6") out.push(`hypothesis is ${JSON.stringify(rec.hypothesis)}, not "M4.6"`);
  const recDeriv = rec.derivation ?? {};
  for (const key of DERIVED_KEYS) {
    if (JSON.stringify(recDeriv[key]) !== JSON.stringify(derivation[key])) {
      out.push(`derivation.${key} disagrees with the transcripts (re-run --assemble and diff)`);
    }
  }
  // The referenced criteria: the ids present and in order (tools/evidence
  // owns their prose; here we only pin the id set the record must carry).
  const ids = Array.isArray(rec.criteria) ? rec.criteria.map((c) => c.id) : [];
  if (JSON.stringify(ids) !== JSON.stringify(CRITERIA)) {
    out.push(`criteria ids ${JSON.stringify(ids)} != the 15 expected ${JSON.stringify(CRITERIA)}`);
  }
  if (rec.verdict !== verdict) out.push(`verdict ${JSON.stringify(rec.verdict)} != derived ${JSON.stringify(verdict)}`);
  return out;
}

const isMain = process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) {
  const opts = parseArgs(process.argv.slice(2));
  if (opts.selfTest) {
    const r = spawnSync(process.execPath, [join(dirname(fileURLToPath(import.meta.url)), "m46-selftest.mjs")], { stdio: "inherit" });
    process.exit(r.status ?? 1);
  }
  if (opts.assemble) {
    const { problems, derivation } = derive(opts.transcripts);
    if (problems.length) { for (const p of problems) console.error(`FAIL: ${p}`); process.exit(1); }
    process.stdout.write(`${JSON.stringify({ derivation })}\n`);
    process.exit(0);
  }
  const problems = validate(opts);
  if (problems.length) { for (const p of problems) console.error(`FAIL: ${p}`); process.exit(1); }
  console.log(`M4.6 evidence: ${opts.record} re-derives from its transcripts`);
}
