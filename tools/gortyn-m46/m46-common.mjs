#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/4.6 S7a — the shared primitives for the M4.6 real-fleet close:
// the fleet facts (seat uuids, endpoint hexes, the seq-5 forwarding-record
// key fingerprints, frigg's host keys), the mesh-log readers
// (`conn_registered`/`conn_closed`, `path_report`, the dialer's attributed
// `agent forwarding stream accepted`), the (correlation_id, request_index)
// join that decision 8 makes assertable across two chains, the G5 label
// rule restated from `g5.rs:1586-1596`, the harvest-decoded guard (a
// pre-4.6 test-client omits `presenting_endpoint_id`, so a harvest without
// the KEY is unreadable — F2), and the `M4.6-` sidecar/partition/content-root
// checks (the m34 validator hard-codes `M3\.4`, so these are re-implemented
// here rather than editing a landed instrument).
//
// Every parser is a PURE function over text or rows so `--self-test` proves
// it without the fleet. The seat facts are LOADED from the committed
// `M4-ops-*` transcripts (the fleet-ops window's record) and cross-checked
// against the constants below, so a drift in either reds rather than a
// silent wrong uuid.
//
// Zero-dependency; node >= 18. Import-only apart from `--self-test`.

import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { existsSync, lstatSync, readFileSync, readdirSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { parseTracingFields, stripAnsi } from "../gortyn-m24/common.mjs";
import { SHA, nearestRank, readJson } from "../gortyn-evidence/g1-criteria.mjs";

export { nearestRank };

export const PREFIX = "M4.6";
/// The mesh-log slices are witness files, never partition payloads (the m34
/// `M3.4-pins.txt` precedent): a sidecar cannot claim one, and a `-run.json`
/// leg partition is over everything else.
export const WITNESS_SUFFIXES = [];

/// The fleet at epoch 23 / grant seq 5, as the fleet-ops window left it
/// (`docs/prds/gortyn/results/M4-fleet-ops.md`). The constants are the
/// human-readable half; `loadFleetFacts` re-reads them from the committed
/// dump + ops sidecar and refuses a disagreement, so neither can drift
/// unobserved. R dials, K holds the keys, T is the `.mesh` target, X is the
/// detach subject (a stopped scratch seat on the odin box — NOT a member at
/// seq 5 under its own uuid; it becomes one at ceremony A, tombstoned at B).
export const SEAT_UUIDS = {
  "mac-dev": "47a22b92-ecae-4dfc-8e0b-028ea98c47c9",
  "odin-dev": "c41d6486-5f89-4b3e-9e51-357baef8e1da",
  frigg: "6060a0f4-f377-446e-bf5f-0258acbb48f4",
  fulla: "9b412944-0cff-47cc-a1d8-9da529b81d41",
};
export const ENDPOINT_HEX = {
  "mac-dev": "7f48a6fe066e29a65b0213321b0c182faf994afadb1dd480b5b8f47a1d2b7e32",
  "odin-dev": "718e2d6d8671741f4e756a1cdc0fba938e9643832ca7871b790939a9c8f597b8",
  frigg: "ac34b590f9a2742ab3a7f91690fe7bc88b490b6977c87b37e2aabe4431f96611",
  fulla: "74f0eaf5be7a7d32e514e41f30497ab56b3539f5117c6c483fce67a38f8729b7",
};
/// The seq-5 forwarding records, by the role each leg uses. The key
/// fingerprints are re-read from the ops sidecar's `records[]`, so a
/// mismatch here reds `loadFleetFacts`.
export const FORWARDING_RECORDS = {
  counted: "agent-fwd-odin-dev-from-mac-dev-counted",
  control: "agent-fwd-odin-dev-from-mac-dev-control",
  demo: "agent-fwd-odin-dev-from-mac-dev-demo",
  second_tier: "agent-fwd-mac-dev-from-odin-dev",
};

const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const HEX32_RE = /^[0-9a-f]{64}$/;
const FP_RE = /^SHA256:[A-Za-z0-9+/]{43}$/;
/// The leading RFC 3339 timestamp of a `tracing_subscriber::fmt()` line
/// (UTC, `Z`, microsecond precision) — the one field the field regex cannot
/// read because it has no `key=`.
const TS_RE = /^(\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d+)?Z)\b/;

