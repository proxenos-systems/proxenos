// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/4.6 S7a — the M4.6 validator's hermetic self-test: a complete
// synthetic transcript set in the REAL shapes the fleet writes (a forwarded
// stream is session-bind → identities → sign, closing `requests: 3`; one
// harvest per seat per window with its sidecar; K's held-sign stream closing
// with one received request that has no row), built from the committed
// fleet-ops `M4-ops-*` facts, assembles and re-derives PASS; a RETAINED G5
// and a failing demo read each derive FINDINGS; then every mutation in the
// table below is refused by the assertion that owns it. Each mutation is
// aimed at ONE assertion and names the words that assertion prints. The
// count is a LITERAL (`EXPECTED_MUTATIONS`): a mutation that stops being
// refused, or a row dropped from the table, moves the number and reds this.
//
// `validate-m46-evidence.mjs --self-test` runs it as its own process (it
// imports the validator, so a cyclic dynamic import would deadlock);
// `node m46-selftest.mjs` runs it directly.

import assert from "node:assert/strict";
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { CRITERIA, derive, validate } from "./validate-m46-evidence.mjs";
import { DEMO_PAYLOADS, judgeDemo, syntheticDemo } from "./demo-extract.mjs";
import { DETACH_GRANT_ID, ENDPOINT_HEX, FORWARDING_RECORDS, SEAT_UUIDS, isMain, isoUs, loadFleetFacts } from "./m46-common.mjs";

const REAL_TRANSCRIPTS = fileURLToPath(new URL("../../docs/prds/gortyn/results/transcripts", import.meta.url));
const FACTS = loadFleetFacts(REAL_TRANSCRIPTS);
const R = SEAT_UUIDS["mac-dev"];
const K = SEAT_UUIDS["odin-dev"];
const T = SEAT_UUIDS.frigg;
const X = "cf1ebff8-bbb2-4092-9e15-757a3ee240bf";   // a member at epoch 23 that no record names
const R_HEX = ENDPOINT_HEX["mac-dev"];
const K_HEX = ENDPOINT_HEX["odin-dev"];
const X_HEX = FACTS.members.get(X);
const COUNTED = FORWARDING_RECORDS.counted.grant_id;
const CONTROL = FORWARDING_RECORDS.control.grant_id;
const DEMO = FORWARDING_RECORDS.demo.grant_id;
const SECOND = FORWARDING_RECORDS.second_tier.grant_id;
const DEMO_FP = FACTS.keys.demo.fingerprint;
const DETACH_FP = "SHA256:detachKEYdetachKEYdetachKEYdetachKEYdetach1";
/// Ceremony B's issued_at (unix seconds).
const B_ISSUED = 1790700000;
const HEAD = "0123456789abcdef0123456789abcdef01234567";
const TOOLS = "a".repeat(40);
const SB_AVF = "5d1f3c2a-0b4e-4f6a-9c1d-2e3f4a5b6c7d";
const SB_CTR = "9e8d7c6b-5a49-4382-b170-6f5e4d3c2b1a";

// --- time ---------------------------------------------------------------------

const W1 = Date.UTC(2026, 8, 21, 19, 0, 0) * 1000;   // µs
const W2 = Date.UTC(2026, 8, 23, 10, 0, 0) * 1000;
const at = (base, sec) => base + Math.round(sec * 1e6);
const iso = (us) => `${new Date(Math.floor(us / 1000)).toISOString().slice(0, 19)}.${String(us % 1e6).padStart(6, "0")}Z`;
const logTs = (us) => iso(us);

// --- row builders (numbered later, per harvest) --------------------------------

const agentReq = (t, p) => ({ timestamp: iso(t), event_kind: "agent.request", payload: {
  sandbox_id: "", connection_id: "", message_type: 0, outcome: "served", reason: "", peer_device_uuid: "", direction: "",
  correlation_id: "", peer_attested_sandbox_id: "", request_index: null, grant_id: "", duration_us: 0,
  identities_withheld: null, presenting_endpoint_id: "", ...p } });
const agentClose = (t, p) => ({ timestamp: iso(t), event_kind: "agent.connection_closed", payload: {
  sandbox_id: "", connection_id: "", reason: "eof", requests: 0, duration_us: 0, peer_device_uuid: "", direction: "",
  correlation_id: "", presenting_endpoint_id: "", ...p } });
const allowed = (t, grant, counted, peer) => ({ timestamp: iso(t), event_kind: "grant.allowed", payload: { grant_id: grant, class: "ssh-signing", enforcement_point: "ssh_signing", counted, advisory: false, peer_device_uuid: peer } });
const denied = (t, reason, peer, presenting) => ({ timestamp: iso(t), event_kind: "grant.denied", payload: { reason, class: "ssh-signing", enforcement_point: "ssh_signing", advisory: false, peer_device_uuid: peer, presenting_endpoint_id: presenting, suppressed: 0 } });
const filler = (t) => ({ timestamp: iso(t), event_kind: "grant.set_aging", payload: { seq: 5 } });
const boot = (t) => ({ timestamp: iso(t), event_kind: "grant.posture_resolved", payload: { posture: "off" } });

/// A dialed stream: bind → identities → sign (+ close). `sign` overrides the
/// sign row's fields; `close` the close row's.
function dialed(rows, t0, { corr, peer, sandbox = "", sign = {}, close = {}, signDur = 2500, types = [27, 11, 13] }) {
  const base = { direction: "dialed", peer_device_uuid: peer, correlation_id: corr, sandbox_id: sandbox };
  types.forEach((mt, ix) => {
    const extra = mt === 13 ? { duration_us: signDur, sign_kind: "userauth", ...sign } : { duration_us: mt === 27 ? 800 : 900 };
    rows.push(agentReq(t0 + ix * 10_000, { ...base, message_type: mt, request_index: ix, ...extra }));
  });
  rows.push(agentClose(t0 + 40_000, { direction: "dialed", peer_device_uuid: peer, correlation_id: corr, sandbox_id: sandbox, reason: "eof", requests: types.length, ...close }));
}

/// The served twin on the key-holding seat: bind → identities → verdict →
/// sign (+ close). `verdict` is a row builder `(t) => row` or null.
function served(rows, t0, { corr, peer, peerHex, attested = "", grant, verdict, sign = {}, close = {}, signDur = 1500, types = [27, 11, 13], identities = {} }) {
  const base = { direction: "served", peer_device_uuid: peer, correlation_id: corr, peer_attested_sandbox_id: attested };
  types.forEach((mt, ix) => {
    if (mt === 13 && verdict) rows.push(verdict(t0 + ix * 10_000 - 1000));
    const extra = mt === 13 ? { duration_us: signDur, grant_id: grant, sign_kind: "userauth", ...sign } : mt === 11 ? { duration_us: 700, identities_answered: 3, identities_withheld: 0, ...identities } : { duration_us: 600 };
    rows.push(agentReq(t0 + 2000 + ix * 10_000, { ...base, message_type: mt, request_index: ix, presenting_endpoint_id: peerHex, ...extra }));
  });
  rows.push(agentClose(t0 + 42_000, { direction: "served", peer_device_uuid: "", correlation_id: corr, reason: "eof", requests: types.length, presenting_endpoint_id: peerHex, ...close }));
}

const openLine = (t, reused) => `${logTs(t)} DEBUG mesh: agent forwarding stream accepted peer_device_uuid=${K} path="direct" reused=${reused}`;
const pathLine = (t, kind = "direct", rtt = "1.4") => `${logTs(t)} DEBUG mesh: path_report peer=${K_HEX} direction=we_dialed path_kind=${kind} rtt_ms=${rtt} relay_url=-`;
/// K's view of the same presence connection (G5's path term since S7b).
const kPathLine = (t, kind = "direct", rtt = "1.4") => `${logTs(t)} DEBUG mesh: path_report peer=${R_HEX} direction=they_dialed path_kind=${kind} rtt_ms=${rtt} relay_url=-`;
const closeLine = (t, reason, direction = "we_dialed") => `${logTs(t)}  INFO mesh: conn_closed peer=${K_HEX} direction=${direction} reason=peer_closed(code=2, reason="${reason}")`;

// --- the synthetic transcript set ---------------------------------------------

