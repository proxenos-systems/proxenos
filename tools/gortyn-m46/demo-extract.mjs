#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/4.6 P4-58 — the joint demo's judge (the gortyn capstone) and the
// typescript renderer.
//
// The demo is three seats: R (mac-dev) roams Wi-Fi → tether under a live
// `ssh <T>.mesh` session whose userauth signature comes from K (odin-dev)
// through the `proxenos/agent/1` tenant, T (frigg) the `.mesh` target. The
// session takes THREE signs — the rtt-probe's own `ssh … cat` session (sign
// 1, alive across the flip), the on-tether `ssh … true` (`sign2`), and one
// after the restore (`sign3`) — and BOTH connections (R↔T's bridge and R↔K's
// tenant) survive. The banner's `ssh-add -l` through the door is one more
// stream to K (identities only), counted separately. `demo.sh extract`
// harvests the three seats over the preflight's bookmarks and runs `judge`,
// which renders THREE INDEPENDENT survival reads plus the probe's verdict:
//
//   1. R's rows: exactly 3 sign streams to K, every request served, each
//      bind? → identities → sign with contiguous indices and closing `eof`
//      with `requests` = its rows (OpenSSH closes its agent connection after
//      userauth — expected, not the tenant closing); 3 `ssh.stream_closed
//      {dialed, peer T}`, clean.
//   2. R's mesh log: ZERO `conn_registered` / `conn_closed` for K or T inside
//      [flip, restore] and across the whole session — the connections rode
//      the roam without re-dialing; `path_report` for K and T tabulated
//      pre / flipped / post (the presence-proxy read, disclosed).
//   3. K's rows: the served twins of R's streams (joined on correlation_id,
//      request_index), each served sign's verdict `grant.allowed{…-demo,
//      counted: true}`, zero `grant.denied` for R; and T's 3
//      `ssh.stream_closed{served, peer R}`, clean.
//
// A failing survival read is a FINDING (the mechanism's answer, recorded);
// a missing or unreadable input is a PROBLEM (the instrument's fault). The
// validator re-runs `judgeDemo` over the committed files.
//
//   demo-extract.mjs judge --demo-dir DIR --head SHA --proxd-current SHORT
//       Judge the committed demo files; write M4.6-demo-rows.jsonl (the rows
//       the reads used) and the demo sidecar M4.6-demo-run.json (its payloads,
//       the judgment, the tools revision). Exit 0 clean, 1 findings, 2 a
//       problem.
//   demo-extract.mjs render-typescript --cast FILE --out FILE
//       The plain typescript from an asciicast (v2 `[t, "o", data]` or v3
//       `[dt, "o", data]`): every output event's data, in order. Needs no
//       `asciinema cat` (whose meaning changed in 3.x) — OQ1 retired.
//   demo-extract.mjs --self-test

import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { parseOptions, requireOptions, runMain } from "../gortyn-m24/common.mjs";
import { SHA } from "../gortyn-evidence/g1-criteria.mjs";
import {
  ENDPOINT_HEX, FORWARDING_RECORDS, SEAT_UUIDS, connEvents, isMain, isoUs, joinRK, nearestRank, pathReports,
  requireDecoded, streamOpens, streamShape, streamsOf, verdictFor,
} from "./m46-common.mjs";

const NAME = "demo-extract";
const REPO = fileURLToPath(new URL("../..", import.meta.url));
export const DEMO_SIGNS = 3;
/// The demo's payloads (claimed by M4.6-demo-run.json); the raw recordings
/// and the log slice are witnesses the validator matches by name.
export const DEMO_PAYLOADS = [
  "M4.6-demo-context.json", "M4.6-demo-audit-mac-dev.jsonl", "M4.6-demo-audit-odin-dev.jsonl",
  "M4.6-demo-audit-frigg.jsonl", "M4.6-demo-rows.jsonl",
];
export const DEMO_WITNESSES = [
  "M4.6-demo.cast", "M4.6-demo-typescript.txt", "M4.6-demo-probe.json", "M4.6-demo-samples.jsonl",
  "M4.6-demo-phases.jsonl", "M4.6-demo-marks.jsonl", "M4.6-demo-mesh-log-mac-dev.txt",
];

const R = SEAT_UUIDS["mac-dev"];
const K = SEAT_UUIDS["odin-dev"];
const T = SEAT_UUIDS.frigg;
const DEMO_GRANT = FORWARDING_RECORDS.demo.grant_id;

