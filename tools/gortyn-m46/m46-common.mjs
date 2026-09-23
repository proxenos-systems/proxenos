#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/4.6 S7a — the shared primitives for the M4.6 real-fleet close:
// the fleet facts (seat uuids, endpoint hexes, the seq-5 forwarding records,
// frigg's host keys, the epoch-23 membership), the microsecond timestamp
// reader every window uses, the mesh-log readers (`conn_registered` /
// `conn_closed`, `path_report`, the dialer's `agent forwarding stream
// accepted`, the attributed `peer_closed(...)` close) and the windowed slice
// the drivers commit, the forwarded-stream grouping the legs judge (one
// stream = one `correlation_id`; OpenSSH sends `session-bind` FIRST, then the
// identities request, then the sign, so a stream's rows are read by message
// type, never by a fixed index), the (correlation_id, request_index) join
// decision 8 makes assertable across two chains, the verdict pairing (the
// ssh-signing verdict nearest before a served sign FOR THE SAME REQUESTER),
// the G5 label rule restated from `g5.rs:1586-1596`, the harvest-decoded
// guard (a pre-4.6 test-client omits `presenting_endpoint_id` — F2), the
// chain-tail read the bookmarks use, and the `M4.6-` sidecar / partition /
// content-root checks (the m34 validator hard-codes `M3\.4`, so these are
// re-implemented here rather than editing a landed instrument).
//
// Every parser is a PURE function over text or rows so `--self-test` proves
// it without the fleet. The seat facts are LOADED from the committed
// `M4-ops-*` transcripts and cross-checked against the constants below, so a
// drift in either reds rather than a silent wrong uuid.
//
// Zero-dependency; node >= 18. Import-only apart from `--self-test`.

import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import {
  appendFileSync, closeSync, existsSync, lstatSync, mkdtempSync, openSync, readFileSync, readSync, readdirSync, realpathSync,
  rmSync, statSync, writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { parseTracingFields, runArgv, stripAnsi } from "../gortyn-m24/common.mjs";
import { SHA, nearestRank, readJson } from "../gortyn-evidence/g1-criteria.mjs";
import { pageArgv } from "../gortyn-m34/harvest-m34.mjs";

export { nearestRank };

export const PREFIX = "M4.6";

/// Whether the module at `metaUrl` is the process's entry point. node
/// resolves the main module's symlinks for `import.meta.url` but leaves
/// `argv[1]` as typed, so a naive `fileURLToPath(import.meta.url) ===
/// argv[1]` is FALSE when a tool is run through a symlinked path — on Fedora
/// Atomic `/home` → `/var/home`, so every tool invoked as `/home/…` on odin
/// would exit 0 having done nothing (the fleet-execution lens, executed).
export function isMain(metaUrl) {
  const argv1 = process.argv[1];
  if (!argv1) return false;
  try { return realpathSync(argv1) === fileURLToPath(metaUrl); } catch { return false; }
}

/// The fleet at epoch 23 / grant seq 5, as the fleet-ops window left it
/// (`docs/prds/gortyn/results/M4-fleet-ops.md`). The constants are the
/// human-readable half; `loadFleetFacts` re-reads them from the committed
/// dump + ops sidecar and refuses a disagreement, so neither can drift
/// unobserved. R dials, K holds the keys, T is the `.mesh` target. X, the
/// detach subject, is the stopped scratch seat `odin` on the odin box: a
/// MEMBER at epoch 23 (so a refusal of it reads `no_matching_grant`, never
/// `peer_not_member`) that no seq-5 record names; ceremony A names it as the
/// detach record's requester and ceremony B tombstones it. Its uuid is a
/// recorded INPUT (the P4-55b driver record), checked against the dump.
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
/// The seq-5 forwarding records, by the role each leg uses, with the seat
/// that holds the key and the one requester each names. `loadFleetFacts`
/// re-reads all of it from the ops sidecar's `records[]`.
export const FORWARDING_RECORDS = {
  counted: { grant_id: "agent-fwd-odin-dev-from-mac-dev-counted", seat: "odin-dev", requester: "mac-dev" },
  control: { grant_id: "agent-fwd-odin-dev-from-mac-dev-control", seat: "odin-dev", requester: "mac-dev" },
  demo: { grant_id: "agent-fwd-odin-dev-from-mac-dev-demo", seat: "odin-dev", requester: "mac-dev" },
  second_tier: { grant_id: "agent-fwd-mac-dev-from-odin-dev", seat: "mac-dev", requester: "odin-dev" },
};
/// Ceremony A's one addition (plan §Ceremonies): the detach leg's record, at
/// seat odin-dev, requester X. Not in any committed set yet — the ceremony
/// artifacts carry it.
export const DETACH_GRANT_ID = "agent-fwd-odin-dev-from-odin-detach";

export const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
export const HEX32_RE = /^[0-9a-f]{64}$/;
export const FP_RE = /^SHA256:[A-Za-z0-9+/]{43}$/;

export const SSH_AGENTC_REQUEST_IDENTITIES = 11;
export const SSH_AGENTC_SIGN_REQUEST = 13;
/// `session-bind@openssh.com` rides SSH_AGENTC_EXTENSION. OpenSSH >= 8.9
/// sends it BEFORE the identities request on every agent connection it
/// authenticates with, and the forwarding door crosses a VERIFIED bind
/// (`forward.rs` `crossing_reply`) — so on the fleet a stream is
/// bind (index 0) → identities (1) → sign (2), closing with `requests: 3`
/// (the M4-ops positive control's rows show the same order on the local door).
export const SSH_AGENTC_EXTENSION = 27;
/// OpenSSH's final userauth failure, `Permission denied (<methods>)`, with
/// publickey among the methods. The list is the SERVER's: frigg's sshd
/// answers `(publickey,gssapi-keyex,gssapi-with-mic,password)`, so a literal
/// `(publickey)` matched only the self-tests' canned line (S7c, 2026-09-23 —
/// the omission dial's own stderr showed the fleet form before the twin ran).
export const PUBLICKEY_DENIED_RE = /Permission denied \((?:[\w-]+,)*publickey(?:,[\w-]+)*\)/;

// --- time --------------------------------------------------------------------

const ISO_Z_RE = /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2}):(\d{2})(?:\.(\d{1,9}))?Z$/;

