// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/4.6 S7a — the M4.6 validator's hermetic self-test: a complete
// synthetic transcript set (the G5 bracket + non-requester refusal, the
// counted budget, the Checkpoint's two tiers, both G6 orderings, the demo
// file set, the frigg-flip, the two ceremonies, the lifted fleet-ops block,
// the partition + content root) assembles and re-derives, then every
// mutation in the table below is refused by the check that owns it. The
// count is asserted as a LITERAL: a mutation that stops being refused, or a
// check that stops being exercised, moves the number.
//
// `validate-m46-evidence.mjs --self-test` runs it as its own process (it
// imports the validator, so a cyclic dynamic import would deadlock);
// `node m46-selftest.mjs` runs it directly.

import assert from "node:assert/strict";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { CRITERIA, DERIVED_KEYS, derive, validate } from "./validate-m46-evidence.mjs";
import { ENDPOINT_HEX, SEAT_UUIDS } from "./m46-common.mjs";

const PREFIX = "M4.6";
const R_UUID = SEAT_UUIDS["mac-dev"];
const K_UUID = SEAT_UUIDS["odin-dev"];
const K_HEX = ENDPOINT_HEX["odin-dev"];
const T_UUID = SEAT_UUIDS.frigg;
const X_UUID = "cf1ebff8-bbb2-4092-9e15-757a3ee240bf";
const COUNTED_ID = "agent-fwd-odin-dev-from-mac-dev-counted";
const CONTROL_ID = "agent-fwd-odin-dev-from-mac-dev-control";
const G5_N = 32;
const BUDGET = 2;
const CONTROL_N = 2;

const iso = (s) => `2026-09-21T19:${s}Z`;

// --- the harvests ------------------------------------------------------------

/// R's harvest (mac-dev): the G5 dialed streams (identities index 0 + sign
/// index 1 per stream, in sequence window 1000..1200) then the budget
/// relayed refusal (window 2000+).
function macDevRows() {
  const rows = [];
  let seq = 1001;
  for (let i = 0; i < G5_N; i++) {
    const c = `c-g5-${i}`;
    rows.push({ sequence: seq++, event_kind: "agent.request", payload: { sandbox_id: "", connection_id: `l-${i}`, message_type: 11, outcome: "served", direction: "dialed", peer_device_uuid: K_UUID, correlation_id: c, request_index: 0, duration_us: 900, presenting_endpoint_id: "" } });
    rows.push({ sequence: seq++, event_kind: "agent.request", payload: { sandbox_id: "", connection_id: `l-${i}`, message_type: 13, outcome: "served", sign_kind: "userauth", direction: "dialed", peer_device_uuid: K_UUID, correlation_id: c, request_index: 1, duration_us: 2500, presenting_endpoint_id: "" } });
    rows.push({ sequence: seq++, event_kind: "agent.connection_closed", payload: { sandbox_id: "", connection_id: `l-${i}`, reason: "eof", requests: 2, correlation_id: c, direction: "dialed", peer_device_uuid: K_UUID, presenting_endpoint_id: "" } });
  }
  // The budget leg's relayed refusal (a different window).
  seq = 2001;
  rows.push({ sequence: seq++, event_kind: "agent.request", payload: { sandbox_id: "", connection_id: "b-1", message_type: 13, outcome: "refused", reason: "budget_exhausted", direction: "dialed", peer_device_uuid: K_UUID, correlation_id: "c-budget-21", request_index: 1, duration_us: 300, presenting_endpoint_id: "" } });
  rows.push({ sequence: seq++, event_kind: "agent.connection_closed", payload: { sandbox_id: "", connection_id: "b-1", reason: "eof", requests: 2, correlation_id: "c-budget-21", direction: "dialed", peer_device_uuid: K_UUID, presenting_endpoint_id: "" } });
  return rows;
}

