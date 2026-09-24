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
//      {dialed, peer T}`, their `clean` recorded, required nowhere (below).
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
import { closeSync, existsSync, mkdtempSync, openSync, readFileSync, readSync, rmSync, statSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { parseOptions, requireOptions, runMainAsync } from "../gortyn-m24/common.mjs";
import { SHA } from "../gortyn-evidence/g1-criteria.mjs";
import {
  ENDPOINT_HEX, FORWARDING_RECORDS, SEAT_UUIDS, connEvents, fileTail, isMain, isoUs, joinRK, logLines, nearestRank, pathReports,
  requireDecoded, streamOpens, streamShape, streamsOf, verdictFor, windowLines,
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

// --- the live view (S7b take 2) -------------------------------------------------
//
// Take 1's cast showed none of the roam: the rtt-probe runs silently for its
// whole duration (it writes its samples only on exit), so the recording held
// a banner, two exit codes and a tag-98 read taken AFTER the restore, which
// printed both peers back on `direct`. The flipped phase had fallen to the
// relay at ~425 ms behind a 9.7 s stall, and nothing on screen said so. The
// ticker prints what IS live while the probe runs: the probe's phase marks as
// it appends them, the Wi-Fi and tether state, and K's and T's newest
// `path_report` in R's log, with a line for every path-kind change and every
// conn event. `story` closes the take with the probe's own numbers and the
// before / flipped / after path table. Both are presentation: the judge reads
// the probe files and the harvests, never the cast.

const PHASE_TEXT = {
  start: "the probe opens its ssh session to T (sign 1) and starts typing",
  "flip-start": "turning Wi-Fi off",
  flip: "Wi-Fi is down: the session must move to the tether",
  "restore-start": "turning Wi-Fi back on",
  restore: "Wi-Fi is back",
  end: "the probe stops typing",
};

/// One status line: seconds since the probe started, both interfaces, and
/// each peer's newest report (kind, smoothed RTT, age).
export function statusLine({ elapsedS, wifiUp, tetherUp, peers, nowUs }) {
  const iface = (name, up) => `${name} ${up ? "up  " : "DOWN"}`;
  const peer = ([name, p]) => (p ? `${name} ${p.path_kind.padEnd(6)} ${String(p.rtt_ms ?? "-").padStart(6)} ms (${Math.max(0, Math.round((nowUs - p.tsUs) / 1e6))}s ago)` : `${name} (no report yet)`);
  return `  +${String(Math.round(elapsedS)).padStart(3, "0")}s  ${iface("wifi", wifiUp)}  ${iface("tether", tetherUp)}  |  ${Object.entries(peers).map(peer).join("   ")}`;
}

/// The live loop. `deps` makes it hermetic: `ifaceUp(name)`, `alive()`,
/// `nowMs()`, `sleep(ms)`, `print(line)`, `readPhases()`. Besides the status
/// line it prints, from R's log as they land: every agent stream R opens to
/// K (its path, and whether it rode the existing tenant connection), every
/// ssh bridge session to T that closes, every path-kind change and every
/// conn event. It never reads K's or T's chain: those reads ride R's mesh and
/// would add connections inside the window the survival read judges.
export async function ticker(o, deps = {}) {
  const now = deps.nowMs ?? (() => Date.now());
  const sleep = deps.sleep ?? ((ms) => new Promise((r) => setTimeout(r, ms)));
  const print = deps.print ?? ((l) => process.stdout.write(`${l}\n`));
  const ifaceUp = deps.ifaceUp ?? ((name) => { try { return /status: active/.test(execFileSync("ifconfig", [name], { encoding: "utf8" })); } catch { return false; } });
  const alive = deps.alive ?? (() => { try { process.kill(Number(o["until-pid"]), 0); return true; } catch { return false; } });
  const readPhases = deps.readPhases ?? (() => (existsSync(o.phases) ? readFileSync(o.phases, "utf8") : ""));
  const tail = deps.tail ?? fileTail(o.log);
  const peers = { K: o["k-hex"], T: o["t-hex"] };
  // Each peer's last report BEFORE the ticker started (the log's last 256 KiB),
  // so the first status line is not blank; events count only from the start.
  const seedText = deps.seedText ?? (() => {
    const size = statSync(o.log).size;
    const n = Math.min(size, 256 * 1024);
    const buf = Buffer.alloc(n);
    const fd = openSync(o.log, "r");
    try { readSync(fd, buf, 0, n, size - n); } finally { closeSync(fd); }
    return buf.toString("utf8");
  })();
  const seeded = Object.fromEntries(Object.entries(peers).map(([name, hex]) => [name, pathReports(seedText, hex).filter((p) => p.tsUs != null).at(-1) ?? null]));
  let opensSeen = 0;
  let bridgeSeen = 0;
  const everyMs = Number(o["every-s"] ?? 5) * 1000;
  const t0 = now();
  let startMs = null;
  let phasesSeen = 0;
  const kinds = { K: seeded.K?.path_kind ?? null, T: seeded.T?.path_kind ?? null };
  const connSeen = { K: 0, T: 0 };
  let nextStatus = 0;
  const tick = () => {
    const nowMs = now();
    const marks = jsonl(readPhases());
    for (const m of marks.slice(phasesSeen)) {
      if (m.mark === "start") startMs = Math.round(m.unix * 1000);
      const at = startMs == null ? 0 : (Math.round(m.unix * 1000) - startMs) / 1000;
      if (PHASE_TEXT[m.mark]) print(`>>> +${at.toFixed(1)}s  ${PHASE_TEXT[m.mark]}`);
    }
    phasesSeen = marks.length;
    const text = tail.since(tail.start);
    const newest = {};
    for (const [name, hex] of Object.entries(peers)) {
      const rs = pathReports(text, hex).filter((p) => p.tsUs != null);
      newest[name] = rs.at(-1) ?? seeded[name];
      if (newest[name] && kinds[name] != null && newest[name].path_kind !== kinds[name]) {
        print(`>>> ${name}'s path: ${kinds[name]} -> ${newest[name].path_kind} (smoothed RTT ${newest[name].rtt_ms ?? "-"} ms)`);
      }
      if (newest[name]) kinds[name] = newest[name].path_kind;
      const ev = connEvents(text, hex);
      for (const e of ev.slice(connSeen[name])) print(`>>> R ${e.kind} ${name} ${e.direction ?? ""}${e.reason ? ` reason=${e.reason}` : ""}`);
      connSeen[name] = ev.length;
    }
    const rel = (tsUs) => (startMs == null || tsUs == null ? "" : `+${((tsUs / 1000 - startMs) / 1000).toFixed(1)}s  `);
    const opens = streamOpens(text, SEAT_UUIDS["odin-dev"]);
    for (const e of opens.slice(opensSeen)) {
      print(`>>> ${rel(e.tsUs)}R -> K agent stream over ${e.path ?? "?"}, ${e.reused ? "reused=true: the SAME tenant connection, never re-dialed" : "reused=false: a NEW tenant connection"}`);
    }
    opensSeen = opens.length;
    const closes = logLines(text, "ssh_stream_closed_dialed").filter((l) => l.fields.peer_device_uuid === SEAT_UUIDS.frigg);
    for (const l of closes.slice(bridgeSeen)) {
      print(`>>> ${rel(l.tsUs)}R's ssh bridge session to T closed after ${l.fields.duration_ms} ms, over ${l.fields.path_kind}`);
    }
    bridgeSeen = closes.length;
    if (nowMs >= nextStatus) {
      const elapsedS = ((nowMs - (startMs ?? t0)) / 1000);
      print(statusLine({ elapsedS, wifiUp: ifaceUp(o["wifi-if"]), tetherUp: ifaceUp(o["tether-if"]), peers: newest, nowUs: nowMs * 1000 }));
      nextStatus = nowMs + everyMs;
    }
  };
  while (alive()) {
    tick();
    await sleep(500);
  }
  tick();
  return 0;
}

/// The closing card: the probe's own numbers and the path table.
export function storyLines({ probe, marks, logText, kHex, tHex }) {
  const at = (name) => isoUs(marks.find((m) => m.mark === name)?.iso);
  const [start, flip, restore, end] = [at("start"), at("flip"), at("restore"), at("end")];
  const lines = ["", "-- what the roam did --"];
  lines.push(`the session ${probe.survived ? "SURVIVED" : "DID NOT SURVIVE"}: ${probe.echoed}/${probe.keystrokes} keystrokes echoed across Wi-Fi -> tether -> Wi-Fi`);
  lines.push(`longest stall ${(probe.max_inter_echo_gap_ms / 1000).toFixed(1)} s; first echo after Wi-Fi went down ${(probe.first_echo_after_flip_ms / 1000).toFixed(1)} s`);
  if ([start, flip, restore, end].some((v) => v == null)) { lines.push("(the phase marks are incomplete; no path table)"); return lines; }
  const fmt = (ph) => `${Object.entries(ph.kinds).map(([k, n]) => `${k} x${n}`).join(", ") || "none"} (median ${ph.rtt_median_ms ?? "-"} ms)`;
  for (const [name, hex] of [["K", kHex], ["T", tHex]]) {
    const t = pathTable(logText, hex, start, flip, restore, end);
    lines.push(`${name}: before ${fmt(t.pre)} | Wi-Fi off ${fmt(t.flipped)} | after ${fmt(t.post)}`);
  }
  return lines;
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
  // The DIALED row's `clean` is not a survival read: OpenSSH tears its
  // ProxyCommand down when the session ends, so a real session's dialed row
  // reads `clean = false` — recorded at gortyn/2.3 (`M2.3-baselines.md`,
  // "recorded, required nowhere"; 3,168 of mac-dev's 3,174 dialed rows since
  // 2026-08-30). Requiring it made every take a FINDING (S7b). T's SERVED
  // twin is the read (below); R's flags are recorded beside it.
  const bridgeDialedClean = bridge.filter((r) => r.payload.clean === true).length;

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
  // clocks — never differenced). demo.sh writes the sign2 mark AFTER the ssh
  // exits, so sign2's stream is the LAST one opened between the flip and the
  // mark. "The first opened at or after the mark less 1 s" picked sign3's
  // stream at S7b: over the relay sign2's login took 2.2 s.
  const sign2Us = markUs(inp.marks, "sign2");
  const sign2Stream = signStreams.filter((s) => { const u = isoUs(s.requests[0].timestamp); return u >= flipUs && u <= sign2Us; }).at(-1) ?? null;
  const sign2K = sign2Stream ? kStreams.find((s) => s.correlation_id === sign2Stream.correlation_id) : null;
  const judgment = {
    r: { sign_streams: signStreams.length, list_streams: listStreams.length, requests_per_stream: signStreams.map((s) => s.requests.length), bridge_streams: bridge.length, bridge_dialed_clean: bridgeDialedClean },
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
      kRows.push(row(ks++, at, "agent.request", { direction: "served", peer_device_uuid: R, correlation_id: c, message_type: mt, request_index: ix, outcome: "served", duration_us: 1500, presenting_endpoint_id: ENDPOINT_HEX["mac-dev"] }));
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

async function selfTest() {
  let checks = 0;
  const base = syntheticDemo();
  const clean = judgeDemo(base);
  assert.deepEqual(clean.problems, []); checks++;
  assert.deepEqual(clean.findings, [], JSON.stringify(clean.findings)); checks++;
  assert.equal(clean.judgment.r.list_streams, 1, "the banner's key list is its own stream"); checks++;
  assert.deepEqual(clean.judgment.r.requests_per_stream, [3, 3, 3], "bind → identities → sign"); checks++;
  assert(clean.judgment.t.any_mixed); checks++;
  {
    // The sign2 mark lands after the ssh exits — 2.2 s after its stream
    // opened over the relay at S7b. The K stamp is still sign2's sign row,
    // never sign3's.
    const late = syntheticDemo();
    late.marks.find((m) => m.mark === "sign2").iso = "2026-09-21T20:01:32.500000Z";
    const sign2Row = late.kRows.filter((r) => r.payload.correlation_id === "c-sign-1" && r.payload.message_type === 13)[0];
    assert.equal(judgeDemo(late).judgment.stamps.sign2_k, sign2Row.timestamp, "sign2's K stamp is sign2's own sign row"); checks++;
  }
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
  {
    // R's dialed rows read clean = false on every real session (ProxyCommand
    // teardown, M2.3): recorded, never a finding — T's served twin is the read.
    const torn = syntheticDemo();
    for (const r of torn.rRows) if (r.event_kind === "ssh.stream_closed") r.payload.clean = false;
    const j = judgeDemo(torn);
    assert.deepEqual(j.findings, [], JSON.stringify(j.findings)); checks++;
    assert.equal(j.judgment.r.bridge_dialed_clean, 0); checks++;
  }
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

  // ticker: phase marks, a path-kind change, a conn event and an interface
  // drop each print as they land; a status line every `every-s`.
  {
    const K_HEX = ENDPOINT_HEX["odin-dev"];
    const T_HEX = ENDPOINT_HEX.frigg;
    const base = Date.UTC(2026, 8, 23, 19, 0, 0);
    const iso = (ms) => new Date(ms).toISOString().replace("Z", "000Z");
    const pr = (ms, hex, kind, rtt) => `${iso(ms)} DEBUG mesh: path_report peer=${hex} direction=they_dialed path_kind=${kind} rtt_ms=${rtt} relay_url=-`;
    const mk = (ms, mark) => JSON.stringify({ mark, unix: ms / 1000, iso: new Date(ms).toISOString() });
    // Per tick: [log lines, phase lines, wifi up].
    const script = [
      [[pr(base, K_HEX, "direct", 4.3), pr(base, T_HEX, "direct", 5.4)], [mk(base, "start")], true],
      [[], [mk(base + 60_000, "flip-start"), mk(base + 60_200, "flip")], false],
      [[pr(base + 70_000, K_HEX, "relay", 424.8), `${iso(base + 71_000)}  INFO mesh: conn_closed peer=${T_HEX} direction=we_dialed reason=idle`,
        `${iso(base + 75_000)} DEBUG mesh: agent forwarding stream accepted peer_device_uuid=${SEAT_UUIDS["odin-dev"]} path="relay" reused=true`,
        `${iso(base + 75_300)}  INFO grants: ssh_stream_closed_dialed peer_device_uuid=${SEAT_UUIDS.frigg} target_service=ssh bytes_up=1 bytes_down=1 duration_ms=297 path_kind=relay dial_kind="warm" dial_us=1 clean=false`], [], false],
    ];
    let i = -1; let log = ""; let phases = ""; let clock = base;
    const out = [];
    const deps = {
      nowMs: () => clock,
      sleep: async () => { clock += 500; },
      print: (l) => out.push(l),
      alive: () => { i++; if (i < script.length) { log += script[i][0].map((l) => `${l}\n`).join(""); phases += script[i][1].map((l) => `${l}\n`).join(""); } return i < script.length; },
      ifaceUp: (name) => (name === "en0" ? script[Math.min(i, script.length - 1)][2] : true),
      readPhases: () => phases,
      tail: { start: 0, since: () => log },
      seedText: pr(base - 9_000, K_HEX, "direct", 4.2),
    };
    await ticker({ "k-hex": K_HEX, "t-hex": T_HEX, "wifi-if": "en0", "tether-if": "en9", "every-s": "0" }, deps);
    const text = out.join("\n");
    assert.match(text, />>> \+0\.0s  the probe opens its ssh session/); checks++;
    assert.match(text, />>> \+60\.0s  turning Wi-Fi off/); checks++;
    assert.match(text, />>> \+60\.2s  Wi-Fi is down/); checks++;
    assert.match(text, />>> K's path: direct -> relay \(smoothed RTT 424\.8 ms\)/); checks++;
    assert.match(text, />>> R conn_closed T we_dialed reason=idle/); checks++;
    assert.match(text, /wifi DOWN\s+tether up\s+\|\s+K relay /); checks++;
    assert.match(text, />>> \+75\.0s  R -> K agent stream over relay, reused=true: the SAME tenant connection/); checks++;
    assert.match(text, />>> \+75\.3s  R's ssh bridge session to T closed after 297 ms, over relay/); checks++;
    assert(!/T's path/.test(text), "T never changed kind, so no T transition line"); checks++;
    // No live report yet: the status line shows the seeded one.
    const seedOut = [];
    await ticker({ "k-hex": K_HEX, "t-hex": T_HEX, "wifi-if": "en0", "tether-if": "en9" }, {
      nowMs: () => base, sleep: async () => {}, print: (l) => seedOut.push(l), alive: () => false, ifaceUp: () => true,
      readPhases: () => "", tail: { start: 0, since: () => "" }, seedText: pr(base - 9_000, K_HEX, "direct", 4.2),
    });
    assert.match(seedOut.join("\n"), /K direct\s+4\.2 ms \(9s ago\)\s+T \(no report yet\)/); checks++;
  }

  // storyLines: the probe's numbers and the path table around the flip.
  {
    const K_HEX = ENDPOINT_HEX["odin-dev"];
    const T_HEX = ENDPOINT_HEX.frigg;
    const t = (s) => `2026-09-23T19:0${Math.floor(s / 60)}:${String(s % 60).padStart(2, "0")}.000000Z`;
    const logText = [[10, K_HEX, "direct", 4.3], [70, K_HEX, "relay", 424.8], [130, K_HEX, "direct", 4.1], [10, T_HEX, "direct", 5.4], [80, T_HEX, "relay", 423]]
      .map(([s, hex, kind, rtt]) => `${t(s)} DEBUG mesh: path_report peer=${hex} direction=they_dialed path_kind=${kind} rtt_ms=${rtt} relay_url=-`).join("\n");
    const marks = [["start", 0], ["flip", 60], ["restore", 120], ["end", 180]].map(([mark, s]) => ({ mark, iso: t(s) }));
    const lines = storyLines({ probe: { survived: true, echoed: 1784, keystrokes: 1784, max_inter_echo_gap_ms: 9692, first_echo_after_flip_ms: 9592.2 }, marks, logText, kHex: K_HEX, tHex: T_HEX });
    assert.match(lines.join("\n"), /SURVIVED: 1784\/1784/); checks++;
    assert.match(lines.join("\n"), /longest stall 9\.7 s; first echo after Wi-Fi went down 9\.6 s/); checks++;
    assert(lines.includes("K: before direct x1 (median 4.3 ms) | Wi-Fi off relay x1 (median 424.8 ms) | after direct x1 (median 4.1 ms)"), lines.join("\n")); checks++;
    assert.match(storyLines({ probe: { survived: false, echoed: 1, keystrokes: 2, max_inter_echo_gap_ms: 1, first_echo_after_flip_ms: 1 }, marks: [], logText: "", kHex: K_HEX, tHex: T_HEX }).join("\n"), /DID NOT SURVIVE[\s\S]*marks are incomplete/); checks++;
  }

  console.log(`${NAME} self-test: ${checks} checks, OK`);
}

if (isMain(import.meta.url)) {
  if (process.argv.includes("--self-test")) {
    selfTest().catch((e) => { console.error(`${NAME} self-test FAILED: ${e.stack || e.message}`); process.exit(1); });
  } else {
    runMainAsync(NAME, async () => {
      const sub = process.argv[2];
      const options = parseOptions(process.argv.slice(3), {});
      if (sub === "judge") return judgeCmd(options);
      if (sub === "ticker") {
        requireOptions(options, ["log", "phases", "k-hex", "t-hex", "wifi-if", "tether-if", "until-pid"], ["every-s"]);
        return await ticker(options);
      }
      if (sub === "story") {
        requireOptions(options, ["probe", "phases", "log", "k-hex", "t-hex", "since-iso"], []);
        const logText = windowLines(readFileSync(options.log, "utf8"), isoUs(options["since-iso"]), Number.MAX_SAFE_INTEGER);
        for (const l of storyLines({ probe: JSON.parse(readFileSync(options.probe, "utf8")), marks: jsonl(readFileSync(options.phases, "utf8")), logText, kHex: options["k-hex"], tHex: options["t-hex"] })) process.stdout.write(`${l}\n`);
        return 0;
      }
      if (sub === "render-typescript") {
        requireOptions(options, ["cast", "out"], []);
        writeFileSync(options.out, renderTypescript(readFileSync(options.cast, "utf8")));
        return 0;
      }
      process.stderr.write("usage: demo-extract.mjs judge|render-typescript|ticker|story ... | --self-test\n");
      return 2;
    });
  }
}