/// An RFC 3339 `…Z` timestamp as integer MICROSECONDS since the epoch, or
/// null. `Date.parse` truncates to milliseconds, which cannot order a row
/// against a log line inside one millisecond; the audit rows carry µs (macOS)
/// or ns (Linux) and tracing prints µs, so every window here compares µs.
export function isoUs(s) {
  if (typeof s !== "string") return null;
  const m = ISO_Z_RE.exec(s);
  if (!m) return null;
  const ms = Date.UTC(+m[1], +m[2] - 1, +m[3], +m[4], +m[5], +m[6]);
  if (!Number.isFinite(ms)) return null;
  const frac = (m[7] ?? "").padEnd(6, "0").slice(0, 6);
  return ms * 1000 + Number(frac);
}

/// The wall clock as an ISO `…Z` string with MICROSECOND digits — the stamp
/// every driver writes, so a stamp and the rows it brackets (same host) order
/// exactly. The sub-ms digits come from the monotonic clock, anchored to
/// `Date.now()` and RE-anchored whenever the two drift apart by more than
/// 1 ms: the monotonic clock does not follow an NTP slew, and proxd stamps
/// its rows with the wall clock, so an unanchored stamp would walk away from
/// the rows it brackets over a long series. A re-anchor can step back by at
/// most ~2 ms, far inside any ssh invocation it brackets.
let wallMinusMonoMs = null;
export function nowIsoUs() {
  const mono = performance.now();
  const offset = Date.now() - mono;
  if (wallMinusMonoMs == null || Math.abs(offset - wallMinusMonoMs) > 1) wallMinusMonoMs = offset;
  const us = Math.round((mono + wallMinusMonoMs) * 1000);
  const ms = Math.floor(us / 1000);
  return `${new Date(ms).toISOString().slice(0, 19)}.${String(us % 1_000_000).padStart(6, "0")}Z`;
}

/// A one-shot leg must never lose its record to a ^C or a dropped ssh
/// session. The listener keeps node alive through SIGINT/SIGTERM/SIGHUP (the
/// default action would kill it on the spot, record unwritten): a synchronous
/// child that shares the terminal's process group (ssh, `recipe launch`) dies
/// with the signal and returns, and the driver records that as the outcome;
/// an async driver's `onSignal` flushes its record and exits. `state.signal`
/// names the first signal seen.
export function trapSignals(onSignal = null) {
  const state = { signal: null };
  const handler = (sig) => {
    if (state.signal != null) return;
    state.signal = sig;
    if (onSignal) onSignal(sig);
  };
  const signals = ["SIGINT", "SIGTERM", "SIGHUP"];
  for (const sig of signals) process.on(sig, handler);
  state.dispose = () => { for (const sig of signals) process.off(sig, handler); };
  return state;
}

// --- fleet facts -------------------------------------------------------------

/// Load and cross-check the fleet facts from the committed fleet-ops
/// transcripts: `M4-ops-dump-epoch23.json` (the membership: uuid ↔ endpoint),
/// `M4-ops-sidecar.json` (`leg_block.records[]`: key fingerprints, seats,
/// requesters, budgets) and `M4-ops-verify-set-5.json` (the full bindings —
/// the destination host keys). Every constant above must agree with the
/// files; a disagreement is thrown, not warned.
export function loadFleetFacts(transcriptsDir) {
  const thrower = (m) => { throw new Error(m); };
  const dump = readJson(join(transcriptsDir, "M4-ops-dump-epoch23.json"), thrower, "epoch-23 dump");
  const sidecar = readJson(join(transcriptsDir, "M4-ops-sidecar.json"), thrower, "ops sidecar");
  const verify = readJson(join(transcriptsDir, "M4-ops-verify-set-5.json"), thrower, "verify-set-5");
  assert.equal(dump.epoch, 23, `the dump is epoch ${dump.epoch}, not 23`);
  assert.equal(sidecar?.leg_block?.seq_after, 5, `the ops sidecar leaves seq ${sidecar?.leg_block?.seq_after}, not 5`);
  assert.equal(verify.seq, 5, `the verify-set output is seq ${verify.seq}, not 5`);
  const members = new Map((dump.members ?? []).map((m) => [m.device_uuid, m.endpoint_id]));
  assert.equal(members.size, 9, `the epoch-23 dump lists ${members.size} members, not 9`);
  const seats = {};
  for (const [name, uuid] of Object.entries(SEAT_UUIDS)) {
    assert(UUID_RE.test(uuid), `seat ${name}: constant uuid ${uuid} is not canonical`);
    const hexFromDump = members.get(uuid);
    assert(hexFromDump, `seat ${name} (${uuid}) is not a member in the epoch-23 dump`);
    assert.equal(hexFromDump, ENDPOINT_HEX[name], `seat ${name}: the dump's endpoint ${hexFromDump} != the constant ${ENDPOINT_HEX[name]}`);
    seats[name] = { uuid, endpointHex: hexFromDump };
  }
  const records = sidecar.leg_block.records;
  assert(Array.isArray(records) && records.length > 0, "the ops sidecar carries no leg_block.records[]");
  const byId = new Map(records.map((r) => [r.grant_id, r]));
  const fullById = new Map((verify.records ?? []).map((r) => [r.grant_id, r]));
  const keys = {};
  let friggHostKeys = null;
  for (const [role, want] of Object.entries(FORWARDING_RECORDS)) {
    const rec = byId.get(want.grant_id);
    assert(rec, `the ops sidecar has no record ${want.grant_id} (role ${role})`);
    const fps = rec.key_fingerprints ?? [];
    assert(fps.length === 1 && FP_RE.test(fps[0]), `record ${want.grant_id}: expected one SHA256 key fingerprint, got ${JSON.stringify(fps)}`);
    assert.equal(rec.seat_device_uuid, SEAT_UUIDS[want.seat], `record ${want.grant_id}: seat ${rec.seat_device_uuid}, expected ${want.seat}`);
    assert.deepEqual(rec.requester_device_uuids, [SEAT_UUIDS[want.requester]], `record ${want.grant_id}: requesters ${JSON.stringify(rec.requester_device_uuids)}, expected [${want.requester}]`);
    // Every forwarding record binds its destination to frigg's three host
    // keys — read from the FULL binding (the sidecar's rows are a summary).
    const dest = fullById.get(want.grant_id)?.binding?.dest_hostkey_fingerprints;
    assert(Array.isArray(dest) && dest.length === 3 && dest.every((f) => FP_RE.test(f)), `record ${want.grant_id}: expected three destination host keys in the verify-set output, got ${JSON.stringify(dest)}`);
    if (friggHostKeys == null) friggHostKeys = [...dest];
    assert.deepEqual(dest, friggHostKeys, `record ${want.grant_id} binds different destination keys from the others`);
    keys[role] = { grant_id: want.grant_id, fingerprint: fps[0], use_count: rec.use_count ?? null };
  }
  return { seats, keys, friggHostKeys, members, epoch: dump.epoch, seq: sidecar.leg_block.seq_after };
}