/// K's harvest (odin-dev): the G5 served signs, then the budget counted
/// allows + exhaustion + control served signs.
function odinDevRows() {
  const rows = [];
  let seq = 5001;
  for (let i = 0; i < G5_N; i++) {
    rows.push({ sequence: seq++, event_kind: "agent.request", payload: { sandbox_id: "", connection_id: `s-${i}`, message_type: 13, outcome: "served", sign_kind: "userauth", direction: "served", peer_device_uuid: R_UUID, correlation_id: `c-g5-${i}`, request_index: 1, duration_us: 1500, presenting_endpoint_id: R_UUID.slice(0, 8) } });
  }
  // The budget leg: `budget` counted allows adjacent-before each served sign,
  // then the exhaustion, then control served signs.
  seq = 6001;
  for (let i = 0; i < BUDGET; i++) {
    rows.push({ sequence: seq++, event_kind: "grant.allowed", payload: { grant_id: COUNTED_ID, class: "ssh-signing", enforcement_point: "ssh_signing", counted: true, advisory: false, peer_device_uuid: R_UUID } });
    rows.push({ sequence: seq++, event_kind: "agent.request", payload: { sandbox_id: "", connection_id: "bk", message_type: 13, outcome: "served", direction: "served", peer_device_uuid: R_UUID, correlation_id: `c-budget-${i}`, request_index: 1, duration_us: 1500, grant_id: COUNTED_ID, presenting_endpoint_id: R_UUID.slice(0, 8) } });
  }
  rows.push({ sequence: seq++, event_kind: "grant.denied", payload: { reason: "budget_exhausted", class: "ssh-signing", enforcement_point: "ssh_signing", advisory: false, peer_device_uuid: R_UUID, presenting_endpoint_id: R_UUID.slice(0, 8), suppressed: 0 } });
  for (let i = 0; i < CONTROL_N; i++) {
    rows.push({ sequence: seq++, event_kind: "grant.allowed", payload: { grant_id: CONTROL_ID, class: "ssh-signing", enforcement_point: "ssh_signing", counted: false, advisory: false, peer_device_uuid: R_UUID } });
    rows.push({ sequence: seq++, event_kind: "agent.request", payload: { sandbox_id: "", connection_id: "ck", message_type: 13, outcome: "served", direction: "served", peer_device_uuid: R_UUID, correlation_id: `c-ctrl-${i}`, request_index: 1, duration_us: 1500, grant_id: CONTROL_ID, presenting_endpoint_id: R_UUID.slice(0, 8) } });
  }
  return rows;
}

/// X's harvest: the refused open (P4-55b) + the mesh-close.
function xRows() {
  return [
    { sequence: 7001, event_kind: "agent.request", payload: { sandbox_id: "", connection_id: "x-1", message_type: 13, outcome: "refused", reason: "no_matching_grant", direction: "dialed", peer_device_uuid: K_UUID, correlation_id: "c-x-1", request_index: null, presenting_endpoint_id: "" } },
    { sequence: 7002, event_kind: "agent.connection_closed", payload: { sandbox_id: "", connection_id: "x-1", reason: "mesh_closed", requests: 1, correlation_id: "c-x-1", direction: "dialed", peer_device_uuid: K_UUID, presenting_endpoint_id: K_HEX } },
  ];
}

// --- the witnesses (mesh-log slices, ping) -----------------------------------

function g5Log(rDur = 2500) {
  void rDur;
  const lines = [];
  for (let i = 0; i < G5_N; i++) {
    lines.push(`${iso(`00:${String(i).padStart(2, "0")}.000000`)} DEBUG mesh: agent forwarding stream accepted peer_device_uuid=${K_UUID} path=direct reused=${i === 0 ? "false" : "true"}`);
    lines.push(`${iso(`00:${String(i).padStart(2, "0")}.500000`)} DEBUG mesh: path_report peer=${K_HEX} direction=we_dialed path_kind=direct rtt_ms=1.4 relay_url=-`);
  }
  return lines.join("\n") + "\n";
}
const g5Ping = () => Array.from({ length: 20 }, () => "64 bytes from 192.168.1.9: icmp_seq=1 ttl=64 time=1.5 ms").join("\n") + "\n";
const budgetLog = () => `${iso("10:00.000000")} DEBUG mesh: path_report peer=${K_HEX} direction=we_dialed path_kind=direct rtt_ms=1.4 relay_url=-\n`;

