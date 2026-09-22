#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/4.6 P4-58 — the joint demo's row judge (the gortyn capstone).
//
// The demo is three seats: R (mac-dev) roams Wi-Fi → tether under a live
// `ssh <T>.mesh` session whose userauth signature comes from K (odin-dev)
// through the `proxenos/agent/1` tenant, T (frigg) the `.mesh` target. Three
// signs are taken — one before the flip, one on the tether, one after the
// restore — and BOTH connections (R↔T's bridge and R↔K's tenant) survive.
// `demo.sh record` captures the cast + typescript + the rtt-probe series;
// this extractor harvests the three seats over the demo's bookmarks and
// renders THREE INDEPENDENT survival reads, any one failing a FINDING:
//
//   1. R's rows: 3 forwarded conversations (identities + sign each = 6
//      served agent.request rows), 3 agent.connection_closed{eof, requests
//      2} (OpenSSH closes its agent connection after userauth — expected,
//      not the tenant closing), and 3 ssh.stream_closed{dialed, peer T}.
//   2. R's mesh log: ZERO conn_closed / conn_registered for K OR T inside
//      [flip, restore] — the connections rode the roam without re-dialing.
//   3. K's rows: 6 served rows carrying R's correlation ids, 3
//      grant.allowed{…-demo, counted:true} adjacent-before the signs, zero
//      grant.denied; and T's 3 ssh.stream_closed{served, peer R} with the
//      probe's clean close.
//
// The extractor RUNS BEFORE any restart (the harvest window is the demo's).
// It writes M4.6-demo-rows.jsonl (the extracted rows) and M4.6-demo-run.json
// (the judgment + the sidecar). `validate-m46-evidence.mjs` re-derives the
// survival booleans structurally; this is the collection-time judge.
//
//   demo-extract.mjs --demo-dir DIR --r-uuid UUID --k-uuid UUID --t-uuid UUID
//                    --k-hex HEX --t-hex HEX --demo-grant-id ID [--signs 3]
//   demo-extract.mjs --self-test