export const SSH_AGENTC_REQUEST_IDENTITIES = 11;
export const SSH_AGENTC_SIGN_REQUEST = 13;

// --- fleet facts -------------------------------------------------------------

/// Load and cross-check the fleet facts from the committed fleet-ops
/// transcripts. `dump` = `M4-ops-dump-epoch23.json` (endpoint_id ↔ uuid),
/// `sidecar` = `M4-ops-sidecar.json` (`leg_block.records[]` for the key
/// fingerprints). Every constant above must agree with the files; a
/// disagreement is thrown, not warned.
export function loadFleetFacts(transcriptsDir) {
  const dump = readJson(join(transcriptsDir, "M4-ops-dump-epoch23.json"), (m) => { throw new Error(m); }, "epoch-23 dump");
  const sidecar = readJson(join(transcriptsDir, "M4-ops-sidecar.json"), (m) => { throw new Error(m); }, "ops sidecar");
  const byUuid = new Map((dump.members ?? []).map((m) => [m.device_uuid, m.endpoint_id]));
  const seats = {};
  for (const [name, uuid] of Object.entries(SEAT_UUIDS)) {
    assert(UUID_RE.test(uuid), `seat ${name}: constant uuid ${uuid} is not canonical`);
    const hexFromDump = byUuid.get(uuid);
    assert(hexFromDump, `seat ${name} (${uuid}) is not a member in the epoch-23 dump`);
    assert(
      hexFromDump === ENDPOINT_HEX[name],
      `seat ${name}: the dump's endpoint ${hexFromDump} != the constant ${ENDPOINT_HEX[name]}`,
    );
    seats[name] = { uuid, endpointHex: hexFromDump };
  }
  const records = sidecar?.leg_block?.records;
  assert(Array.isArray(records) && records.length > 0, "the ops sidecar carries no leg_block.records[]");
  const byId = new Map(records.map((r) => [r.grant_id, r]));
  const keys = {};
  for (const [role, grantId] of Object.entries(FORWARDING_RECORDS)) {
    const rec = byId.get(grantId);
    assert(rec, `the ops sidecar has no record ${grantId} (role ${role})`);
    const fps = rec.key_fingerprints ?? [];
    assert(fps.length === 1 && FP_RE.test(fps[0]), `record ${grantId}: expected one SHA256 key fingerprint, got ${JSON.stringify(fps)}`);
    keys[role] = { grant_id: grantId, fingerprint: fps[0], use_count: rec.use_count ?? null };
  }
  // The Checkpoint's second tier signs for frigg with the SAME three host
  // keys every forwarding record binds; the FULL binding lives in the
  // offline-verify output (the sidecar's `records[]` is a summary without
  // it), so read them off the counted record there and require exactly three.
  const verify = readJson(join(transcriptsDir, "M4-ops-verify-set-5.json"), (m) => { throw new Error(m); }, "verify-set-5");
  const countedFull = (verify?.records ?? []).find((r) => r.grant_id === FORWARDING_RECORDS.counted)
    ?? (verify?.records ?? []).find((r) => Array.isArray(r?.binding?.dest_hostkey_fingerprints) && r.binding.dest_hostkey_fingerprints.length === 3);
  const friggHostKeys = countedFull?.binding?.dest_hostkey_fingerprints ?? null;
  assert(
    Array.isArray(friggHostKeys) && friggHostKeys.length === 3 && friggHostKeys.every((f) => FP_RE.test(f)),
    `expected frigg's three host-key fingerprints in the verify-set output, got ${JSON.stringify(friggHostKeys)}`,
  );
  return { seats, keys, friggHostKeys, epoch: dump.epoch, seq: sidecar?.leg_block?.seq_after ?? null };
}

// --- mesh-log readers --------------------------------------------------------

/// One structured tracing line: the leading timestamp (epoch ms, or null
/// when the line has none), the `key=value` fields, and whether the line
/// carries the given event message (matched as a bare token, since a
/// `%`-message has no `key=`). ANSI is stripped first.
export function parseLogLine(raw) {
  const line = stripAnsi(raw);
  const tsMatch = TS_RE.exec(line);
  const tsMs = tsMatch ? Date.parse(tsMatch[1]) : null;
  return { line, tsMs: Number.isFinite(tsMs) ? tsMs : null, fields: parseTracingFields(line) };
}