function jsonl(text) {
  return text.split("\n").filter((l) => l.trim() !== "").map((l) => JSON.parse(l));
}

/// Load the demo files from a directory. A missing file is a problem the
/// caller reports; nothing here throws past the loader.
export function loadDemo(dir) {
  const missing = [...DEMO_PAYLOADS.filter((f) => f !== "M4.6-demo-rows.jsonl"), ...DEMO_WITNESSES.filter((f) => !f.endsWith(".cast") && !f.endsWith("typescript.txt") && !f.endsWith("samples.jsonl"))]
    .filter((f) => !existsSync(join(dir, f)));
  if (missing.length) return { missing };
  const rd = (f) => readFileSync(join(dir, f), "utf8");
  return {
    context: JSON.parse(rd("M4.6-demo-context.json")),
    rRows: jsonl(rd("M4.6-demo-audit-mac-dev.jsonl")),
    kRows: jsonl(rd("M4.6-demo-audit-odin-dev.jsonl")),
    tRows: jsonl(rd("M4.6-demo-audit-frigg.jsonl")),
    rLog: rd("M4.6-demo-mesh-log-mac-dev.txt"),
    phases: jsonl(rd("M4.6-demo-phases.jsonl")),
    marks: jsonl(rd("M4.6-demo-marks.jsonl")),
    probe: JSON.parse(rd("M4.6-demo-probe.json")),
  };
}

const markUs = (list, name) => isoUs(list.find((m) => m.mark === name)?.iso);
/// A close row the door writes just after the session's last ssh exits
/// still belongs to the session.
const CLOSE_SLACK_US = 5_000_000;
const median = (xs) => (xs.length ? nearestRank(xs, 0.5) : null);

/// `path_report` for one peer, split pre / flipped / post around the flip.
function pathTable(logText, hex, startUs, flipUs, restoreUs, endUs) {
  const phase = (lo, hi) => {
    const rs = pathReports(logText, hex).filter((p) => p.tsUs != null && p.tsUs >= lo && p.tsUs < hi);
    const kinds = {};
    for (const p of rs) kinds[p.path_kind] = (kinds[p.path_kind] ?? 0) + 1;
    return { n: rs.length, kinds, rtt_median_ms: median(rs.map((p) => p.rtt_ms).filter((v) => v != null)), relay_urls: [...new Set(rs.map((p) => p.relay_url).filter(Boolean))].sort() };
  };
  return { pre: phase(startUs, flipUs), flipped: phase(flipUs, restoreUs + 1), post: phase(restoreUs + 1, endUs + 1) };
}