// --- the driver records ------------------------------------------------------

const g5Driver = (rDur) => ({ leg: "g5", dialer_seat: "mac-dev", key_holder_seat: "odin-dev", target_uuid: T_UUID, peer_uuid: K_UUID, peer_hex: K_HEX, n: G5_N, interval_ms: 1500, ping_host: "192.168.1.9", started: iso("00:00.000000"), ended: iso("01:00.000000"), dialer_sequence_window: [1000, 1200], invocations: [], expected: { warm_signs: G5_N, stream_opens: G5_N, cold: 1, fresh: G5_N - 1 } });
const budgetDriver = () => ({ leg: "budget", dialer_seat: "mac-dev", key_holder_seat: "odin-dev", target_uuid: T_UUID, peer_uuid: K_UUID, counted_grant_id: COUNTED_ID, budget: BUDGET, counted_n: BUDGET + 1, control_n: CONTROL_N, started: iso("10:00.000000"), ended: iso("11:00.000000"), dialer_sequence_window: [2000, 2100], counted: Array.from({ length: BUDGET + 1 }, (_, i) => ({ i, exit: i < BUDGET ? 0 : 255, stderr: "" })), control: Array.from({ length: CONTROL_N }, (_, i) => ({ i, exit: 0, stderr: "" })), expected: { counted_served: BUDGET, exhausted_at: BUDGET, control_served: CONTROL_N } });
const checkpointDriver = (tier) => ({ leg: "checkpoint", tier, kind_requested: tier === "avf" ? "separate-kernel" : "container", dialer_seat: tier === "avf" ? "mac-dev" : "odin-dev", forward_seat: tier === "avf" ? K_UUID : R_UUID, frigg_destination: "core@192.168.1.21:22", recipe_id: `rcp-${tier}`, recipe_name: `m46-checkpoint-${tier}`, n_scheduled: 20, steps_exit_zero: 20, sandbox_id: `sb-${tier}`, started: iso("20:00.000000"), ended: iso("21:00.000000"), launch_record: { steps: [] } });
const g6Hold = (leg, reason) => ({ leg, role: "hold", reason, staged: "s", target: "t", gap_s: 10, t_hold_armed: iso("30:00.000000"), entered_stamp: iso("30:01.000000"), t_entered: iso("30:01.000000"), t_install: iso("30:02.000000"), t_release: iso("30:12.000000") });
const g6Dial = (leg, reason) => ({ leg, role: "dial", reason, peer_hex: K_HEX, t_ssh_start: iso("30:00.000000"), t_close_observed: iso("30:03.000000"), t_ssh_exit: iso("30:04.000000"), close_line: `conn_closed peer=${K_HEX} ... reason=peer_closed(code=2, reason="${reason}")`, ssh_exit: 255, ssh_signal: null, ssh_stderr: "sign_and_send_pubkey: signing failed", close_observed: true, exit_255: true, stderr_is_agent_refusal: true });
const g6TwinOmission = () => ({ leg: "omission", role: "twin", kind: "ssh", exit: 255, stderr: "Permission denied", exit_255: true });
const g6TwinDetach = () => ({ leg: "detach", role: "twin", kind: "ssh-add", exit: 1, stderr: "agent refused operation", exit_1: true });

// --- the demo, frigg-flip, ceremonies, fleet-ops, sidecars -------------------