/// Every line of a log slice, parsed, keeping only those that carry
/// `message` as a whole word (so `conn_closed` never matches inside a URL).
export function logLines(text, message) {
  const re = new RegExp(`(?:^|\\s)${message.replace(/[.*+?^${}()|[\\]\\\\]/g, "\\$&")}(?:$|\\s)`);
  const out = [];
  for (const raw of text.split("\n")) {
    if (raw.trim() === "") continue;
    if (!re.test(stripAnsi(raw))) continue;
    out.push(parseLogLine(raw));
  }
  return out;
}

/// The `reason=` field of a conn_closed line, read from the RAW line rather
/// than through `parseTracingFields`: a `peer_closed(code=2, reason="…")`
/// Display carries a space and an embedded `=`, which the generic key=value
/// splitter mangles into a truncated first half and a second `reason=`.
/// Everything from `reason=` to the end of the (single-line) event is the
/// value — `reason` is the last field the supervisor logs on these lines
/// (`:2734`, `:3848`).
export function closeReasonOf(line) {
  const m = /\breason=(.+)$/.exec(line);
  return m ? m[1].trim() : null;
}

/// The presence-connection `conn_registered` / `conn_closed` lines for a
/// peer HEX, in order. The supervisor logs `peer=<hex>` (not uuid) on both
/// (`supervisor.rs:2734`, `:3848`).
export function connEvents(text, peerHex) {
  assert(HEX32_RE.test(peerHex), `connEvents needs a 32-byte hex peer id, got ${JSON.stringify(peerHex)}`);
  const out = [];
  for (const kind of ["conn_registered", "conn_closed"]) {
    for (const l of logLines(text, kind)) {
      if (l.fields.peer !== peerHex) continue;
      out.push({ kind, tsMs: l.tsMs, direction: l.fields.direction ?? null, reason: kind === "conn_closed" ? closeReasonOf(l.line) : null, line: l.line });
    }
  }
  return out.sort((a, b) => (a.tsMs ?? 0) - (b.tsMs ?? 0));
}

/// The `path_report` telemetry for a peer HEX, in order: kind, smoothed RTT
/// (ms, or null for the `-` sentinel), relay url (or null), direction. One
/// per presence connection per keepalive tick (`supervisor.rs:3890-3920`).
export function pathReports(text, peerHex) {
  assert(HEX32_RE.test(peerHex), `pathReports needs a 32-byte hex peer id, got ${JSON.stringify(peerHex)}`);
  const out = [];
  for (const l of logLines(text, "path_report")) {
    if (l.fields.peer !== peerHex) continue;
    const rttRaw = l.fields.rtt_ms;
    const rtt = rttRaw == null || rttRaw === "-" ? null : Number(rttRaw);
    out.push({
      tsMs: l.tsMs,
      path_kind: l.fields.path_kind ?? null,
      rtt_ms: Number.isFinite(rtt) ? rtt : null,
      relay_url: l.fields.relay_url === "-" ? null : (l.fields.relay_url ?? null),
      direction: l.fields.direction ?? null,
    });
  }
  return out;
}

/// The dialer-side `agent forwarding stream accepted` lines for a TARGET
/// uuid, in order (`mesh_forward.rs:57-63` logs `peer_device_uuid=<uuid>`,
/// `path=<kind>`, `reused=<bool>`). One per stream OPEN; joined to the
/// stream's correlation id BY ORDER inside a bracket (the line carries no
/// correlation id).
export function streamOpens(text, peerUuid) {
  assert(UUID_RE.test(peerUuid), `streamOpens needs a canonical uuid, got ${JSON.stringify(peerUuid)}`);
  const out = [];
  for (const l of logLines(text, "agent forwarding stream accepted")) {
    if (l.fields.peer_device_uuid !== peerUuid) continue;
    const reused = l.fields.reused;
    assert(reused === "true" || reused === "false", `stream-open line has a non-boolean reused=${JSON.stringify(reused)}`);
    out.push({ tsMs: l.tsMs, path: l.fields.path ?? null, reused: reused === "true", line: l.line });
  }
  return out;
}