/// `opts` reshape a leg where a mutation needs a structural change (a row
/// added, moved or re-typed) rather than a field edit.
export function build(opts = {}) {
  const g5N = opts.g5N ?? 32;
  const rDur = opts.retainedG5 ? 8000 : 2500;
  const H = { "mac-dev-w1": [], "odin-dev-w1": [], "x-w1": [], "frigg-w1": [], "mac-dev-w2": [], "odin-dev-w2": [], "x-w2": [] };
  const F = {};
  const r1 = H["mac-dev-w1"]; const k1 = H["odin-dev-w1"]; const x1 = H["x-w1"];
  r1.push(boot(at(W1, -600))); k1.push(boot(at(W1, -600)));
  H["frigg-w1"].push(boot(at(W1, -600)), filler(at(W1, -599)));

  // G5 — R's host door → K, the control key, n streams 1.5 s apart. K's
  // journal carries the path term; R's own reports are an observation (and
  // `rJump` jumps one of them, which must not gate).
  const g5Log = [];
  const g5KLog = [];
  for (let s = -20; s <= 2 + 1.5 * g5N + 10; s += 5) {
    g5Log.push(pathLine(at(W1, s), "direct", opts.rJump && s === 30 ? "848.8" : "1.4"));
    g5KLog.push(kPathLine(at(W1, s + 0.5)));
  }
  const invocations = [];
  for (let i = 0; i < g5N; i++) {
    const t0 = at(W1, 2 + 1.5 * i);
    const types = opts.g5SignFirst && i === 3 ? [13, 27, 11] : [27, 11, 13];
    dialed(r1, t0, { corr: `c-g5-${i}`, peer: K, signDur: rDur, types });
    served(k1, t0, { corr: `c-g5-${i}`, peer: R, peerHex: R_HEX, grant: CONTROL, verdict: (t) => allowed(t, CONTROL, false, R), types });
    if (i % 8 === 4) k1.push(filler(t0 + 50_000));
    if (i === 10 && !opts.xDenialAfterG5) k1.push(denied(t0 + 60_000, "no_matching_grant", X, X_HEX));
    g5Log.push(openLine(t0 - 1000, i !== 0));
    if (i === 0) g5Log.push(`${logTs(t0 - 900)}  INFO mesh: conn_registered peer=${K_HEX} direction=we_dialed`);
    invocations.push({ i, t_start: iso(t0 - 5000), t_end: iso(t0 + 60_000), exit: 0, stderr: "" });
  }
  if (opts.xDenialAfterG5) k1.push(denied(at(W1, 150), "no_matching_grant", X, X_HEX));
  g5Log.sort((a, b) => a.localeCompare(b));
  F["M4.6-g5-mesh-log-mac-dev.txt"] = `${g5Log.join("\n")}\n`;
  F["M4.6-g5-mesh-log-odin-dev.txt"] = `${g5KLog.join("\n")}\n`;
  F["M4.6-g5-ping.txt"] = Array.from({ length: 40 }, (_, i) => `64 bytes from 192.168.1.9: icmp_seq=${i} ttl=64 time=1.5 ms`).join("\n") + "\n";
  F["M4.6-g5-driver.json"] = { leg: "g5", dialer_seat: "mac-dev", key_holder_seat: "odin-dev", target_uuid: T, peer_uuid: K, peer_hex: K_HEX, n: g5N, interval_ms: 1500, ping_host: "192.168.1.9", started: iso(at(W1, 0)), ended: iso(at(W1, 2 + 1.5 * g5N + 1)), invocations };

  // P4-55b — X's refused open, on X's clock, inside the G5 run.
  x1.push(boot(at(W1, -600)));
  x1.push(agentReq(at(W1, 20.1), { direction: "dialed", peer_device_uuid: K, correlation_id: "c-x", message_type: 11, outcome: "refused", reason: "no_matching_grant", request_index: null }));
  x1.push(agentClose(at(W1, 20.12), { direction: "dialed", peer_device_uuid: K, correlation_id: "c-x", reason: "mesh_closed", requests: 1 }));
  F["M4.6-g5-nonrequester.json"] = { leg: "g5_non_requester", x_uuid: X, auth_sock: "/run/user/1000/m46-x/proxenos-agent.sock", t_start: iso(at(W1, 20)), t_end: iso(at(W1, 20.5)), exit: 1, stdout: "", stderr: "error fetching identities: agent refused operation" };
  if (opts.kAgentRowForX) k1.push(agentReq(at(W1, 160), { direction: "served", peer_device_uuid: X, correlation_id: "c-x-leak", message_type: 11, request_index: 0, presenting_endpoint_id: X_HEX }));

  // The budget — 21 counted (20 served, the 21st exhausted) then 25 control.
  const budgetLog = [];
  const counted = [];
  const control = [];
  for (let s = 190; s <= 270; s += 5) budgetLog.push(pathLine(at(W1, s)));
  if (opts.extraCountedAllow) k1.push(allowed(at(W1, 195), COUNTED, true, R));
  for (let i = 0; i < 46; i++) {
    const isCounted = i < 21;
    const tStart = at(W1, 201 + i * 1.2);
    const t0 = tStart + 100_000;
    const corr = `c-b-${i}`;
    const exhaust = i === 20;
    dialed(r1, t0, { corr, peer: K, sign: exhaust ? { outcome: "refused", reason: "budget_exhausted" } : {} });
    served(k1, t0, {
      corr, peer: R, peerHex: R_HEX, grant: isCounted && !exhaust ? COUNTED : exhaust ? "" : CONTROL,
      verdict: exhaust ? (t) => denied(t, "budget_exhausted", R, R_HEX) : (t) => allowed(t, isCounted ? COUNTED : CONTROL, isCounted, R),
      sign: exhaust ? { outcome: "refused", reason: "budget_exhausted" } : {},
    });
    if (i % 10 === 5) k1.push(filler(t0 + 50_000));
    budgetLog.push(openLine(t0 - 1000, true));
    const inv = { i: isCounted ? i : i - 21, t_start: iso(tStart), t_end: iso(tStart + 800_000), exit: exhaust ? 255 : 0, stderr: exhaust ? "sign_and_send_pubkey: signing failed for ED25519 \"c.pub\" from agent: agent refused operation" : "" };
    (isCounted ? counted : control).push(inv);
  }
  if (opts.extraBudgetStream) dialed(r1, at(W1, 201 + 30 * 1.2 + 0.95), { corr: "c-b-extra", peer: K });
  budgetLog.sort((a, b) => a.localeCompare(b));
  F["M4.6-budget-mesh-log-mac-dev.txt"] = `${budgetLog.join("\n")}\n`;
  F["M4.6-budget-driver.json"] = { leg: "budget", dialer_seat: "mac-dev", key_holder_seat: "odin-dev", target_uuid: T, peer_uuid: K, counted_grant_id: COUNTED, counted_since: 24104, virgin_read: { rows: 40, counted_allows: 0 }, budget: 20, counted_n: 21, control_n: 25, started: iso(at(W1, 200)), ended: iso(at(W1, 201 + 46 * 1.2 + 1)), counted, control, aborted: null };

  // The Checkpoint — AVF (mac-dev → K, control) and container (odin-dev → mac-dev, second tier).
  const cpN = opts.checkpointN ?? 20;
  const cpScheduledN = opts.checkpointScheduledN ?? cpN;
  r1.push({ timestamp: iso(at(W1, 399.5)), event_kind: "sandbox.created", payload: { sandbox_id: SB_AVF, kind: "native_macos_vm" } });
  for (let i = 0; i < cpN; i++) {
    const t0 = at(W1, 400 + i * 2);
    dialed(r1, t0, { corr: `c-avf-${i}`, peer: K, sandbox: SB_AVF });
    served(k1, t0, { corr: `c-avf-${i}`, peer: R, peerHex: R_HEX, attested: SB_AVF, grant: CONTROL, verdict: (t) => allowed(t, CONTROL, false, R) });
  }
  k1.push({ timestamp: iso(at(W1, 499.5)), event_kind: "sandbox.created", payload: { sandbox_id: SB_CTR, kind: "native_linux" } });
  for (let i = 0; i < cpN; i++) {
    const t0 = at(W1, 500 + i * 2);
    dialed(k1, t0, { corr: `c-ctr-${i}`, peer: R, sandbox: SB_CTR });
    served(r1, t0, { corr: `c-ctr-${i}`, peer: K, peerHex: K_HEX, attested: SB_CTR, grant: SECOND, verdict: (t) => allowed(t, SECOND, true, K) });
  }
  const cpDriver = (tier, sb, dialer, holder, kind) => ({ leg: "checkpoint", tier, kind_requested: kind, dialer_seat: dialer, key_holder_seat: holder, forward_seat: SEAT_UUIDS[holder], frigg_destination: "core@192.168.1.21:22", recipe_id: "3b0b8f1e-6d1a-4c3e-9a57-0d7e2f6b9c11", recipe_name: `m46-checkpoint-${tier}`, n_scheduled: cpScheduledN, steps_exit_zero: cpN, sandbox_id: sb, launch_exit: cpN < cpScheduledN ? 1 : 0, started: iso(at(W1, tier === "avf" ? 399 : 499)), ended: iso(at(W1, tier === "avf" ? 450 : 550)), launch_record: { launch: { sandbox_id: sb, kind: tier === "avf" ? "native_macos_vm" : "native_linux" }, steps: Array.from({ length: cpScheduledN }, (_, i) => ({ exit_code: i < cpN ? 0 : 255 })) } });
  F["M4.6-checkpoint-avf-driver.json"] = cpDriver("avf", SB_AVF, "mac-dev", "odin-dev", "native_vm");
  F["M4.6-checkpoint-container-driver.json"] = cpDriver("container", SB_CTR, "odin-dev", "mac-dev", "native");

  // Window 2 — G6 omission: R dials, K holds the demo sign, seq 6 installs.
  const r2 = H["mac-dev-w2"]; const k2 = H["odin-dev-w2"]; const x2 = H["x-w2"];
  r2.push(boot(at(W2, -600))); k2.push(boot(at(W2, -600))); x2.push(boot(at(W2, -600)));
  {
    const corr = "c-om";
    r2.push(agentReq(at(W2, 10.9), { direction: "dialed", peer_device_uuid: K, correlation_id: corr, message_type: 27, request_index: 0 }));
    r2.push(agentReq(at(W2, 10.91), { direction: "dialed", peer_device_uuid: K, correlation_id: corr, message_type: 11, request_index: 1 }));
    k2.push(agentReq(at(W2, 11.0), { direction: "served", peer_device_uuid: R, correlation_id: corr, message_type: 27, request_index: 0, presenting_endpoint_id: R_HEX }));
    k2.push(agentReq(at(W2, 11.01), { direction: "served", peer_device_uuid: R, correlation_id: corr, message_type: 11, request_index: 1, presenting_endpoint_id: R_HEX, identities_answered: 3, identities_withheld: 1 }));
    const install = { timestamp: iso(at(W2, 13.0)), event_kind: "grant.set_installed", payload: { seq: 6, revoked_grant_ids: [DEMO], records_verified: 10, source: "file" } };
    if (opts.g6InstallEarly) k2.push(install);
    k2.push(allowed(at(W2, 11.95), DEMO, true, R));
    if (opts.g6KSignRow) k2.push(agentReq(at(W2, 12.5), { direction: "served", peer_device_uuid: R, correlation_id: corr, message_type: 13, request_index: 2, grant_id: DEMO, presenting_endpoint_id: R_HEX }));
    if (opts.g6Boot) k2.push(boot(at(W2, 12.8)));
    const kClose = agentClose(at(W2, 13.5), { direction: "served", correlation_id: corr, reason: "mesh_closed", requests: 3, presenting_endpoint_id: R_HEX });
    if (opts.g6CloseFirst) k2.push(kClose);
    if (!opts.g6InstallEarly) k2.push(install);
    if (!opts.g6CloseFirst) k2.push(kClose);
    r2.push(agentReq(at(W2, 13.6), { direction: "dialed", peer_device_uuid: K, correlation_id: corr, message_type: 13, request_index: 2, outcome: "refused", reason: "stream_lost", key_fingerprint: DEMO_FP }));
    r2.push(agentClose(at(W2, 13.61), { direction: "dialed", peer_device_uuid: K, correlation_id: corr, reason: "mesh_closed", requests: 3 }));
    if (opts.g6Leak) k2.push(agentReq(at(W2, 20), { direction: "served", peer_device_uuid: R, correlation_id: "c-leak", message_type: 13, request_index: 2, grant_id: DEMO, presenting_endpoint_id: R_HEX }));
    // The twin (after the release): the demo key withheld; then the control sign on a new connection.
    dialed(r2, at(W2, 30.1), { corr: "c-om-twin", peer: K, types: [27, 11] });
    served(k2, at(W2, 30.1), { corr: "c-om-twin", peer: R, peerHex: R_HEX, grant: "", verdict: null, types: [27, 11], identities: { identities_answered: 2, identities_withheld: 2 } });
    dialed(r2, at(W2, 32.1), { corr: "c-om-ctrl", peer: K });
    served(k2, at(W2, 32.1), { corr: "c-om-ctrl", peer: R, peerHex: R_HEX, grant: CONTROL, verdict: (t) => allowed(t, CONTROL, false, R) });
  }
  const omClose = closeLine(at(W2, 13.55), "grant-revoked");
  F["M4.6-g6-omission-mesh-log-mac-dev.txt"] = `${pathLine(at(W2, 10))}\n${omClose}\n${pathLine(at(W2, 15))}\n`;
  F["M4.6-g6-omission-hold.json"] = { leg: "omission", role: "hold", reason: "grant-revoked", key_fp: DEMO_FP, staged: "/var/home/core/.proxenos/mesh/grant-set.new", target: "/var/home/core/.proxenos/mesh/grant-set.bin", gap_s: 10, t_hold_armed: iso(at(W2, 10)), entered_stamp: iso(at(W2, 12)), t_entered: iso(at(W2, 12.05)), askpass_pid: 4242, mechanism: "askpass", holder_args: "/bin/bash /var/home/core/proxenos/tools/gortyn-m46/hold-askpass.sh Allow use of key", prompt: `Allow use of key demo?\nKey fingerprint ${DEMO_FP}.`, prompt_names_key: true, t_install: iso(at(W2, 12.1)), askpass_alive_before_install: true, askpass_alive_after_install: true, t_release: iso(at(W2, 22.2)), reader_present_at_release: true, aborted: null };
  F["M4.6-g6-omission-dial.json"] = { leg: "omission", role: "dial", reason: "grant-revoked", dialer_seat: "mac-dev", peer_hex: K_HEX, t_ssh_start: iso(at(W2, 10.5)), t_close_observed: iso(at(W2, 13.7)), t_ssh_exit: iso(at(W2, 13.8)), close_line: omClose, ssh_exit: 255, ssh_signal: null, ssh_stderr: "sign_and_send_pubkey: signing failed for ED25519 \"demo.pub\" from agent: agent refused operation\ncore@x.mesh: Permission denied (publickey).", aborted: null };
  F["M4.6-g6-omission-twin.json"] = { leg: "omission", role: "twin", dialer_seat: "mac-dev", kind: "ssh", t_start: iso(at(W2, 30)), t_end: iso(at(W2, 31)), exit: 255, stdout: "", stderr: "core@x.mesh: Permission denied (publickey,gssapi-keyex,gssapi-with-mic,password).", control: { t_start: iso(at(W2, 32)), t_end: iso(at(W2, 33)), exit: 0, stdout: "", stderr: "" } };

  // G6 detach: X dials, K holds the detach sign, epoch 25 drops X, then seq 7.
  {
    const corr = "c-de";
    x2.push(agentReq(at(W2, 110.9), { direction: "dialed", peer_device_uuid: K, correlation_id: corr, message_type: 27, request_index: 0 }));
    x2.push(agentReq(at(W2, 110.91), { direction: "dialed", peer_device_uuid: K, correlation_id: corr, message_type: 11, request_index: 1 }));
    k2.push(agentReq(at(W2, 111.0), { direction: "served", peer_device_uuid: X, correlation_id: corr, message_type: 27, request_index: 0, presenting_endpoint_id: X_HEX }));
    k2.push(agentReq(at(W2, 111.01), { direction: "served", peer_device_uuid: X, correlation_id: corr, message_type: 11, request_index: 1, presenting_endpoint_id: X_HEX, identities_withheld: 0 }));
    k2.push(allowed(at(W2, 111.95), DETACH_GRANT_ID, false, X));
    // X takes epoch 25 from agora after it has seen K's close (113.55) but
    // before the dial driver's polled `t_close_observed` (113.7) — accepted;
    // the mutation moves it before the close.
    x2.push({ timestamp: iso(at(W2, opts.xSelfInstall ? 112.5 : 113.65)), event_kind: "mesh.snapshot_installed", payload: { epoch: 25, members: 8, source: "coordinator" } });
    const snap25 = { timestamp: iso(at(W2, 113.0)), event_kind: "mesh.snapshot_installed", payload: { epoch: 25, members: 8, source: "file" } };
    const kClose = agentClose(at(W2, 113.5), { direction: "served", correlation_id: corr, reason: "mesh_closed", requests: 3, presenting_endpoint_id: X_HEX });
    if (opts.g6CloseFirst) k2.push(kClose);
    k2.push(snap25);
    const set7 = { timestamp: iso(at(W2, 114.0)), event_kind: "grant.set_installed", payload: { seq: 7, revoked_grant_ids: [COUNTED, CONTROL, DETACH_GRANT_ID, SECOND], records_verified: 6, source: "file", issued_at_unix: B_ISSUED } };
    if (opts.set7BeforeClose) k2.push(set7);
    if (!opts.g6CloseFirst) k2.push(kClose);
    if (!opts.set7BeforeClose) k2.push(set7);
    // The install tick judges the new set and, with 30-day certs, reports it
    // aging at once — carrying B's re-minted cert deadline.
    k2.push({ timestamp: iso(at(W2, 114.01)), event_kind: "grant.set_aging", payload: { seq: 7, issued_at_unix: B_ISSUED, age_secs: 60, effective_ceiling_secs: 7776000, ceiling_source: "local", cert_not_after_unix: B_ISSUED + 30 * 24 * 3600 } });
    if (opts.kRowForXAfter25) k2.push(denied(at(W2, 125), "peer_not_member", X, X_HEX));
    x2.push(agentReq(at(W2, 113.6), { direction: "dialed", peer_device_uuid: K, correlation_id: corr, message_type: 13, request_index: 2, outcome: "refused", reason: "stream_lost", key_fingerprint: DETACH_FP }));
    x2.push(agentClose(at(W2, 113.61), { direction: "dialed", peer_device_uuid: K, correlation_id: corr, reason: "mesh_closed", requests: 3 }));
    x2.push(agentReq(at(W2, 130.1), { direction: "dialed", peer_device_uuid: K, correlation_id: "c-de-twin", message_type: 11, outcome: "refused", reason: "peer_unreachable", request_index: null }));
    x2.push(agentClose(at(W2, 130.12), { direction: "dialed", peer_device_uuid: K, correlation_id: "c-de-twin", reason: "mesh_closed", requests: 1 }));
  }
  const deClose = closeLine(at(W2, 113.55), "revoked");
  F["M4.6-g6-detach-mesh-log-x.txt"] = `${deClose}\n${closeLine(at(W2, 113.56), "revoked", "they_dialed")}\n`;
  F["M4.6-g6-detach-hold.json"] = { leg: "detach", role: "hold", reason: "revoked", key_fp: DETACH_FP, staged: "/var/home/core/.proxenos/mesh/snapshot.new", target: "/var/home/core/.proxenos/mesh/snapshot.bin", gap_s: 10, t_hold_armed: iso(at(W2, 110)), entered_stamp: iso(at(W2, 112)), t_entered: iso(at(W2, 112.05)), askpass_pid: 4343, mechanism: "askpass", holder_args: "/bin/bash /var/home/core/proxenos/tools/gortyn-m46/hold-askpass.sh Allow use of key", prompt: `Allow use of key detach?\nKey fingerprint ${DETACH_FP}.`, prompt_names_key: true, t_install: iso(at(W2, 112.1)), askpass_alive_before_install: true, askpass_alive_after_install: true, t_release: iso(at(W2, 122.2)), reader_present_at_release: true, aborted: null };
  F["M4.6-g6-detach-dial.json"] = { leg: "detach", role: "dial", reason: "revoked", dialer_seat: "x", peer_hex: K_HEX, t_ssh_start: iso(at(W2, 110.5)), t_close_observed: iso(at(W2, 113.7)), t_ssh_exit: iso(at(W2, 113.8)), close_line: deClose, ssh_exit: 255, ssh_signal: null, ssh_stderr: "sign_and_send_pubkey: signing failed for ED25519 \"detach.pub\" from agent: agent refused operation", aborted: null };
  F["M4.6-g6-detach-twin.json"] = { leg: "detach", role: "twin", dialer_seat: "x", kind: "ssh-add", t_start: iso(at(W2, 130)), t_end: iso(at(W2, 130.5)), exit: 1, stdout: "", stderr: "error fetching identities: agent refused operation" };

  // The demo (its own harvests and sidecar), frigg's reopened window, the ceremonies.
  const demo = opts.demo ?? syntheticDemo();
  const w = (rows) => rows;
  F["M4.6-demo-context.json"] = demo.context;
  F["M4.6-demo-audit-mac-dev.jsonl"] = w(demo.rRows);
  F["M4.6-demo-audit-odin-dev.jsonl"] = w(demo.kRows);
  F["M4.6-demo-audit-frigg.jsonl"] = w(demo.tRows);
  F["M4.6-demo-mesh-log-mac-dev.txt"] = demo.rLog;
  F["M4.6-demo-phases.jsonl"] = demo.phases;
  F["M4.6-demo-marks.jsonl"] = demo.marks;
  F["M4.6-demo-probe.json"] = demo.probe;
  F["M4.6-demo-samples.jsonl"] = [{ i: 0, rtt_ms: 30 }];
  F["M4.6-demo.cast"] = '{"version":3,"term":{"cols":80,"rows":24}}\n[0.1,"o","== gortyn/4.6 joint demo ==\\r\\n"]\n';
  F["M4.6-demo-typescript.txt"] = "== gortyn/4.6 joint demo ==\r\n";
  F["M4.6-demo-rows.jsonl"] = judgeDemo(demo).rows;
  const flip = (phase, by, exit = 0) => `# M4.6 frigg-flip phase=${phase} captured_by=${by} t_start=2026-09-21T20:00:00Z t_end=2026-09-21T20:00:05Z exit=${exit}\n${phase} transcript\n`;
  F["M4.6-frigg-flip-revert.txt"] = flip("revert", "operator");
  F["M4.6-frigg-flip-rearm.txt"] = flip("rearm", "operator");
  F["M4.6-frigg-flip-scan.txt"] = flip("scan", "run-m46");
  F["M4.6-ceremony-a-request.json"] = { epoch: 24, seq: 6 };
  F["M4.6-ceremony-b-request.json"] = { epoch: 25, seq: 7 };
  F["M4.6-ceremonies-tools.txt"] = "mesh-root sha256 …\n";

  // The sidecars.
  const claims = {
    "mac-dev-w1": ["M4.6-g5-driver.json", "M4.6-budget-driver.json", "M4.6-checkpoint-avf-driver.json"],
    "odin-dev-w1": ["M4.6-checkpoint-container-driver.json"],
    "x-w1": ["M4.6-g5-nonrequester.json"],
    "frigg-w1": ["M4.6-frigg-flip-revert.txt", "M4.6-frigg-flip-rearm.txt", "M4.6-frigg-flip-scan.txt"],
    "mac-dev-w2": ["M4.6-g6-omission-dial.json", "M4.6-g6-omission-twin.json"],
    "odin-dev-w2": ["M4.6-g6-omission-hold.json", "M4.6-g6-detach-hold.json"],
    "x-w2": ["M4.6-g6-detach-dial.json", "M4.6-g6-detach-twin.json"],
  };
  const S = {};
  for (const [key, files] of Object.entries(claims)) {
    const [seat, window] = [key.slice(0, key.lastIndexOf("-")), key.slice(key.lastIndexOf("-") + 1)];
    S[key] = { leg: key, seat, window, host: seat, os: "synthetic", kernel: "synthetic", ssh: "OpenSSH_10.3", proxd_current: HEAD.slice(0, 7), head: HEAD, started: iso(W1), ended: iso(W2), sequence_range: null, tools_head: TOOLS, tools_tree_clean: true, tools_dirty: [], evidence_files: [`M4.6-${key}-audit.jsonl`, ...files] };
  }
  const L = {
    "M4.6-demo-run.json": { leg: "demo", started: iso(W1), ended: iso(W1 + 1), head: HEAD, proxd_current: HEAD.slice(0, 7), tools_head: TOOLS, tools_tree_clean: true, tools_dirty: [], evidence_files: DEMO_PAYLOADS, judgment: null, findings: [], problems: [] },
    "M4.6-ceremonies-a-run.json": { leg: "ceremony-a", started: iso(W2), ended: iso(W2 + 1), tools_head: TOOLS, tools_tree_clean: true, tools_dirty: [], evidence_files: ["M4.6-ceremony-a-request.json", "M4.6-ceremonies-tools.txt"] },
    "M4.6-ceremonies-b-run.json": { leg: "ceremony-b", started: iso(W2), ended: iso(W2 + 1), tools_head: TOOLS, tools_tree_clean: true, tools_dirty: [], evidence_files: ["M4.6-ceremony-b-request.json"] },
  };
  return { H, F, S, L, tamper: {}, extraFiles: {} };
}