const demoFiles = () => ({
  "M4.6-demo.cast": "[0.0, \"o\", \"$ ssh frigg.mesh\\r\\n\"]\n",
  "M4.6-demo-typescript.txt": "Script started\n",
  "M4.6-demo-probe.json": { probe: "rtt", survived: true, max_inter_echo_gap_ms: 900 },
  "M4.6-demo-samples.jsonl": [{ i: 0, rtt_ms: 30 }],
  "M4.6-demo-phases.jsonl": [{ mark: "flip" }],
  "M4.6-demo-marks.jsonl": [{ mark: "sign2" }],
  "M4.6-demo-context.json": { carrier: "synthetic", door: "/door.sock" },
  "M4.6-demo-audit-mac-dev.jsonl": [{ sequence: 1, event_kind: "agent.request", payload: { presenting_endpoint_id: "", message_type: 13 } }],
  "M4.6-demo-audit-odin-dev.jsonl": [{ sequence: 1, event_kind: "agent.request", payload: { presenting_endpoint_id: R_UUID.slice(0, 8), message_type: 13 } }],
  "M4.6-demo-audit-frigg.jsonl": [{ sequence: 1, event_kind: "ssh.stream_closed", payload: { direction: "served" } }],
  "M4.6-demo-mesh-log-mac-dev.txt": "path_report ...\n",
  "M4.6-demo-rows.jsonl": [{ seat: "R", rows: 6 }],
});

const fleetOpsSidecar = () => ({ leg: "M4-ops", leg_block: { evidence_prefix: "M4-ops", epoch_after: 23, seq_after: 5, members: 9, records_verified: 10 } });

// The seat/leg sidecars — the partition owners.
function sidecars() {
  const sc = (leg, files) => ({ leg, host: leg, os: "synthetic", kernel: "synthetic", ssh: "OpenSSH_10.3", proxd_current: "0123456", head: "0123456789abcdef0123456789abcdef01234567", tree_clean: true, dirty: [], started: iso("00:00.000000"), ended: iso("59:00.000000"), sequence_range: [1, 2], evidence_files: files });
  return {
    "M4.6-mac-dev-run.json": sc("mac-dev", ["M4.6-mac-dev-audit.jsonl", "M4.6-g5-driver.json", "M4.6-budget-driver.json", "M4.6-checkpoint-avf-driver.json", "M4.6-g6-omission-dial.json", "M4.6-g6-omission-twin.json"]),
    "M4.6-odin-dev-run.json": sc("odin-dev", ["M4.6-odin-dev-audit.jsonl", "M4.6-checkpoint-container-driver.json", "M4.6-g6-omission-hold.json", "M4.6-g6-detach-hold.json"]),
    "M4.6-x-run.json": sc("x", ["M4.6-x-audit.jsonl", "M4.6-g6-detach-dial.json", "M4.6-g6-detach-twin.json"]),
    "M4.6-frigg-run.json": sc("frigg", ["M4.6-frigg-flip-revert.txt", "M4.6-frigg-flip-rearm.txt", "M4.6-frigg-flip-scan.txt"]),
    "M4.6-demo-run.json": sc("demo", ["M4.6-demo-context.json", "M4.6-demo-audit-mac-dev.jsonl", "M4.6-demo-audit-odin-dev.jsonl", "M4.6-demo-audit-frigg.jsonl", "M4.6-demo-rows.jsonl"]),
    "M4.6-ceremonies-a-run.json": { leg: "ceremony-a", started: iso("40:00.000000"), evidence_files: ["M4.6-ceremony-a-snapshot.json"] },
    "M4.6-ceremonies-b-run.json": { leg: "ceremony-b", started: iso("50:00.000000"), evidence_files: ["M4.6-ceremony-b-snapshot.json"] },
  };
}