/// The three survival reads + the probe's verdict. Returns `{problems,
/// findings, judgment, rows}`; `rows` are the rows the reads used.
export function judgeDemo(inp) {
  const problems = [];
  const findings = [];
  for (const [label, rows] of [["R", inp.rRows], ["K", inp.kRows]]) {
    try { requireDecoded(rows); } catch (e) { problems.push(`${label}: ${e.message}`); }
  }
  const flipUs = markUs(inp.phases, "flip");
  const restoreUs = markUs(inp.phases, "restore");
  const startUs = markUs(inp.marks, "session_start");
  const endUs = markUs(inp.marks, "session_end");
  if (flipUs == null || restoreUs == null) problems.push("the probe's phases carry no executed flip and restore (mechanism A did not run)");
  if (startUs == null || endUs == null) problems.push("the session marks carry no session_start / session_end");
  if (problems.length) return { problems, findings, judgment: null, rows: [] };

  // 1. R's rows — only the SESSION's, on R's own clock (the marks are R's):
  // the preflight's reads of K and T ride R's mesh and leave rows of their
  // own inside R's harvest window. A stream belongs to the session when it
  // OPENED inside it; a bridge row when it closed inside it (+ the door's
  // close-row slack).
  const inSession = (r) => { const ts = isoUs(r.timestamp); return ts != null && ts >= startUs && ts <= endUs + CLOSE_SLACK_US; };
  const toK = streamsOf(inp.rRows, "dialed").filter((s) => s.requests.length > 0 && inSession(s.requests[0]) && s.requests.every((r) => r.payload.peer_device_uuid === K));
  const signStreams = toK.filter((s) => streamShape(s).sign.length > 0);
  const listStreams = toK.filter((s) => streamShape(s).sign.length === 0);
  if (signStreams.length !== DEMO_SIGNS) findings.push(`R: ${signStreams.length} sign streams to K, expected ${DEMO_SIGNS}`);
  for (const s of signStreams) {
    const shape = streamShape(s);
    if (shape.identities.length !== 1 || shape.sign.length !== 1 || shape.bind.length > 1) findings.push(`R: stream ${s.correlation_id} is not bind? → identities → sign (${s.requests.map((r) => r.payload.message_type).join(",")})`);
    if (!shape.contiguous) problems.push(`R: stream ${s.correlation_id} has a lost row (indices ${shape.indices.join(",")})`);
    const refused = s.requests.filter((r) => r.payload.outcome !== "served");
    if (refused.length) findings.push(`R: stream ${s.correlation_id} has ${refused.length} request(s) not served (${refused.map((r) => r.payload.reason).join(",")})`);
    if (!s.close) problems.push(`R: stream ${s.correlation_id} has no close row in the harvest`);
    else if (s.close.payload.reason !== "eof" || s.close.payload.requests !== s.requests.length) findings.push(`R: stream ${s.correlation_id} closed {${s.close.payload.reason}, requests ${s.close.payload.requests}}, expected {eof, requests ${s.requests.length}}`);
  }
  const bridge = inp.rRows.filter((r) => r.event_kind === "ssh.stream_closed" && r.payload.direction === "dialed" && r.payload.peer_device_uuid === T && inSession(r));
  if (bridge.length !== DEMO_SIGNS) findings.push(`R: ${bridge.length} dialed ssh.stream_closed to T, expected ${DEMO_SIGNS}`);
  if (bridge.some((r) => r.payload.clean !== true)) findings.push("R: a dialed bridge stream to T did not close clean");

  // 2. R's mesh log. The TENANT connection survived iff every agent stream
  // opened at or after the flip (sign2 on the tether, sign3 after the
  // restore) REUSED it — a connection lost in the roam would make the next
  // open dial (`reused=false`). The BRIDGE survived iff the probe's one
  // `ssh … cat` session echoed across the flip (the probe's verdict) and
  // closed clean on T having lived through the whole flip window. The raw
  // `conn_*` counts are recorded beside, never read as a verdict: those lines
  // name no connection kind, and an operator's own ssh over the mesh (the
  // preflight's remote reads ride it) registers and closes connections too.
  const opens = streamOpens(inp.rLog, K).filter((o) => o.tsUs != null && o.tsUs >= startUs && o.tsUs <= endUs);
  const afterFlip = opens.filter((o) => o.tsUs >= flipUs);
  if (afterFlip.length < 2) findings.push(`R's log: ${afterFlip.length} agent stream open(s) at or after the flip, expected sign2's and sign3's`);
  else if (afterFlip.some((o) => !o.reused)) findings.push("R's log: an agent stream opened at or after the flip DIALED a new tenant connection — the tenant connection did not survive the roam");
  const churn = (lo, hi) => [ENDPOINT_HEX["odin-dev"], ENDPOINT_HEX.frigg]
    .flatMap((hex) => connEvents(inp.rLog, hex)).filter((e) => e.tsUs != null && e.tsUs >= lo && e.tsUs <= hi).length;
  const churnFlip = churn(flipUs, restoreUs);
  const churnSession = churn(startUs, endUs);

  // 3. K's rows (the served twins) and T's.
  const corr = new Set(signStreams.map((s) => s.correlation_id));
  const kStreams = streamsOf(inp.kRows, "served").filter((s) => corr.has(s.correlation_id));
  const idx = (rows) => rows.filter((r) => r.payload.request_index != null).map((r) => ({ sequence: r.sequence, correlation_id: r.payload.correlation_id, request_index: r.payload.request_index }));
  let joined = 0;
  try { joined = joinRK(idx(signStreams.flatMap((s) => s.requests)), idx(kStreams.flatMap((s) => s.requests))).length; } catch (e) { findings.push(`K: the twins do not join (${e.message})`); }
  // The direction names the serving seat, not the request's outcome: an
  // allowed verdict can still end in an upstream refusal. Only completed
  // signs count toward this survival read.
  const kSigns = kStreams.flatMap((s) => streamShape(s).sign).filter((r) => r.payload.outcome === "served");
  const verdicts = kSigns.map((sg) => verdictFor(inp.kRows, sg));
  const demoAllows = verdicts.filter((v) => v?.event_kind === "grant.allowed" && v.payload.grant_id === DEMO_GRANT && v.payload.counted === true && v.payload.advisory === false).length;
  if (kSigns.length !== DEMO_SIGNS) findings.push(`K: ${kSigns.length} served sign twins, expected ${DEMO_SIGNS}`);
  if (demoAllows !== kSigns.length) findings.push(`K: ${demoAllows}/${kSigns.length} served signs carry the verdict grant.allowed{${DEMO_GRANT}, counted:true}`);
  const kDenials = inp.kRows.filter((r) => r.event_kind === "grant.denied" && r.payload.peer_device_uuid === R).length;
  if (kDenials) findings.push(`K: ${kDenials} grant.denied for R during the demo`);
  // T's served rows from R, less the preflight's own T read: the session
  // that read T's tail closes AFTER it (preflight reads the tail twice so
  // that is exactly one), so it is the FIRST such row in T's window —
  // dropped by ORDER, since T's clock is never compared with R's marks.
  const tFromR = inp.tRows.filter((r) => r.event_kind === "ssh.stream_closed" && r.payload.direction === "served" && r.payload.peer_device_uuid === R).sort((a, b) => a.sequence - b.sequence);
  const tDropped = inp.context?.bookmarks?.t_sessions_after_since ?? 0;
  const tStreams = tFromR.slice(tDropped);
  if (tStreams.length !== DEMO_SIGNS) findings.push(`T: ${tStreams.length} served ssh.stream_closed from R, expected ${DEMO_SIGNS}`);
  if (tStreams.some((r) => r.payload.clean !== true)) findings.push("T: a served bridge stream from R did not close clean");
  const flipWindowMs = Math.ceil((restoreUs - flipUs) / 1000);
  const longest = Math.max(0, ...tStreams.map((r) => r.payload.duration_ms ?? 0));
  if (longest < flipWindowMs) findings.push(`T: no served bridge stream lived through the flip window (longest ${longest} ms < ${flipWindowMs} ms) — the probe's session did not ride the roam`);
  if (inp.probe?.survived !== true) findings.push(`the rtt-probe reports survived=${JSON.stringify(inp.probe?.survived)}`);

  // sign2's key-holding-seat stamp, recorded BESIDE the flip interval (two
  // clocks — never differenced).
  const sign2Us = markUs(inp.marks, "sign2");
  const sign2Stream = signStreams.find((s) => isoUs(s.requests[0].timestamp) >= sign2Us - 1_000_000) ?? null;
  const sign2K = sign2Stream ? kStreams.find((s) => s.correlation_id === sign2Stream.correlation_id) : null;
  const judgment = {
    r: { sign_streams: signStreams.length, list_streams: listStreams.length, requests_per_stream: signStreams.map((s) => s.requests.length), bridge_streams: bridge.length },
    r_log: { opens: opens.map((o) => (o.reused ? "reused" : "dialed")), conn_events_any_kind: { in_flip: churnFlip, in_session: churnSession }, path_k: pathTable(inp.rLog, ENDPOINT_HEX["odin-dev"], startUs, flipUs, restoreUs, endUs), path_t: pathTable(inp.rLog, ENDPOINT_HEX.frigg, startUs, flipUs, restoreUs, endUs) },
    k: { twins_joined: joined, served_signs: kSigns.length, demo_allows: demoAllows, denials_for_r: kDenials },
    t: { preflight_sessions_dropped: tDropped, served_streams: tStreams.length, clean: tStreams.filter((r) => r.payload.clean === true).length, path_kinds: tStreams.map((r) => r.payload.path_kind), any_mixed: tStreams.some((r) => r.payload.path_kind === "mixed") },
    probe: { survived: inp.probe?.survived ?? null, max_inter_echo_gap_ms: inp.probe?.max_inter_echo_gap_ms ?? null, first_echo_after_flip_ms: inp.probe?.first_echo_after_flip_ms ?? null },
    stamps: { flip: inp.phases.find((m) => m.mark === "flip").iso, restore: inp.phases.find((m) => m.mark === "restore").iso, sign2_r: inp.marks.find((m) => m.mark === "sign2")?.iso ?? null, sign2_k: sign2K?.requests.at(-1)?.timestamp ?? null },
    findings: findings.length,
  };
  const used = new Set([...signStreams, ...listStreams, ...kStreams].flatMap((s) => [...s.requests, ...(s.close ? [s.close] : [])]).map((r) => r.sequence));
  const rows = [
    ...inp.rRows.filter((r) => used.has(r.sequence) || bridge.includes(r)).map((r) => ({ seat: "mac-dev", ...r })),
    ...inp.kRows.filter((r) => used.has(r.sequence) || verdicts.includes(r)).map((r) => ({ seat: "odin-dev", ...r })),
    ...tStreams.map((r) => ({ seat: "frigg", ...r })),
  ];
  return { problems, findings, judgment, rows };
}