/// Number each harvest contiguously (the shape harvest-m34 writes), fill the
/// seat sidecars' ranges, copy the real fleet-ops facts, write everything.
function writeSet(dir, B) {
  rmSync(dir, { recursive: true, force: true });
  mkdirSync(dir, { recursive: true });
  for (const f of ["M4-ops-dump-epoch23.json", "M4-ops-sidecar.json", "M4-ops-verify-set-5.json"]) {
    if (!B.dropOps?.includes(f)) copyFileSync(join(REAL_TRANSCRIPTS, f), join(dir, f));
  }
  const bases = { "mac-dev-w1": 150_000, "odin-dev-w1": 24_200, "x-w1": 500, "frigg-w1": 3_000, "mac-dev-w2": 160_000, "odin-dev-w2": 26_000, "x-w2": 900 };
  for (const [key, rows] of Object.entries(B.H)) {
    let numbered = rows.map((r, i) => ({ sequence: bases[key] + i, ...r }));
    if (B.S[key]) B.S[key].sequence_range = [numbered[0].sequence, numbered.at(-1).sequence];
    if (B.tamper[key]) numbered = B.tamper[key](numbered);
    if (!B.dropHarvest?.includes(key)) writeFileSync(join(dir, `M4.6-${key}-audit.jsonl`), numbered.map((r) => JSON.stringify(r)).join("\n") + "\n");
  }
  for (const [key, sc] of Object.entries(B.S)) writeFileSync(join(dir, `M4.6-${key}-run.json`), `${JSON.stringify(sc, null, 2)}\n`);
  const put = (name, content) => {
    const body = typeof content === "string" ? content : name.endsWith(".jsonl") ? content.map((r) => JSON.stringify(r)).join("\n") + "\n" : `${JSON.stringify(content, null, 2)}\n`;
    writeFileSync(join(dir, name), body);
  };
  for (const [name, content] of Object.entries({ ...B.F, ...B.L, ...B.extraFiles })) if (content !== undefined) put(name, content);
}