/// The whole synthetic transcript set (`{name: content}`; arrays → JSONL,
/// objects → JSON). `over` mutates the plain object before serialization.
export function syntheticTranscripts({ retainedG5 = false } = {}) {
  const rDur = retainedG5 ? 8000 : 2500;
  const T = {};
  T[`${PREFIX}-mac-dev-audit.jsonl`] = retainedG5
    ? macDevRows().map((r) => (r.event_kind === "agent.request" && r.payload.message_type === 13 && r.payload.outcome === "served" && r.payload.direction === "dialed" && r.payload.correlation_id.startsWith("c-g5") ? { ...r, payload: { ...r.payload, duration_us: rDur } } : r))
    : macDevRows();
  T[`${PREFIX}-odin-dev-audit.jsonl`] = odinDevRows();
  T[`${PREFIX}-x-audit.jsonl`] = xRows();
  T[`${PREFIX}-g5-driver.json`] = g5Driver(rDur);
  T[`${PREFIX}-g5-mesh-log-mac-dev.txt`] = g5Log(rDur);
  T[`${PREFIX}-g5-ping.txt`] = g5Ping();
  T[`${PREFIX}-budget-driver.json`] = budgetDriver();
  T[`${PREFIX}-budget-mesh-log-mac-dev.txt`] = budgetLog();
  T[`${PREFIX}-checkpoint-avf-driver.json`] = checkpointDriver("avf");
  T[`${PREFIX}-checkpoint-container-driver.json`] = checkpointDriver("container");
  T[`${PREFIX}-g6-omission-hold.json`] = g6Hold("omission", "grant-revoked");
  T[`${PREFIX}-g6-omission-dial.json`] = g6Dial("omission", "grant-revoked");
  T[`${PREFIX}-g6-omission-twin.json`] = g6TwinOmission();
  T[`${PREFIX}-g6-detach-hold.json`] = g6Hold("detach", "revoked");
  T[`${PREFIX}-g6-detach-dial.json`] = g6Dial("detach", "revoked");
  T[`${PREFIX}-g6-detach-twin.json`] = g6TwinDetach();
  Object.assign(T, demoFiles());
  T[`${PREFIX}-frigg-flip-revert.txt`] = "revert\n";
  T[`${PREFIX}-frigg-flip-rearm.txt`] = "rearm\n";
  T[`${PREFIX}-frigg-flip-scan.txt`] = "scan exit 0\n";
  T[`${PREFIX}-ceremony-a-snapshot.json`] = { epoch: 24 };
  T[`${PREFIX}-ceremony-b-snapshot.json`] = { epoch: 25 };
  T["M4-ops-sidecar.json"] = fleetOpsSidecar();
  Object.assign(T, sidecars());
  return T;
}

function writeTranscripts(dir, T) {
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  for (const [name, content] of Object.entries(T)) {
    const body = typeof content === "string" ? content : name.endsWith(".jsonl") ? content.map((r) => JSON.stringify(r)).join("\n") + "\n" : JSON.stringify(content, null, 2) + "\n";
    writeFileSync(join(dir, name), body);
  }
}

// --- the mutation table ------------------------------------------------------

const rowsOf = (T, host) => T[`${PREFIX}-${host}-audit.jsonl`];
const findSign = (T, host, pred) => rowsOf(T, host).find((r) => r.event_kind === "agent.request" && r.payload.message_type === 13 && pred(r));