// --- mesh-log readers --------------------------------------------------------

/// The tracing timestamp of a `tracing_subscriber::fmt()` line: the first
/// RFC 3339 `…Z` token at a word boundary. A journald `-o short-iso-precise`
/// prefix (`…+00:00 host unit[pid]:`) carries an offset, not a `Z`, so the
/// daemon's own stamp after it is the one read.
const TS_TOKEN_RE = /(?:^|\s)(\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2}(?:\.\d{1,9})?Z)(?=\s)/;

/// One structured tracing line: the timestamp (µs, or null when the line has
/// none), the `key=value` fields, the ANSI-stripped text.
export function parseLogLine(raw) {
  const line = stripAnsi(raw);
  const ts = TS_TOKEN_RE.exec(line);
  return { line, tsUs: ts ? isoUs(ts[1]) : null, fields: parseTracingFields(line) };
}

const escapeRe = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/// Every line of a log text carrying `message` as a whole whitespace-bounded
/// token (so `conn_closed` never matches inside a URL), parsed, in log order.
export function logLines(text, message) {
  const re = new RegExp(`(?:^|\\s)${escapeRe(message)}(?:$|\\s)`);
  const out = [];
  for (const raw of text.split("\n")) {
    if (raw.trim() === "") continue;
    if (!re.test(stripAnsi(raw))) continue;
    out.push(parseLogLine(raw));
  }
  return out;
}

/// The lines of a log text whose timestamp lies in [loUs, hiUs], verbatim, in
/// order — the windowed slice a driver commits and the window a check reads.
/// A line without a timestamp (a wrapped continuation) is dropped: nothing
/// here reads one, and an undated line cannot be placed in a window.
export function windowLines(text, loUs, hiUs) {
  const out = [];
  for (const raw of text.split("\n")) {
    if (raw.trim() === "") continue;
    const { tsUs } = parseLogLine(raw);
    if (tsUs != null && tsUs >= loUs && tsUs <= hiUs) out.push(raw);
  }
  return out.length ? `${out.join("\n")}\n` : "";
}

/// The `reason=` field of a conn_closed line, read from the RAW line rather
/// than through `parseTracingFields`: a `peer_closed(code=2, reason="…")`
/// Display carries a space and an embedded `=`, which the generic key=value
/// splitter mangles into a truncated first half and a second `reason=`.
/// Everything from the first `reason=` to the end of the (single-line) event
/// is the value — `reason` is the last field the supervisor logs on these
/// lines (`supervisor.rs:2730`, `:3848-3853`).
export function closeReasonOf(line) {
  const m = /\breason=(.+)$/.exec(line);
  return m ? m[1].trim() : null;
}

/// The `conn_registered` / `conn_closed` lines for a peer HEX, in LOG order
/// (one pass — a timestamp tie never reorders them). The supervisor logs
/// both for EVERY connection kind (presence and tenant) with `peer=<hex>`.
export function connEvents(text, peerHex) {
  assert(HEX32_RE.test(peerHex), `connEvents needs a 32-byte hex peer id, got ${JSON.stringify(peerHex)}`);
  const out = [];
  for (const raw of text.split("\n")) {
    if (raw.trim() === "") continue;
    const stripped = stripAnsi(raw);
    const kind = /(?:^|\s)conn_registered(?:$|\s)/.test(stripped) ? "conn_registered"
      : /(?:^|\s)conn_closed(?:$|\s)/.test(stripped) ? "conn_closed" : null;
    if (kind == null) continue;
    const l = parseLogLine(raw);
    if (l.fields.peer !== peerHex) continue;
    out.push({ kind, tsUs: l.tsUs, direction: l.fields.direction ?? null, reason: kind === "conn_closed" ? closeReasonOf(l.line) : null, line: l.line });
  }
  return out;
}

/// The `path_report` telemetry for a peer HEX, in order: kind, smoothed RTT
/// (ms, or null for the `-` sentinel), relay url (or null), direction. One
/// per PRESENCE connection per keepalive tick (`supervisor.rs:3905-3918`); it
/// names no connection kind, so it is the per-peer proxy the plan discloses.
export function pathReports(text, peerHex) {
  assert(HEX32_RE.test(peerHex), `pathReports needs a 32-byte hex peer id, got ${JSON.stringify(peerHex)}`);
  const out = [];
  for (const l of logLines(text, "path_report")) {
    if (l.fields.peer !== peerHex) continue;
    const rttRaw = l.fields.rtt_ms;
    const rtt = rttRaw == null || rttRaw === "-" ? null : Number(rttRaw);
    out.push({
      tsUs: l.tsUs,
      path_kind: l.fields.path_kind ?? null,
      rtt_ms: Number.isFinite(rtt) ? rtt : null,
      relay_url: l.fields.relay_url === "-" ? null : (l.fields.relay_url ?? null),
      direction: l.fields.direction ?? null,
    });
  }
  return out;
}

/// A warm G5 sample's path term is the nearest `path_report` at-or-before
/// it, no older than this (the plan's 15 s). The G5 pilot gates the report
/// cadence on the same number, so a pilot GO means no sample can go without
/// a path term.
export const PATH_LOOKBACK_US = 15_000_000;