/// The plain typescript of an asciicast: every output event's data, in
/// order (v2 and v3 both put the event code at [1] and the data at [2]).
export function renderTypescript(castText) {
  const lines = castText.split("\n").filter((l) => l.trim() !== "");
  assert(lines.length > 1, "the cast has no events");
  const header = JSON.parse(lines[0]);
  assert(header.version === 2 || header.version === 3, `unsupported asciicast version ${header.version}`);
  let out = "";
  for (const l of lines.slice(1)) {
    const ev = JSON.parse(l);
    if (Array.isArray(ev) && ev[1] === "o" && typeof ev[2] === "string") out += ev[2];
  }
  assert(out.length > 0, "the cast carries no output events");
  return out;
}

function toolsRevision() {
  const head = execFileSync("git", ["-C", REPO, "rev-parse", "HEAD"], { encoding: "utf8" }).trim();
  const dirty = execFileSync("git", ["-C", REPO, "status", "--porcelain", "--", ".", ":(exclude)docs/prds/gortyn/results/transcripts"], { encoding: "utf8" }).split("\n").filter(Boolean);
  return { tools_head: head, tools_tree_clean: dirty.length === 0, tools_dirty: dirty };
}

function judgeCmd(options, { revision = toolsRevision } = {}) {
  requireOptions(options, ["demo-dir", "head", "proxd-current"], []);
  assert(SHA.test(options.head), "--head must be the full 40-char sha");
  assert(options["proxd-current"].length >= 7 && options.head.startsWith(options["proxd-current"]), "--proxd-current must be a >=7-char prefix of --head");
  const dir = options["demo-dir"];
  const inp = loadDemo(dir);
  if (inp.missing) throw new Error(`missing demo file(s): ${inp.missing.join(", ")}`);
  const { problems, findings, judgment, rows } = judgeDemo(inp);
  writeFileSync(join(dir, "M4.6-demo-rows.jsonl"), rows.map((r) => JSON.stringify(r)).join("\n") + (rows.length ? "\n" : ""));
  const sidecar = {
    leg: "demo", started: inp.context.preflight_at, ended: new Date().toISOString(),
    head: options.head, proxd_current: options["proxd-current"], ...revision(),
    evidence_files: DEMO_PAYLOADS, judgment, findings, problems,
  };
  writeFileSync(join(dir, "M4.6-demo-run.json"), `${JSON.stringify(sidecar, null, 2)}\n`);
  for (const p of problems) process.stderr.write(`PROBLEM: ${p}\n`);
  for (const f of findings) process.stderr.write(`FINDING: ${f}\n`);
  if (problems.length) return 2;
  if (findings.length) return 1;
  process.stderr.write(`${NAME}: three survival reads + the probe clean → ${dir}/M4.6-demo-run.json\n`);
  return 0;
}