/** Each edit to the transcript set must be refused by the check that owns it. */
export const MUTATIONS = [
  // G5.
  ["g5 driver missing", (T) => { delete T[`${PREFIX}-g5-driver.json`]; }, "g5 driver"],
  ["g5 a warm sample joins nowhere (unmatched twin)", (T) => { rowsOf(T, "odin-dev").splice(0, 1); }, "unmatched twin"],
  ["g5 a stream-open line dropped", (T) => { T[`${PREFIX}-g5-mesh-log-mac-dev.txt`] = T[`${PREFIX}-g5-mesh-log-mac-dev.txt`].split("\n").filter((l) => !l.includes("stream accepted") || !l.includes(":01.000000")).join("\n"); }, "the open/stream join is off"],
  ["g5 a relay path_report in the bracket", (T) => { T[`${PREFIX}-g5-mesh-log-mac-dev.txt`] += `${iso("00:59.000000")} DEBUG mesh: path_report peer=${K_HEX} direction=we_dialed path_kind=relay rtt_ms=20.0 relay_url=https://fsn1\n`; }, "non-direct path_report"],
  ["g5 the ping disagrees with the telemetry", (T) => { T[`${PREFIX}-g5-ping.txt`] = "time=99.0 ms\n".repeat(20); }, "disagrees with ping"],
  ["g5 the warm cohort is too small", (T) => { const rows = rowsOf(T, "odin-dev"); T[`${PREFIX}-odin-dev-audit.jsonl`] = rows.filter((r) => !(r.event_kind === "agent.request" && r.payload.correlation_id?.startsWith("c-g5-") && Number(r.payload.correlation_id.split("-")[2]) >= 5)); T[`${PREFIX}-mac-dev-audit.jsonl`] = rowsOf(T, "mac-dev").filter((r) => !(r.payload.correlation_id?.startsWith("c-g5-") && Number(r.payload.correlation_id.split("-")[2]) >= 5)); T[`${PREFIX}-g5-mesh-log-mac-dev.txt`] = g5LogSmall(5); }, "warm sample"],
  ["g5 a pre-4.6 R harvest (no presenting_endpoint_id)", (T) => { const r = findSign(T, "mac-dev", (x) => x.payload.correlation_id === "c-g5-0"); delete r.payload.presenting_endpoint_id; }, "pre-4.6 test-client"],
  ["g5 the ping witness is empty", (T) => { T[`${PREFIX}-g5-ping.txt`] = "no samples here\n"; }, "no time= samples"],
  // P4-55b.
  ["55b X's refused open is gone", (T) => { T[`${PREFIX}-x-audit.jsonl`] = rowsOf(T, "x").filter((r) => r.event_kind !== "agent.request"); }, "no X agent.request{refused"],
  ["55b X's mesh-close is gone", (T) => { T[`${PREFIX}-x-audit.jsonl`] = rowsOf(T, "x").filter((r) => r.event_kind !== "agent.connection_closed"); }, "no X agent.connection_closed"],
  // Budget.
  ["budget a counted allow is missing", (T) => { const rows = rowsOf(T, "odin-dev"); const i = rows.findIndex((r) => r.event_kind === "grant.allowed" && r.payload.counted === true); rows.splice(i, 1); }, "counted grant.allowed on K, expected"],
  ["budget no exhaustion", (T) => { T[`${PREFIX}-odin-dev-audit.jsonl`] = rowsOf(T, "odin-dev").filter((r) => r.payload?.reason !== "budget_exhausted"); }, "no K grant.denied{budget_exhausted}"],
  ["budget no relayed reason on R", (T) => { T[`${PREFIX}-mac-dev-audit.jsonl`] = rowsOf(T, "mac-dev").filter((r) => r.payload?.reason !== "budget_exhausted"); }, "the relayed reason"],
  ["budget the connection dropped mid-leg", (T) => { T[`${PREFIX}-budget-mesh-log-mac-dev.txt`] += `${iso("10:30.000000")} INFO mesh: conn_closed peer=${K_HEX} direction=we_dialed reason=keepalive_timeout\n`; }, "did not stay up"],
  ["budget a control ssh failed", (T) => { T[`${PREFIX}-budget-driver.json`].control[0].exit = 255; }, "did not survive exhaustion"],
  // Checkpoint.
  ["checkpoint under the scheduled N", (T) => { T[`${PREFIX}-checkpoint-avf-driver.json`].steps_exit_zero = 5; T[`${PREFIX}-checkpoint-container-driver.json`].steps_exit_zero = 5; }, "fewer than the scheduled"],
  ["checkpoint a tier driver missing", (T) => { delete T[`${PREFIX}-checkpoint-container-driver.json`]; }, "checkpoint container driver"],
  // G6.
  ["g6 omission wrong close reason", (T) => { T[`${PREFIX}-g6-omission-dial.json`].reason = "revoked"; }, "dial reason"],
  ["g6 omission close not observed", (T) => { T[`${PREFIX}-g6-omission-dial.json`].close_observed = false; }, "attributed close was not observed"],
  ["g6 omission ssh not 255", (T) => { T[`${PREFIX}-g6-omission-dial.json`].exit_255 = false; }, "did not exit 255"],
  ["g6 omission a banner stderr", (T) => { T[`${PREFIX}-g6-omission-dial.json`].stderr_is_agent_refusal = false; }, "not an agent refusal"],
  ["g6 omission install before entered", (T) => { T[`${PREFIX}-g6-omission-hold.json`].t_install = iso("30:00.000000"); }, "hold stamp order"],
  ["g6 omission twin not refused", (T) => { T[`${PREFIX}-g6-omission-twin.json`].exit_255 = false; }, "twin was not refused"],
  ["g6 detach wrong close reason", (T) => { T[`${PREFIX}-g6-detach-dial.json`].reason = "grant-revoked"; }, "dial reason"],
  ["g6 detach twin not refused", (T) => { T[`${PREFIX}-g6-detach-twin.json`].exit_1 = false; }, "twin was not refused"],
  // Demo.
  ["demo a file is missing", (T) => { delete T[`${PREFIX}-demo-context.json`]; }, "demo: missing file"],
  // frigg-flip + ceremonies.
  ["frigg-flip a phase is missing", (T) => { delete T[`${PREFIX}-frigg-flip-scan.txt`]; }, "scan transcript is missing"],
  ["fleet-ops sidecar missing", (T) => { delete T["M4-ops-sidecar.json"]; }, "fleet-ops sidecar"],
  // Partition / content root.
  ["a payload claimed by no sidecar", (T) => { T[`${PREFIX}-orphan.json`] = { x: 1 }; }, "claimed by no sidecar"],
  ["a sidecar claims a missing payload", (T) => { T[`${PREFIX}-mac-dev-run.json`].evidence_files.push("M4.6-ghost.json"); }, "outside the payload set"],
];