/// The ICMP cross-check the G5 validation and its pilot share: the median
/// `path_report` RTT (ms values) against the median `time=` of a ping
/// series, within max(1 ms, 25 % of the ping median). Medians are null when
/// a side has no samples; `agrees` is false then.
///
/// `steady` bounds every report, not just the median: each one must lie
/// within the same tolerance of the path median. A median check alone lets
/// a jump in the smoothed RTT through when it covers under half the reports,
/// and a jumped report inflates its samples' path term, which lowers
/// `p95(added − path RTT)` in the gate's favour. S7b saw exactly that on R:
/// R's estimate of K's presence connection took intermittent multi-second
/// samples (the EWMA reading 4 → 849 ms) while K's estimate of the same
/// connection held at ~4 ms.
export function icmpCrossCheck(pathRttsMs, pingText) {
  const pings = [...pingText.matchAll(/time[=<]([0-9.]+)\s*ms/g)].map((m) => Math.round(Number(m[1]) * 1000));
  const pathUs = pathRttsMs.map((v) => v * 1000);
  const pathMedian = nearestRank(pathUs, 0.5);
  const pingMedian = nearestRank(pings, 0.5);
  const path_median_us = pathMedian == null ? null : Math.round(pathMedian);
  const ping_median_us = pingMedian == null ? null : Math.round(pingMedian);
  const tolerance_us = ping_median_us == null ? null : Math.max(1000, Math.round(0.25 * ping_median_us));
  const agrees = path_median_us != null && ping_median_us != null && Math.abs(path_median_us - ping_median_us) <= tolerance_us;
  const path_max_dev_us = path_median_us == null ? null : Math.round(Math.max(...pathUs.map((v) => Math.abs(v - path_median_us))));
  const steady = path_max_dev_us != null && tolerance_us != null && path_max_dev_us <= tolerance_us;
  return { path_n: pathRttsMs.length, ping_n: pings.length, path_median_us, ping_median_us, tolerance_us, agrees, path_max_dev_us, steady };
}

/// Reads only what a log gains after `start` (its size when the tail was
/// taken) — a driver watching for its own lines never re-reads the earlier
/// log. A truncated or rotated file reads as empty.
export function fileTail(path) {
  const start = existsSync(path) ? statSync(path).size : 0;
  return {
    start,
    since(offset) {
      const size = statSync(path).size;
      if (size <= offset) return "";
      const fd = openSync(path, "r");
      try {
        const buf = Buffer.alloc(size - offset);
        readSync(fd, buf, 0, buf.length, offset);
        return buf.toString("utf8");
      } finally { closeSync(fd); }
    },
    all: () => readFileSync(path, "utf8"),
  };
}

/// The dialer's `agent forwarding stream accepted` lines for a TARGET uuid,
/// in order (`mesh_forward.rs:59-65`: DEBUG, target `mesh`,
/// `peer_device_uuid=<uuid> path=<kind> reused=<bool>`). One per stream
/// OPEN; the line carries no correlation id, so a check joins them to the
/// streams BY ORDER inside a window and refuses a count mismatch.
export function streamOpens(text, peerUuid) {
  assert(UUID_RE.test(peerUuid), `streamOpens needs a canonical uuid, got ${JSON.stringify(peerUuid)}`);
  const out = [];
  for (const l of logLines(text, "agent forwarding stream accepted")) {
    if (l.fields.peer_device_uuid !== peerUuid) continue;
    const reused = l.fields.reused;
    assert(reused === "true" || reused === "false", `stream-open line has a non-boolean reused=${JSON.stringify(reused)}`);
    out.push({ tsUs: l.tsUs, path: l.fields.path ?? null, reused: reused === "true", line: l.line });
  }
  return out;
}

/// The dialer's ATTRIBUTED close lines for a peer HEX: `conn_closed …
/// reason=peer_closed(code=<c>, reason="<r>")` (`presence.rs` `GoneReason`
/// Display, the reason `{:?}`-quoted). Every such line, in order, with the
/// code, the inner reason BYTES and the raw reason text. A seat's OWN
/// teardown (`reason=revoked`, `reason=grant_revoked`) is not attributed.
export function attributedCloses(text, peerHex) {
  assert(HEX32_RE.test(peerHex), `attributedCloses needs a 32-byte hex peer id, got ${JSON.stringify(peerHex)}`);
  const out = [];
  for (const e of connEvents(text, peerHex)) {
    if (e.kind !== "conn_closed") continue;
    const m = /^peer_closed\(code=(\d+), reason="((?:[^"\\]|\\.)*)"\)$/.exec(e.reason ?? "");
    if (!m) continue;
    let reason;
    try { reason = JSON.parse(`"${m[2]}"`); } catch { reason = m[2]; }
    out.push({ tsUs: e.tsUs, code: Number(m[1]), reason, raw: e.reason, direction: e.direction, line: e.line });
  }
  return out;
}

// --- the forwarded streams ---------------------------------------------------

/// The G5 label rule, restated from `g5.rs:1586-1596` for the fleet: a
/// request on an ALREADY-ACCEPTED stream (`request_index > 0`) is `accepted`
/// (WARM, the only population the bracket reads); the stream-OPENING request
/// (index 0 — on the fleet the session-bind) on a stream whose open line says
/// the peer was dialed (`reused=false`) is `cold`; one opened over an
/// existing connection (`reused=true`) is `fresh`.
export function labelFor(requestIndex, reused) {
  if (requestIndex > 0) return "accepted";
  return reused ? "fresh" : "cold";
}