/// The dialer's ATTRIBUTED close line for a peer HEX with an application
/// close reason (`conn_closed … reason=peer_closed(code=<c>, reason=<r>)`,
/// `presence.rs:58`). Returns every such line for the peer, in order, with
/// the parsed code and inner reason BYTES.
export function attributedCloses(text, peerHex) {
  assert(HEX32_RE.test(peerHex), `attributedCloses needs a 32-byte hex peer id, got ${JSON.stringify(peerHex)}`);
  const out = [];
  for (const l of logLines(text, "conn_closed")) {
    if (l.fields.peer !== peerHex) continue;
    const m = /^peer_closed\(code=(\d+), reason="((?:[^"\\]|\\.)*)"\)$/.exec(closeReasonOf(l.line) ?? "");
    if (!m) continue;
    out.push({ tsMs: l.tsMs, code: Number(m[1]), reason: JSON.parse(`"${m[2]}"`), direction: l.fields.direction ?? null, line: l.line });
  }
  return out;
}

// --- the cross-chain join ----------------------------------------------------

/// The G5 label rule, restated from `g5.rs:1586-1596` for the fleet: a sign
/// on an ALREADY-ACCEPTED stream (`request_index > 0`) is `accepted` (WARM,
/// the only population the bracket reads); the FIRST request on a stream
/// whose open line says the peer was dialed (`reused=false`) is `cold`; the
/// first request on a stream opened over an existing connection
/// (`reused=true`) is `fresh`.
export function labelFor(requestIndex, reused) {
  if (requestIndex > 0) return "accepted";
  return reused ? "fresh" : "cold";
}

/// Join the dialing seat's forwarded sign rows to the key-holding seat's
/// served rows on (correlation_id, request_index) — the direction-aware
/// match decision 8 makes assertable across two chains. Returns
/// `[{dialed, served}]` in dialed order; a dialed row with no served twin,
/// a served row with no dialed twin, or a duplicate key is a throw (the
/// caller turns it into the criterion's red). `pred` selects which rows on
/// each side participate (e.g. served signs only).
export function joinRK(dialedRows, servedRows) {
  const keyOf = (r) => `${r.correlation_id}#${r.request_index}`;
  const dialedByKey = new Map();
  for (const r of dialedRows) {
    assert(typeof r.correlation_id === "string" && r.correlation_id !== "", `a dialed row without a correlation_id (seq ${r.sequence})`);
    assert(Number.isInteger(r.request_index), `a dialed row without an integer request_index (seq ${r.sequence})`);
    const k = keyOf(r);
    assert(!dialedByKey.has(k), `two dialed rows share (${k}) — the join is not 1:1`);
    dialedByKey.set(k, r);
  }
  const servedByKey = new Map();
  for (const r of servedRows) {
    assert(typeof r.correlation_id === "string" && r.correlation_id !== "", `a served row without a correlation_id (seq ${r.sequence})`);
    assert(Number.isInteger(r.request_index), `a served row without an integer request_index (seq ${r.sequence})`);
    const k = keyOf(r);
    assert(!servedByKey.has(k), `two served rows share (${k}) — the join is not 1:1`);
    servedByKey.set(k, r);
  }
  const pairs = [];
  for (const [k, dialed] of dialedByKey) {
    const served = servedByKey.get(k);
    assert(served, `dialed (${k}) has no served twin on the key-holding seat`);
    pairs.push({ dialed, served });
  }
  for (const k of servedByKey.keys()) {
    assert(dialedByKey.has(k), `served (${k}) has no dialed twin on the dialing seat`);
  }
  return pairs;
}

/// The guard F2 exists for: a harvest read by a pre-4.6 test-client renders
/// no `presenting_endpoint_id` KEY on the two agent kinds, so it cannot
/// witness a served close row's attribution. Every such row must carry the
/// key (even empty). Throws on the first that does not.
export function requireDecoded(rows) {
  for (const r of rows) {
    if (r.event_kind !== "agent.request" && r.event_kind !== "agent.connection_closed") continue;
    assert(
      r.payload != null && Object.hasOwn(r.payload, "presenting_endpoint_id"),
      `row ${r.sequence} (${r.event_kind}) has no presenting_endpoint_id key — the harvest was read by a pre-4.6 test-client (gortyn/4.6 C-a1)`,
    );
  }
}

// --- the M4.6 partition (the m34 checks, re-keyed to this prefix) ------------