/// The small-cohort log for the "warm sample too small" mutation.
function g5LogSmall(n) {
  const lines = [];
  for (let i = 0; i < n; i++) {
    lines.push(`${iso(`00:${String(i).padStart(2, "0")}.000000`)} DEBUG mesh: agent forwarding stream accepted peer_device_uuid=${K_UUID} path=direct reused=${i === 0 ? "false" : "true"}`);
    lines.push(`${iso(`00:${String(i).padStart(2, "0")}.500000`)} DEBUG mesh: path_report peer=${K_HEX} direction=we_dialed path_kind=direct rtt_ms=1.4 relay_url=-`);
  }
  return lines.join("\n") + "\n";
}

/** Edits to the assembled record; each must be refused by `validate`. */
export const RECORD_MUTATIONS = [
  ["hypothesis wrong", (r) => { r.hypothesis = "M4.5"; }, 'not "M4.6"'],
  ["a derived key edited", (r) => { r.derivation.content_root = "0".repeat(64); }, "derivation.content_root disagrees"],
  ["the legs block edited", (r) => { r.derivation.legs.budget.counted_served = 99; }, "derivation.legs disagrees"],
  ["a criterion id dropped", (r) => { r.criteria = r.criteria.filter((c) => c.id !== "P4-57a"); }, "criteria ids"],
  ["the criteria reordered", (r) => { r.criteria.reverse(); }, "criteria ids"],
  ["the verdict reworded", (r) => { r.verdict = "FAIL"; }, "verdict"],
];

export const EXPECTED_MUTATIONS = MUTATIONS.length + RECORD_MUTATIONS.length + 1; // +1: the two-line record.

// --- the runner --------------------------------------------------------------