/// The forwarded streams of one seat's rows in one `direction` ("dialed" |
/// "served"), keyed by `correlation_id`, in first-appearance order: each
/// `{correlation_id, requests: [agent.request rows in chain order], close:
/// the agent.connection_closed row | null, first_seq, last_seq}`. A stream
/// with two close rows is refused (one stream closes once).
export function streamsOf(rows, direction) {
  const byC = new Map();
  for (const r of rows) {
    if (r.event_kind !== "agent.request" && r.event_kind !== "agent.connection_closed") continue;
    const p = r.payload ?? {};
    if (p.direction !== direction) continue;
    const c = p.correlation_id;
    if (typeof c !== "string" || c === "") continue;
    let s = byC.get(c);
    if (!s) { s = { correlation_id: c, requests: [], close: null, first_seq: r.sequence, last_seq: r.sequence }; byC.set(c, s); }
    if (r.event_kind === "agent.request") s.requests.push(r);
    else {
      assert(s.close == null, `stream ${c} (${direction}) has two close rows (${s.close?.sequence}, ${r.sequence})`);
      s.close = r;
    }
    s.last_seq = r.sequence;
  }
  return [...byC.values()];
}

/// A stream's rows by message type: the bind (27), identities (11) and sign
/// (13) rows, and whether every crossed index is present exactly once from 0
/// (a lost row is a refusal, not a gap — the m34 connections() rule).
export function streamShape(stream) {
  const byType = (t) => stream.requests.filter((r) => r.payload.message_type === t);
  const indices = stream.requests.map((r) => r.payload.request_index).filter((i) => i != null).sort((a, b) => a - b);
  const contiguous = indices.every((v, i) => v === i);
  return { bind: byType(SSH_AGENTC_EXTENSION), identities: byType(SSH_AGENTC_REQUEST_IDENTITIES), sign: byType(SSH_AGENTC_SIGN_REQUEST), indices, contiguous };
}

/// Join the dialing seat's rows to the key-holding seat's rows on
/// (correlation_id, request_index) — the direction-aware match decision 8
/// makes assertable across two chains. Returns `[{dialed, served}]` in dialed
/// order; a dialed row with no served twin, a served row with no dialed twin,
/// or a duplicate key is a throw (the caller turns it into the criterion's
/// red).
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