// --- self-test ---------------------------------------------------------------

/// A synthetic demo in the REAL row shapes: bind → identities → sign per
/// stream, `requests: 3`, the list stream from the banner's `ssh-add -l`,
/// the probe's phases in its own `{mark, iso}` shape.
export function syntheticDemo() {
  const t = (s) => `2026-09-21T20:${s}Z`;
  const rRows = [];
  const kRows = [];
  let rs = 100;
  let ks = 500;
  const row = (sequence, timestamp, event_kind, payload) => ({ sequence, timestamp, event_kind, payload });
  // The preflight's own read of T (its bookmark), over R's mesh, BEFORE the
  // session: a bridge row on R before session_start, and T's first served
  // row after T's bookmark.
  rRows.push(row(rs++, t("00:00.100000"), "ssh.stream_closed", { direction: "dialed", peer_device_uuid: T, clean: true, path_kind: "direct" }));
  // The banner's key list: identities only (a list stream).
  rRows.push(row(rs++, t("00:01.000000"), "agent.request", { direction: "dialed", peer_device_uuid: K, correlation_id: "c-list", message_type: 11, request_index: 0, outcome: "served", presenting_endpoint_id: "" }));
  rRows.push(row(rs++, t("00:01.100000"), "agent.connection_closed", { direction: "dialed", peer_device_uuid: K, correlation_id: "c-list", reason: "eof", requests: 1, presenting_endpoint_id: "" }));
  const streamAt = [t("00:02.000000"), t("01:30.000000"), t("03:05.000000")];
  streamAt.forEach((at, i) => {
    const c = `c-sign-${i}`;
    [[27, 0], [11, 1], [13, 2]].forEach(([mt, ix]) => {
      rRows.push(row(rs++, at, "agent.request", { direction: "dialed", peer_device_uuid: K, correlation_id: c, message_type: mt, request_index: ix, outcome: "served", presenting_endpoint_id: "" }));
      if (mt === 13) kRows.push(row(ks++, at, "grant.allowed", { grant_id: DEMO_GRANT, class: "ssh-signing", enforcement_point: "ssh_signing", counted: true, advisory: false, peer_device_uuid: R }));
      kRows.push(row(ks++, at, "agent.request", { direction: "served", peer_device_uuid: R, correlation_id: c, message_type: mt, request_index: ix, outcome: "served", presenting_endpoint_id: ENDPOINT_HEX["mac-dev"] }));
    });
    rRows.push(row(rs++, at, "agent.connection_closed", { direction: "dialed", peer_device_uuid: K, correlation_id: c, reason: "eof", requests: 3, presenting_endpoint_id: "" }));
    kRows.push(row(ks++, at, "agent.connection_closed", { direction: "served", peer_device_uuid: "", correlation_id: c, reason: "eof", requests: 3, presenting_endpoint_id: ENDPOINT_HEX["mac-dev"] }));
    rRows.push(row(rs++, at, "ssh.stream_closed", { direction: "dialed", peer_device_uuid: T, clean: true, path_kind: "direct" }));
  });
  const tRows = [row(899, t("00:00.100000"), "ssh.stream_closed", { direction: "served", peer_device_uuid: R, clean: true, path_kind: "direct", duration_ms: 400 }),
    ...streamAt.map((at, i) => row(900 + i, at, "ssh.stream_closed", { direction: "served", peer_device_uuid: R, clean: true, path_kind: i === 0 ? "mixed" : "direct", duration_ms: i === 0 ? 180_000 : 900 }))];
  const phases = [{ mark: "start", iso: t("00:02.000000") }, { mark: "flip", iso: t("01:02.000000") }, { mark: "restore", iso: t("02:02.000000") }, { mark: "end", iso: t("03:02.000000") }];
  const marks = [{ mark: "session_start", iso: t("00:00.500000") }, { mark: "sign2", iso: t("01:30.000000") }, { mark: "sign3", iso: t("03:05.000000") }, { mark: "session_end", iso: t("03:10.000000") }];
  const kHex = ENDPOINT_HEX["odin-dev"];
  const open = (at) => `${at} DEBUG mesh: agent forwarding stream accepted peer_device_uuid=${K} path=direct reused=true`;
  const rLog = [
    open(t("00:01.000000")), open(t("00:02.000000")),
    `${t("01:30.000000")} DEBUG mesh: path_report peer=${kHex} direction=we_dialed path_kind=relay rtt_ms=25.0 relay_url=https://fsn1`,
    open(t("01:30.000000")),
    `${t("01:31.000000")} DEBUG mesh: path_report peer=${ENDPOINT_HEX.frigg} direction=we_dialed path_kind=relay rtt_ms=26.0 relay_url=https://fsn1`,
    open(t("03:05.000000")),
  ].join("\n") + "\n";
  return { context: { preflight_at: t("00:00.000000"), bookmarks: { since: { r: 99, k: 499, t: 898 }, t_first: 897, t_sessions_after_since: 1 } }, rRows, kRows, tRows, rLog, phases, marks, probe: { survived: true, max_inter_echo_gap_ms: 900 } };
}