export function selfTest() {
  const root = mkdtempSync(join(tmpdir(), "m46-"));
  const dir = join(root, "t");
  const recordPath = join(root, "M4.6.jsonl");
  const opts = { record: recordPath, transcripts: dir };
  try {
    // The clean fixture re-derives with no problems, verdict PASS.
    writeTranscripts(dir, syntheticTranscripts());
    const clean = derive(dir);
    if (clean.problems.length) throw new Error(`the clean fixture does not derive: ${JSON.stringify(clean.problems)}`);
    if (clean.verdict !== "PASS") throw new Error(`the clean verdict is ${clean.verdict}, not PASS`);
    if (clean.derivation.legs.g5.verdict !== "RATIFIED") throw new Error(`the clean G5 is ${clean.derivation.legs.g5.verdict}, not RATIFIED`);
    if (clean.derivation.legs.g5.cold !== 1 || clean.derivation.legs.g5.fresh !== G5_N - 1) throw new Error(`G5 cold/fresh = ${clean.derivation.legs.g5.cold}/${clean.derivation.legs.g5.fresh}`);
    if (clean.derivation.legs.checkpoint.total_forwarded_signs !== 40) throw new Error(`checkpoint total ${clean.derivation.legs.checkpoint.total_forwarded_signs}`);

    // A RETAINED-G5 fixture → verdict FINDINGS, no problem, the bracket kept.
    writeTranscripts(dir, syntheticTranscripts({ retainedG5: true }));
    const retained = derive(dir);
    if (retained.problems.length) throw new Error(`the retained-G5 fixture does not derive: ${JSON.stringify(retained.problems)}`);
    if (retained.verdict !== "FINDINGS") throw new Error(`a RETAINED G5 must be FINDINGS, got ${retained.verdict}`);
    if (retained.derivation.legs.g5.verdict !== "RETAINED") throw new Error("the retained G5 is not RETAINED");

    // Build a committed record from the clean derivation and validate it.
    writeTranscripts(dir, syntheticTranscripts());
    const { derivation, verdict } = derive(dir);
    const record = { hypothesis: "M4.6", run_id: "M4.6-selftest", ci_run: "0", host: "synthetic", pin: "synthetic", criteria_source: { file: "x", rev: "0".repeat(40), note: "" }, derivation, criteria: CRITERIA.map((id) => ({ id, expected: id, close_text_line: 1, pass: true, status: "evaluated" })), criteria_count: CRITERIA.length, verdict, notes: "" };
    writeFileSync(recordPath, `${JSON.stringify(record)}\n`);
    const p0 = validate(opts);
    if (p0.length) throw new Error(`the clean record failed to validate: ${JSON.stringify(p0)}`);

    let mutations = 0;
    for (const [label, edit, needle] of MUTATIONS) {
      const T = syntheticTranscripts();
      edit(T);
      writeTranscripts(dir, T);
      const { problems } = derive(dir);
      if (!problems.some((m) => m.includes(needle))) throw new Error(`${label} was not refused by ${JSON.stringify(needle)} (problems: ${JSON.stringify(problems)})`);
      mutations++;
    }

    // The record-comparison mutations.
    writeTranscripts(dir, syntheticTranscripts());
    for (const [label, edit, needle] of RECORD_MUTATIONS) {
      const r = structuredClone(record);
      edit(r);
      writeFileSync(recordPath, `${JSON.stringify(r)}\n`);
      const problems = validate(opts);
      if (!problems.some((m) => m.includes(needle))) throw new Error(`${label} was not refused by ${JSON.stringify(needle)} (problems: ${JSON.stringify(problems)})`);
      mutations++;
    }
    writeFileSync(recordPath, `${JSON.stringify(record)}\n${JSON.stringify(record)}\n`);
    if (!validate(opts).some((m) => m.includes("exactly one JSON line"))) throw new Error("a two-line record was not refused");
    mutations++;

    if (mutations !== EXPECTED_MUTATIONS) throw new Error(`${mutations} mutations, expected ${EXPECTED_MUTATIONS}`);
    console.log(`m46 self-test: the clean synthetic transcript set assembles, validates (PASS; FINDINGS on a RETAINED G5), and ${mutations} mutations are refused`);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

const isMain = process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) selfTest();