// --- the mutation table ---------------------------------------------------------

const rowsOf = (B, key) => B.H[key];
const find = (B, key, pred) => B.H[key].find((r) => pred(r.payload, r));
const byCorr = (c, mt) => (p) => p.correlation_id === c && (mt == null || p.message_type === mt);
const closeOf = (c) => (p, r) => r.event_kind === "agent.connection_closed" && p.correlation_id === c;
const opt = (o) => ({ opts: o });

// Exchange the last counted success with the first control, preserving
// each stream, verdict and twin. Sorting and writeSet's numbering leave a
// coherent chain: control, exhaustion, then the last counted success. The
// single-seat forms leave the other seat's evidence alone, so neither
// order guard can mask the other's pin.
function swapBudgetSuccessAndControl(B, only = null) {
  const d = B.F["M4.6-budget-driver.json"];
  const counted = d.counted.at(-2);
  const control = d.control[0];
  const cLo = isoUs(counted.t_start), cHi = isoUs(counted.t_end);
  const uLo = isoUs(control.t_start), uHi = isoUs(control.t_end);
  const delta = uLo - cLo;
  const move = (stamp) => {
    const t = isoUs(stamp);
    return t >= cLo && t <= cHi ? iso(t + delta) : t >= uLo && t <= uHi ? iso(t - delta) : stamp;
  };
  for (const seat of only === "K" ? ["odin-dev-w1"] : only === "R" ? ["mac-dev-w1"] : ["mac-dev-w1", "odin-dev-w1"]) {
    for (const row of B.H[seat]) row.timestamp = move(row.timestamp);
    B.H[seat].sort((a, b) => a.timestamp.localeCompare(b.timestamp));
  }
  if (only === "K") return;
  for (const inv of [counted, control]) { inv.t_start = move(inv.t_start); inv.t_end = move(inv.t_end); }
  const log = "M4.6-budget-mesh-log-mac-dev.txt";
  B.F[log] = B.F[log].trimEnd().split("\n").map((line) => {
    const split = line.indexOf(" ");
    return move(line.slice(0, split)) + line.slice(split);
  }).sort((a, b) => a.localeCompare(b)).join("\n") + "\n";
}