/// The ssh-signing VERDICT of a served forwarded sign row on the key-holding
/// seat: the nearest `grant.allowed` / `grant.denied` of class `ssh-signing`
/// BEFORE it that names the same requester (`peer_device_uuid`), provided no
/// other sign row from that requester, and no boot boundary
/// (`grant.posture_resolved`), sits between them. The serve pipeline is
/// verdict → key record → upstream → row, and a requester's streams are
/// serial in every leg, so that row is the sign's own verdict; anything
/// else (another stream's verdict interleaving) cannot claim it. Returns the
/// verdict row or null. `rows` must be the seat's harvest in chain order.
export function verdictFor(rows, signRow) {
  const at = rows.findIndex((r) => r.sequence === signRow.sequence);
  assert(at >= 0, `sign ${signRow.sequence} is not in the seat harvest`);
  const requester = signRow.payload.peer_device_uuid;
  for (let i = at - 1; i >= 0; i--) {
    const r = rows[i];
    if (r.event_kind === "grant.posture_resolved") return null;
    if ((r.event_kind === "grant.allowed" || r.event_kind === "grant.denied")
      && r.payload.class === "ssh-signing" && r.payload.peer_device_uuid === requester) return r;
    if (r.event_kind === "agent.request" && r.payload.message_type === SSH_AGENTC_SIGN_REQUEST
      && r.payload.peer_device_uuid === requester) return null;
  }
  return null;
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

/// The rows of a harvest whose `timestamp` (the writing seat's clock) lies in
/// [loUs, hiUs]. Only ever applied to the seat whose clock took the bounds.
export function rowsInTime(rows, loUs, hiUs) {
  return rows.filter((r) => {
    const t = isoUs(r.timestamp);
    return t != null && t >= loUs && t <= hiUs;
  });
}

// --- the chain tail (bookmarks) ----------------------------------------------

const SERVER_PAGE_CAP = 10_000;

/// The seat's audit-chain TAIL: the last sequence, read by paging
/// `query-audit --kind "" --since <cursor> --limit 10000` until a SHORT page
/// (the server answers oldest-first and caps a page at 10 000 rows, so a
/// single unbounded read returns the chain's HEAD, not its tail — a 150 000-row
/// seat would bookmark ~10 000). `hint` (a sequence known to exist, e.g. the
/// previous bookmark) skips the pages below it. Every read opens a session and
/// appends rows of its own, so the tail is "as of this read". Rows are never
/// retained — only the cursor and the contiguity check.
export function tailSequence({ testClient, stateDir, ssh = null, hint = 0 }, { run = runArgv, env } = {}) {
  let cursor = hint;
  for (let page = 0; ; page++) {
    assert(page < 1000, "1000 pages and the chain is still not drained");
    const argv = pageArgv({ testClient, stateDir, limit: SERVER_PAGE_CAP, since: cursor });
    const r = ssh == null
      ? run(argv, { env })
      : run(["ssh", "-o", "BatchMode=yes", ssh, argv.map((w) => (w === "" ? "''" : w)).join(" ")], { env });
    assert(r.status === 0, `query-audit failed (${ssh ?? "local"}, since ${cursor}, status ${r.status}): ${String(r.stderr).trim()}`);
    const rows = JSON.parse(r.stdout);
    assert(Array.isArray(rows), "query-audit did not print a JSON array");
    for (const e of rows) {
      assert(Number.isSafeInteger(e.sequence) && e.sequence === cursor + 1, `sequence gap after ${cursor}: got ${e.sequence}`);
      cursor = e.sequence;
    }
    if (page === 0 && hint > 0) assert(rows.length > 0, `--hint ${hint} is at or past the chain's tail`);
    if (rows.length < SERVER_PAGE_CAP) return cursor;
  }
}

// --- the M4.6 partition (the m34 checks, re-keyed to this prefix) ------------

const EVIDENCE_NAME_RE = /^M4\.6-[A-Za-z0-9][A-Za-z0-9._-]*$/;

function checkCommon(run, fail, label) {
  for (const key of ["leg", "started", "ended"]) {
    if (typeof run[key] !== "string" || run[key] === "") fail(`${label} sidecar ${key} must be a non-empty string`);
  }
  if (!SHA.test(run.tools_head ?? "")) fail(`${label} sidecar tools_head is not a full sha: ${JSON.stringify(run.tools_head)}`);
  if (run.tools_tree_clean !== true) fail(`${label} sidecar tools_tree_clean is ${JSON.stringify(run.tools_tree_clean)} — the tools that collected it were not a committed revision`);
  if (!Array.isArray(run.evidence_files) || run.evidence_files.length === 0
    || !run.evidence_files.every((f) => typeof f === "string" && EVIDENCE_NAME_RE.test(f))) {
    fail(`${label} sidecar evidence_files must be a non-empty list of M4.6-* names`);
  }
}

/// A seat-window sidecar (`M4.6-<seat>-<w1|w2>-run.json`, written by
/// `run-m46.sh harvest`): the harvest's sequence range, the fielded head and
/// the seat's build, the host probes, the tools revision. Returns the head.
export function checkSeatSidecar46(run, fail, label) {
  if (!run || typeof run !== "object") { fail(`${label} sidecar is not an object`); return { head: "" }; }
  checkCommon(run, fail, label);
  const head = typeof run.head === "string" ? run.head : "";
  if (!SHA.test(head)) fail(`${label} sidecar head is not a full sha: ${JSON.stringify(run.head)}`);
  for (const key of ["seat", "window", "host", "os", "kernel", "ssh", "proxd_current"]) {
    if (typeof run[key] !== "string" || run[key] === "") fail(`${label} sidecar ${key} must be a non-empty string`);
  }
  if (!["w1", "w2"].includes(run.window)) fail(`${label} sidecar window ${JSON.stringify(run.window)} is not w1|w2`);
  if (typeof run.proxd_current === "string" && head && !(run.proxd_current.length >= 7 && head.startsWith(run.proxd_current))) {
    fail(`${label} sidecar proxd_current ${JSON.stringify(run.proxd_current)} is not a prefix (>= 7) of head ${head}`);
  }
  const range = run.sequence_range;
  if (!Array.isArray(range) || range.length !== 2 || !range.every(Number.isSafeInteger) || range[0] > range[1]) {
    fail(`${label} sidecar sequence_range must be [first, last] integers`);
  }
  return { head };
}

/// A leg sidecar that is not a seat harvest (`M4.6-demo-run.json`,
/// `M4.6-ceremonies-<a|b>-run.json`).
export function checkLegSidecar46(run, fail, label) {
  if (!run || typeof run !== "object") { fail(`${label} sidecar is not an object`); return; }
  checkCommon(run, fail, label);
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
/// sidecar never claims another sidecar or a witness, and never a name
/// outside the payload set. `witnesses` (the mesh-log slices, the ping
/// series, the demo's raw recordings) stand outside the partition, read
/// directly by the record. Returns the sorted payload set. The M4-ops files
/// are NOT part of the M4.6 partition (the fleet-ops record's, lifted whole).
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

  // isoUs: ns, µs, ms and whole-second stamps; a non-Z or junk stamp is null.
  assert.equal(isoUs("2026-09-19T02:48:36.580420549Z"), Date.UTC(2026, 8, 19, 2, 48, 36) * 1000 + 580420); checks++;
  assert.equal(isoUs("2026-09-18T19:19:38.764514Z") - isoUs("2026-09-18T19:19:38.764513Z"), 1, "µs ordering survives"); checks++;
  assert.equal(isoUs("2026-09-21T18:00:00Z"), Date.UTC(2026, 8, 21, 18) * 1000); checks++;
  assert.equal(isoUs("2026-09-21T18:00:00.5Z") % 1_000_000, 500000); checks++;
  assert.equal(isoUs("2026-09-21T18:00:00+00:00"), null); checks++;
  assert.equal(isoUs("yesterday"), null); checks++;
  assert(isoUs(nowIsoUs()) != null, "nowIsoUs round-trips through isoUs"); checks++;
  assert(Math.abs(isoUs(nowIsoUs()) / 1000 - Date.now()) <= 3, "nowIsoUs tracks the wall clock"); checks++;

  // trapSignals: the first signal is kept and reported once; dispose detaches.
  {
    const seen = [];
    const trap = trapSignals((sig) => seen.push(sig));
    process.emit("SIGHUP", "SIGHUP");
    process.emit("SIGINT", "SIGINT");
    assert.deepEqual([trap.signal, seen], ["SIGHUP", ["SIGHUP"]]); checks++;
    trap.dispose();
    assert.equal(process.listenerCount("SIGHUP"), 0, "dispose removes the listeners"); checks++;
  }

  const K_HEX = ENDPOINT_HEX["odin-dev"];
  const K_UUID = SEAT_UUIDS["odin-dev"];
  const ts = (s) => `2026-09-21T18:${s}Z`;

  // parseLogLine: the stamp (bare and behind a journald prefix), ANSI paint.
  {
    const l = parseLogLine(`${ts("38:45.330776")} DEBUG mesh: path_report peer=abc direction=we_dialed path_kind=direct rtt_ms=1.2 relay_url=-`);
    assert.equal(l.fields.peer, "abc"); checks++;
    assert.equal(l.tsUs, isoUs(ts("38:45.330776"))); checks++;
    const journald = parseLogLine(`2026-09-21T18:38:45.330776+00:00 odin proxd[1]: ${ts("38:45.330770")}  INFO mesh: conn_registered peer=${K_HEX} direction=we_dialed`);
    assert.equal(journald.tsUs, isoUs(ts("38:45.330770")), "the daemon's stamp after a journald prefix"); checks++;
    const painted = parseLogLine(`${ts("38:45.330776")} \x1b[2mDEBUG\x1b[0m mesh: \x1b[3mpath_kind\x1b[0m\x1b[2m=\x1b[0mdirect`);
    assert.equal(painted.fields.path_kind, "direct"); checks++;
  }

  // windowLines: inclusive bounds, undated lines dropped, order kept.
  {
    const text = [`${ts("00:00.000000")} INFO a`, "  continuation", `${ts("00:05.000000")} INFO b`, `${ts("00:10.000000")} INFO c`].join("\n");
    assert.equal(windowLines(text, isoUs(ts("00:00.000000")), isoUs(ts("00:05.000000"))), `${ts("00:00.000000")} INFO a\n${ts("00:05.000000")} INFO b\n`); checks++;
    assert.equal(windowLines(text, isoUs(ts("01:00.000000")), isoUs(ts("02:00.000000"))), ""); checks++;
  }

  // logLines: a regex metacharacter in the message is literal.
  assert.equal(logLines(`${ts("00:00.000000")} INFO a.b c`, "a.b").length, 1); checks++;
  assert.equal(logLines(`${ts("00:00.000000")} INFO axb c`, "a.b").length, 0, "the dot is not a wildcard"); checks++;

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
    assert.equal(pathReports(text, ENDPOINT_HEX.frigg)[0].relay_url, "https://fsn1"); checks++;
  }

  // icmpCrossCheck: the 1 ms floor, the 25 % arm, an empty side never agrees.
  {
    const ping = (ms, n = 9) => `64 bytes: time=${ms} ms\n`.repeat(n);
    assert.equal(icmpCrossCheck([1.4, 1.5, 1.6], ping("1.5")).agrees, true); checks++;
    const floor = icmpCrossCheck([2.6], ping("1.5"));
    assert.deepEqual([floor.tolerance_us, floor.agrees], [1000, false], "1.1 ms off a 1.5 ms ping is past the 1 ms floor"); checks++;
    const pct = icmpCrossCheck([23.0], ping("20.0"));
    assert.deepEqual([pct.tolerance_us, pct.agrees], [5000, true], "the 25 % arm above 4 ms"); checks++;
    assert.equal(icmpCrossCheck([], ping("1.5")).agrees, false); checks++;
    assert.equal(icmpCrossCheck([1.5], "no samples").agrees, false); checks++;
    // steady: the S7b shape — a median that agrees while one decaying jump
    // (under half the reports) is 800 ms off it — is NOT steady.
    const jumped = icmpCrossCheck([4.1, 4.2, 4.1, 4.3, 848.8, 650.8, 4.2], ping("3.3"));
    assert.deepEqual([jumped.agrees, jumped.steady, jumped.path_max_dev_us], [true, false, 844600]); checks++;
    const jitter = icmpCrossCheck([3.7, 4.5, 4.1, 3.9], ping("3.3"));
    assert.deepEqual([jitter.agrees, jitter.steady, jitter.path_max_dev_us], [true, true, 600], "the fleet's measured ±0.4 ms jitter is steady"); checks++;
    assert.equal(icmpCrossCheck([], ping("1.5")).steady, false); checks++;
  }

  // fileTail: only the bytes appended after the tail was taken.
  {
    const dir = mkdtempSync(join(tmpdir(), "m46-tail-"));
    const f = join(dir, "log");
    writeFileSync(f, "before\n");
    const tail = fileTail(f);
    assert.equal(tail.since(tail.start), ""); checks++;
    appendFileSync(f, "after\n");
    assert.equal(tail.since(tail.start), "after\n"); checks++;
    rmSync(dir, { recursive: true, force: true });
  }

  // connEvents + attributedCloses: log order kept on a timestamp tie; the
  // application-close reason parsed to code + bytes; a seat's own teardown
  // (`reason=revoked`) is not attributed.
  {
    const text = [
      `${ts("00:30.000000")} INFO mesh: conn_closed peer=${K_HEX} direction=we_dialed reason=keepalive_timeout`,
      `${ts("00:30.000000")} INFO mesh: conn_registered peer=${K_HEX} direction=we_dialed`,
      `${ts("00:31.000000")} INFO mesh: conn_closed peer=${K_HEX} direction=we_dialed reason=peer_closed(code=2, reason="grant-revoked")`,
      `${ts("00:32.000000")} INFO mesh: conn_closed peer=${K_HEX} direction=they_dialed reason=revoked`,
    ].join("\n");
    const ce = connEvents(text, K_HEX);
    assert.deepEqual(ce.map((e) => e.kind), ["conn_closed", "conn_registered", "conn_closed", "conn_closed"], "log order, not a sort"); checks++;
    const ac = attributedCloses(text, K_HEX);
    assert.equal(ac.length, 1); checks++;
    assert.equal(ac[0].code, 2); checks++;
    assert.equal(ac[0].reason, "grant-revoked"); checks++;
    assert.equal(ac[0].raw, 'peer_closed(code=2, reason="grant-revoked")'); checks++;
  }

  // streamOpens: ordered, reused parsed as boolean, non-boolean refused.
  {
    const text = [
      `${ts("00:00.000000")} DEBUG mesh: agent forwarding stream accepted peer_device_uuid=${K_UUID} path=direct reused=false`,
      `${ts("00:01.000000")} DEBUG mesh: agent forwarding stream accepted peer_device_uuid=${K_UUID} path=direct reused=true`,
    ].join("\n");
    assert.deepEqual(streamOpens(text, K_UUID).map((s) => s.reused), [false, true]); checks++;
    assert.throws(
      () => streamOpens(`${ts("00:00.000000")} DEBUG mesh: agent forwarding stream accepted peer_device_uuid=${K_UUID} path=direct reused=maybe`, K_UUID),
      /non-boolean reused/,
    ); checks++;
  }

  // labelFor: the g5.rs rule.
  assert.equal(labelFor(2, true), "accepted"); checks++;
  assert.equal(labelFor(3, false), "accepted", "index dominates"); checks++;
  assert.equal(labelFor(0, false), "cold"); checks++;
  assert.equal(labelFor(0, true), "fresh"); checks++;

  // streamsOf + streamShape: bind → identities → sign, one close; a second
  // close refuses; a missing index shows as non-contiguous.
  {
    const R = SEAT_UUIDS["mac-dev"];
    const row = (sequence, event_kind, payload) => ({ sequence, event_kind, payload: { direction: "dialed", peer_device_uuid: K_UUID, presenting_endpoint_id: "", ...payload } });
    const rows = [
      row(1, "agent.request", { correlation_id: "c1", message_type: 27, request_index: 0, outcome: "served" }),
      row(2, "agent.request", { correlation_id: "c1", message_type: 11, request_index: 1, outcome: "served" }),
      row(3, "grant.allowed", { class: "ssh-signing", peer_device_uuid: R }),
      row(4, "agent.request", { correlation_id: "c1", message_type: 13, request_index: 2, outcome: "served" }),
      row(5, "agent.connection_closed", { correlation_id: "c1", reason: "eof", requests: 3 }),
      row(6, "agent.request", { correlation_id: "c2", message_type: 11, request_index: 1, outcome: "served" }),
    ];
    const s = streamsOf(rows, "dialed");
    assert.equal(s.length, 2); checks++;
    const shape = streamShape(s[0]);
    assert.equal(shape.bind.length + shape.identities.length + shape.sign.length, 3); checks++;
    assert(shape.contiguous); checks++;
    assert.equal(streamShape(s[1]).contiguous, false, "index 1 without 0 is a lost row"); checks++;
    assert.throws(() => streamsOf([...rows, row(7, "agent.connection_closed", { correlation_id: "c1", reason: "eof", requests: 3 })], "dialed"), /two close rows/); checks++;
    assert.equal(streamsOf(rows, "served").length, 0, "direction filters"); checks++;
  }

  // verdictFor: the nearest same-requester ssh-signing verdict; another
  // requester's verdict never claims it; an intervening sign or a boot
  // boundary means none.
  {
    const R = SEAT_UUIDS["mac-dev"];
    const X = "cf1ebff8-bbb2-4092-9e15-757a3ee240bf";
    const rows = [
      { sequence: 10, event_kind: "grant.allowed", payload: { class: "ssh-signing", peer_device_uuid: R, grant_id: "g" } },
      { sequence: 11, event_kind: "grant.allowed", payload: { class: "ssh-signing", peer_device_uuid: X, grant_id: "x" } },
      { sequence: 12, event_kind: "agent.request", payload: { message_type: 13, peer_device_uuid: R, direction: "served" } },
      { sequence: 13, event_kind: "agent.request", payload: { message_type: 13, peer_device_uuid: R, direction: "served" } },
      { sequence: 14, event_kind: "grant.posture_resolved", payload: {} },
      { sequence: 15, event_kind: "agent.request", payload: { message_type: 13, peer_device_uuid: R, direction: "served" } },
    ];
    assert.equal(verdictFor(rows, rows[2])?.sequence, 10, "X's verdict between does not claim R's sign"); checks++;
    assert.equal(verdictFor(rows, rows[3]), null, "one verdict never serves two signs"); checks++;
    assert.equal(verdictFor(rows, rows[5]), null, "a boot boundary ends the search"); checks++;
  }

  // joinRK: 1:1 on (correlation, index); a missing or duplicate twin refuses.
  {
    const dialed = [{ sequence: 1, correlation_id: "c1", request_index: 0 }, { sequence: 2, correlation_id: "c1", request_index: 2 }];
    const served = [{ sequence: 10, correlation_id: "c1", request_index: 2 }, { sequence: 11, correlation_id: "c1", request_index: 0 }];
    const pairs = joinRK(dialed, served);
    assert.equal(pairs.length, 2); checks++;
    assert.equal(pairs[1].dialed.request_index, pairs[1].served.request_index); checks++;
    assert.throws(() => joinRK(dialed, [served[0]]), /no served twin/); checks++;
    assert.throws(() => joinRK([dialed[0]], served), /no dialed twin/); checks++;
    assert.throws(() => joinRK([dialed[0], dialed[0]], [served[1]]), /not 1:1/); checks++;
  }

  // requireDecoded: a row without the key is a pre-4.6 harvest.
  requireDecoded([{ sequence: 1, event_kind: "agent.request", payload: { presenting_endpoint_id: "" } }]); checks++;
  assert.throws(() => requireDecoded([{ sequence: 2, event_kind: "agent.connection_closed", payload: { reason: "eof" } }]), /pre-4.6 test-client/); checks++;
  requireDecoded([{ sequence: 3, event_kind: "grant.allowed", payload: {} }]); checks++;

  // rowsInTime: inclusive, on the row's own stamp.
  assert.equal(rowsInTime([{ timestamp: ts("00:00.000001Z").slice(0, -1) }, { timestamp: "bad" }], isoUs(ts("00:00.000000")), isoUs(ts("00:00.000001"))).length, 1); checks++;

  // tailSequence: pages to a SHORT page from the hint, keeps no rows, refuses
  // a gap, and refuses a hint past the tail.
  {
    const tail = 25_000;
    const shim = (argv) => {
      const since = Number(argv[argv.indexOf("--since") + 1]);
      const n = Math.max(0, Math.min(SERVER_PAGE_CAP, tail - since));
      return { status: 0, stdout: JSON.stringify(Array.from({ length: n }, (_, i) => ({ sequence: since + 1 + i }))), stderr: "" };
    };
    assert.equal(tailSequence({ testClient: "tc", stateDir: "sd" }, { run: shim }), tail); checks++;
    assert.equal(tailSequence({ testClient: "tc", stateDir: "sd", hint: 24_000 }, { run: shim }), tail); checks++;
    assert.throws(() => tailSequence({ testClient: "tc", stateDir: "sd", hint: 30_000 }, { run: shim }), /past the chain's tail/); checks++;
    const gappy = () => ({ status: 0, stdout: JSON.stringify([{ sequence: 1 }, { sequence: 3 }]), stderr: "" });
    assert.throws(() => tailSequence({ testClient: "tc", stateDir: "sd" }, { run: gappy }), /sequence gap/); checks++;
  }

  // loadFleetFacts: the committed fleet-ops transcripts agree with the
  // constants (run from the repo; skipped with a note elsewhere).
  {
    const dir = join(fileURLToPath(new URL("../..", import.meta.url)), "docs/prds/gortyn/results/transcripts");
    if (existsSync(join(dir, "M4-ops-dump-epoch23.json"))) {
      const facts = loadFleetFacts(dir);
      assert.equal(facts.keys.counted.use_count, 20); checks++;
      assert.equal(facts.friggHostKeys.length, 3); checks++;
      assert.equal(facts.members.size, 9); checks++;
    }
  }

  console.log(`m46-common self-test: ${checks} checks, OK`);
}

if (isMain(import.meta.url)) {
  if (process.argv.includes("--self-test")) { selfTest(); }
  else { console.error("m46-common.mjs is an import-only module; run --self-test to exercise it"); process.exit(2); }
}