/// A seat/leg sidecar in the m34 shape, re-validated for `M4.6-*`
/// (`checkSeatSidecar` in the m34 validator hard-codes `M3\.4`).
export function checkSeatSidecar46(run, fail, label) {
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
  if (!Array.isArray(run.evidence_files) || run.evidence_files.length === 0
    || !run.evidence_files.every((f) => typeof f === "string" && /^M4\.6-[A-Za-z0-9][A-Za-z0-9._-]*$/.test(f))) {
    fail(`${label} sidecar evidence_files must be a non-empty list of M4.6-* names`);
  }
  return { head };
}

/// One root over the exact file set (the m34 rule): each file hashed before
/// its name is framed, sorted names.
export function evidenceContentRoot(dir, names) {
  const root = createHash("sha256");
  for (const name of [...names].sort()) {
    const fileHash = createHash("sha256").update(readFileSync(join(dir, name))).digest("hex");
    root.update(name); root.update("\0"); root.update(fileHash); root.update("\n");
  }
  return root.digest("hex");
}

/// Every `M4.6-*` payload on disk is claimed by exactly ONE sidecar; a
/// sidecar never claims another sidecar or a name outside the payload set.
/// `witnesses` (e.g. the mesh-log slices and the pins file) stand outside
/// the partition, read directly by the record. Returns the sorted payload
/// set. `sidecars` maps sidecar filename → its parsed object; the M4-ops
/// files are NOT part of the M4.6 partition (they are the fleet-ops record's,
/// lifted whole).
export function checkPartition(dir, sidecars, witnesses, fail) {
  const witnessSet = new Set(witnesses);
  const onDisk = readdirSync(dir)
    .filter((f) => f.startsWith(`${PREFIX}-`) && !witnessSet.has(f))
    .sort();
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
      if (witnessSet.has(f)) { fail(`${name} claims the witness ${f} as a payload`); continue; }
      if (!payloadSet.has(f)) fail(`${name} claims ${f}, which is outside the payload set`);
      if (owners.has(f)) fail(`${f} is claimed by both ${owners.get(f)} and ${name}`);
      owners.set(f, name);
      if (!existsSync(join(dir, f))) fail(`${name} claims ${f}, which is not on disk`);
    }
  }
  for (const f of payloads) if (!owners.has(f)) fail(`${f} is on disk but claimed by no sidecar`);
  return payloads;
}

// --- self-test ---------------------------------------------------------------