/** `[label, edit | {opts}, needle]` — each refused by the assertion that prints `needle`. */
export const MUTATIONS = [
  // The context: facts, harvests.
  ["fleet facts unreadable", (B) => { B.dropOps = ["M4-ops-dump-epoch23.json"]; }, "fleet facts:"],
  ["a seat harvest missing", (B) => { B.dropHarvest = ["x-w1"]; }, "the x w1 harvest is missing"],
  ["a harvest out of order", (B) => { B.tamper["frigg-w1"] = (rows) => [rows[1], rows[0]]; }, "not strictly ascending"],
  ["a pre-4.6 harvest", (B) => { delete find(B, "mac-dev-w1", byCorr("c-g5-0", 13)).payload.presenting_endpoint_id; }, "pre-4.6 test-client"],
  // G5.
  ["g5 driver bracket unparseable", (B) => { B.F["M4.6-g5-driver.json"].started = "yesterday"; }, "not two ordered µs stamps"],
  ["g5 an ssh did not exit 0", (B) => { B.F["M4.6-g5-driver.json"].invocations[3].exit = 255; }, "not all exit 0"],
  ["g5 a stream missing", (B) => { B.H["mac-dev-w1"] = rowsOf(B, "mac-dev-w1").filter((r) => r.payload.correlation_id !== "c-g5-5"); }, "but the driver ran 32 ssh"],
  ["g5 a request not served", (B) => { find(B, "mac-dev-w1", byCorr("c-g5-2", 11)).payload.outcome = "refused"; }, "has a request not served"],
  ["g5 not the host door", (B) => { for (const r of rowsOf(B, "mac-dev-w1")) if (r.payload.correlation_id === "c-g5-4") r.payload.sandbox_id = SB_AVF; }, "g5: R: stream c-g5-4 did not come through the HOST door"],
  ["g5 an unmatched twin", (B) => { find(B, "odin-dev-w1", byCorr("c-g5-6", 13)).payload.correlation_id = "c-g5-6x"; }, "the sign join refused"],
  ["g5 K twin not R's host door", (B) => { for (const r of rowsOf(B, "odin-dev-w1")) if (r.payload.correlation_id === "c-g5-7") r.payload.peer_attested_sandbox_id = SB_AVF; }, "is not R's host door"],
  ["g5 K refused a sign after its verdict", (B) => { const p = find(B, "odin-dev-w1", byCorr("c-g5-7", 13)).payload; p.outcome = "refused"; p.reason = "upstream_failed"; }, "expected served for the latency sample"],
  ["g5 K sign without its control verdict", (B) => { find(B, "odin-dev-w1", (p, r) => r.event_kind === "grant.allowed" && p.grant_id === CONTROL).payload.counted = true; }, "without its adjacent grant.allowed{…-control"],
  ["g5 a plane change on K mid-bracket", (B) => { find(B, "odin-dev-w1", (p, r) => r.event_kind === "grant.set_aging").event_kind = "grant.set_rejected"; }, "plane-change row(s) on K inside the bracket"],
  ["g5 a stream-open line dropped", (B) => { B.F["M4.6-g5-mesh-log-mac-dev.txt"] = B.F["M4.6-g5-mesh-log-mac-dev.txt"].split("\n").filter((l, i, a) => !(l.includes("stream accepted") && a.slice(0, i).filter((x) => x.includes("stream accepted")).length === 5)).join("\n"); }, "the open/stream join is off"],
  ["g5 the tenant re-dialed mid-bracket", (B) => { let n = 0; B.F["M4.6-g5-mesh-log-mac-dev.txt"] = B.F["M4.6-g5-mesh-log-mac-dev.txt"].split("\n").map((l) => (l.includes("stream accepted") && n++ === 9 ? l.replace("reused=true", "reused=false") : l)).join("\n"); }, "re-dialed mid-bracket"],
  ["g5 K's journal slice missing", (B) => { delete B.F["M4.6-g5-mesh-log-odin-dev.txt"]; }, "M4.6-g5-mesh-log-odin-dev.txt is missing"],
  ["g5 a relay path_report in the bracket", (B) => { B.F["M4.6-g5-mesh-log-odin-dev.txt"] = B.F["M4.6-g5-mesh-log-odin-dev.txt"].replace(kPathLine(at(W1, 30.5)), kPathLine(at(W1, 30.5), "relay")); }, "non-direct path_report"],
  ["g5 no path_report within 15 s of a sample", (B) => { B.F["M4.6-g5-mesh-log-odin-dev.txt"] = B.F["M4.6-g5-mesh-log-odin-dev.txt"].split("\n").filter((l) => !(l.includes("path_report") && l > logTs(at(W1, 12)) && l < logTs(at(W1, 40)))).join("\n"); }, "within 15 s before it"],
  ["g5 a jump in K's path_report (the median still agrees)", (B) => { B.F["M4.6-g5-mesh-log-odin-dev.txt"] = B.F["M4.6-g5-mesh-log-odin-dev.txt"].replace(kPathLine(at(W1, 40.5)), kPathLine(at(W1, 40.5), "direct", "848.8")); }, "a jump in the smoothed RTT"],
  ["g5 the warm cohort under the floor", opt({ g5N: 29 }), "warm sample(s) (< 30)"],
  ["g5 a sign opening its stream (index 0)", opt({ g5SignFirst: true }), "the warm set holds only signs on an accepted stream"],
  ["g5 the ping witness empty", (B) => { B.F["M4.6-g5-ping.txt"] = "no samples\n"; }, "no time= samples"],
  ["g5 ping disagrees with the telemetry", (B) => { B.F["M4.6-g5-ping.txt"] = "time=9.0 ms\n".repeat(40); }, "disagrees with ping median"],
  // P4-55b.
  ["55b X not a member", (B) => { B.F["M4.6-g5-nonrequester.json"].x_uuid = "00000000-0000-4000-8000-00000000abcd"; }, "is not a member at epoch 23"],
  ["55b X is a named seat", (B) => { B.F["M4.6-g5-nonrequester.json"].x_uuid = SEAT_UUIDS.fulla; }, "is one of R/K/T/fulla"],
  ["55b ssh-add did not refuse", (B) => { B.F["M4.6-g5-nonrequester.json"].stderr = "The agent has no identities."; }, "expected 1 with \"agent refused operation\""],
  ["55b X wrote no dialed row", (B) => { find(B, "x-w1", byCorr("c-x", 11)).payload.direction = "served"; }, "dialed agent.request row(s) on X during its ssh-add"],
  ["55b X's refusal reason", (B) => { find(B, "x-w1", byCorr("c-x", 11)).payload.reason = "peer_not_member"; }, "expected {refused, no_matching_grant, index null, peer K}"],
  ["55b X's close", (B) => { find(B, "x-w1", closeOf("c-x")).payload.reason = "eof"; }, "agent.connection_closed{mesh_closed}"],
  ["55b K has no denial for X", (B) => { find(B, "odin-dev-w1", (p, r) => r.event_kind === "grant.denied" && p.peer_device_uuid === X).payload.peer_device_uuid = T; }, "grant.denied for X on K, expected exactly one"],
  ["55b K's denial advisory", (B) => { find(B, "odin-dev-w1", (p, r) => r.event_kind === "grant.denied" && p.peer_device_uuid === X).payload.advisory = true; }, "expected {no_matching_grant, ssh-signing"],
  ["55b the denial outside the G5 run", opt({ xDenialAfterG5: true }), "not \"in the same run\""],
  ["55b an agent.request for X on K", opt({ kAgentRowForX: true }), "an open-time refusal writes only grant.denied"],
  // The budget.
  ["budget the wrong grant spent", (B) => { B.F["M4.6-budget-driver.json"].counted_grant_id = CONTROL; }, "budget: the driver spent"],
  ["budget an aborted driver", (B) => { B.F["M4.6-budget-driver.json"].aborted = "counted #5 exited 255"; }, "the driver aborted"],
  ["budget a smaller budget than the record's", (B) => { B.F["M4.6-budget-driver.json"].budget = 19; }, "the driver ran a budget of 19, but the counted record allows 20"],
  ["budget more than one sign past the budget", (B) => { B.F["M4.6-budget-driver.json"].counted_n = 22; }, "exactly one past the budget is the exhaustion"],
  ["budget no uncounted control after exhaustion", (B) => {
    const d = B.F["M4.6-budget-driver.json"];
    const first = d.control[0].t_start;
    const last = d.control.at(-1).t_end;
    d.control = [];
    d.control_n = 0;
    d.ended = d.counted.at(-1).t_end;
    for (const seat of ["mac-dev-w1", "odin-dev-w1"]) B.H[seat] = B.H[seat].filter((r) => {
      const c = /^c-b-(\d+)$/.exec(r.payload.correlation_id ?? "");
      return !(c && Number(c[1]) >= d.counted_n)
        && !(r.event_kind === "grant.allowed" && r.payload.grant_id === CONTROL && r.timestamp >= first && r.timestamp <= last);
    });
    B.F["M4.6-budget-mesh-log-mac-dev.txt"] = B.F["M4.6-budget-mesh-log-mac-dev.txt"].split("\n").filter((l) => !l || l.split(" ", 1)[0] <= d.ended).join("\n");
  }, "at least one uncounted control after exhaustion is required"],
  ["budget a series short", (B) => { B.F["M4.6-budget-driver.json"].control.pop(); }, "not the planned lengths"],
  ["budget a counted success after exhaustion", (B) => { swapBudgetSuccessAndControl(B); }, "the brackets must be valid with increasing starts"],
  ["budget R's counted success after exhaustion", (B) => { swapBudgetSuccessAndControl(B, "R"); }, "the brackets must be valid with increasing starts"],
  ["budget K's counted success after exhaustion", (B) => { swapBudgetSuccessAndControl(B, "K"); }, "K: sign twin 20 is not after its predecessor"],
  ["budget an invocation maps to no stream", (B) => { const c = B.F["M4.6-budget-driver.json"].counted[7]; c.t_start = iso(at(W1, 210.25)); c.t_end = iso(at(W1, 210.3)); }, "invocations map to"],
  ["budget a stream no invocation made", opt({ extraBudgetStream: true }), "streams in the leg but 46 invocations"],
  ["budget not the host door", (B) => { for (const r of rowsOf(B, "mac-dev-w1")) if (r.payload.correlation_id === "c-b-3") r.payload.sandbox_id = SB_AVF; }, "budget: stream 3 did not come through the HOST door"],
  ["budget a counted stream unclean", (B) => { find(B, "mac-dev-w1", byCorr("c-b-3", 13)).payload.outcome = "refused"; }, "budget: R: stream c-b-3"],
  ["budget the exhaustion not relayed", (B) => { find(B, "mac-dev-w1", byCorr("c-b-20", 13)).payload.reason = "unregistered_refusal_reason"; }, "expected refused budget_exhausted (the relayed reason)"],
  ["budget the exhausting stream's identities", (B) => { find(B, "mac-dev-w1", byCorr("c-b-20", 11)).payload.outcome = "refused"; }, "the exhausting stream's other requests"],
  ["budget the exhausting close", (B) => { find(B, "mac-dev-w1", closeOf("c-b-20")).payload.reason = "mesh_closed"; }, "the connection stayed up, the client left"],
  ["budget an unmatched twin", (B) => { find(B, "odin-dev-w1", byCorr("c-b-9", 27)).payload.correlation_id = "c-b-9x"; }, "budget: the join refused"],
  ["budget a twin without its sign", (B) => { find(B, "odin-dev-w1", byCorr("c-b-11", 13)).payload.message_type = 12; }, "stream 11 has no sign twin"],
  ["budget a counted verdict uncounted", (B) => { const s = find(B, "odin-dev-w1", byCorr("c-b-4", 13)); const rows = rowsOf(B, "odin-dev-w1"); rows[rows.indexOf(s) - 1].payload.counted = false; }, `expected grant.allowed{${COUNTED}, counted:true`],
  ["budget a counted twin refused", (B) => { find(B, "odin-dev-w1", byCorr("c-b-6", 13)).payload.outcome = "refused"; }, "sign twin 6 is refused"],
  ["budget the exhausting twin's reason", (B) => { find(B, "odin-dev-w1", byCorr("c-b-20", 13)).payload.reason = "no_matching_grant"; }, "the exhausting twin is refused no_matching_grant"],
  ["budget the exhausting verdict unattributed", (B) => { find(B, "odin-dev-w1", (p, r) => r.event_kind === "grant.denied" && p.reason === "budget_exhausted").payload.presenting_endpoint_id = ""; }, "expected grant.denied{budget_exhausted, presenting R}"],
  ["budget a spend before the leg", opt({ extraCountedAllow: true }), "21 counted grant.allowed on K, expected 20"],
  ["budget a re-dial after exhaustion", (B) => { let n = 0; B.F["M4.6-budget-driver.json"]; B.F["M4.6-budget-mesh-log-mac-dev.txt"] = B.F["M4.6-budget-mesh-log-mac-dev.txt"].split("\n").map((l) => (l.includes("stream accepted") && n++ === 30 ? l.replace("reused=true", "reused=false") : l)).join("\n"); }, "DIALED"],
  ["budget K mesh-closed R mid-leg", (B) => { find(B, "odin-dev-w1", closeOf("c-b-25")).payload.reason = "mesh_closed"; }, "non-eof close row(s) on K for R"],
  ["budget R's connection died mid-leg", (B) => { find(B, "odin-dev-w1", closeOf("c-b-25")).payload.reason = "io"; }, "non-eof close row(s) on K for R during the leg (io)"],
  ["budget a set installed mid-leg", (B) => { const f = rowsOf(B, "odin-dev-w1").filter((r) => r.event_kind === "grant.set_aging"); f.at(-2).event_kind = "grant.set_installed"; }, "future/0111"],
  // The Checkpoint.
  ["checkpoint a driver without its sandbox", (B) => { B.F["M4.6-checkpoint-avf-driver.json"].sandbox_id = null; }, "avf: the driver recorded no sandbox id"],
  ["checkpoint an unscheduled accumulation", (B) => { for (const tier of ["avf", "container"]) { const d = B.F[`M4.6-checkpoint-${tier}-driver.json`]; d.n_scheduled = 0; d.steps_exit_zero = 0; d.launch_record.steps = []; } }, "n_scheduled must be a positive safe integer"],
  ["checkpoint the scheduled N below the floor", (B) => { for (const tier of ["avf", "container"]) { const d = B.F[`M4.6-checkpoint-${tier}-driver.json`]; d.n_scheduled = 10; d.steps_exit_zero = 10; d.launch_record.steps = d.launch_record.steps.slice(0, 10); } }, "20 scheduled operations across both tiers, fewer than 30"],
  ["checkpoint an incomplete launch record", (B) => { const d = B.F["M4.6-checkpoint-avf-driver.json"]; d.launch_record.steps.pop(); d.steps_exit_zero--; }, "the launch records 19 steps for 20 scheduled"],
  ["checkpoint both tiers swapped", (B) => { for (const [tier, seat, requested, actual] of [["avf", "mac-dev-w1", "native", "native_linux"], ["container", "odin-dev-w1", "native_vm", "native_macos_vm"]]) { const d = B.F[`M4.6-checkpoint-${tier}-driver.json`]; d.kind_requested = requested; d.launch_record.launch.kind = actual; find(B, seat, (p, r) => r.event_kind === "sandbox.created" && p.sandbox_id === d.sandbox_id).payload.kind = actual; } }, "avf: requested native, expected native_vm"],
  ["checkpoint the backend created another tier", (B) => { find(B, "mac-dev-w1", (p, r) => r.event_kind === "sandbox.created" && p.sandbox_id === SB_AVF).payload.kind = "native_linux"; }, "with kind native_macos_vm inside the driver's bracket"],
  ["checkpoint the launch returned another tier", (B) => { B.F["M4.6-checkpoint-avf-driver.json"].launch_record.launch.kind = "native_linux"; }, "with actual kind native_macos_vm"],
  ["checkpoint the created row absent", (B) => { B.H["mac-dev-w1"] = B.H["mac-dev-w1"].filter((r) => !(r.event_kind === "sandbox.created" && r.payload.sandbox_id === SB_AVF)); }, "expected one sandbox.created"],
  ["checkpoint the launch names another sandbox", (B) => { B.F["M4.6-checkpoint-avf-driver.json"].launch_record.launch.sandbox_id = SB_CTR; }, "the launch must name sandbox"],
  ["checkpoint the rows precede the run's bracket", (B) => { const d = B.F["M4.6-checkpoint-avf-driver.json"]; d.started = iso(at(W1, 600)); d.ended = iso(at(W1, 650)); }, "inside the driver's bracket"],
  ["checkpoint the streams start after the run", (B) => { B.F["M4.6-checkpoint-avf-driver.json"].ended = iso(at(W1, 399.8)); }, "a dialing tier contributed no forwarded sign"],
  ["checkpoint an unmatched twin", (B) => { find(B, "odin-dev-w1", byCorr("c-avf-3", 11)).payload.correlation_id = "c-avf-3x"; }, "avf: the join refused"],
  ["checkpoint a twin attested elsewhere", (B) => { for (const r of rowsOf(B, "odin-dev-w1")) if (r.payload.correlation_id === "c-avf-5") r.payload.peer_attested_sandbox_id = SB_CTR; }, "is not attested to sandbox"],
  ["checkpoint the container verdict uncounted", (B) => { const s = find(B, "mac-dev-w1", byCorr("c-ctr-2", 13)); const rows = rowsOf(B, "mac-dev-w1"); rows[rows.indexOf(s) - 1].payload.counted = false; }, "container: served sign"],
  ["checkpoint a tier with no forwarded sign", (B) => { for (const r of rowsOf(B, "mac-dev-w1")) if (r.payload.correlation_id?.startsWith("c-ctr-") && r.payload.message_type === 13) r.payload.outcome = "refused"; }, "contributed no forwarded sign"],
  ["checkpoint under the scheduled N", opt({ checkpointN: 10, checkpointScheduledN: 20 }), "fewer than the scheduled 30"],
  // G6 omission.
  ["g6 omission the wrong key held", (B) => { B.F["M4.6-g6-omission-hold.json"].key_fp = DETACH_FP; }, "g6 omission: the hold did not hold the leg key"],
  ["g6 omission held by an unknown process", (B) => { B.F["M4.6-g6-omission-hold.json"].mechanism = "unknown"; }, "is neither hold-askpass.sh nor hold-proxy.mjs"],
  ["g6 omission the askpass died before the install", (B) => { B.F["M4.6-g6-omission-hold.json"].askpass_alive_after_install = false; }, "askpass was not alive across the install"],
  ["g6 omission no reader at the release", (B) => { B.F["M4.6-g6-omission-hold.json"].reader_present_at_release = false; }, "no reader was blocked on the fifo"],
  ["g6 omission a stale entered.stamp", (B) => { B.F["M4.6-g6-omission-hold.json"].entered_stamp = iso(at(W2, -3600)); }, "a stale stamp"],
  ["g6 omission the close unobserved", (B) => { B.F["M4.6-g6-omission-dial.json"].t_close_observed = null; }, "the dial did not observe the close"],
  ["g6 omission ssh timed out", (B) => { const d = B.F["M4.6-g6-omission-dial.json"]; d.ssh_stderr = "Connection closed by UNKNOWN port 65535"; }, "not the agent refusal"],
  ["g6 omission the dialer tore K down", (B) => { B.F["M4.6-g6-omission-mesh-log-mac-dev.txt"] += `${logTs(at(W2, 12))}  INFO mesh: conn_closed peer=${K_HEX} direction=we_dialed reason=revoked\n`; }, "tore its own connection to K down"],
  ["g6 omission the dialer's sign names another key", (B) => { find(B, "mac-dev-w2", byCorr("c-om", 13)).payload.key_fingerprint = DETACH_FP; }, "the dialer's held sign names"],
  ["g6 omission K's close is eof", (B) => { find(B, "odin-dev-w2", closeOf("c-om")).payload.reason = "eof"; }, "expected {mesh_closed,"],
  ["g6 omission K's close is io", (B) => { find(B, "odin-dev-w2", closeOf("c-om")).payload.reason = "io"; }, "K's close is {io,"],
  ["g6 omission the twin failed in transport", (B) => { B.F["M4.6-g6-omission-twin.json"].stderr = "ssh: connect to host x.mesh port 22: Connection timed out"; }, "expected 255 with a publickey denial"],
  ["g6 omission the twin asked for a signature", (B) => { find(B, "mac-dev-w2", byCorr("c-om-twin", 11)).payload.message_type = 13; }, "the twin's streams carry a sign row"],
  ["g6 omission two attributed closes", (B) => { B.F["M4.6-g6-omission-mesh-log-mac-dev.txt"] += `${closeLine(at(W2, 13.56), "grant-revoked")}\n`; }, "the omission closes only the agent connection"],
  ["g6 omission the observed line not committed", (B) => { B.F["M4.6-g6-omission-dial.json"].close_line = "elsewhere"; }, "not in the committed log slice"],
  ["g6 omission no dialed stream", (B) => { for (const r of rowsOf(B, "mac-dev-w2")) if (r.payload.correlation_id === "c-om") r.payload.peer_device_uuid = T; }, "dialed stream(s) to K in the dial, expected one"],
  ["g6 omission the sign relayed a verdict", (B) => { find(B, "mac-dev-w2", byCorr("c-om", 13)).payload.reason = "no_matching_grant"; }, "expected refused stream_lost"],
  ["g6 omission the identities refused", (B) => { find(B, "mac-dev-w2", byCorr("c-om", 11)).payload.outcome = "refused"; }, "bind/identities were not served"],
  ["g6 omission the dialer closed eof", (B) => { find(B, "mac-dev-w2", closeOf("c-om")).payload.reason = "eof"; }, "expected {mesh_closed, requests 3}"],
  ["g6 omission K has no close", (B) => { find(B, "odin-dev-w2", closeOf("c-om")).payload.correlation_id = "c-om-x"; }, "has no served stream + close for c-om"],
  ["g6 omission K released the sign", opt({ g6KSignRow: true }), "the held signature was released (F3"],
  ["g6 omission K's rows for another peer", (B) => { find(B, "odin-dev-w2", byCorr("c-om", 11)).payload.peer_device_uuid = X; }, "are not mac-dev's served bind/identities"],
  ["g6 omission the twins do not join", (B) => { find(B, "odin-dev-w2", byCorr("c-om", 11)).payload.request_index = 5; }, "the twins do not join"],
  ["g6 omission no seq-6 install", (B) => { find(B, "odin-dev-w2", (p, r) => r.event_kind === "grant.set_installed" && p.seq === 6).payload.seq = 66; }, "grant.set_installed{seq 6} row(s) on K, expected one"],
  ["g6 omission the wrong record revoked", (B) => { find(B, "odin-dev-w2", (p, r) => r.event_kind === "grant.set_installed" && p.seq === 6).payload.revoked_grant_ids = [CONTROL]; }, "seq 6 revokes"],
  ["g6 omission the verdict uncounted", (B) => { find(B, "odin-dev-w2", (p, r) => r.event_kind === "grant.allowed" && p.grant_id === DEMO).payload.counted = false; }, `expected one grant.allowed{${DEMO}, counted:true}`],
  ["g6 omission the install before the verdict", opt({ g6InstallEarly: true }), "expected verdict < install"],
  ["g6 omission the close before the rename", (B) => { find(B, "odin-dev-w2", closeOf("c-om")).timestamp = iso(at(W2, 12.08)); }, "g6 omission: the close predates the hold's rename"],
  ["g6 omission K's close counts every request", (B) => { find(B, "odin-dev-w2", closeOf("c-om")).payload.requests = 2; }, "one received request with no row"],
  ["g6 omission a restart between", opt({ g6Boot: true }), "the close came from a restart"],
  ["g6 omission a sign released after the install", opt({ g6Leak: true }), "a signature was released"],
  ["g6 omission released before the install", (B) => { B.F["M4.6-g6-omission-hold.json"].t_release = iso(at(W2, 12.5)); }, "expected entered ≤ install ≤ release"],
  ["g6 omission the twin signed", (B) => { B.F["M4.6-g6-omission-twin.json"].exit = 0; }, "the omission twin exited 0"],
  ["g6 omission the twin was offered the key", (B) => { find(B, "odin-dev-w2", byCorr("c-om-twin", 11)).payload.identities_withheld = 0; }, "expected exactly one key fewer"],
  ["g6 omission the control sign failed", (B) => { B.F["M4.6-g6-omission-twin.json"].control.exit = 255; }, "the control sign after the omission exited 255"],
  ["g6 omission no control run", (B) => { delete B.F["M4.6-g6-omission-twin.json"].control; }, "the control sign after the omission is missing"],
  ["g6 omission control exit without rows", (B) => {
    for (const seat of ["mac-dev-w2", "odin-dev-w2"]) B.H[seat] = B.H[seat].filter((r) => r.payload.correlation_id !== "c-om-ctrl");
  }, "control has 0 dialed streams"],
  ["g6 omission control before the twin", (B) => { B.F["M4.6-g6-omission-twin.json"].control.t_start = iso(at(W2, 29)); }, "control brackets must follow the omission twin"],
  ["g6 omission control refused on R", (B) => { find(B, "mac-dev-w2", byCorr("c-om-ctrl", 13)).payload.outcome = "refused"; }, "control on R: stream c-om-ctrl has a request not served"],
  ["g6 omission control without K's twin", (B) => { B.H["odin-dev-w2"] = B.H["odin-dev-w2"].filter((r) => r.payload.correlation_id !== "c-om-ctrl"); }, "control streams do not join"],
  ["g6 omission control for another requester", (B) => { find(B, "odin-dev-w2", byCorr("c-om-ctrl", 11)).payload.peer_device_uuid = X; }, "control is not R's post-release stream on K"],
  ["g6 omission control before the install", (B) => {
    const rows = B.H["odin-dev-w2"], control = rows.filter((r) => r.payload.correlation_id === "c-om-ctrl");
    B.H["odin-dev-w2"] = [...control, ...rows.filter((r) => r.payload.correlation_id !== "c-om-ctrl")];
  }, "control is not R's post-release stream on K"],
  ["g6 omission control counted", (B) => {
    const rows = B.H["odin-dev-w2"], sign = find(B, "odin-dev-w2", byCorr("c-om-ctrl", 13));
    rows[rows.indexOf(sign) - 1].payload.counted = true;
  }, "control on K: served sign"],
  // G6 detach.
  ["g6 detach no close this seat dialed", (B) => { B.F["M4.6-g6-detach-mesh-log-x.txt"] = B.F["M4.6-g6-detach-mesh-log-x.txt"].replace("direction=we_dialed", "direction=they_dialed"); B.F["M4.6-g6-detach-dial.json"].close_line = B.F["M4.6-g6-detach-mesh-log-x.txt"].split("\n")[0]; }, "no attributed close of a connection this seat dialed"],
  ["g6 detach X tore itself down", (B) => { B.F["M4.6-g6-detach-mesh-log-x.txt"] = B.F["M4.6-g6-detach-mesh-log-x.txt"].replaceAll('reason=peer_closed(code=2, reason="revoked")', "reason=revoked"); }, "shows no peer_closed(code=2, reason=\"revoked\")"],
  ["g6 detach X's teardown beside the attributed close", (B) => { B.F["M4.6-g6-detach-mesh-log-x.txt"] += `${logTs(at(W2, 113.57))}  INFO mesh: conn_closed peer=${K_HEX} direction=we_dialed reason=revoked\n`; }, "tore its own connection to K down"],
  ["g6 detach the snapshot keeps X", (B) => { find(B, "odin-dev-w2", (p, r) => r.event_kind === "mesh.snapshot_installed").payload.members = 9; }, "epoch 25 carries 9 members"],
  ["g6 detach the set before the close", opt({ set7BeforeClose: true }), "the membership clause must land first"],
  ["g6 detach the close before the rename", (B) => { find(B, "odin-dev-w2", closeOf("c-de")).timestamp = iso(at(W2, 112.08)); }, "g6 detach: the close predates the hold's rename"],
  ["g6 detach X installed epoch 25 itself", opt({ xSelfInstall: true }), "tore itself down"],
  ["g6 detach the twin listed nothing", (B) => { B.F["M4.6-g6-detach-twin.json"].stderr = ""; }, "g6 detach: the detach twin exited 1"],
  ["g6 detach X's twin reason", (B) => { find(B, "x-w2", byCorr("c-de-twin", 11)).payload.reason = "no_matching_grant"; }, "expected one refused peer_unreachable"],
  ["g6 detach K still answers X", opt({ kRowForXAfter25: true }), "K row(s) for X after epoch 25"],
  ["checkpoint conflicting overlapping harvest", (B) => {
    const ix = B.H["odin-dev-w1"].findIndex((r) => r.event_kind === "agent.request" && r.payload.message_type === 13);
    const row = B.H["odin-dev-w1"][ix];
    B.F["M4.6-demo-audit-odin-dev.jsonl"].push({ sequence: 24_200 + ix, ...row, payload: { ...row.payload, duration_us: 0 } });
  }, "two harvests disagree at sequence"],
  // The demo.
  ["demo a witness missing", (B) => { B.F["M4.6-demo.cast"] = undefined; }, "demo: missing witness file"],
  ["demo the typescript empty", (B) => { B.F["M4.6-demo-typescript.txt"] = "  \n"; }, "the typescript is empty"],
  ["demo the flip never ran", (B) => { B.F["M4.6-demo-phases.jsonl"] = B.F["M4.6-demo-phases.jsonl"].filter((m) => m.mark !== "flip"); }, "demo: the probe's phases carry no executed flip"],
  // frigg's reopened window.
  ["frigg-flip a transcript missing", (B) => { B.F["M4.6-frigg-flip-scan.txt"] = undefined; B.S["frigg-w1"].evidence_files = B.S["frigg-w1"].evidence_files.filter((f) => f !== "M4.6-frigg-flip-scan.txt"); }, "M4.6-frigg-flip-scan.txt is missing"],
  ["frigg-flip no header", (B) => { B.F["M4.6-frigg-flip-rearm.txt"] = "rearm transcript\n"; }, "the rearm transcript has no run-m46 header"],
  ["frigg-flip the scan exited nonzero", (B) => { B.F["M4.6-frigg-flip-scan.txt"] = B.F["M4.6-frigg-flip-scan.txt"].replace("exit=0", "exit=3"); }, "frigg-flip: scan exited 3"],
  ["frigg-flip the scan typed in", (B) => { B.F["M4.6-frigg-flip-scan.txt"] = B.F["M4.6-frigg-flip-scan.txt"].replace("captured_by=run-m46", "captured_by=operator"); }, "was not captured by run-m46"],
  // The ceremonies.
  ["ceremonies a sidecar missing", (B) => { delete B.L["M4.6-ceremonies-b-run.json"]; B.extraFiles["M4.6-ceremony-b-request.json"] = undefined; B.F["M4.6-ceremony-b-request.json"] = undefined; }, "M4.6-ceremonies-b-run.json is missing"],
  ["ceremonies B revokes the wrong set", (B) => { find(B, "odin-dev-w2", (p, r) => r.event_kind === "grant.set_installed" && p.seq === 7).payload.revoked_grant_ids = [COUNTED]; }, "seq 7 revokes"],
  ["ceremonies no aging row for seq 7", (B) => { find(B, "odin-dev-w2", (p, r) => r.event_kind === "grant.set_aging" && p.seq === 7).payload.seq = 77; }, "grant.set_aging{seq 7} row(s), expected one"],
  ["ceremonies the cert deadline is not B + 30 d", (B) => { find(B, "odin-dev-w2", (p, r) => r.event_kind === "grant.set_aging" && p.seq === 7).payload.cert_not_after_unix += 86400; }, "expected B's issued_at"],
  ["ceremonies A added more than one record", (B) => { find(B, "odin-dev-w2", (p, r) => r.event_kind === "grant.set_installed" && p.seq === 6).payload.records_verified = 11; }, "records verified: seq6 11"],
  // The sidecars, the partition.
  ["a sidecar head short", (B) => { B.S["x-w2"].head = "0123456"; }, "head is not a full sha"],
  ["a sidecar from a dirty tools tree", (B) => { B.S["frigg-w1"].tools_tree_clean = false; }, "were not a committed revision"],
  ["a sidecar range off its harvest", (B) => { B.tamper["x-w1"] = (rows) => rows.map((r) => ({ ...r, sequence: r.sequence + 7 })); }, "does not match its harvest"],
  ["a harvest missing a row", (B) => { B.tamper["x-w1"] = (rows) => [rows[0], rows[2]]; }, "a row is missing"],
  ["a sidecar misnames its window", (B) => { B.S["x-w1"].window = "w2"; }, "records seat x window w2"],
  ["two fielded heads", (B) => { B.S["odin-dev-w2"].head = "f".repeat(40); B.S["odin-dev-w2"].proxd_current = "fffffff"; }, "fielded heads"],
  ["an unknown sidecar", (B) => { B.extraFiles["M4.6-bogus-run.json"] = { leg: "bogus", evidence_files: [] }; }, "is not a known sidecar"],
  ["a payload claimed by no sidecar", (B) => { B.extraFiles["M4.6-orphan.json"] = { x: 1 }; }, "claimed by no sidecar"],
  ["a sidecar claims a missing payload", (B) => { B.S["mac-dev-w1"].evidence_files.push("M4.6-ghost.json"); }, "outside the payload set"],
  ["two sidecars claim one payload", (B) => { B.S["odin-dev-w1"].evidence_files.push("M4.6-g5-driver.json"); }, "is claimed by both"],
  ["a sidecar claims a witness", (B) => { B.S["mac-dev-w1"].evidence_files.push("M4.6-g5-ping.txt"); }, "claims the witness"],
];