function selfTest() {
  let checks = 0;
  const base = syntheticDemo();
  const clean = judgeDemo(base);
  assert.deepEqual(clean.problems, []); checks++;
  assert.deepEqual(clean.findings, [], JSON.stringify(clean.findings)); checks++;
  assert.equal(clean.judgment.r.list_streams, 1, "the banner's key list is its own stream"); checks++;
  assert.deepEqual(clean.judgment.r.requests_per_stream, [3, 3, 3], "bind → identities → sign"); checks++;
  assert(clean.judgment.t.any_mixed); checks++;
  // The preflight's reads stay out: R's bridge row before session_start is
  // not counted; T's first row (the bookmark read) is dropped by order.
  assert.deepEqual([clean.judgment.r.bridge_streams, clean.judgment.t.served_streams, clean.judgment.t.preflight_sessions_dropped], [3, 3, 1]); checks++;
  {
    const noDrop = syntheticDemo();
    noDrop.context.bookmarks.t_sessions_after_since = 0;
    assert(judgeDemo(noDrop).findings.some((f) => f.includes("T: 4 served ssh.stream_closed from R")), "without the drop the preflight's read would count"); checks++;
    const extra = syntheticDemo();
    extra.rRows.push({ sequence: 999, timestamp: "2026-09-21T20:02:00.000000Z", event_kind: "ssh.stream_closed", payload: { direction: "dialed", peer_device_uuid: T, clean: true, path_kind: "direct" } });
    assert(judgeDemo(extra).findings.some((f) => f.includes("R: 4 dialed ssh.stream_closed to T")), "an extra bridge stream INSIDE the session is still a finding"); checks++;
  }
  assert.equal(clean.judgment.r_log.path_k.flipped.kinds.relay, 1, "the flipped phase's path_report is tabulated"); checks++;

  const mutate = (fn, needle, kind = "findings") => {
    const inp = structuredClone(base);
    fn(inp);
    const out = judgeDemo(inp);
    assert(out[kind].some((p) => p.includes(needle)), `mutation "${needle}" not reported as a ${kind.slice(0, -1)}: ${JSON.stringify(out)}`);
    checks++;
  };
  const kHex = ENDPOINT_HEX["odin-dev"];
  // One mutation per read.
  mutate((i) => { i.rRows = i.rRows.filter((r) => r.payload.correlation_id !== "c-sign-1"); }, "sign streams to K, expected 3");
  mutate((i) => { i.rRows.find((r) => r.event_kind === "agent.connection_closed" && r.payload.correlation_id === "c-sign-0").payload.reason = "mesh_closed"; }, "closed {mesh_closed");
  mutate((i) => { i.rRows.find((r) => r.payload.correlation_id === "c-sign-2" && r.payload.message_type === 13).payload.outcome = "refused"; }, "not served");
  mutate((i) => { i.rRows = i.rRows.filter((r) => !(r.payload.correlation_id === "c-sign-0" && r.payload.message_type === 11)); }, "lost row", "problems");
  mutate((i) => { i.rRows = i.rRows.filter((r) => r.event_kind !== "ssh.stream_closed"); }, "dialed ssh.stream_closed to T");
  mutate((i) => { i.rLog = i.rLog.replace(/(01:30\.000000Z DEBUG mesh: agent forwarding stream accepted .*)reused=true/, "$1reused=false"); }, "did not survive the roam");
  mutate((i) => { i.rLog = i.rLog.split("\n").filter((l) => !l.includes("03:05.000000Z DEBUG mesh: agent forwarding")).join("\n"); }, "expected sign2's and sign3's");
  mutate((i) => { i.tRows[1].payload.duration_ms = 5_000; }, "lived through the flip window");
  {
    // An operator's own ssh over the mesh registers/closes a connection mid-session: recorded, not a finding.
    const inp = structuredClone(base);
    inp.rLog += `2026-09-21T20:01:40.000000Z  INFO mesh: conn_registered peer=${kHex} direction=we_dialed\n2026-09-21T20:01:50.000000Z  INFO mesh: conn_closed peer=${kHex} direction=we_dialed reason=transport_error("closed")\n`;
    const out = judgeDemo(inp);
    assert.deepEqual(out.findings, [], "any-kind conn churn is recorded, not a finding"); checks++;
    assert.equal(out.judgment.r_log.conn_events_any_kind.in_flip, 2); checks++;
  }
  mutate((i) => { i.kRows = i.kRows.filter((r) => r.event_kind !== "grant.allowed"); }, "carry the verdict");
  mutate((i) => { i.kRows.find((r) => r.event_kind === "grant.allowed").payload.counted = false; }, "carry the verdict");
  mutate((i) => { const p = i.kRows.find((r) => r.event_kind === "agent.request" && r.payload.message_type === 13).payload; p.outcome = "refused"; p.reason = "upstream_failed"; }, "K: 2 served sign twins, expected 3");
  mutate((i) => { i.kRows = i.kRows.filter((r) => !(r.payload.correlation_id === "c-sign-1" && r.payload.message_type === 27)); }, "twins do not join");
  mutate((i) => { i.kRows.push({ sequence: 999, timestamp: "2026-09-21T20:03:30Z", event_kind: "grant.denied", payload: { reason: "x", peer_device_uuid: R } }); }, "grant.denied for R");
  mutate((i) => { i.tRows[1].payload.clean = false; }, "did not close clean");
  mutate((i) => { i.probe = { survived: false }; }, "survived=false");
  mutate((i) => { i.phases = i.phases.filter((m) => m.mark !== "flip"); }, "no executed flip", "problems");
  mutate((i) => { delete i.rRows.find((r) => r.event_kind === "agent.request").payload.presenting_endpoint_id; }, "pre-4.6 test-client", "problems");

  // renderTypescript: v2 and v3 casts, output events only, empty refused.
  assert.equal(renderTypescript('{"version":2,"width":80,"height":24}\n[0.1,"o","$ ssh "]\n[0.2,"i","x"]\n[0.3,"o","frigg\\r\\n"]\n'), "$ ssh frigg\r\n"); checks++;
  assert.equal(renderTypescript('{"version":3,"term":{"cols":80,"rows":24}}\n[0.1,"o","a"]\n[0.05,"o","b"]\n'), "ab"); checks++;
  assert.throws(() => renderTypescript('{"version":3}\n[0.1,"i","x"]\n'), /no output events/); checks++;

  // The judge subcommand through files: the sidecar claims exactly the
  // payloads and records the judgment; exit 0.
  {
    const root = mkdtempSync(join(tmpdir(), "demo-extract-"));
    const w = (n, rows) => writeFileSync(join(root, n), rows.map((r) => JSON.stringify(r)).join("\n") + "\n");
    writeFileSync(join(root, "M4.6-demo-context.json"), JSON.stringify(base.context));
    w("M4.6-demo-audit-mac-dev.jsonl", base.rRows);
    w("M4.6-demo-audit-odin-dev.jsonl", base.kRows);
    w("M4.6-demo-audit-frigg.jsonl", base.tRows);
    writeFileSync(join(root, "M4.6-demo-mesh-log-mac-dev.txt"), base.rLog);
    w("M4.6-demo-phases.jsonl", base.phases);
    w("M4.6-demo-marks.jsonl", base.marks);
    writeFileSync(join(root, "M4.6-demo-probe.json"), JSON.stringify(base.probe));
    const rev = () => ({ tools_head: "a".repeat(40), tools_tree_clean: true, tools_dirty: [] });
    const rc = judgeCmd({ "demo-dir": root, head: "b".repeat(40), "proxd-current": "bbbbbbb" }, { revision: rev });
    assert.equal(rc, 0); checks++;
    const sc = JSON.parse(readFileSync(join(root, "M4.6-demo-run.json"), "utf8"));
    assert.deepEqual(sc.evidence_files, DEMO_PAYLOADS); checks++;
    assert.equal(sc.judgment.k.demo_allows, 3); checks++;
    assert(readFileSync(join(root, "M4.6-demo-rows.jsonl"), "utf8").split("\n").filter(Boolean).length > 0); checks++;
    rmSync(join(root, "M4.6-demo-phases.jsonl"));
    assert.throws(() => judgeCmd({ "demo-dir": root, head: "b".repeat(40), "proxd-current": "bbbbbbb" }, { revision: rev }), /missing demo file/); checks++;
    rmSync(root, { recursive: true, force: true });
  }

  console.log(`${NAME} self-test: ${checks} checks, OK`);
}

if (isMain(import.meta.url)) {
  if (process.argv.includes("--self-test")) {
    try { selfTest(); } catch (e) { console.error(`${NAME} self-test FAILED: ${e.stack || e.message}`); process.exit(1); }
  } else {
    runMain(NAME, () => {
      const sub = process.argv[2];
      const options = parseOptions(process.argv.slice(3), {});
      if (sub === "judge") return judgeCmd(options);
      if (sub === "render-typescript") {
        requireOptions(options, ["cast", "out"], []);
        writeFileSync(options.out, renderTypescript(readFileSync(options.cast, "utf8")));
        return 0;
      }
      process.stderr.write("usage: demo-extract.mjs judge|render-typescript ... | --self-test\n");
      return 2;
    });
  }
}