function selfTest() {
  let checks = 0;

  // parseLogLine: the leading timestamp and the fields, ANSI stripped.
  {
    const l = parseLogLine("2026-09-21T18:38:45.330776Z DEBUG mesh: path_report peer=abc direction=we_dialed path_kind=direct rtt_ms=1.2 relay_url=-");
    assert.equal(l.fields.peer, "abc"); checks++;
    assert.equal(l.fields.path_kind, "direct"); checks++;
    assert.equal(l.tsMs, Date.parse("2026-09-21T18:38:45.330776Z")); checks++;
    const painted = parseLogLine("2026-09-21T18:38:45.330776Z \x1b[2mDEBUG\x1b[0m mesh: \x1b[3mpath_kind\x1b[0m\x1b[2m=\x1b[0mdirect");
    assert.equal(painted.fields.path_kind, "direct"); checks++;
  }

  const K_HEX = ENDPOINT_HEX["odin-dev"];
  const K_UUID = SEAT_UUIDS["odin-dev"];
  const ts = (s) => `2026-09-21T18:${s}Z`;

  // pathReports: only the peer's lines, `-` → null, kinds preserved.
  {
    const text = [
      `${ts("00:00.000000")} DEBUG mesh: path_report peer=${K_HEX} direction=we_dialed path_kind=direct rtt_ms=1.4 relay_url=-`,
      `${ts("00:05.000000")} DEBUG mesh: path_report peer=${ENDPOINT_HEX.frigg} direction=we_dialed path_kind=relay rtt_ms=20.0 relay_url=https://fsn1`,
      `${ts("00:10.000000")} DEBUG mesh: path_report peer=${K_HEX} direction=we_dialed path_kind=direct rtt_ms=- relay_url=-`,
    ].join("\n");
    const pr = pathReports(text, K_HEX);
    assert.equal(pr.length, 2); checks++;
    assert.equal(pr[0].rtt_ms, 1.4); checks++;
    assert.equal(pr[1].rtt_ms, null, "the `-` sentinel is null"); checks++;
    assert.equal(pr[0].path_kind, "direct"); checks++;
    assert.equal(pathReports(text, ENDPOINT_HEX.frigg)[0].relay_url, "https://fsn1"); checks++;
  }

  // connEvents + attributedCloses: registered/closed for the peer, the
  // application-close reason parsed to code + bytes.
  {
    const text = [
      `${ts("00:00.000000")} INFO mesh: conn_registered peer=${K_HEX} direction=we_dialed`,
      `${ts("00:30.000000")} INFO mesh: conn_closed peer=${K_HEX} direction=we_dialed reason=peer_closed(code=2, reason="grant-revoked")`,
      `${ts("00:31.000000")} INFO mesh: conn_closed peer=${ENDPOINT_HEX.frigg} direction=we_dialed reason=keepalive_timeout`,
    ].join("\n");
    const ce = connEvents(text, K_HEX);
    assert.equal(ce.length, 2); checks++;
    assert.equal(ce[0].kind, "conn_registered"); checks++;
    const ac = attributedCloses(text, K_HEX);
    assert.equal(ac.length, 1); checks++;
    assert.equal(ac[0].code, 2); checks++;
    assert.equal(ac[0].reason, "grant-revoked"); checks++;
    assert.equal(attributedCloses(text, ENDPOINT_HEX.frigg).length, 0, "a non-application close is not attributed"); checks++;
  }

  // streamOpens: ordered, reused parsed as boolean, non-boolean refused.
  {
    const text = [
      `${ts("00:00.000000")} DEBUG mesh: agent forwarding stream accepted peer_device_uuid=${K_UUID} path=direct reused=false`,
      `${ts("00:01.000000")} DEBUG mesh: agent forwarding stream accepted peer_device_uuid=${K_UUID} path=direct reused=true`,
    ].join("\n");
    const so = streamOpens(text, K_UUID);
    assert.deepEqual(so.map((s) => s.reused), [false, true]); checks++;
    assert.throws(
      () => streamOpens(`${ts("00:00.000000")} DEBUG mesh: agent forwarding stream accepted peer_device_uuid=${K_UUID} path=direct reused=maybe`, K_UUID),
      /non-boolean reused/,
    ); checks++;
  }

  // labelFor: the g5.rs rule.
  assert.equal(labelFor(1, true), "accepted"); checks++;
  assert.equal(labelFor(3, false), "accepted", "index dominates"); checks++;
  assert.equal(labelFor(0, false), "cold"); checks++;
  assert.equal(labelFor(0, true), "fresh"); checks++;

  // joinRK: 1:1 on (correlation, index); a missing or duplicate twin refuses.
  {
    const dialed = [
      { sequence: 1, correlation_id: "c1", request_index: 0 },
      { sequence: 2, correlation_id: "c1", request_index: 1 },
    ];
    const served = [
      { sequence: 10, correlation_id: "c1", request_index: 1 },
      { sequence: 11, correlation_id: "c1", request_index: 0 },
    ];
    const pairs = joinRK(dialed, served);
    assert.equal(pairs.length, 2); checks++;
    assert.equal(pairs[0].dialed.request_index, pairs[0].served.request_index); checks++;
    assert.throws(() => joinRK(dialed, [served[0]]), /no served twin/); checks++;
    assert.throws(() => joinRK([dialed[0]], served), /no dialed twin/); checks++;
    assert.throws(() => joinRK([dialed[0], dialed[0]], [served[1]]), /not 1:1/); checks++;
  }

  // requireDecoded: a row without the key is a pre-4.6 harvest.
  {
    const ok = [{ sequence: 1, event_kind: "agent.request", payload: { presenting_endpoint_id: "" } }];
    requireDecoded(ok); checks++;
    assert.throws(
      () => requireDecoded([{ sequence: 2, event_kind: "agent.connection_closed", payload: { reason: "eof" } }]),
      /pre-4.6 test-client/,
    ); checks++;
    // A non-agent row is exempt.
    requireDecoded([{ sequence: 3, event_kind: "grant.allowed", payload: {} }]); checks++;
  }

  console.log(`m46-common self-test: ${checks} checks, OK`);
}

const isMain = process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1];
if (isMain) {
  if (process.argv.includes("--self-test")) { selfTest(); }
  else { console.error("m46-common.mjs is an import-only module; run --self-test to exercise it"); process.exit(2); }
}