/** Edits to the assembled record; each must be refused by `validate`. */
export const RECORD_MUTATIONS = [
  ["hypothesis wrong", (r) => { r.hypothesis = "M4.5"; }, 'not "M4.6"'],
  ["the content root edited", (r) => { r.derivation.content_root = "0".repeat(64); }, "derivation.content_root disagrees"],
  ["the fielded head edited", (r) => { r.derivation.head = "f".repeat(40); }, "derivation.head disagrees"],
  ["a leg number edited", (r) => { r.derivation.legs.budget.control_signs_incl_g5 = 99; }, "derivation.legs disagrees"],
  ["the hard criteria edited", (r) => { r.derivation.hard_criteria = ["P4-55a"]; }, "derivation.hard_criteria disagrees"],
  ["a criterion id dropped", (r) => { r.criteria = r.criteria.filter((c) => c.id !== "P4-57a"); }, "criteria ids"],
  ["the criteria reordered", (r) => { r.criteria.reverse(); }, "criteria ids"],
  ["the verdict reworded", (r) => { r.verdict = "FAIL"; }, "verdict"],
];

/// A LITERAL: 145 transcript mutations + 8 record mutations + the two-line
/// record + an edited witness. Move it only together with the tables, never to make a red go away.
export const EXPECTED_MUTATIONS = 164;