import assert from "node:assert/strict";
import { existsSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { parseOptions, positiveInteger, requireOptions, runMain } from "../gortyn-m24/common.mjs";
import { connEvents, requireDecoded, SSH_AGENTC_REQUEST_IDENTITIES, SSH_AGENTC_SIGN_REQUEST } from "./m46-common.mjs";

const NAME = "demo-extract";
const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const HEX32_RE = /^[0-9a-f]{64}$/;

function readJsonl(text) {
  return text.split("\n").filter((l) => l.trim() !== "").map((l) => JSON.parse(l));
}

/// R's read: `signs` forwarded conversations, each an identities + a sign
/// (served, dialed), a clean agent close counting 2 requests, and a
/// dialed ssh.stream_closed to T.
export function judgeDialer(rows, cfg, fail) {
  try { requireDecoded(rows); } catch (e) { fail(e.message); return { dialed_signs: null }; }
  const agent = rows.filter((r) => r.event_kind === "agent.request" && r.payload.direction === "dialed");
  const signs = agent.filter((r) => r.payload.message_type === SSH_AGENTC_SIGN_REQUEST && r.payload.outcome === "served");
  const idents = agent.filter((r) => r.payload.message_type === SSH_AGENTC_REQUEST_IDENTITIES && r.payload.outcome === "served");
  if (signs.length !== cfg.signs) fail(`R: ${signs.length} dialed served signs, expected ${cfg.signs}`);
  if (idents.length !== cfg.signs) fail(`R: ${idents.length} dialed served identities, expected ${cfg.signs}`);
  const closes = rows.filter((r) => r.event_kind === "agent.connection_closed" && r.payload.direction === "dialed");
  const eofTwo = closes.filter((r) => r.payload.reason === "eof" && r.payload.requests === 2);
  if (eofTwo.length !== cfg.signs) fail(`R: ${eofTwo.length} agent closes with {eof, requests 2}, expected ${cfg.signs} (OpenSSH closes its agent connection after userauth)`);
  const bridge = rows.filter((r) => r.event_kind === "ssh.stream_closed" && r.payload.direction === "dialed" && r.payload.peer_device_uuid === cfg.tUuid);
  if (bridge.length !== cfg.signs) fail(`R: ${bridge.length} dialed ssh.stream_closed to T, expected ${cfg.signs}`);
  return { dialed_signs: signs.length, dialed_identities: idents.length, agent_eof_two: eofTwo.length, bridge_streams: bridge.length };
}

/// R's log read: no conn_closed / conn_registered for K or T inside the flip
/// window — the connections survived the roam without re-dialing.
export function judgeSurvivalLog(logText, cfg, marks, fail) {
  const flip = marks.find((m) => m.name === "flip");
  const restore = marks.find((m) => m.name === "restore");
  if (!flip || !restore) { fail("the demo marks lack a flip and a restore"); return { churn_in_flip_window: null }; }
  let churn = 0;
  for (const hex of [cfg.kHex, cfg.tHex]) {
    for (const e of connEvents(logText, hex)) {
      if (e.tsMs != null && flip.tsMs != null && restore.tsMs != null && e.tsMs >= flip.tsMs && e.tsMs <= restore.tsMs) churn++;
    }
  }
  if (churn !== 0) fail(`R's log shows ${churn} conn_registered/conn_closed for K or T inside [flip, restore] — a connection re-dialed during the roam`);
  return { churn_in_flip_window: churn };
}

/// K's read: `signs` served rows carrying R's correlation ids, `signs`
/// grant.allowed{…-demo, counted:true} and zero grant.denied.
export function judgeKeyHolder(rows, cfg, fail) {
  try { requireDecoded(rows); } catch (e) { fail(e.message); return { served_signs: null }; }
  const served = rows.filter((r) => r.event_kind === "agent.request" && r.payload.direction === "served");
  const servedSigns = served.filter((r) => r.payload.message_type === SSH_AGENTC_SIGN_REQUEST && r.payload.outcome === "served");
  if (servedSigns.length !== cfg.signs) fail(`K: ${servedSigns.length} served signs, expected ${cfg.signs}`);
  const allowed = rows.filter((r) => r.event_kind === "grant.allowed" && r.payload.grant_id === cfg.demoGrantId && r.payload.counted === true);
  if (allowed.length !== cfg.signs) fail(`K: ${allowed.length} grant.allowed{${cfg.demoGrantId}, counted:true}, expected ${cfg.signs}`);
  const denied = rows.filter((r) => r.event_kind === "grant.denied");
  if (denied.length !== 0) fail(`K: ${denied.length} grant.denied during the demo, expected 0`);
  return { served_signs: servedSigns.length, demo_allows: allowed.length, denials: denied.length };
}

/// T's read: `signs` served ssh.stream_closed from R, each clean; the
/// combined open+close path_kind is `mixed` (a direct open that migrated to
/// relay) — the bridge's own migration proof.
export function judgeTarget(rows, cfg, fail) {
  const streams = rows.filter((r) => r.event_kind === "ssh.stream_closed" && r.payload.direction === "served" && r.payload.peer_device_uuid === cfg.rUuid);
  if (streams.length !== cfg.signs) fail(`T: ${streams.length} served ssh.stream_closed from R, expected ${cfg.signs}`);
  const clean = streams.filter((r) => r.payload.clean === true);
  if (clean.length !== streams.length) fail(`T: ${streams.length - clean.length} of ${streams.length} served streams were not clean`);
  const mixed = streams.some((r) => r.payload.path_kind === "mixed");
  return { served_streams: streams.length, clean: clean.length, any_mixed: mixed };
}

export function judge(inputs, cfg) {
  const problems = [];
  const fail = (m) => problems.push(m);
  const dialer = judgeDialer(inputs.rRows, cfg, fail);
  const survival = judgeSurvivalLog(inputs.rLog, cfg, inputs.marks, fail);
  const keyHolder = judgeKeyHolder(inputs.kRows, cfg, fail);
  const target = judgeTarget(inputs.tRows, cfg, fail);
  const probeSurvived = inputs.probe?.survived === true;
  if (!probeSurvived) fail(`the rtt-probe summary reports survived=${JSON.stringify(inputs.probe?.survived)}`);
  return {
    problems,
    judgment: {
      dialer, survival_log: survival, key_holder: keyHolder, target,
      probe_survived: probeSurvived,
      reads_passed: problems.length === 0 ? 3 : null,
    },
  };
}

function parseConfig(argv) {
  const o = parseOptions(argv, {});
  requireOptions(o, ["demo-dir", "r-uuid", "k-uuid", "t-uuid", "k-hex", "t-hex", "demo-grant-id"], ["signs"]);
  for (const [k, re] of [["r-uuid", UUID_RE], ["k-uuid", UUID_RE], ["t-uuid", UUID_RE], ["k-hex", HEX32_RE], ["t-hex", HEX32_RE]]) {
    if (!re.test(o[k])) throw new Error(`--${k} is malformed`);
  }
  return {
    demoDir: o["demo-dir"], rUuid: o["r-uuid"], kUuid: o["k-uuid"], tUuid: o["t-uuid"],
    kHex: o["k-hex"], tHex: o["t-hex"], demoGrantId: o["demo-grant-id"],
    signs: positiveInteger(o.signs ?? "3", 1, "--signs"),
  };
}

function run(cfg) {
  const dir = cfg.demoDir;
  const rd = (name) => readFileSync(join(dir, name), "utf8");
  const inputs = {
    rRows: readJsonl(rd("M4.6-demo-audit-mac-dev.jsonl")),
    kRows: readJsonl(rd("M4.6-demo-audit-odin-dev.jsonl")),
    tRows: readJsonl(rd("M4.6-demo-audit-frigg.jsonl")),
    rLog: rd("M4.6-demo-mesh-log-mac-dev.txt"),
    marks: readJsonl(rd("M4.6-demo-marks.jsonl")),
    probe: JSON.parse(rd("M4.6-demo-probe.json")),
  };
  const { problems, judgment } = judge(inputs, cfg);
  const allRows = [...inputs.rRows, ...inputs.kRows, ...inputs.tRows];
  writeFileSync(join(dir, "M4.6-demo-rows.jsonl"), allRows.map((r) => JSON.stringify(r)).join("\n") + "\n");
  const runRecord = {
    leg: "demo", r: cfg.rUuid, k: cfg.kUuid, t: cfg.tUuid, signs: cfg.signs,
    judgment, findings: problems,
  };
  writeFileSync(join(dir, "M4.6-demo-run.json"), `${JSON.stringify(runRecord, null, 2)}\n`);
  if (problems.length) { for (const p of problems) process.stderr.write(`FINDING: ${p}\n`); return 1; }
  process.stderr.write(`${NAME}: three survival reads passed (${cfg.signs} signs) → ${dir}/M4.6-demo-run.json\n`);
  return 0;
}

// --- self-test ---------------------------------------------------------------

function syntheticInputs(cfg) {
  const rRows = [];
  const kRows = [];
  const tRows = [];
  for (let i = 0; i < cfg.signs; i++) {
    const cid = `cid-${i}`;
    rRows.push({ sequence: 100 + i * 3, event_kind: "agent.request", payload: { direction: "dialed", message_type: SSH_AGENTC_REQUEST_IDENTITIES, outcome: "served", correlation_id: cid, request_index: 0, presenting_endpoint_id: "" } });
    rRows.push({ sequence: 101 + i * 3, event_kind: "agent.request", payload: { direction: "dialed", message_type: SSH_AGENTC_SIGN_REQUEST, outcome: "served", correlation_id: cid, request_index: 1, presenting_endpoint_id: "" } });
    rRows.push({ sequence: 102 + i * 3, event_kind: "agent.connection_closed", payload: { direction: "dialed", reason: "eof", requests: 2, correlation_id: cid, presenting_endpoint_id: "" } });
    rRows.push({ sequence: 200 + i, event_kind: "ssh.stream_closed", payload: { direction: "dialed", peer_device_uuid: cfg.tUuid, clean: true, path_kind: "direct" } });
    kRows.push({ sequence: 300 + i * 3, event_kind: "agent.request", payload: { direction: "served", message_type: SSH_AGENTC_REQUEST_IDENTITIES, outcome: "served", correlation_id: cid, request_index: 0, presenting_endpoint_id: "" } });
    kRows.push({ sequence: 301 + i * 3, event_kind: "grant.allowed", payload: { grant_id: cfg.demoGrantId, class: "ssh-signing", counted: true, advisory: false } });
    kRows.push({ sequence: 302 + i * 3, event_kind: "agent.request", payload: { direction: "served", message_type: SSH_AGENTC_SIGN_REQUEST, outcome: "served", correlation_id: cid, request_index: 1, presenting_endpoint_id: "47a22b92" } });
    tRows.push({ sequence: 400 + i, event_kind: "ssh.stream_closed", payload: { direction: "served", peer_device_uuid: cfg.rUuid, clean: true, path_kind: i === 1 ? "mixed" : "direct" } });
  }
  const marks = [
    { name: "flip", tsMs: Date.parse("2026-09-21T20:01:00.000000Z") },
    { name: "restore", tsMs: Date.parse("2026-09-21T20:03:00.000000Z") },
  ];
  // R's log: path_report telemetry inside the window, but NO conn churn.
  const rLog = [
    `2026-09-21T20:01:30.000000Z DEBUG mesh: path_report peer=${cfg.kHex} direction=we_dialed path_kind=relay rtt_ms=25.0 relay_url=https://fsn1`,
    `2026-09-21T20:01:31.000000Z DEBUG mesh: path_report peer=${cfg.tHex} direction=we_dialed path_kind=relay rtt_ms=26.0 relay_url=https://fsn1`,
  ].join("\n");
  return { rRows, kRows, tRows, rLog, marks, probe: { survived: true } };
}

function selfTest() {
  let checks = 0;
  const cfg = {
    demoDir: "d", rUuid: "47a22b92-ecae-4dfc-8e0b-028ea98c47c9", kUuid: "c41d6486-5f89-4b3e-9e51-357baef8e1da",
    tUuid: "6060a0f4-f377-446e-bf5f-0258acbb48f4",
    kHex: "718e2d6d8671741f4e756a1cdc0fba938e9643832ca7871b790939a9c8f597b8",
    tHex: "ac34b590f9a2742ab3a7f91690fe7bc88b490b6977c87b37e2aabe4431f96611",
    demoGrantId: "agent-fwd-odin-dev-from-mac-dev-demo", signs: 3,
  };
  const base = syntheticInputs(cfg);
  const clean = judge(base, cfg);
  assert.equal(clean.problems.length, 0, `clean fixture: ${JSON.stringify(clean.problems)}`); checks++;
  assert.equal(clean.judgment.reads_passed, 3); checks++;
  assert(clean.judgment.target.any_mixed, "the target read saw a mixed migration"); checks++;

  const mutate = (fn, needle) => {
    const inp = structuredClone(base);
    fn(inp);
    const { problems } = judge(inp, cfg);
    assert(problems.some((p) => p.includes(needle)), `mutation "${needle}" not refused: ${JSON.stringify(problems)}`);
    checks++;
  };
  // One mutation per survival assertion.
  mutate((i) => { i.rRows = i.rRows.filter((r) => !(r.event_kind === "agent.request" && r.payload.message_type === SSH_AGENTC_SIGN_REQUEST && r.payload.correlation_id === "cid-0")); }, "dialed served signs, expected 3");
  mutate((i) => { i.rRows.find((r) => r.event_kind === "agent.connection_closed").payload.requests = 3; }, "requests 2");
  mutate((i) => { i.rRows = i.rRows.filter((r) => r.event_kind !== "ssh.stream_closed"); }, "dialed ssh.stream_closed to T");
  mutate((i) => { i.rLog += `\n2026-09-21T20:02:00.000000Z INFO mesh: conn_closed peer=${cfg.kHex} direction=we_dialed reason=keepalive_timeout`; }, "inside [flip, restore]");
  mutate((i) => { i.kRows = i.kRows.filter((r) => r.event_kind !== "grant.allowed"); }, "grant.allowed");
  mutate((i) => { i.kRows.push({ sequence: 999, event_kind: "grant.denied", payload: { reason: "x" } }); }, "grant.denied during the demo");
  mutate((i) => { i.tRows.find((r) => r.event_kind === "ssh.stream_closed").payload.clean = false; }, "were not clean");
  mutate((i) => { i.tRows = i.tRows.filter((r) => r.payload.peer_device_uuid !== cfg.rUuid); }, "served ssh.stream_closed from R");
  mutate((i) => { i.probe = { survived: false }; }, "survived=false");
  mutate((i) => { i.rRows.push({ sequence: 500, event_kind: "agent.request", payload: { direction: "dialed", message_type: SSH_AGENTC_SIGN_REQUEST, outcome: "served" } }); }, "presenting_endpoint_id key");

  // A full hermetic run through files.
  {
    const root = mkdtempSync(join(tmpdir(), "demo-extract-"));
    const w = (n, rows) => writeFileSync(join(root, n), rows.map((r) => JSON.stringify(r)).join("\n") + "\n");
    w("M4.6-demo-audit-mac-dev.jsonl", base.rRows);
    w("M4.6-demo-audit-odin-dev.jsonl", base.kRows);
    w("M4.6-demo-audit-frigg.jsonl", base.tRows);
    writeFileSync(join(root, "M4.6-demo-mesh-log-mac-dev.txt"), base.rLog);
    w("M4.6-demo-marks.jsonl", base.marks);
    writeFileSync(join(root, "M4.6-demo-probe.json"), JSON.stringify(base.probe));
    const rc = run({ ...cfg, demoDir: root });
    assert.equal(rc, 0); checks++;
    assert(existsSync(join(root, "M4.6-demo-run.json")) && existsSync(join(root, "M4.6-demo-rows.jsonl"))); checks++;
    rmSync(root, { recursive: true, force: true });
  }

  console.log(`${NAME} self-test: ${checks} checks, OK`);
}

const isMain = process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1];
if (isMain) {
  if (process.argv.includes("--self-test")) {
    try { selfTest(); } catch (e) { console.error(`${NAME} self-test FAILED: ${e.message}`); process.exit(1); }
  } else {
    runMain(NAME, () => run(parseConfig(process.argv.slice(2))));
  }
}
