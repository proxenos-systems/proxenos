#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/4.6 S7a — the M4.6 validator: the committed record's DERIVATION
// re-derives from its transcripts (default), `--assemble` derives the
// `{derivation}` line for the referenced-record stub, `--self-test` proves
// the checks discriminate.
//
// M4.6 is the gortyn/phase-4 close on the REAL fleet: the G5 overhead bracket
// (P4-55a) and the non-requester refusal (P4-55b), G6 in both orderings for
// omission (P4-56a) and device detach (P4-56b), the counted budget spent live
// (P4-57), the joint demo (P4-58) and the Checkpoint's SCHEDULED N across
// both tiers (P4-59). The record is the REFERENCED form (`tools/evidence`
// scrapes the PRD close texts into `criteria[]`); THIS validator owns the
// `derivation` block — every key in DERIVED_KEYS is re-derived from the
// committed transcripts and compared byte-for-byte (`JSON.stringify` per
// key, the m34 :824 rule); every other `derivation` key is author-sourced and
// passes through. Numbers are integers (µs) so the raw-text round trip is
// byte-stable. The verdict is three-valued (gortyn/phase-2's rule): FAIL when any
// leg's evidence refuses; FINDINGS when the G5 bracket is RETAINED or a demo
// survival read fails (both honest outcomes, never a red); PASS otherwise.
//
// Every assertion is read from the HARVESTS and the committed log slices —
// never from a driver's own verdict about itself. The drivers' records supply
// only what the chains cannot: the bracket stamps (on the dialing seat's
// clock, compared only with that seat's rows and log), the ssh exits, and
// K's hold stamps (compared only with K's rows). Cross-chain joins are on
// decision 8's (correlation_id, request_index), never a wall clock. A stream
// is read by message type: OpenSSH sends `session-bind` first, then the
// identities request, then the sign, so on the fleet a clean stream is
// bind (0) → identities (1) → sign (2), closing with `requests` = its rows.
//
// The layout it reads (`tools/gortyn-m46/README.md`): one harvest per seat per
// window (`M4.6-<seat>-<w1|w2>-audit.jsonl` + its `-run.json` sidecar), the
// drivers' records, the windowed log slices, the demo's files, the frigg-flip
// transcripts, the ceremony artifacts, and the fleet-ops `M4-ops-*` files the
// seat facts come from (lifted, not partitioned).
//
// Zero-dependency; node >= 18.

import { spawnSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { SHA, readJson } from "../gortyn-evidence/g1-criteria.mjs";
import { orderedRows, planeChangesBetween } from "../gortyn-m34/joins.mjs";
import { DEMO_WITNESSES, judgeDemo, loadDemo } from "./demo-extract.mjs";
import {
  DETACH_GRANT_ID, ENDPOINT_HEX, FORWARDING_RECORDS, PATH_LOOKBACK_US, PREFIX, PUBLICKEY_DENIED_RE, SEAT_UUIDS, SSH_AGENTC_SIGN_REQUEST,
  attributedCloses, checkLegSidecar46, checkPartition, checkSeatSidecar46, connEvents, evidenceContentRoot,
  icmpCrossCheck, isMain, isoUs, joinRK, labelFor, loadFleetFacts, nearestRank, pathReports, requireDecoded,
  streamOpens, streamShape, streamsOf, verdictFor,
} from "./m46-common.mjs";

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..");
const DEFAULTS = {
  record: join(REPO, "docs/prds/gortyn/results/M4.6.jsonl"),
  transcripts: join(REPO, "docs/prds/gortyn/results/transcripts"),
};

/// The G5 bracket: `p95(added − path RTT) ≤ 5 ms` (M4.3's proposal).
export const G5_BRACKET_US = 5000;
/// The bracket needs a warm cohort of at least this many samples.
export const G5_WARM_FLOOR = 30;
/// The Checkpoint's scheduled floor (PRD §Checkpoint: ≥ 30 forwarded sign
/// operations across both dialing tiers inside 4.6's window).
export const CHECKPOINT_N_REQUIRED = 30;
/// A member cert's lifetime from its ceremony's issued_at: the 30-day
/// constant (`future/0130`), as the ops window observed it at seq 5.
const CERT_LIFETIME_S = 30 * 24 * 3600;
/// A row written by the door after the ssh exits (the detached close-row
/// writer) still belongs to the stream it closes.
const CLOSE_SLACK_US = 5_000_000;

/// The 14 close-text criteria (referenced from the PRD at the record's rev;
/// the ids the record's `criteria[]` must carry, in order).
export const CRITERIA = [
  "P4-55a", "P4-55b", "P4-56a", "P4-56b", "P4-57a", "P4-57b", "P4-57c",
  "P4-58", "P4-59", "P4-60a", "P4-60b", "P4-60c", "P4-60d", "P4-60e",
];
/// The re-derived derivation keys (everything else in `derivation` is
/// author-sourced and passes through untouched on compare).
export const DERIVED_KEYS = ["legs", "frigg_flip", "ceremonies", "fleet_ops", "head", "content_root", "hard_criteria"];
/// The criteria a failing leg turns into a FAIL; P4-58 (the demo) reads
/// FINDINGS instead, and P4-60 is the docs close (no transcript).
export const HARD_CRITERIA = ["P4-55a", "P4-55b", "P4-56a", "P4-56b", "P4-57a", "P4-57b", "P4-57c", "P4-59"];
/// The witness files (M4.6-*) that stand OUTSIDE the sidecar partition — the
/// raw recordings and telemetry slices no sidecar claims.
const WITNESS_MATCHERS = [
  /-mesh-log-[a-z-]+\.txt$/,      // the windowed proxd log slices (G5, budget, G6, demo)
  /^M4\.6-g5-ping\.txt$/,          // the independent ICMP series
  /^M4\.6-demo\.cast$/,            // the asciinema recording
  /^M4\.6-demo-typescript\.txt$/,  // the rendered typescript
  /^M4\.6-demo-(probe|samples|phases|marks)\.[a-z]+$/, // the probe's raw output + the session marks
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

const R = SEAT_UUIDS["mac-dev"];
const K = SEAT_UUIDS["odin-dev"];

/// Nearest-rank p50/p95/max as integers.
function statsInt(values) {
  if (values.length === 0) return { n: 0, p50: null, p95: null, max: null };
  return { n: values.length, p50: Math.round(nearestRank(values, 0.5)), p95: Math.round(nearestRank(values, 0.95)), max: Math.round(Math.max(...values)) };
}
const within = (t, lo, hi) => t != null && t >= lo && t <= hi;
const tsOf = (row) => isoUs(row.timestamp);
/// The index-bearing rows of streams, in the join's shape.
const joinRows = (rows) => rows.filter((r) => r.payload.request_index != null)
  .map((r) => ({ sequence: r.sequence, correlation_id: r.payload.correlation_id, request_index: r.payload.request_index }));

/// The seat facts and the per-seat-window harvests, loaded once.
function context(dir, fail) {
  let facts = null;
  try { facts = loadFleetFacts(dir); } catch (e) { fail(`fleet facts: ${e.message}`); }
  const cache = new Map();
  const rows = (seat, window) => {
    const key = `${seat}-${window}`;
    if (cache.has(key)) return cache.get(key);
    const name = window === "demo" ? `${PREFIX}-demo-audit-${seat}.jsonl` : `${PREFIX}-${seat}-${window}-audit.jsonl`;
    const path = join(dir, name);
    let out = null;
    if (!existsSync(path)) fail(`the ${seat} ${window} harvest is missing (${name})`);
    else {
      try {
        out = readFileSync(path, "utf8").split("\n").filter((l) => l.trim() !== "").map((l) => JSON.parse(l));
        orderedRows(out);
        requireDecoded(out);
      } catch (e) { fail(`the ${seat} ${window} harvest: ${e.message}`); out = null; }
    }
    cache.set(key, out);
    return out;
  };
  const json = (name) => (existsSync(join(dir, name)) ? readJson(join(dir, name), fail, name) : (fail(`${name} is missing`), null));
  const text = (name) => (existsSync(join(dir, name)) ? readFileSync(join(dir, name), "utf8") : (fail(`${name} is missing`), null));
  return { dir, fail, facts, rows, json, text };
}

/// The dialed streams to `peerUuid` whose FIRST row lies in [lo, hi] on the
/// dialing seat's clock, in chain order.
function dialedStreamsIn(rows, peerUuid, lo, hi) {
  return streamsOf(rows, "dialed")
    .filter((s) => s.requests.length > 0 && s.requests.every((r) => r.payload.peer_device_uuid === peerUuid))
    .filter((s) => within(tsOf(s.requests[0]), lo, hi));
}

/// A clean forwarded stream: served bind? → identities → sign, contiguous,
/// closed `eof` with `requests` = its rows. Returns the problem or null.
function cleanStreamProblem(s) {
  const shape = streamShape(s);
  if (shape.identities.length !== 1 || shape.sign.length !== 1 || shape.bind.length > 1) return `stream ${s.correlation_id} is not bind? → identities → sign (${s.requests.map((r) => r.payload.message_type).join(",")})`;
  if (!shape.contiguous) return `stream ${s.correlation_id} has a lost row (indices ${shape.indices.join(",")})`;
  const notServed = s.requests.find((r) => r.payload.outcome !== "served");
  if (notServed) return `stream ${s.correlation_id} has a request not served (${notServed.payload.outcome} ${notServed.payload.reason})`;
  if (!s.close) return `stream ${s.correlation_id} has no close row`;
  if (s.close.payload.reason !== "eof" || s.close.payload.requests !== s.requests.length) return `stream ${s.correlation_id} closed {${s.close.payload.reason}, requests ${s.close.payload.requests}}, expected {eof, requests ${s.requests.length}}`;
  return null;
}

/// Join a dialing seat's streams to their served twins on the key-holding
/// seat; returns `{pairs, kStreams}` or throws the join's refusal.
function twinsOf(dStreams, kRows) {
  const corr = new Set(dStreams.map((s) => s.correlation_id));
  const kStreams = streamsOf(kRows, "served").filter((s) => corr.has(s.correlation_id));
  const pairs = joinRK(joinRows(dStreams.flatMap((s) => s.requests)), joinRows(kStreams.flatMap((s) => s.requests)));
  return { pairs, kStreams };
}

/// The verdict of a served sign must be `grant.allowed` for `grantId` with
/// the expected `counted`, never advisory (peer signing is enforced at every
/// posture). Returns the problem or null.
function allowProblem(kRows, sign, grantId, counted) {
  const v = verdictFor(kRows, sign);
  if (!v) return `served sign ${sign.sequence} has no ssh-signing verdict before it for its requester`;
  if (v.event_kind !== "grant.allowed" || v.payload.grant_id !== grantId || v.payload.counted !== counted || v.payload.advisory !== false) {
    return `served sign ${sign.sequence}'s verdict is ${v.event_kind}{${v.payload.grant_id ?? v.payload.reason}, counted:${v.payload.counted}, advisory:${v.payload.advisory}}, expected grant.allowed{${grantId}, counted:${counted}, advisory:false}`;
  }
  return null;
}

// --- G5 (P4-55a) -------------------------------------------------------------

function deriveG5(ctx) {
  const fail = (m) => ctx.fail(`g5: ${m}`);
  const driver = ctx.json(`${PREFIX}-g5-driver.json`);
  const rRows = ctx.rows("mac-dev", "w1");
  const kRows = ctx.rows("odin-dev", "w1");
  const log = ctx.text(`${PREFIX}-g5-mesh-log-mac-dev.txt`);
  const kLog = ctx.text(`${PREFIX}-g5-mesh-log-odin-dev.txt`);
  const ping = ctx.text(`${PREFIX}-g5-ping.txt`);
  if (!driver || !rRows || !kRows || log == null || kLog == null || ping == null || !ctx.facts) return null;
  const lo = isoUs(driver.started);
  const hi = isoUs(driver.ended);
  if (lo == null || hi == null || hi < lo) { fail(`the driver's bracket [${driver.started}, ${driver.ended}] is not two ordered µs stamps`); return null; }
  if (!Array.isArray(driver.invocations) || driver.invocations.length !== driver.n || driver.invocations.some((i) => i.exit !== 0)) {
    fail(`the driver recorded ${driver.invocations?.length} invocations for n ${driver.n}, not all exit 0`); return null;
  }

  // R's streams in the bracket: one per invocation, each a clean host-door stream.
  const streams = dialedStreamsIn(rRows, K, lo, hi);
  if (streams.length !== driver.n) { fail(`${streams.length} forwarded stream(s) to K in the bracket, but the driver ran ${driver.n} ssh`); return null; }
  for (const s of streams) {
    const p = cleanStreamProblem(s);
    if (p) { fail(`R: ${p}`); return null; }
    if (s.requests.some((r) => r.payload.sandbox_id !== "")) { fail(`R: stream ${s.correlation_id} did not come through the HOST door (sandbox_id set)`); return null; }
  }

  // The twins on K: 1:1 on (correlation, index), host-door attested, each
  // served sign the CONTROL record's verdict.
  let twins;
  try { twins = twinsOf(streams, kRows); } catch (e) { fail(`the sign join refused (an unmatched twin): ${e.message}`); return null; }
  const control = FORWARDING_RECORDS.control.grant_id;
  for (const ks of twins.kStreams) {
    if (ks.requests.some((r) => r.payload.peer_device_uuid !== R || r.payload.peer_attested_sandbox_id !== "")) { fail(`K: served stream ${ks.correlation_id} is not R's host door (peer ${ks.requests[0].payload.peer_device_uuid}, attested sandbox "${ks.requests[0].payload.peer_attested_sandbox_id}")`); return null; }
    const sign = streamShape(ks).sign[0];
    if (!sign) { fail(`K: served stream ${ks.correlation_id} has no sign row`); return null; }
    // A verdict precedes upstream contact, so an allowed sign can still be
    // refused by K. Its duration is not a served-sign latency sample, even
    // if the dialing seat's twin claims success.
    if (sign.payload.outcome !== "served") { fail(`K: sign ${sign.sequence} is ${sign.payload.outcome} ${sign.payload.reason}, expected served for the latency sample`); return null; }
    const p = allowProblem(kRows, sign, control, false);
    if (p) { fail(`K: ${p} (a K sign row without its adjacent grant.allowed{…-control, counted:false})`); return null; }
  }
  // K's bracket and the future/0111 guard: nothing that changes what the
  // plane answers (a set, a snapshot, a posture = a boot) inside it.
  const kSeqs = twins.kStreams.flatMap((s) => s.requests.map((r) => r.sequence));
  const kBracket = [Math.min(...kSeqs), Math.max(...kSeqs)];
  const planeChanges = planeChangesBetween(kRows, kBracket[0], kBracket[1]);
  if (planeChanges.length) { fail(`${planeChanges.length} plane-change row(s) on K inside the bracket (${planeChanges.map((r) => `${r.event_kind}@${r.sequence}`).join(",")})`); return null; }

  // R's log: the stream opens join to the streams BY ORDER; cold = the one
  // that dialed; the only conn events for K are that dial's registration.
  const kHex = ENDPOINT_HEX["odin-dev"];
  const opens = streamOpens(log, K).filter((o) => within(o.tsUs, lo, hi));
  if (opens.length !== streams.length) { fail(`${opens.length} stream-open line(s) in the bracket but ${streams.length} stream(s) — the open/stream join is off`); return null; }
  const cold = opens.filter((o) => !o.reused).length;
  const labels = opens.map((o) => labelFor(0, o.reused));
  // The tenant connection is dialed at most ONCE, by the first stream (R's
  // first dial after a restart); a later `reused=false` is a mid-bracket
  // re-dial — its warm samples would ride a new connection.
  if (cold > 1 || (cold === 1 && opens[0].reused)) { fail(`the bracket's opens are ${opens.map((o) => (o.reused ? "reused" : "DIALED")).join(",")} — the tenant connection re-dialed mid-bracket`); return null; }
  // `conn_*` lines name no connection kind (an operator's ssh over the mesh
  // registers too), so they are recorded, never gated.
  const events = connEvents(log, kHex).filter((e) => within(e.tsUs, lo, hi));
  const connEventsAnyKind = { registered: events.filter((e) => e.kind === "conn_registered").length, closed: events.filter((e) => e.kind === "conn_closed").length };

  // The path term, per WARM sample: K's path_report for R nearest
  // at-or-before K's served sign row (K's journal and K's rows share K's
  // clock), ≤ 15 s old. S7b moved the term off R's own reports: R's estimate
  // of K's presence connection took multi-second samples while K's estimate
  // of the same connection held steady, and a jumped term lowers `net`.
  // Every report the bracket reads must be direct.
  const kTimes = twins.kStreams.flatMap((s) => s.requests.map(tsOf));
  const [kLo, kHi] = [Math.min(...kTimes), Math.max(...kTimes)];
  const reports = pathReports(kLog, ENDPOINT_HEX["mac-dev"]).filter((p) => within(p.tsUs, kLo - PATH_LOOKBACK_US, kHi));
  const nonDirect = reports.filter((p) => p.path_kind !== "direct");
  if (nonDirect.length) { fail(`${nonDirect.length} non-direct path_report(s) in the bracket (${[...new Set(nonDirect.map((p) => p.path_kind))].join(",")}) — an instrument fault, not a ruling`); return null; }
  const warm = [];
  for (const { dialed, served } of twins.pairs) {
    const dRow = rRows.find((r) => r.sequence === dialed.sequence);
    const kRow = kRows.find((r) => r.sequence === served.sequence);
    if (dRow.payload.message_type !== SSH_AGENTC_SIGN_REQUEST) continue;
    if (labelFor(dRow.payload.request_index, true) !== "accepted") { fail(`a sign at request_index ${dRow.payload.request_index} — the warm set holds only signs on an accepted stream`); return null; }
    const t = tsOf(kRow);
    const path = reports.filter((p) => p.rtt_ms != null && p.tsUs <= t && t - p.tsUs <= PATH_LOOKBACK_US).at(-1);
    if (!path) { fail(`sample ${kRow.sequence} has no path_report for R in K's journal within 15 s before it`); return null; }
    const added = dRow.payload.duration_us - kRow.payload.duration_us;
    warm.push({ added, net: added - Math.round(path.rtt_ms * 1000) });
  }
  if (warm.length < G5_WARM_FLOOR) { fail(`only ${warm.length} warm sample(s) (< ${G5_WARM_FLOOR}) — the bracket is unproven`); return null; }

  // The independent ICMP cross-check over every report the bracket read
  // (the same two rules the pilot applied before the run): the median
  // agrees, and no single report jumped off it.
  const icmp = icmpCrossCheck(reports.filter((p) => p.rtt_ms != null).map((p) => p.rtt_ms), ping);
  if (icmp.ping_n === 0) { fail("the ping witness carries no time= samples"); return null; }
  if (icmp.path_n === 0) { fail("no path_report RTT inside the bracket for the ICMP cross-check"); return null; }
  const { path_median_us: pathMedianUs, ping_median_us: pingMedianUs, tolerance_us: toleranceUs, path_max_dev_us: pathMaxDevUs } = icmp;
  if (!icmp.agrees) { fail(`path_report RTT median ${pathMedianUs} µs disagrees with ping median ${pingMedianUs} µs beyond ${toleranceUs} µs — an instrument fault`); return null; }
  if (!icmp.steady) { fail(`a path_report RTT in the bracket sits ${pathMaxDevUs} µs off the path median (> ${toleranceUs} µs) — a jump in the smoothed RTT, an instrument fault`); return null; }
  // R's own reports for K over the bracket: recorded, never gated (the view
  // S7b found jumping).
  const rOwn = pathReports(log, kHex).filter((p) => within(p.tsUs, lo - PATH_LOOKBACK_US, hi) && p.rtt_ms != null).map((p) => Math.round(p.rtt_ms * 1000));

  const net = statsInt(warm.map((s) => s.net));
  const verdict = net.p95 <= G5_BRACKET_US ? "RATIFIED" : "RETAINED";
  return {
    block: {
      n: driver.n, warm_n: warm.length, cold, fresh: labels.filter((l) => l === "fresh").length, conn_events_any_kind: connEventsAnyKind,
      added_us: statsInt(warm.map((s) => s.added)), net_us: net,
      rtt_model: "per warm sample, K's path_report for R nearest at-or-before K's served sign row on K's clock (<= 15 s); path_report names no connection kind, so it is the presence connection's — a per-peer proxy; R's own path_report for K is recorded, not used (it took multi-second samples at S7b)",
      path_source: "odin-dev",
      path_rtt_median_us: pathMedianUs, ping_median_us: pingMedianUs, rtt_tolerance_us: toleranceUs, path_rtt_max_dev_us: pathMaxDevUs,
      r_own_path_report_us: statsInt(rOwn),
      k_bracket: kBracket, bracket_us: G5_BRACKET_US, verdict,
    },
    kBracket,
    bracketMet: verdict === "RATIFIED",
  };
}

// --- P4-55b: the non-requester refusal, in the same run ----------------------

function deriveNonRequester(ctx, g5) {
  const fail = (m) => ctx.fail(`55b: ${m}`);
  const rec = ctx.json(`${PREFIX}-g5-nonrequester.json`);
  const xRows = ctx.rows("x", "w1");
  const kRows = ctx.rows("odin-dev", "w1");
  if (!rec || !xRows || !kRows || !ctx.facts) return null;
  const X = rec.x_uuid;
  const xHex = ctx.facts.members.get(X);
  if (!xHex) { fail(`X (${X}) is not a member at epoch 23 — the refusal would read peer_not_member, not no_matching_grant`); return null; }
  if (Object.values(SEAT_UUIDS).includes(X)) { fail(`X (${X}) is one of R/K/T/fulla`); return null; }
  if (rec.exit !== 1 || !/agent refused operation/.test(rec.stderr ?? "")) { fail(`X's ssh-add -l exited ${rec.exit} saying ${JSON.stringify(rec.stderr)} — expected 1 with "agent refused operation"`); return null; }
  const lo = isoUs(rec.t_start);
  const hi = isoUs(rec.t_end) + CLOSE_SLACK_US;
  const xRefused = xRows.filter((r) => r.event_kind === "agent.request" && within(tsOf(r), lo, hi) && r.payload.direction === "dialed");
  if (xRefused.length !== 1) { fail(`${xRefused.length} dialed agent.request row(s) on X during its ssh-add, expected exactly the one refused open`); return null; }
  const open = xRefused[0].payload;
  if (open.outcome !== "refused" || open.reason !== "no_matching_grant" || open.request_index !== null || open.peer_device_uuid !== K) {
    fail(`X's row is {${open.outcome}, ${open.reason}, index ${open.request_index}, peer ${open.peer_device_uuid}}, expected {refused, no_matching_grant, index null, peer K}`); return null;
  }
  const xClose = xRows.find((r) => r.event_kind === "agent.connection_closed" && r.payload.correlation_id === open.correlation_id);
  if (!xClose || xClose.payload.reason !== "mesh_closed") { fail(`X's refused open is not followed by its agent.connection_closed{mesh_closed} (got ${xClose?.payload.reason ?? "none"})`); return null; }
  const denials = kRows.filter((r) => r.event_kind === "grant.denied" && r.payload.peer_device_uuid === X);
  if (denials.length !== 1) { fail(`${denials.length} grant.denied for X on K, expected exactly one`); return null; }
  const d = denials[0].payload;
  if (d.reason !== "no_matching_grant" || d.class !== "ssh-signing" || d.enforcement_point !== "ssh_signing" || d.advisory !== false || d.presenting_endpoint_id !== xHex) {
    fail(`K's denial is {${d.reason}, ${d.class}, ${d.enforcement_point}, advisory ${d.advisory}, presenting ${d.presenting_endpoint_id}}, expected {no_matching_grant, ssh-signing, ssh_signing, false, X's endpoint}`); return null;
  }
  if (g5 && !(denials[0].sequence > g5.kBracket[0] && denials[0].sequence < g5.kBracket[1])) { fail(`K's denial (seq ${denials[0].sequence}) is outside the G5 bracket on K ${JSON.stringify(g5.kBracket)} — not "in the same run"`); return null; }
  const xAgentOnK = kRows.filter((r) => r.event_kind === "agent.request" && r.payload.peer_device_uuid === X).length;
  if (xAgentOnK) { fail(`${xAgentOnK} agent.request row(s) for X on K — an open-time refusal writes only grant.denied (F3)`); return null; }
  return { x_uuid: X, x_hex: xHex, x_row: { outcome: open.outcome, reason: open.reason, request_index: open.request_index }, x_close: xClose.payload.reason, k_denial: { reason: d.reason, advisory: d.advisory, sequence: denials[0].sequence }, k_agent_rows_for_x: 0, ssh_add_exit: rec.exit };
}

// --- the budget (P4-57) ------------------------------------------------------

function deriveBudget(ctx, g5) {
  const fail = (m) => ctx.fail(`budget: ${m}`);
  const driver = ctx.json(`${PREFIX}-budget-driver.json`);
  const rRows = ctx.rows("mac-dev", "w1");
  const kRows = ctx.rows("odin-dev", "w1");
  const log = ctx.text(`${PREFIX}-budget-mesh-log-mac-dev.txt`);
  if (!driver || !rRows || !kRows || log == null || !ctx.facts) return null;
  const { budget } = driver;
  const counted = FORWARDING_RECORDS.counted.grant_id;
  const control = FORWARDING_RECORDS.control.grant_id;
  if (driver.counted_grant_id !== counted) { fail(`the driver spent ${driver.counted_grant_id}, not ${counted}`); return null; }
  if (driver.aborted != null) { fail(`the driver aborted: ${driver.aborted}`); return null; }
  // The budget is the committed record's, never the driver's say-so: with it
  // pinned, "exactly `budget` counted allows, then budget_exhausted" in the
  // harvest proves the ledger was virgin from the harvest alone.
  if (budget !== ctx.facts?.keys.counted.use_count) { fail(`the driver ran a budget of ${budget}, but the counted record allows ${ctx.facts?.keys.counted.use_count}`); return null; }
  if (driver.counted_n !== budget + 1) { fail(`the driver ran ${driver.counted_n} counted signs for a budget of ${budget} — exactly one past the budget is the exhaustion`); return null; }
  // The exhausting request alone cannot witness survival afterwards. P4-57
  // needs a served uncounted control on that same connection after it.
  if (!Number.isSafeInteger(driver.control_n) || driver.control_n < 1) { fail(`the driver planned ${driver.control_n} controls — at least one uncounted control after exhaustion is required`); return null; }
  const invs = [...(driver.counted ?? []), ...(driver.control ?? [])];
  if ((driver.counted ?? []).length !== driver.counted_n || (driver.control ?? []).length !== driver.control_n) { fail("the driver's series are not the planned lengths"); return null; }

  // The driver finishes each command before starting the next. Array
  // position cannot stand in for that order: a counted success after the
  // exhaustion can otherwise replace an earlier control in the open count.
  // nowIsoUs can re-anchor backwards between one exit and the next start;
  // allow that boundary overlap, while requiring starts to advance.
  let previousStart = null;
  for (const [i, inv] of invs.entries()) {
    const lo = isoUs(inv.t_start);
    const hi = isoUs(inv.t_end);
    if (lo == null || hi == null || hi < lo || (previousStart != null && lo <= previousStart)) { fail(`invocation ${i}: the brackets must be valid with increasing starts in counted, exhaustion, control order`); return null; }
    previousStart = lo;
  }

  // One stream per invocation, identified by the invocation's own stamps
  // (R's clock), in order.
  const all = dialedStreamsIn(rRows, K, isoUs(driver.started), isoUs(driver.ended));
  const streamOf = invs.map((inv) => all.filter((s) => within(tsOf(s.requests[0]), isoUs(inv.t_start), isoUs(inv.t_end))));
  if (streamOf.some((m) => m.length !== 1)) { fail(`invocations map to ${streamOf.map((m) => m.length).join(",")} streams, expected one each`); return null; }
  const streams = streamOf.map((m) => m[0]);
  if (all.length !== streams.length) { fail(`${all.length} streams in the leg but ${streams.length} invocations`); return null; }
  for (const [i, s] of streams.entries()) {
    const isExhaust = i === budget;
    const shape = streamShape(s);
    if (s.requests.some((r) => r.payload.sandbox_id !== "")) { fail(`stream ${i} did not come through the HOST door`); return null; }
    if (!isExhaust) { const p = cleanStreamProblem(s); if (p) { fail(`R: ${p}`); return null; } continue; }
    // The (budget+1)-th: the sign refused `budget_exhausted` — relayed
    // verbatim (a key-holding-seat reason, not door-authored) — the rest served.
    const sign = shape.sign[0];
    if (!sign || sign.payload.outcome !== "refused" || sign.payload.reason !== "budget_exhausted") { fail(`R: the exhausting sign is ${sign ? `${sign.payload.outcome} ${sign.payload.reason}` : "absent"}, expected refused budget_exhausted (the relayed reason)`); return null; }
    if (s.requests.some((r) => r !== sign && r.payload.outcome !== "served")) { fail("R: the exhausting stream's other requests were not served"); return null; }
    if (!s.close || s.close.payload.reason !== "eof" || s.close.payload.requests !== s.requests.length) { fail(`R: the exhausting stream closed {${s.close?.payload.reason}, requests ${s.close?.payload.requests}}, expected {eof, requests ${s.requests.length}} — the connection stayed up, the client left`); return null; }
  }

  // The twins on K and every sign's verdict.
  let twins;
  try { twins = twinsOf(streams, kRows); } catch (e) { fail(`the join refused: ${e.message}`); return null; }
  const kSignOf = (s) => streamShape(twins.kStreams.find((k) => k.correlation_id === s.correlation_id) ?? { requests: [] }).sign[0];
  let previousSignSequence = null;
  for (const [i, s] of streams.entries()) {
    const ks = kSignOf(s);
    if (!ks) { fail(`K: stream ${i} has no sign twin`); return null; }
    // A completed reply has awaited its request row before the driver can
    // issue the next command. Judge K by its chain, never R's clock, and do
    // not order close rows: their detached append can lag the next stream.
    if (previousSignSequence != null && ks.sequence <= previousSignSequence) { fail(`K: sign twin ${i} is not after its predecessor in counted, exhaustion, control order`); return null; }
    previousSignSequence = ks.sequence;
    if (i < budget || i > budget) {
      const p = allowProblem(kRows, ks, i < budget ? counted : control, i < budget);
      if (p) { fail(`K: ${p}`); return null; }
      if (ks.payload.outcome !== "served") { fail(`K: sign twin ${i} is ${ks.payload.outcome}`); return null; }
    } else {
      if (ks.payload.outcome !== "refused" || ks.payload.reason !== "budget_exhausted") { fail(`K: the exhausting twin is ${ks.payload.outcome} ${ks.payload.reason}`); return null; }
      const v = verdictFor(kRows, ks);
      if (!v || v.event_kind !== "grant.denied" || v.payload.reason !== "budget_exhausted" || v.payload.presenting_endpoint_id !== ENDPOINT_HEX["mac-dev"] || v.payload.advisory !== false) {
        fail(`K: the exhausting sign's verdict is ${v ? `${v.event_kind}{${v.payload.reason}, presenting ${v.payload.presenting_endpoint_id}}` : "absent"}, expected grant.denied{budget_exhausted, presenting R}`); return null;
      }
    }
  }
  // The ledger: exactly `budget` counted allows in the whole window-1
  // harvest — the leg's own `budget` verdicts, so none before the leg (the
  // virgin precondition, within the harvest; the driver's live read covers
  // the seq-5 install up to the harvest's start).
  const countedAllows = kRows.filter((r) => r.event_kind === "grant.allowed" && r.payload.grant_id === counted && r.payload.counted === true);
  const firstTwin = Math.min(...twins.kStreams.flatMap((k) => k.requests.map((r) => r.sequence)));
  if (countedAllows.length !== budget) { fail(`${countedAllows.length} counted grant.allowed on K, expected ${budget} — the ledger was not virgin, or a spend is unaccounted for`); return null; }

  // Still up: no conn event for K from the exhausting ssh to the last
  // control exit; every open in that span reused; K never mesh-closed R.
  const upLo = isoUs(invs[budget].t_start);
  const upHi = isoUs(invs.at(-1).t_end);
  const kHex = ENDPOINT_HEX["odin-dev"];
  // `conn_*` lines name no connection kind, so the tenant's survival is read
  // from ITS opens (every one after the exhaustion reused the connection);
  // the any-kind counts are recorded beside.
  const upEvents = connEvents(log, kHex).filter((e) => within(e.tsUs, upLo, upHi));
  const upOpens = streamOpens(log, K).filter((o) => within(o.tsUs, upLo, upHi));
  if (upOpens.length !== invs.length - budget || upOpens.some((o) => !o.reused)) { fail(`the stream opens after the exhaustion are ${upOpens.map((o) => (o.reused ? "reused" : "DIALED")).join(",") || "none"} — expected ${invs.length - budget}, all reused`); return null; }
  const lastTwin = Math.max(...twins.kStreams.flatMap((k) => k.requests.map((r) => r.sequence)));
  // The leg on K ends at its last twin's own close row: the streams are
  // serial on one connection and each ends when its client leaves (`eof`),
  // so ANY other close inside this span is the connection lost mid-leg —
  // `mesh_closed` if K closed it, `io` if it died (and the next open
  // re-dials — the reused check above).
  const legEnd = Math.max(...twins.kStreams.map((k) => k.last_seq));
  const kLost = kRows.filter((r) => r.event_kind === "agent.connection_closed" && r.payload.reason !== "eof" && r.payload.presenting_endpoint_id === ENDPOINT_HEX["mac-dev"] && r.sequence > firstTwin && r.sequence <= legEnd);
  if (kLost.length) { fail(`${kLost.length} non-eof close row(s) on K for R during the leg (${kLost.map((r) => r.payload.reason).join(",")})`); return null; }
  // future/0111: no set installed (nor snapshot, nor boot) mid-leg.
  const firstAllow = countedAllows[0].sequence;
  const planeChanges = planeChangesBetween(kRows, firstAllow, lastTwin);
  if (planeChanges.length) { fail(`${planeChanges.length} plane-change row(s) on K mid-leg (${planeChanges.map((r) => `${r.event_kind}@${r.sequence}`).join(",")}) — future/0111`); return null; }
  const controlSigns = kRows.filter((r) => r.event_kind === "agent.request" && r.payload.direction === "served" && r.payload.message_type === SSH_AGENTC_SIGN_REQUEST && r.payload.outcome === "served" && r.payload.grant_id === control && r.payload.peer_device_uuid === R).length;
  return {
    budget, counted_served: budget, exhausted_at: budget, relayed_reason: "budget_exhausted",
    control_served: driver.control_n, control_signs_incl_g5: controlSigns, control_exhausted: false,
    still_up: { opens_after_exhaustion: upOpens.length, all_reused: true, k_lost_closes: 0, conn_events_any_kind: upEvents.length },
    plane_changes_mid_leg: 0, counted_since: driver.counted_since, virgin_rows_read: driver.virgin_read?.rows ?? null,
    g5_control_signs: g5 ? g5.block.n : null,
  };
}

// --- the Checkpoint (P4-59) --------------------------------------------------

function deriveCheckpoint(ctx) {
  const fail = (m) => ctx.fail(`checkpoint: ${m}`);
  const tiers = {};
  let scheduled = 0;
  const want = {
    avf: { dialer: "mac-dev", holder: "odin-dev", grant: FORWARDING_RECORDS.control.grant_id, counted: false, requested: "native_vm", actual: "native_macos_vm" },
    container: { dialer: "odin-dev", holder: "mac-dev", grant: FORWARDING_RECORDS.second_tier.grant_id, counted: true, requested: "native", actual: "native_linux" },
  };
  for (const [tier, w] of Object.entries(want)) {
    const d = ctx.json(`${PREFIX}-checkpoint-${tier}-driver.json`);
    const dRows = ctx.rows(w.dialer, "w1");
    const hRows = ctx.rows(w.holder, "w1");
    if (!d || !dRows || !hRows) return null;
    const sb = d.sandbox_id;
    if (typeof sb !== "string" || sb === "") { fail(`${tier}: the driver recorded no sandbox id`); return null; }
    // A count accumulated on a named sandbox is not the scheduled run. The
    // driver keeps the launch and every requested step, including failures.
    if (!Number.isSafeInteger(d.n_scheduled) || d.n_scheduled < 1) { fail(`${tier}: n_scheduled must be a positive safe integer`); return null; }
    scheduled += d.n_scheduled;
    if (d.kind_requested !== w.requested) { fail(`${tier}: requested ${d.kind_requested}, expected ${w.requested}`); return null; }
    const launch = d.launch_record;
    if (launch?.launch?.sandbox_id !== sb || launch?.launch?.kind !== w.actual) { fail(`${tier}: the launch must name sandbox ${sb} with actual kind ${w.actual}`); return null; }
    if (!Array.isArray(launch.steps) || launch.steps.length !== d.n_scheduled) { fail(`${tier}: the launch records ${launch.steps?.length} steps for ${d.n_scheduled} scheduled`); return null; }
    const stepsExitZero = launch.steps.filter((s) => s.exit_code === 0).length;
    if (d.steps_exit_zero !== stepsExitZero) { fail(`${tier}: steps_exit_zero ${d.steps_exit_zero} disagrees with the launch's ${stepsExitZero}`); return null; }
    const loUs = isoUs(d.started);
    const hiUs = isoUs(d.ended);
    if (loUs == null || hiUs == null || hiUs < loUs) { fail(`${tier}: the driver's bracket is not two ordered stamps`); return null; }
    const inRun = (row) => within(tsOf(row), loUs, hiUs);
    // The backend's own row proves the actual tier independently of the
    // driver's descriptor and reply. Its append precedes the exec steps.
    const created = dRows.filter((r) => r.event_kind === "sandbox.created" && r.payload.sandbox_id === sb);
    if (created.length !== 1 || created[0].payload.kind !== w.actual || !inRun(created[0])) { fail(`${tier}: expected one sandbox.created for ${sb} with kind ${w.actual} inside the driver's bracket`); return null; }
    // The tier's forwarded streams: the dialer's rows from THIS sandbox, the
    // key holder's served rows the dialer attested to this sandbox.
    const dStreams = streamsOf(dRows, "dialed").filter((s) => s.requests.length && s.requests.every((r) => inRun(r) && r.payload.sandbox_id === sb && r.payload.peer_device_uuid === SEAT_UUIDS[w.holder]));
    if (dStreams.some((s) => s.requests[0].sequence <= created[0].sequence)) { fail(`${tier}: a forwarded stream precedes its sandbox.created row`); return null; }
    let twins;
    try { twins = twinsOf(dStreams, hRows); } catch (e) { fail(`${tier}: the join refused: ${e.message}`); return null; }
    if (twins.kStreams.some((s) => s.requests.some((r) => r.payload.peer_attested_sandbox_id !== sb || r.payload.peer_device_uuid !== SEAT_UUIDS[w.dialer]))) { fail(`${tier}: a served twin is not attested to sandbox ${sb} from ${w.dialer}`); return null; }
    const served = twins.kStreams.flatMap((s) => streamShape(s).sign).filter((r) => r.payload.outcome === "served");
    for (const sign of served) {
      const p = allowProblem(hRows, sign, w.grant, w.counted);
      if (p) { fail(`${tier}: ${p}`); return null; }
    }
    const lo = served.length ? served[0].sequence : 0;
    const hi = served.length ? served.at(-1).sequence : 0;
    const denials = {};
    for (const r of hRows) if (r.event_kind === "grant.denied" && r.payload.peer_device_uuid === SEAT_UUIDS[w.dialer] && r.sequence >= lo && r.sequence <= hi) denials[r.payload.reason] = (denials[r.payload.reason] ?? 0) + 1;
    tiers[tier] = {
      sandbox_id: sb, kind_requested: d.kind_requested, dialer: w.dialer, key_holder: w.holder, grant_id: w.grant,
      n_scheduled: d.n_scheduled, steps_exit_zero: stepsExitZero, forwarded_signs_served: served.length,
      twins_joined: twins.pairs.length, denials_by_reason: denials,
      latency_us: { served: statsInt(served.map((r) => r.payload.duration_us)) },
    };
  }
  if (scheduled < CHECKPOINT_N_REQUIRED) { fail(`${scheduled} scheduled operations across both tiers, fewer than ${CHECKPOINT_N_REQUIRED}`); return null; }
  const total = tiers.avf.forwarded_signs_served + tiers.container.forwarded_signs_served;
  if (tiers.avf.forwarded_signs_served === 0 || tiers.container.forwarded_signs_served === 0) { fail("a dialing tier contributed no forwarded sign — the N must span both tiers"); return null; }
  if (total < CHECKPOINT_N_REQUIRED) { fail(`${total} forwarded signs across both tiers, fewer than the scheduled ${CHECKPOINT_N_REQUIRED}`); return null; }
  // The Checkpoint's inputs over the whole 4.6 window, per key-holding seat.
  const cross = {};
  for (const seat of ["odin-dev", "mac-dev"]) {
    // The final demo was harvested separately, after w1's bookmark closed.
    // Include it, counting a row once if harvests overlap on the same chain.
    const bySequence = new Map();
    for (const window of ["w1", "w2", "demo"]) {
      for (const row of ctx.rows(seat, window) ?? []) {
        const prior = bySequence.get(row.sequence);
        if (prior && JSON.stringify(prior) !== JSON.stringify(row)) {
          fail(`${seat}: two harvests disagree at sequence ${row.sequence}`); return null;
        }
        bySequence.set(row.sequence, row);
      }
    }
    const rows = [...bySequence.values()];
    const signs = rows.filter((r) => r.event_kind === "agent.request" && r.payload.direction === "served" && r.payload.message_type === SSH_AGENTC_SIGN_REQUEST);
    const denied = {};
    for (const r of rows) if (r.event_kind === "grant.denied" && r.payload.class === "ssh-signing" && r.payload.presenting_endpoint_id) denied[r.payload.reason] = (denied[r.payload.reason] ?? 0) + 1;
    cross[seat] = {
      served_signs: signs.filter((r) => r.payload.outcome === "served").length,
      requesters: [...new Set(signs.map((r) => r.payload.peer_device_uuid))].sort(),
      deny_counts_by_reason: denied,
      latency_us: statsInt(signs.filter((r) => r.payload.outcome === "served").map((r) => r.payload.duration_us)),
    };
  }
  return { n_required: CHECKPOINT_N_REQUIRED, total_forwarded_signs: total, tiers, cross_seat_sign_ops: cross };
}

// --- G6 (P4-56a omission, P4-56b detach) -------------------------------------

function deriveG6(ctx, leg, nonReq) {
  const fail = (m) => ctx.fail(`g6 ${leg}: ${m}`);
  const L = leg === "omission"
    ? { reason: "grant-revoked", dialer: "mac-dev", dialerUuid: R, dialerHex: ENDPOINT_HEX["mac-dev"], grant: FORWARDING_RECORDS.demo.grant_id, counted: true }
    : { reason: "revoked", dialer: "x", dialerUuid: nonReq?.x_uuid, dialerHex: nonReq?.x_hex, grant: DETACH_GRANT_ID, counted: false };
  const hold = ctx.json(`${PREFIX}-g6-${leg}-hold.json`);
  const dial = ctx.json(`${PREFIX}-g6-${leg}-dial.json`);
  const twin = ctx.json(`${PREFIX}-g6-${leg}-twin.json`);
  const log = ctx.text(`${PREFIX}-g6-${leg}-mesh-log-${L.dialer}.txt`);
  const dRows = ctx.rows(L.dialer, "w2");
  const kRows = ctx.rows("odin-dev", "w2");
  if (!hold || !dial || !twin || log == null || !dRows || !kRows || !ctx.facts) return null;
  if (!L.dialerUuid) { fail("X's identity is unknown (P4-55b did not derive)"); return null; }

  // The hold (K): a live, leg-key hold across the install, released into a
  // blocked reader, armed fresh.
  const wantFp = leg === "omission" ? ctx.facts.keys.demo.fingerprint : hold.key_fp;
  if (hold.aborted != null || hold.key_fp !== wantFp || hold.prompt_names_key !== true || !String(hold.prompt ?? "").includes(wantFp)) { fail(`the hold did not hold the leg key (${hold.key_fp}; prompt ${JSON.stringify(hold.prompt)}; aborted ${hold.aborted})`); return null; }
  if (hold.mechanism !== "askpass" && hold.mechanism !== "proxy") { fail(`the holder (pid ${hold.askpass_pid}: ${JSON.stringify(hold.holder_args)}) is neither hold-askpass.sh nor hold-proxy.mjs`); return null; }
  if (hold.askpass_alive_before_install !== true || hold.askpass_alive_after_install !== true) { fail("the askpass was not alive across the install — the request was not held when the revocation landed"); return null; }
  if (hold.reader_present_at_release !== true) { fail("no reader was blocked on the fifo at the release — the hold ended early"); return null; }
  const armedUs = isoUs(hold.t_hold_armed);
  const enteredUs = isoUs(hold.entered_stamp);
  if (enteredUs == null || enteredUs < armedUs - 1_000_000) { fail(`entered.stamp ${hold.entered_stamp} predates the arm ${hold.t_hold_armed} — a stale stamp`); return null; }

  // The dial (the dialer's clock): exit 255, an agent refusal on stderr.
  if (dial.aborted != null || dial.t_close_observed == null) { fail(`the dial did not observe the close (${dial.aborted ?? "no close"})`); return null; }
  if (dial.ssh_exit !== 255 || !/agent refused operation|signing failed/.test(dial.ssh_stderr ?? "") || /Timeout|banner|Connection closed by/i.test(dial.ssh_stderr ?? "")) { fail(`ssh exited ${dial.ssh_exit} with ${JSON.stringify(String(dial.ssh_stderr).slice(0, 120))} — not the agent refusal`); return null; }
  const dLo = isoUs(dial.t_ssh_start);
  const dHi = isoUs(dial.t_ssh_exit) + CLOSE_SLACK_US;

  // The dialer's log: the ATTRIBUTED close of K's connection, by its exact
  // reason bytes. Omission: the grant sweep closes ONLY the agent connection
  // this seat dialed — exactly one such line. Detach: the membership sweep
  // closes EVERY connection to the dropped member (the tenant and the
  // presence connections, both directions), so at least one, one of them
  // we_dialed. `conn_closed` lines name no connection kind, so every OTHER
  // close in the window (a presence keepalive, an admission-rejected redial
  // `peer_closed(code=1, …)` after the detach) is recorded, never gated —
  // except this seat's OWN teardown of K (a bare `revoked`): the "X tore
  // itself down" escape, whose line the attributed close must not ride beside.
  const kHex = ENDPOINT_HEX["odin-dev"];
  const closes = connEvents(log, kHex).filter((e) => e.kind === "conn_closed" && within(e.tsUs, dLo, dHi));
  const attributed = attributedCloses(log, kHex).filter((c) => within(c.tsUs, dLo, dHi));
  const exact = attributed.filter((c) => c.code === 2 && c.reason === L.reason);
  const others = closes.filter((e) => !exact.some((c) => c.line === e.line));
  if (exact.length === 0) { fail(`the dialer's log shows no peer_closed(code=2, reason="${L.reason}") for K in the dial (its closes: ${closes.map((c) => `${c.direction} ${c.reason}`).join(" | ") || "none"})`); return null; }
  if (closes.some((e) => e.reason === "revoked")) { fail(`this seat tore its own connection to K down (a bare reason=revoked) inside the dial — the close was not K's`); return null; }
  if (leg === "omission" && exact.length !== 1) { fail(`${exact.length} attributed closes — the omission closes only the agent connection`); return null; }
  if (!exact.some((c) => c.direction === "we_dialed")) { fail("no attributed close of a connection this seat dialed — the tenant connection was not the one closed"); return null; }
  if (!exact.some((c) => c.line === dial.close_line)) { fail("the dial's observed close line is not in the committed log slice"); return null; }

  // The dialer's rows: ONE stream in the dial — its bind/identities served,
  // its sign refused `stream_lost` (the crossing lost its stream to the
  // close, never a verdict relayed from K), closed `mesh_closed`.
  const dStreams = dialedStreamsIn(dRows, K, dLo, isoUs(dial.t_ssh_exit));
  if (dStreams.length !== 1) { fail(`${dStreams.length} dialed stream(s) to K in the dial, expected one`); return null; }
  const ds = dStreams[0];
  const dShape = streamShape(ds);
  const dSign = dShape.sign[0];
  if (!dSign || dSign.payload.outcome !== "refused" || dSign.payload.reason !== "stream_lost") { fail(`the dialer's sign row is ${dSign ? `${dSign.payload.outcome} ${dSign.payload.reason}` : "absent"}, expected refused stream_lost (an early install would relay a verdict instead)`); return null; }
  // The key the dialer asked K to sign with is on the dialer's OWN row (its
  // parsed context stays on a refusal): the hold must have held THAT key —
  // for detach, the only independent read of the detach key.
  if (dSign.payload.key_fingerprint !== hold.key_fp || (leg === "omission" && dSign.payload.key_fingerprint !== wantFp)) { fail(`the dialer's held sign names ${dSign.payload.key_fingerprint}, but the hold held ${hold.key_fp}${leg === "omission" ? ` (the demo key is ${wantFp})` : ""}`); return null; }
  if (ds.requests.some((r) => r !== dSign && r.payload.outcome !== "served")) { fail("the dialer's bind/identities were not served"); return null; }
  if (!ds.close || ds.close.payload.reason !== "mesh_closed" || ds.close.payload.requests !== ds.requests.length) { fail(`the dialer's close is {${ds.close?.payload.reason}, requests ${ds.close?.payload.requests}}, expected {mesh_closed, requests ${ds.requests.length}}`); return null; }

  // K's chain, in sequence order: the served rows of C (no sign — F3), the
  // held sign's verdict, the INSTALL, then C's close counting one received
  // request with no row (the cancelled sign).
  const C = ds.correlation_id;
  const ks = streamsOf(kRows, "served").find((s) => s.correlation_id === C);
  if (!ks || !ks.close) { fail(`K has no served stream + close for ${C}`); return null; }
  const kShape = streamShape(ks);
  if (kShape.sign.length) { fail(`K wrote a sign row for ${C} — the held signature was released (F3: a cancelled forward leaves none)`); return null; }
  if (ks.requests.some((r) => r.payload.outcome !== "served" || r.payload.peer_device_uuid !== L.dialerUuid)) { fail(`K's rows for ${C} are not ${L.dialer}'s served bind/identities`); return null; }
  try { joinRK(joinRows(ds.requests.filter((r) => r !== dSign)), joinRows(ks.requests)); } catch (e) { fail(`the twins do not join: ${e.message}`); return null; }
  const install = leg === "omission"
    ? kRows.filter((r) => r.event_kind === "grant.set_installed" && r.payload.seq === 6)
    : kRows.filter((r) => r.event_kind === "mesh.snapshot_installed" && r.payload.epoch === 25);
  if (install.length !== 1) { fail(`${install.length} ${leg === "omission" ? "grant.set_installed{seq 6}" : "mesh.snapshot_installed{epoch 25}"} row(s) on K, expected one`); return null; }
  const inst = install[0];
  if (leg === "omission" && JSON.stringify(inst.payload.revoked_grant_ids) !== JSON.stringify([L.grant])) { fail(`seq 6 revokes ${JSON.stringify(inst.payload.revoked_grant_ids)}, expected exactly [${L.grant}]`); return null; }
  if (leg === "detach" && inst.payload.members !== 8) { fail(`epoch 25 carries ${inst.payload.members} members, expected 8`); return null; }
  const lastServed = ks.requests.at(-1).sequence;
  const verdicts = kRows.filter((r) => (r.event_kind === "grant.allowed" || r.event_kind === "grant.denied") && r.payload.class === "ssh-signing" && r.payload.peer_device_uuid === L.dialerUuid && r.sequence > lastServed && r.sequence < ks.close.sequence);
  if (verdicts.length !== 1 || verdicts[0].event_kind !== "grant.allowed" || verdicts[0].payload.grant_id !== L.grant || verdicts[0].payload.counted !== L.counted) {
    fail(`between C's identities and its close, K shows ${verdicts.map((v) => `${v.event_kind}{${v.payload.grant_id ?? v.payload.reason}}`).join(",") || "no verdict"}, expected one grant.allowed{${L.grant}, counted:${L.counted}} (the held sign was past its verdict)`); return null;
  }
  // Verdict < install and verdict < close are causal, so they are read by
  // sequence. Install < close is NOT: the grant poller wakes the sweep before
  // it appends `grant.set_installed`, the snapshot row goes through the audit
  // pump, and the close row is appended by a separately spawned writer — the
  // install row usually wins, by task hops only. So the close is placed
  // against the hold's rename on K's clock, the rule the stamps below use.
  if (!(verdicts[0].sequence < inst.sequence && verdicts[0].sequence < ks.close.sequence)) { fail(`K's order is verdict ${verdicts[0].sequence}, install ${inst.sequence}, close ${ks.close.sequence} — expected verdict < install and verdict < close`); return null; }
  if (!(isoUs(hold.t_install) <= tsOf(ks.close))) { fail(`the close predates the hold's rename (K's close row ${ks.close.timestamp}, the rename ${hold.t_install}) — the close was not the revocation's`); return null; }
  // K's close: `mesh_closed`. The sweep is the seat's own close, and the
  // supervisor cancels the connection's token before it closes, so the held
  // stream's row cannot read `io` whichever arm noticed first (pinned by
  // `the_seats_own_close_is_mesh_closed_*`). An `io` here is a connection
  // that died on its own under the held sign — not this leg.
  const c = ks.close.payload;
  if (c.reason !== "mesh_closed" || c.requests !== ks.requests.length + 1 || c.presenting_endpoint_id !== L.dialerHex || c.direction !== "served") {
    fail(`K's close is {${c.reason}, requests ${c.requests}, presenting ${c.presenting_endpoint_id}}, expected {mesh_closed, requests ${ks.requests.length + 1} (one received request with no row), presenting ${L.dialer}}`); return null;
  }
  const boots = kRows.filter((r) => r.event_kind === "grant.posture_resolved" && r.sequence > ks.requests[0].sequence && r.sequence < ks.close.sequence);
  if (boots.length) { fail("a boot boundary on K between the stream's rows and its close — the close came from a restart"); return null; }
  const released = kRows.filter((r) => r.event_kind === "agent.request" && r.payload.message_type === SSH_AGENTC_SIGN_REQUEST && r.payload.outcome === "served" && r.payload.grant_id === L.grant && r.sequence > inst.sequence);
  if (released.length) { fail(`${released.length} served sign(s) under ${L.grant} after the install — a signature was released`); return null; }
  // K's stamps against K's own rows: entered < install row < release, and
  // the close landed while the sign was still held.
  const instUs = tsOf(inst);
  if (!(enteredUs <= instUs && instUs <= isoUs(hold.t_release) && tsOf(ks.close) <= isoUs(hold.t_release))) {
    fail(`K's clock orders entered ${hold.entered_stamp}, install ${inst.timestamp}, close ${ks.close.timestamp}, release ${hold.t_release} — expected entered ≤ install ≤ release and close ≤ release`); return null;
  }
  let setAfter = null;
  if (leg === "detach") {
    const set7 = kRows.find((r) => r.event_kind === "grant.set_installed" && r.payload.seq === 7);
    if (!set7 || set7.sequence < ks.close.sequence) { fail(`the seq-7 set is ${set7 ? `at ${set7.sequence}, before the close ${ks.close.sequence}` : "absent"} — the membership clause must land first`); return null; }
    setAfter = set7.sequence;
    // X takes epoch 25 itself soon after K's drop (agora carries it — K's own
    // re-feed — within a second), so the question is only whether X had
    // OBSERVED K's close first. Both stamps are X's clock (its log line, its
    // rows: one process). Not the driver's `t_close_observed`: a 200 ms tail
    // poll stamps that late, and would refuse an install that followed the
    // close by milliseconds (S7c, 2026-09-23).
    const observedUs = exact.find((c) => c.line === dial.close_line).tsUs;
    const selfInstall = dRows.filter((r) => r.event_kind === "mesh.snapshot_installed" && r.payload.epoch === 25 && tsOf(r) <= observedUs);
    if (selfInstall.length) { fail("X installed epoch 25 itself before its log shows K's close — it tore itself down"); return null; }
  }

  // The twin (after the release).
  let twinBlock;
  if (leg === "omission") {
    // K withholds the omitted key from the identities answer, so the stock
    // client has nothing to sign with: publickey denied, never a transport
    // failure (which also exits 255).
    const tStderr = twin.stderr ?? "";
    if (twin.exit !== 255 || !PUBLICKEY_DENIED_RE.test(tStderr) || /Timeout|banner|Connection closed by/i.test(tStderr)) { fail(`the omission twin exited ${twin.exit} saying ${JSON.stringify(tStderr.slice(0, 120))}, expected 255 with a publickey denial`); return null; }
    const tStreams = dialedStreamsIn(dRows, K, isoUs(twin.t_start), isoUs(twin.t_end));
    let tw;
    try { tw = twinsOf(tStreams, kRows); } catch (e) { fail(`the twin's streams do not join: ${e.message}`); return null; }
    if ([...tStreams, ...tw.kStreams].some((st) => streamShape(st).sign.length)) { fail("the twin's streams carry a sign row — the omitted key was offered and asked for"); return null; }
    // "Withheld ≥ 1" alone is vacuous (K withholds every key not covered for
    // R — the detach key is one before seq 6 lands). The twin's answer must
    // be EXACTLY one key fewer than the held stream's, from the same K.
    const cIds = kShape.identities;
    const tIds = tw.kStreams.flatMap((st) => streamShape(st).identities);
    if (cIds.length !== 1 || tIds.length !== 1) { fail(`K answered identities ${cIds.length}× on the held stream and ${tIds.length}× to the twin, expected once each`); return null; }
    const [before, after] = [cIds[0].payload, tIds[0].payload];
    if (after.identities_withheld !== before.identities_withheld + 1 || after.identities_answered !== before.identities_answered - 1) {
      fail(`K's identities answer to the twin is {answered ${after.identities_answered}, withheld ${after.identities_withheld}} against the held stream's {answered ${before.identities_answered}, withheld ${before.identities_withheld}} — expected exactly one key fewer (the omitted one)`); return null;
    }
    // The unaffected key must actually sign after the omission, on a stream
    // opened after the held connection closed. An exit stamp alone could
    // describe another authentication path; require its clean R/K twins and
    // K's enforcing, uncounted control verdict after the install/release.
    if (!twin.control) { fail("the control sign after the omission is missing"); return null; }
    if (twin.control.exit !== 0) { fail(`the control sign after the omission exited ${twin.control.exit}`); return null; }
    const controlLo = isoUs(twin.control.t_start), controlHi = isoUs(twin.control.t_end);
    const twinEnd = isoUs(twin.t_end);
    if (controlLo == null || controlHi == null || twinEnd == null || controlLo < twinEnd || controlHi < controlLo) { fail("control brackets must follow the omission twin on R's clock"); return null; }
    const controlStreams = dialedStreamsIn(dRows, K, controlLo, controlHi);
    if (controlStreams.length !== 1) { fail(`control has ${controlStreams.length} dialed streams, expected one`); return null; }
    const rProblem = cleanStreamProblem(controlStreams[0]);
    if (rProblem) { fail(`control on R: ${rProblem}`); return null; }
    let controlTwins;
    try { controlTwins = twinsOf(controlStreams, kRows); } catch (e) { fail(`control streams do not join: ${e.message}`); return null; }
    const controlK = controlTwins.kStreams[0];
    if (controlTwins.kStreams.length !== 1 || controlK.requests.some((r) => r.payload.peer_device_uuid !== R || r.sequence <= inst.sequence || tsOf(r) < isoUs(hold.t_release))) { fail("control is not R's post-release stream on K"); return null; }
    const kProblem = cleanStreamProblem(controlK);
    if (kProblem) { fail(`control on K: ${kProblem}`); return null; }
    const controlSign = streamShape(controlK).sign[0];
    const verdictProblem = allowProblem(kRows, controlSign, FORWARDING_RECORDS.control.grant_id, false);
    if (verdictProblem) { fail(`control on K: ${verdictProblem}`); return null; }
    twinBlock = { exit: twin.exit, identities_before: { answered: before.identities_answered, withheld: before.identities_withheld }, identities_after: { answered: after.identities_answered, withheld: after.identities_withheld }, control_exit: twin.control.exit, control_sign_sequence: controlSign.sequence };
  } else {
    if (twin.exit !== 1 || !/agent refused operation/.test(twin.stderr ?? "")) { fail(`the detach twin exited ${twin.exit} saying ${JSON.stringify(twin.stderr)}, expected 1 with "agent refused operation"`); return null; }
    const xRefused = dRows.filter((r) => r.event_kind === "agent.request" && within(tsOf(r), isoUs(twin.t_start), isoUs(twin.t_end) + CLOSE_SLACK_US));
    // `peer_unreachable` is the dialing door's own: K's transport admission
    // rejects a non-member before any stream. A relayed `peer_not_member`
    // would mean K admitted X after epoch 25 (and wrote a row for it — the
    // check below), so it is not accepted here.
    if (xRefused.length !== 1 || xRefused[0].payload.outcome !== "refused" || xRefused[0].payload.reason !== "peer_unreachable") {
      fail(`X's twin rows are ${xRefused.map((r) => `${r.payload.outcome} ${r.payload.reason}`).join(",") || "none"}, expected one refused peer_unreachable`); return null;
    }
    const kForX = kRows.filter((r) => r.sequence > inst.sequence && (r.payload.peer_device_uuid === L.dialerUuid || r.payload.presenting_endpoint_id === L.dialerHex) && r.event_kind !== "agent.connection_closed");
    if (kForX.length) { fail(`${kForX.length} K row(s) for X after epoch 25`); return null; }
    twinBlock = { exit: twin.exit, x_reason: xRefused[0].payload.reason };
  }
  return {
    reason: L.reason, attributed_closes: exact.length, other_closes_any_kind: others.map((e) => e.reason ?? "?"),
    dialer: { rows: ds.requests.length, sign: `${dSign.payload.outcome} ${dSign.payload.reason}`, close: { reason: ds.close.payload.reason, requests: ds.close.payload.requests } },
    k: { rows: ks.requests.length, close_reason: c.reason, close_requests: c.requests, verdict_grant: L.grant, order: [verdicts[0].sequence, inst.sequence, ks.close.sequence], set_after_close: setAfter },
    hold: { mechanism: hold.mechanism, gap_s: hold.gap_s, prompt_names_key: true, askpass_alive_across_install: true, reader_present_at_release: true },
    stamps: { entered: hold.entered_stamp, install_row: inst.timestamp, close_row: ks.close.timestamp, release: hold.t_release, dial_close_observed: dial.t_close_observed },
    twin: twinBlock,
  };
}

// --- the demo (P4-58) — recorded; a failing survival read is a FINDING --------

function deriveDemo(ctx) {
  const missingWitness = DEMO_WITNESSES.filter((f) => !existsSync(join(ctx.dir, f)));
  if (missingWitness.length) { ctx.fail(`demo: missing witness file(s): ${missingWitness.join(", ")}`); return { block: null, findings: [] }; }
  if (readFileSync(join(ctx.dir, "M4.6-demo-typescript.txt"), "utf8").trim() === "") { ctx.fail("demo: the typescript is empty"); return { block: null, findings: [] }; }
  const inp = loadDemo(ctx.dir);
  if (inp.missing) { ctx.fail(`demo: missing file(s): ${inp.missing.join(", ")}`); return { block: null, findings: [] }; }
  const { problems, findings, judgment } = judgeDemo(inp);
  for (const p of problems) ctx.fail(`demo: ${p}`);
  return { block: judgment ? { ...judgment, findings_text: findings } : null, findings };
}

// --- frigg's reopened window, the ceremonies, the fleet-ops lift --------------

function deriveFriggFlip(ctx) {
  const out = {};
  for (const phase of ["revert", "rearm", "scan"]) {
    const text = ctx.text(`${PREFIX}-frigg-flip-${phase}.txt`);
    if (text == null) return null;
    const m = /^# M4\.6 frigg-flip phase=(\S+) captured_by=(\S+) t_start=(\S+) t_end=(\S+) exit=(\d+)$/m.exec(text.split("\n")[0]);
    if (!m || m[1] !== phase) { ctx.fail(`frigg-flip: the ${phase} transcript has no run-m46 header`); return null; }
    if (m[5] !== "0") { ctx.fail(`frigg-flip: ${phase} exited ${m[5]}`); return null; }
    if (phase === "scan" && m[2] !== "run-m46") { ctx.fail("frigg-flip: the G2 rescan was not captured by run-m46 (its exit would be typed, not observed)"); return null; }
    out[phase] = { captured_by: m[2], t_start: m[3], t_end: m[4], exit: 0 };
  }
  return out;
}

function deriveCeremonies(ctx) {
  const kRows = ctx.rows("odin-dev", "w2");
  if (!kRows) return null;
  const fail = (m) => ctx.fail(`ceremonies: ${m}`);
  const out = {};
  for (const which of ["a", "b"]) {
    const sc = ctx.json(`${PREFIX}-ceremonies-${which}-run.json`);
    if (!sc) return null;
    out[which] = { files: Array.isArray(sc.evidence_files) ? sc.evidence_files.length : 0 };
  }
  const set6 = kRows.filter((r) => r.event_kind === "grant.set_installed" && r.payload.seq === 6);
  const snap25 = kRows.filter((r) => r.event_kind === "mesh.snapshot_installed" && r.payload.epoch === 25);
  const set7 = kRows.filter((r) => r.event_kind === "grant.set_installed" && r.payload.seq === 7);
  if (set6.length !== 1 || snap25.length !== 1 || set7.length !== 1) { fail(`K installed seq6 ×${set6.length}, epoch25 ×${snap25.length}, seq7 ×${set7.length} — expected one each`); return null; }
  const bRevoked = [FORWARDING_RECORDS.counted.grant_id, FORWARDING_RECORDS.control.grant_id, DETACH_GRANT_ID, FORWARDING_RECORDS.second_tier.grant_id].sort();
  if (JSON.stringify([...set7[0].payload.revoked_grant_ids].sort()) !== JSON.stringify(bRevoked)) { fail(`seq 7 revokes ${JSON.stringify(set7[0].payload.revoked_grant_ids)}, expected the four forwarding records`); return null; }
  // A: minus the demo record, plus the detach record → still 10; B: the six standing records.
  if (set6[0].payload.records_verified !== 10 || set7[0].payload.records_verified !== 6) { fail(`records verified: seq6 ${set6[0].payload.records_verified} (expected 10), seq7 ${set7[0].payload.records_verified} (expected 6)`); return null; }
  // The certs' deadline after B, read off K's chain (the ops window read it
  // the same way): `grant.set_aging` is judged on the tick that installs a
  // set and fires once per set — always, with 30-day certs inside the band —
  // carrying the seat's cert `not_after`. For seq 7 the epoch-25 snapshot is
  // already installed (the detach leg drops it first), so this is B's
  // re-minted cert, and it must be B's issued_at + 30 d. The close's
  // certs-only ceremony date is derived from it, never typed.
  const aging7 = kRows.filter((r) => r.event_kind === "grant.set_aging" && r.payload.seq === 7);
  if (aging7.length !== 1) { fail(`K's w2 harvest has ${aging7.length} grant.set_aging{seq 7} row(s), expected one — harvest after the seq-7 install's tick (the cert deadline is read from it)`); return null; }
  const notAfter = aging7[0].payload.cert_not_after_unix;
  if (notAfter !== set7[0].payload.issued_at_unix + CERT_LIFETIME_S) { fail(`K's cert not_after after B is ${notAfter}, expected B's issued_at ${set7[0].payload.issued_at_unix} + 30 d`); return null; }
  out.a = { ...out.a, seq: 6, revoked: set6[0].payload.revoked_grant_ids, records_verified: 10 };
  out.b = { ...out.b, epoch: 25, members: snap25[0].payload.members, seq: 7, revoked: bRevoked, records_verified: 6, issued_at_unix: set7[0].payload.issued_at_unix, cert_not_after: new Date(notAfter * 1000).toISOString().replace(".000Z", "Z") };
  return out;
}

function deriveFleetOps(ctx) {
  const sidecar = ctx.json("M4-ops-sidecar.json");
  // Lifted verbatim (the F1-rode-M3.4 pattern): the ops record is the
  // fleet-ops window's, not the M4.6 partition's.
  return sidecar?.leg_block ?? null;
}

// --- the sidecars, the partition, the content root ---------------------------

function deriveSidecars(ctx) {
  const names = readdirSync(ctx.dir).filter((f) => f.startsWith(`${PREFIX}-`) && f.endsWith("-run.json"));
  const sidecars = {};
  const heads = new Set();
  const seatRe = /^M4\.6-(mac-dev|odin-dev|x|frigg)-(w1|w2)-run\.json$/;
  for (const name of names) {
    const sc = readJson(join(ctx.dir, name), ctx.fail, `sidecar ${name}`);
    if (!sc) return null;
    sidecars[name] = sc;
    const seat = seatRe.exec(name);
    if (seat) {
      const { head } = checkSeatSidecar46(sc, ctx.fail, name);
      heads.add(head);
      if (sc.seat !== seat[1] || sc.window !== seat[2]) ctx.fail(`${name} records seat ${sc.seat} window ${sc.window}`);
      const rows = ctx.rows(seat[1], seat[2]);
      if (rows && (rows[0]?.sequence !== sc.sequence_range?.[0] || rows.at(-1)?.sequence !== sc.sequence_range?.[1])) ctx.fail(`${name}'s sequence_range ${JSON.stringify(sc.sequence_range)} does not match its harvest`);
      // harvest-m34 refuses a gap at collection; a row removed afterwards
      // (a hand edit) shows here as a count short of the range.
      else if (rows && rows.length !== sc.sequence_range[1] - sc.sequence_range[0] + 1) ctx.fail(`${name}: the harvest has ${rows.length} rows but its range spans ${sc.sequence_range[1] - sc.sequence_range[0] + 1} — a row is missing`);
    } else if (name === `${PREFIX}-demo-run.json` || /^M4\.6-ceremonies-[ab]-run\.json$/.test(name)) {
      checkLegSidecar46(sc, ctx.fail, name);
      if (name === `${PREFIX}-demo-run.json`) heads.add(sc.head);
    } else ctx.fail(`${name} is not a known sidecar`);
  }
  if (heads.size !== 1) ctx.fail(`the sidecars name ${heads.size} fielded heads (${[...heads].join(", ")}) — every leg ran on ONE head (H0)`);
  const head = heads.size === 1 ? [...heads][0] : null;
  if (head && !SHA.test(head)) ctx.fail(`the fielded head ${head} is not a full sha`);
  const witnesses = readdirSync(ctx.dir).filter((f) => f.startsWith(`${PREFIX}-`) && isWitness(f));
  const payloads = checkPartition(ctx.dir, sidecars, witnesses, ctx.fail);
  // The root covers the witnesses too: they stand outside the partition
  // (no sidecar claims them), but the record reads them, so an edit to one
  // must move the root even when the numbers it feeds do not change.
  return { head, contentRoot: evidenceContentRoot(ctx.dir, [...payloads, ...Object.keys(sidecars), ...witnesses]) };
}

// --- derive + validate -------------------------------------------------------

export function derive(transcriptsDir) {
  const problems = [];
  const fail = (m) => problems.push(m);
  const ctx = context(transcriptsDir, fail);

  const g5 = deriveG5(ctx);
  const nonRequester = deriveNonRequester(ctx, g5);
  const budget = deriveBudget(ctx, g5);
  const checkpoint = deriveCheckpoint(ctx);
  const g6Omission = deriveG6(ctx, "omission", nonRequester);
  const g6Detach = deriveG6(ctx, "detach", nonRequester);
  const demo = deriveDemo(ctx);
  const friggFlip = deriveFriggFlip(ctx);
  const ceremonies = deriveCeremonies(ctx);
  const fleetOps = deriveFleetOps(ctx);
  let sc = null;
  try { sc = deriveSidecars(ctx); } catch (e) { fail(`sidecars: ${e.message}`); }

  const derivation = {
    validator: "tools/gortyn-m46/validate-m46-evidence.mjs (--assemble derives this block; the default mode re-derives and compares); joins by tools/gortyn-m46/m46-common.mjs, harvests by tools/gortyn-m34/harvest-m34.mjs",
    legs: {
      g5: g5?.block ?? null,
      g5_non_requester: nonRequester,
      budget,
      checkpoint,
      demo: demo.block,
      g6_omission: g6Omission,
      g6_detach: g6Detach,
    },
    frigg_flip: friggFlip,
    ceremonies,
    fleet_ops: fleetOps,
    head: sc?.head ?? null,
    content_root: sc?.contentRoot ?? null,
    hard_criteria: HARD_CRITERIA,
  };
  const findings = [];
  if (g5 && g5.bracketMet === false) findings.push(`G5 RETAINED: p95(added − path RTT) = ${g5.block.net_us.p95} µs > ${G5_BRACKET_US} µs`);
  for (const f of demo.findings) findings.push(`demo: ${f}`);
  const verdict = problems.length ? "FAIL" : findings.length ? "FINDINGS" : "PASS";
  return { problems, findings, derivation, verdict };
}

/// Compare a committed record's derivation to the re-derived one: every
/// re-derived key byte-equal (the m34 :824 rule), other keys ignored (they
/// are author-sourced), the criteria ids and the verdict equal.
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
  const ids = Array.isArray(rec.criteria) ? rec.criteria.map((c) => c.id) : [];
  if (JSON.stringify(ids) !== JSON.stringify(CRITERIA)) {
    out.push(`criteria ids ${JSON.stringify(ids)} != the ${CRITERIA.length} expected ${JSON.stringify(CRITERIA)}`);
  }
  if (rec.verdict !== verdict) out.push(`verdict ${JSON.stringify(rec.verdict)} != derived ${JSON.stringify(verdict)}`);
  return out;
}

if (isMain(import.meta.url)) {
  const opts = parseArgs(process.argv.slice(2));
  if (opts.selfTest) {
    const r = spawnSync(process.execPath, [join(dirname(fileURLToPath(import.meta.url)), "m46-selftest.mjs")], { stdio: "inherit" });
    process.exit(r.status ?? 1);
  }
  if (opts.assemble) {
    const { problems, findings, derivation, verdict } = derive(opts.transcripts);
    if (problems.length) { for (const p of problems) console.error(`FAIL: ${p}`); process.exit(1); }
    for (const f of findings) console.error(`FINDING: ${f}`);
    process.stdout.write(`${JSON.stringify({ derivation, verdict })}\n`);
    process.exit(0);
  }
  const problems = validate(opts);
  if (problems.length) { for (const p of problems) console.error(`FAIL: ${p}`); process.exit(1); }
  console.log(`M4.6 evidence: ${opts.record} re-derives from its transcripts`);
}