// --- the runner ---------------------------------------------------------------

export function selfTest() {
  const root = mkdtempSync(join(tmpdir(), "m46-"));
  const dir = join(root, "t");
  const recordPath = join(root, "M4.6.jsonl");
  const opts = { record: recordPath, transcripts: dir };
  try {
    // The clean set derives PASS, in the real shapes.
    writeSet(dir, build());
    const clean = derive(dir);
    if (clean.problems.length) throw new Error(`the clean set does not derive: ${JSON.stringify(clean.problems, null, 1)}`);
    if (clean.verdict !== "PASS") throw new Error(`the clean verdict is ${clean.verdict}, not PASS (${JSON.stringify(clean.findings)})`);
    const L = clean.derivation.legs;
    assert.equal(L.g5.verdict, "RATIFIED");
    assert.equal(L.g5.warm_n, 32);
    assert.deepEqual([L.g5.cold, L.g5.fresh], [1, 31]);
    assert.equal(L.g5.net_us.p95, 1000 - 1400, "added 2500 − 1500, less the 1.4 ms path term");
    assert.deepEqual([L.g5.path_source, L.g5.path_rtt_max_dev_us, L.g5.r_own_path_report_us.max], ["odin-dev", 0, 1400]);
    // R's own view jumping is recorded, never gated: the set still derives
    // PASS, with the jump visible in the observation.
    writeSet(dir, build({ rJump: true }));
    const rJumped = derive(dir);
    if (rJumped.problems.length || rJumped.verdict !== "PASS") throw new Error(`R's own jumped report gated the run: ${JSON.stringify(rJumped.problems)}`);
    assert.equal(rJumped.derivation.legs.g5.r_own_path_report_us.max, 848800);
    assert.equal(rJumped.derivation.legs.g5.net_us.p95, 1000 - 1400, "the path term is K's, untouched by R's jump");
    assert.equal(L.budget.control_signs_incl_g5, 32 + 25 + 20, "window 1's control signs on K: G5's, the budget's, the Checkpoint's AVF tier");
    assert.equal(L.checkpoint.total_forwarded_signs, 40);
    assert.equal(L.checkpoint.cross_seat_sign_ops["odin-dev"].served_signs, 101,
      "the whole-window count includes the demo's three signs in its separate harvest");
    {
      // A separate harvest may overlap the window's chain; the shared sign
      // must contribute exactly once, including to its latency distribution.
      const rows = readFileSync(join(dir, "M4.6-odin-dev-w1-audit.jsonl"), "utf8").trim().split("\n").map((s) => JSON.parse(s));
      const shared = rows.find((r) => r.event_kind === "agent.request" && r.payload.message_type === 13);
      const path = join(dir, "M4.6-demo-audit-odin-dev.jsonl");
      const original = readFileSync(path, "utf8");
      writeFileSync(path, original + JSON.stringify(shared) + "\n");
      const overlap = derive(dir);
      assert.deepEqual(overlap.problems, []);
      assert.deepEqual(overlap.derivation.legs.checkpoint.cross_seat_sign_ops, L.checkpoint.cross_seat_sign_ops,
        "overlapping harvests count each chain row once");
      writeFileSync(path, original);
    }
    assert.equal(L.g6_omission.k.close_requests, 3, "two rows + the cancelled sign");
    assert.equal(L.g6_omission.k.close_reason, "mesh_closed");
    assert.deepEqual(L.g6_omission.twin.identities_after, { answered: 2, withheld: 2 }, "exactly one key fewer than the held stream's 3/1");
    assert.equal(L.g6_detach.attributed_closes, 2, "the tenant and the they-dialed presence connection");
    assert.equal(clean.derivation.ceremonies.b.cert_not_after, new Date((B_ISSUED + 30 * 24 * 3600) * 1000).toISOString().replace(".000Z", "Z"));

    // An unattributed close in the dial (a presence keepalive; `conn_*`
    // names no connection kind) is recorded, never gated.
    const keepalive = build();
    keepalive.F["M4.6-g6-omission-mesh-log-mac-dev.txt"] += `${logTs(at(W2, 12))}  INFO mesh: conn_closed peer=${K_HEX} direction=we_dialed reason=keepalive_timeout\n`;
    writeSet(dir, keepalive);
    const ka = derive(dir);
    if (ka.problems.length) throw new Error(`an unattributed close refused the leg: ${JSON.stringify(ka.problems)}`);
    assert.deepEqual(ka.derivation.legs.g6_omission.other_closes_any_kind, ["keepalive_timeout"]);
    assert.equal(clean.derivation.head, HEAD);

    // K's close row may be SEQUENCED before the install row (the install row
    // and the close row are appended by different tasks; H0 does not order
    // them). The discriminating content does not depend on that order, so
    // the set still derives PASS, with the order recorded as it happened.
    writeSet(dir, build({ g6CloseFirst: true }));
    const closeFirst = derive(dir);
    if (closeFirst.problems.length || closeFirst.verdict !== "PASS") throw new Error(`a close sequenced before the install refused the leg: ${JSON.stringify(closeFirst.problems)}`);
    for (const leg of ["g6_omission", "g6_detach"]) {
      const [, inst, close] = closeFirst.derivation.legs[leg].k.order;
      assert(close < inst, `${leg}: the fixture sequences the close first`);
    }

    // A RETAINED G5 and a failing demo read are honest outcomes: FINDINGS, never FAIL.
    writeSet(dir, build({ retainedG5: true }));
    const retained = derive(dir);
    if (retained.problems.length) throw new Error(`the retained-G5 set does not derive: ${JSON.stringify(retained.problems)}`);
    assert.equal(retained.verdict, "FINDINGS");
    assert.equal(retained.derivation.legs.g5.verdict, "RETAINED");
    const demo = syntheticDemo();
    demo.probe = { survived: false };
    writeSet(dir, build({ demo }));
    const demoFinding = derive(dir);
    if (demoFinding.problems.length) throw new Error(`the demo-finding set does not derive: ${JSON.stringify(demoFinding.problems)}`);
    assert.equal(demoFinding.verdict, "FINDINGS");
    // A K-side refusal after grant.allowed is a failed survival read, even
    // when R's twin says served. Keep the demo's FINDINGS policy and derive
    // its served count from the outcome, not the serving-seat direction.
    const refusedDemo = syntheticDemo();
    for (const r of refusedDemo.kRows) if (r.event_kind === "agent.request" && r.payload.message_type === 13) {
      r.payload.outcome = "refused";
      r.payload.reason = "upstream_failed";
    }
    writeSet(dir, build({ demo: refusedDemo }));
    const refusedDemoFinding = derive(dir);
    assert.deepEqual(refusedDemoFinding.problems, []);
    assert.equal(refusedDemoFinding.verdict, "FINDINGS");
    assert.equal(refusedDemoFinding.derivation.legs.demo.k.served_signs, 0);
    assert(refusedDemoFinding.derivation.legs.demo.findings_text.some((f) => f.includes("K: 0 served sign twins, expected 3")));

    // nowIsoUs may re-anchor backwards by a millisecond between an exit
    // and the next start. The commands still have increasing starts and K
    // records their signs in order; the shared boundary may overlap.
    const reanchored = build();
    const budgetDriver = reanchored.F["M4.6-budget-driver.json"];
    budgetDriver.counted[6].t_end = iso(isoUs(budgetDriver.counted[7].t_start) + 1000);
    writeSet(dir, reanchored);
    const reanchoredResult = derive(dir);
    assert.deepEqual(reanchoredResult.problems, []);
    assert.equal(reanchoredResult.verdict, "PASS");
    assert.equal(reanchoredResult.derivation.legs.budget.control_served, 25);

    // The last AVF stream opens inside the run, but its sign finishes
    // outside. Its earlier identities row cannot pull that sign into N.
    const lateSign = build();
    lateSign.F["M4.6-checkpoint-avf-driver.json"].ended = iso(at(W1, 438.01));
    writeSet(dir, lateSign);
    const lateSignResult = derive(dir);
    assert.deepEqual(lateSignResult.problems, []);
    assert.equal(lateSignResult.verdict, "PASS");
    assert.equal(lateSignResult.derivation.legs.checkpoint.tiers.avf.forwarded_signs_served, 19);
    assert.equal(lateSignResult.derivation.legs.checkpoint.total_forwarded_signs, 39);

    // Signing may succeed before the remote command fails. Those completed
    // signs still count, while the scheduled steps remain an honest record.
    const failedSteps = build();
    for (const tier of ["avf", "container"]) {
      const d = failedSteps.F[`M4.6-checkpoint-${tier}-driver.json`];
      d.launch_record.steps[0].exit_code = 255;
      d.steps_exit_zero--;
      d.launch_exit = 1;
    }
    writeSet(dir, failedSteps);
    const failedStepsResult = derive(dir);
    assert.deepEqual(failedStepsResult.problems, []);
    assert.equal(failedStepsResult.verdict, "PASS");
    assert.equal(failedStepsResult.derivation.legs.checkpoint.total_forwarded_signs, 40);
    assert.equal(failedStepsResult.derivation.legs.checkpoint.tiers.avf.steps_exit_zero, 19);

    // The committed record built from the clean derivation validates.
    writeSet(dir, build());
    const { derivation, verdict } = derive(dir);
    const record = { hypothesis: "M4.6", run_id: "M4.6-selftest", ci_run: "0", host: "synthetic", pin: "synthetic", criteria_source: { file: "x", rev: "0".repeat(40), note: "" }, derivation, criteria: CRITERIA.map((id) => ({ id, expected: id, close_text_line: 1, pass: true, status: "evaluated" })), criteria_count: CRITERIA.length, verdict, notes: "" };
    writeFileSync(recordPath, `${JSON.stringify(record)}\n`);
    const p0 = validate(opts);
    if (p0.length) throw new Error(`the clean record failed to validate: ${JSON.stringify(p0)}`);

    let mutations = 0;
    for (const [label, edit, needle] of MUTATIONS) {
      const B = typeof edit === "function" ? build() : build(edit.opts);
      if (typeof edit === "function") edit(B);
      writeSet(dir, B);
      const { problems } = derive(dir);
      if (!problems.some((m) => m.includes(needle))) throw new Error(`${label} was not refused by ${JSON.stringify(needle)} (problems: ${JSON.stringify(problems, null, 1)})`);
      mutations++;
    }
    writeSet(dir, build());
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
    // A witness edited after the record: no number moves, the root does.
    writeFileSync(recordPath, `${JSON.stringify(record)}\n`);
    writeFileSync(join(dir, "M4.6-g5-ping.txt"), `${readFileSync(join(dir, "M4.6-g5-ping.txt"), "utf8")}# an edit\n`);
    if (!validate(opts).some((m) => m.includes("derivation.content_root disagrees"))) throw new Error("an edited witness did not move the content root");
    mutations++;

    if (mutations !== EXPECTED_MUTATIONS) throw new Error(`${mutations} mutations ran, the literal says ${EXPECTED_MUTATIONS}`);
    console.log(`m46 self-test: the clean synthetic set assembles and validates (PASS; FINDINGS on a RETAINED G5 and on a failing demo read), and ${mutations} mutations are refused, each by the assertion it aims at`);
  } finally {
    rmSync(root, { recursive: true, force: true });
  }
}

if (isMain(import.meta.url)) selfTest();
