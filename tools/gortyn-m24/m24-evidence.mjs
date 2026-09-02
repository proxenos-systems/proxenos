// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/2.4 — the ONE derivation of the M2.4 real-fleet record.
//
// 2.3 shipped an assembler and a validator that each derived the same facts
// from the same transcripts, in two places: a change to one had to be
// mirrored by hand into the other, and only a review caught a drift. Here
// the derivation lives once. `deriveRecord(dir, options)` reads the
// committed transcripts, RECOMPUTES every number from the raw rows,
// asserts the causal and instrument-validity facts, and returns the whole
// record plus a digest and the list of files it read:
//
//   - assemble-m24-record.mjs (collection time) writes what it returns;
//   - validate-m24-evidence.mjs (standing) re-derives and compares to the
//     COMMITTED M2.4.jsonl field by field — the template is deterministic,
//     so a hand-edit to any number, id, status or prose is a mismatch.
//
// The split between an ASSERT and a FAILED criterion is deliberate:
//
//   - assert  = the file cannot be read as what it claims (a shape wrong, a
//               summary that does not recompute from its rows, a run whose
//               tunnel was up, a held client that exited cleanly). Refusing
//               is right: there is no evidence to record.
//   - pass    = the gate's own predicate over the measured number. A red is
//               a FINDING, recorded in the row, never a re-collection
//               trigger (g3-flip.md's rule: a red number is still a number).
//
// `survived` and `echoes_lost` therefore ride the PASS predicate, not the
// asserts: a flip command that failed leaves a tiny inter-echo gap, and a
// gap-only predicate would read that as a pass. (The session-1 sketch had
// them as asserts; g3-flip.md — the committed normative procedure — says a
// non-survival is a finding, and the failure mode above settles it.)
//
// Nothing here asserts a latency: brackets are ratified by hand at the
// close, from these numbers (the house rule).
//
// Zero-dependency; node >= 18 — the tools/gortyn-m23 floor.

import assert from "node:assert/strict";
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";

import { assertIso, parseTracingFields, readJson, readJsonl, stats } from "./common.mjs";
import { compareIso, validateSidecar } from "./fleet-sidecar.mjs";

/** The criterion ids, in record order. Fixed so collector, assembler and validator agree. */
export const CRITERIA_IDS = [
  "E20.validity_refresh_fulla_join_seq2",
  "G1.client_matrix_mac_dev_to_odin_dev",
  "G1.client_matrix_odin_dev_to_mac_dev_cgnat",
  "G1.frigg_target_smoke",
  "G2.loopback_only_fleet_gate",
  "G3.flip_stall_mechanism_a",
  "G3.flip_stall_mechanism_b",
  "E21.seq3_ceremony_wall_clock",
  "G4.revocation_teardown_real_fleet",
  "G5.cold_dial_direct_real_pair",
  "G5.warm_stream_open_real_pair",
  "G5.idle_close_edge",
  "G5.cold_dial_relay_real_pair",
  "G6.direct_rtt_real_pair",
  "G6.relay_rtt_real_pair",
  "G6.relay_cost_model_monthly",
];

/** The per-fleet-session provenance sidecars (fleet-sidecar.mjs). */
export const SIDECARS = ["M2.4-s3-run.json", "M2.4-s4-run.json", "M2.4-s5-run.json"];

export const DEFAULTS = {
  // The epoch-19 re-mint's expiry: every epoch-20 cert must outlive it, which
  // is what makes the ceremony a validity REFRESH (g3-flip.md's 2026-09-09 is
  // the stale epoch-18 value).
  certNotAfter: "2026-09-17T23:49:32Z",
  e20Seats: ["mac-dev", "odin-dev", "frigg", "fulla"],
  e21Seats: ["mac-dev", "odin-dev", "frigg", "fulla"],
  g5Hosts: ["thor", "odin"],
  g3TargetS: 5,
  g4TargetMs: 250,
  g5ColdTargetMs: 300,
  g5WarmTargetUs: 10_000,
  allowanceTb: 20,
  deferGate: "2.5",
  membersBefore: 8,
  membersAfter: 9,
  revokedAtSeq2: ["offload-hosted-fallback-mac-dev"],
  revokedAtSeq3: "ssh-mac-dev-from-odin-dev",
};

// The rounded row values the probes write are exact inputs to a nearest-rank
// percentile (the percentile IS one of them), so stats recompute exactly; a
// max-gap recomputed from `mono_ms` pairs carries each row's r3 rounding.
const EXACT = 1e-9;
const GAP_TOLERANCE_MS = 1e-2;

// ---- formatting: one rule for every number the record cites (the M2.3 rule) --
export function ms(x) {
  if (x == null) return "n/a";
  if (Math.abs(x) < 10) return x.toFixed(2);
  if (Math.abs(x) < 100) return x.toFixed(1);
  return x.toFixed(0);
}
export function us(x) {
  return x == null ? "n/a" : x.toFixed(0);
}
const tri = (s) => `p50 ${ms(s.p50)} / p95 ${ms(s.p95)} / max ${ms(s.max)} ms`;
const triUs = (s) => `p50 ${us(s.p50)} / p95 ${us(s.p95)} / max ${us(s.max)} µs`;
// Thousands separators by hand: `toLocaleString` is ICU- and locale-shaped,
// and this record must derive byte-identically on every seat.
const int = (x) => {
  const n = Math.round(x);
  const sign = n < 0 ? "-" : "";
  const digits = String(Math.abs(n));
  let out = "";
  for (let i = 0; i < digits.length; i++) {
    if (i > 0 && (digits.length - i) % 3 === 0) out += ",";
    out += digits[i];
  }
  return sign + out;
};

/**
 * The scan table rendered from its JSON — the M2.3 text/JSON join.
 *
 * Deliberately a private copy, not an import: this string is the exact output
 * format of tools/fleet/scan-ssh-exposure.sh AT THIS MILESTONE, and the two
 * m23 copies (assemble-m23-record.mjs, validate-m23-evidence.mjs) are the
 * format at THEIRS. Sharing one renderer would make a future scanner tweak
 * retroactively reject M2.3's committed transcript. A scanner format change
 * must therefore add a copy here, and the milestone whose collection it
 * breaks is the one that notices — at collection time, not silently.
 */
export function expectedScanText(scan) {
  const rows = scan.seats.map(
    (s) => `${s.name.padEnd(14)} ${s.os.padEnd(8)} external[v4=${s.external_v4} v6=${s.external_v6}]  on-node[${s.on_node_class}]`,
  );
  return `# ssh-exposure (port ${scan.port}, ${scan.mode})\n${rows.join("\n")}\n`;
}

function assertStats(actual, values, label) {
  const expected = stats(values);
  assert(actual != null && typeof actual === "object", `${label}: no statistics block`);
  assert.equal(actual.n, expected.n, `${label}.n: ${actual.n} != recomputed ${expected.n}`);
  for (const field of ["p50", "p95", "max"]) {
    assert(
      typeof actual[field] === "number" && Number.isFinite(actual[field]),
      `${label}.${field} is a finite number`,
    );
    assert(
      Math.abs(actual[field] - expected[field]) < EXACT,
      `${label}.${field}: ${actual[field]} != recomputed ${expected[field]}`,
    );
  }
  return expected;
}

function finite(value, label) {
  assert(typeof value === "number" && Number.isFinite(value), `${label}: expected a finite number`);
  return value;
}

/** The one value across a set, or a refusal naming what disagreed. */
function same(values, label) {
  const set = new Set(values);
  assert.equal(set.size, 1, `${label}: expected one value, got ${JSON.stringify([...set])}`);
  return values[0];
}

/** The ceremony transcript has one unambiguous `t0=<ISO>` compose stamp. */
function parseT0(text, name, expected) {
  assert.equal(typeof text, "string", `${name}: ceremony transcript is text`);
  assert(!text.includes("\0"), `${name}: ceremony transcript contains a NUL byte`);
  const stamps = text.split(/\r?\n/).filter((line) => line.startsWith("t0="));
  assert.equal(stamps.length, 1, `${name}: expected exactly one 't0=<ISO>' line, got ${stamps.length}`);
  const match = /^t0=(\S+)$/.exec(stamps[0]);
  assert(match != null, `${name}: malformed 't0=<ISO>' line`);
  const t0 = assertIso(match[1], `${name} t0`);
  assert.equal(t0, expected, `${name}: standing compose stamp`);
  return t0;
}

const unixMs = (iso, label) => {
  const t = Date.parse(assertIso(iso, label));
  assert(Number.isFinite(t), `${label}: unparseable timestamp ${iso}`);
  return t;
};

// Date.parse intentionally supplies the protected record's historical
// millisecond rendering. G4 also retains six-digit audit fractions, so its
// append-order proof needs a parser which does not discard the last three
// digits before ordering the appends and deriving their raw spacing.
const unixNs = (iso, label) => {
  assertIso(iso, label);
  const match = /^(\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2})(?:\.(\d{1,9}))?Z$/.exec(iso);
  assert(match != null, `${label}: timestamp has no exact UTC fractional form`);
  const secondsMs = Date.parse(`${match[1]}Z`);
  assert(Number.isFinite(secondsMs), `${label}: unparseable timestamp ${iso}`);
  const fractionNs = BigInt((match[2] ?? "").padEnd(9, "0"));
  return BigInt(secondsMs) * 1_000_000n + fractionNs;
};

// ---- the reader: every path it hands out is recorded as read ----
function makeCtx(dir) {
  const files = new Set();
  const path = (name) => {
    assert(existsSync(join(dir, name)), `missing transcript: ${name}`);
    files.add(name);
    return join(dir, name);
  };
  return {
    files,
    json: (name) => readJson(path(name)),
    jsonl: (name) => readJsonl(path(name)),
    text: (name) => readFileSync(path(name), "utf8"),
    optionalText: (name) => (existsSync(join(dir, name)) ? readFileSync(path(name), "utf8") : null),
  };
}

// ---- E20 / E21: the two ceremonies ----
const CEREMONY_UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const CEREMONY_HEX64_RE = /^[0-9a-f]{64}$/;
const CEREMONY_AUTHORITY_KEY_HEX =
  "04e5190c47de9c6a13f7e419edcce852f5ef4be525090448af0f4c605e5a689e876f32cc81d5b249b8a3d44a37dde65afe8a49c1d357829a23858b22ade1050dae";
const CEREMONY_COORDINATOR_UUID = "23ce9d5d-e370-4b66-94c0-76ee83475710";
const CEREMONY_SEAT_UUIDS = {
  "mac-dev": "47a22b92-ecae-4dfc-8e0b-028ea98c47c9",
  "odin-dev": "c41d6486-5f89-4b3e-9e51-357baef8e1da",
  frigg: "6060a0f4-f377-446e-bf5f-0258acbb48f4",
  fulla: "9b412944-0cff-47cc-a1d8-9da529b81d41",
};
const CEREMONY_SEATS = Object.keys(CEREMONY_SEAT_UUIDS);
const CEREMONY_E20_NOT_AFTER = "2026-09-28T23:25:08Z";
const CEREMONY_E21_NOT_AFTER = "2026-10-01T19:26:11Z";
const CEREMONY_MEMBERS = [
  ["cf1ebff8-bbb2-4092-9e15-757a3ee240bf", "8d2be721ea431cc469dbf31810cb015d2b34f0251188dbe400611e1074b34159", "05006be0281ab1a8b032799532d37f4ce9e27e9a9cb3eb186c028328691aa364", "oregon-foxtrot-eighteen-red-pizza-grey-august-robin", "edward-mississippi-kitten-wolfram"],
  ["7498fc38-675a-44c5-855a-3bfe6c8f5291", "876696262489da2c5068452772ed6aec71a4c3c667dfecaa9be14eeaa9ff241d", "fe7cf6001fd1ead7c8e8234fc80102abc2a0e0ed0a8b6df6a9d413e79e6c4b3a", "seven-stairway-muppet-romeo-whiskey-network-nine-violet", "bulldog-network-seven-robert"],
  ["23ce9d5d-e370-4b66-94c0-76ee83475710", "9103e06101a8e9ac40c90eaf2b9f735752b29ce303344edd605c62e4f669a119", "69f25035764e71d2651bebaa373150c09e916d7a193c1def918c6112ce1cd43d", "king-florida-moon-white-network-pip-aspen-wolfram", "bulldog-oranges-vermont-oregon"],
  ["e1f22cd0-d1a9-400d-96c3-15a3c756f2bf", "89398046409a957ad1acb2042a9118c38157a14882d066eb4116949f3336a899", "d8f83264b60e9c8a87f4d1b81b617d1ac15dd781f697785fc4d1f56d1cb68d83", "maine-queen-don-north-minnesota-zulu-twenty-snake", "cola-twenty-tango-bulldog"],
  ["605462cd-ae0f-474f-8e31-a2f4e9b9c8c2", "dbff293cd8125e2d15872016207b22d34d89d800ea3c0cdd6cb6cb8d32254e10", "96c45af0bd08eb3b71d82ad30bec4f3f6e4b48a2f6b9775df234eeda07301c09", "ink-alanine-nineteen-angel-hamper-earth-hawaii-eighteen", "sweet-delaware-hot-earth"],
  ["47a22b92-ecae-4dfc-8e0b-028ea98c47c9", "7f48a6fe066e29a65b0213321b0c182faf994afadb1dd480b5b8f47a1d2b7e32", "d73949d2fee023c706dc4be4767e53419912d51a9c535a007a488f70bd27a9ac", "mockingbird-arkansas-xray-december-carpet-friend-arizona-whiskey", "jersey-stairway-georgia-oregon"],
  ["c41d6486-5f89-4b3e-9e51-357baef8e1da", "718e2d6d8671741f4e756a1cdc0fba938e9643832ca7871b790939a9c8f597b8", "77817fbe99aba803d734ac5ae0cca8ae28b129e6d6c12e0eaf6cb1d5ad8e3954", "early-oklahoma-orange-december-butter-bakerloo-east-high", "georgia-high-cola-sweet"],
  ["6060a0f4-f377-446e-bf5f-0258acbb48f4", "ac34b590f9a2742ab3a7f91690fe7bc88b490b6977c87b37e2aabe4431f96611", "ea1fe9ce5dba8dfd28d9f3200d0d45be5ccbbe307b60ba8e5413d96d5d24f276", "bravo-shade-alabama-eighteen-may-georgia-football-ohio", "venus-white-robin-seven"],
  ["9b412944-0cff-47cc-a1d8-9da529b81d41", "74f0eaf5be7a7d32e514e41f30497ab56b3539f5117c6c483fce67a38f8729b7", "4795435b2686bcc848c91530871b7115795ccdd73a2c0074f58e1b421fca5af8", "lima-eleven-east-yellow-river-india-fourteen-maine", "india-queen-paris-summer"],
].map(([device_uuid, endpoint_id, capability_pubkey, key_binding_words, confirmation_words]) => ({
  device_uuid,
  endpoint_id,
  capability_pubkey,
  key_binding_words,
  confirmation_words,
}));
const CEREMONY_MEMBER_UUIDS = CEREMONY_MEMBERS.map((member) => member.device_uuid);

// These are verifier-emitted record headers only. The immutable verifier
// output did not include binding dimensions, so this derivation deliberately
// does not infer dialers or target_services from ids or ceremony prose.
const CEREMONY_E20_GRANT_HEADERS = [
  { class: "inference-egress", expires_at_unix: 1793229563, grant_id: "offload-hosted-fallback-mac-dev-2", human_in_loop: false, not_before_unix: 1788045563, seat_device_uuid: CEREMONY_SEAT_UUIDS["mac-dev"], subject_user: "656beaca-4a21-4808-9da1-ead65b06bdec", use_count: 500 },
  { class: "ssh-admission", expires_at_unix: 1793229563, grant_id: "ssh-frigg-from-mac-dev", human_in_loop: false, not_before_unix: 1788045563, seat_device_uuid: CEREMONY_SEAT_UUIDS.frigg, subject_user: "423fc371-d92a-4403-907d-e4a02d2050b1", use_count: null },
  { class: "ssh-admission", expires_at_unix: 1793229563, grant_id: "ssh-mac-dev-from-odin-dev", human_in_loop: false, not_before_unix: 1788045563, seat_device_uuid: CEREMONY_SEAT_UUIDS["mac-dev"], subject_user: "656beaca-4a21-4808-9da1-ead65b06bdec", use_count: null },
  { class: "ssh-admission", expires_at_unix: 1793229563, grant_id: "ssh-odin-dev-from-mac-dev", human_in_loop: false, not_before_unix: 1788045563, seat_device_uuid: CEREMONY_SEAT_UUIDS["odin-dev"], subject_user: "6cf85aeb-3efc-4d99-abde-856d3fdbe4de", use_count: null },
];
const CEREMONY_E21_ADDED_HEADERS = [
  { class: "ssh-admission", expires_at_unix: 1793229563, grant_id: "ssh-frigg-from-odin-dev", human_in_loop: false, not_before_unix: 1788045563, seat_device_uuid: CEREMONY_SEAT_UUIDS.frigg, subject_user: "423fc371-d92a-4403-907d-e4a02d2050b1", use_count: null },
  { class: "ssh-admission", expires_at_unix: 1793229563, grant_id: "ssh-fulla-from-mac-dev-odin-dev", human_in_loop: false, not_before_unix: 1788045563, seat_device_uuid: CEREMONY_SEAT_UUIDS.fulla, subject_user: "4c637342-4c06-443f-a73c-6dae1b89ad93", use_count: null },
];
const CEREMONY_E21_GRANT_HEADERS = [
  CEREMONY_E20_GRANT_HEADERS[0],
  CEREMONY_E20_GRANT_HEADERS[1],
  ...CEREMONY_E21_ADDED_HEADERS,
  CEREMONY_E20_GRANT_HEADERS[3],
];
const CEREMONY_AUDIT_ROW_FIELDS = [
  "actor_sandbox", "actor_session", "actor_task", "actor_user", "event_kind", "id", "payload", "sequence",
  "timestamp",
];
const CEREMONY_SET_PAYLOAD_FIELDS = [
  "authority_key_hex", "dropped_duplicate_ids", "dropped_unverifiable", "issued_at_unix", "records_verified",
  "refresh_interval_secs", "revoked_grant_ids", "scope_device_uuid", "seat_device_uuid", "seq", "source",
];
const CEREMONY_SNAPSHOT_PAYLOAD_FIELDS = ["authority_key_hex", "epoch", "members", "source"];
const CEREMONY_DUMP_FIELDS = ["epoch", "format_version", "member_count", "members", "revoked_device_uuids"];
const CEREMONY_DUMP_MEMBER_FIELDS = ["capability_pubkey", "device_uuid", "endpoint_id"];
const CEREMONY_VERIFY_SNAPSHOT_FIELDS = ["admitted", "epoch", "member_count", "policy", "verified"];
const CEREMONY_ADMITTED_FIELDS = ["confirmation_words", "device_uuid"];
const CEREMONY_VERIFY_SET_FIELDS = [
  "dropped_duplicate_ids", "dropped_unverifiable", "issued_at_unix", "record_count", "records",
  "refresh_interval_secs", "scope_device_uuid", "seq", "verified",
];
const CEREMONY_GRANT_HEADER_FIELDS = [
  "class", "expires_at_unix", "grant_id", "human_in_loop", "not_before_unix", "seat_device_uuid",
  "subject_user", "use_count",
];
const CEREMONY_TAG98_FIELDS = [
  "coordinator", "device_uuid", "enabled", "endpoint_id", "installed_epoch", "key_binding", "members", "peers",
  "relays",
];
const CEREMONY_TAG98_COORDINATOR_FIELDS = ["connections", "served_epoch", "serving"];
const CEREMONY_TAG98_CONNECTION_FIELDS = ["connected", "endpoint_id", "origin"];
const CEREMONY_TAG98_KEY_BINDING_FIELDS = ["installed_words", "live_words", "rotation_pending"];
const CEREMONY_TAG98_MEMBER_FIELDS = [
  "capability_pubkey", "device_uuid", "endpoint_id", "key_binding_words", "not_after", "user_id",
];
const CEREMONY_TAG98_PEER_FIELDS = [
  "advertises_inference", "device_uuid", "endpoint_id", "gone_reason", "last_transition_at", "path_kind", "presence",
  "relay_url", "rtt_ms",
];
const CEREMONY_TAG98_RELAYS_FIELDS = [
  "authorized", "bootstrap", "bootstrap_active", "effective", "selection", "staged_rebind",
];
const CEREMONY_TAG98_AUTHORIZED_FIELDS = ["name", "region", "roles", "url"];
const CEREMONY_TAG98_EFFECTIVE_FIELDS = ["gate_reason", "gated", "name", "tier", "tier_expiry", "url"];

const CEREMONY_SPECS = {
  e20: {
    label: "E20",
    prefix: "M2.4-e20",
    sidecar: "M2.4-s3-run.json",
    t0: "2026-08-29T23:19:23Z",
    epoch: 20,
    seq: 2,
    issuedAt: 1788045908,
    records: CEREMONY_E20_GRANT_HEADERS,
    revoked: ["offload-hosted-fallback-mac-dev"],
    snapshotSources: { "mac-dev": "file", "odin-dev": "coordinator", frigg: "coordinator", fulla: "coordinator" },
    setRows: {
      "mac-dev": [{ id: "01a04fd8-c1ba-7650-ab17-7b4f7a4dacc1", sequence: 34340, timestamp: "2026-08-29T23:26:40.570587Z" }],
      "odin-dev": [{ id: "01a04fd9-9f26-7da1-8558-222070e76e19", sequence: 1833, timestamp: "2026-08-29T23:27:37.25445853Z" }],
      frigg: [{ id: "01a04fd9-e9e0-7f42-affc-764f6146de40", sequence: 2081, timestamp: "2026-08-29T23:27:56.384723136Z" }],
      fulla: [
        { id: "01a04fdb-4550-7d20-9f63-482ca5d831e4", sequence: 74, timestamp: "2026-08-29T23:29:25.328997Z", legacySeq1: true },
        { id: "01a04fdb-6c63-73a2-91e4-cd6e6b2bbd9e", sequence: 75, timestamp: "2026-08-29T23:29:35.331744Z" },
      ],
    },
    snapshotRows: {
      "mac-dev": { id: "01a04fd8-c1bc-7f31-b168-69385abf7045", sequence: 34342, timestamp: "2026-08-29T23:26:40.572312Z" },
      "odin-dev": { id: "01a04fd8-cb1e-7770-b8e7-9b3e2be0622b", sequence: 1832, timestamp: "2026-08-29T23:26:42.974384765Z" },
      frigg: { id: "01a04fd8-cb23-7a52-a4a3-d7be01386ec3", sequence: 2080, timestamp: "2026-08-29T23:26:42.979996486Z" },
      fulla: { id: "01a04fd9-49eb-7f11-8f5c-5fb0b7126dc6", sequence: 73, timestamp: "2026-08-29T23:27:15.435596Z" },
    },
    tagFiles: {
      before: "M2.4-e20-tag98-before-mac-dev.json",
      after: "M2.4-e20-tag98-after-mac-dev.json",
      afterFulla: "M2.4-e20-tag98-after-fulla.json",
    },
    dumpFile: "M2.4-e20-dump-epoch20.json",
    verifySnapshotFile: "M2.4-e20-verify-snapshot-20.txt",
    verifySetFile: "M2.4-e20-verify-set-2.json",
  },
  e21: {
    label: "E21",
    prefix: "M2.4-e21",
    sidecar: "M2.4-s5-run.json",
    t0: "2026-09-01T18:48:04Z",
    epoch: 21,
    seq: 3,
    issuedAt: 1788290771,
    records: CEREMONY_E21_GRANT_HEADERS,
    revoked: ["ssh-mac-dev-from-odin-dev"],
    snapshotSources: { "mac-dev": "file", "odin-dev": "coordinator", frigg: "coordinator", fulla: "coordinator" },
    setRows: {
      "mac-dev": [{ id: "01a05e71-e8f0-7682-bc90-54d8196e71ad", sequence: 69133, timestamp: "2026-09-01T19:28:38.640574Z" }],
      "odin-dev": [{ id: "01a05e72-eaed-73c1-a43b-6018571f0d20", sequence: 17862, timestamp: "2026-09-01T19:29:44.685687867Z" }],
      frigg: [{ id: "01a05e73-a917-7493-b259-17ec7d12e999", sequence: 2250, timestamp: "2026-09-01T19:30:33.367164026Z" }],
      fulla: [{ id: "01a05e73-d919-7362-be66-99b08e9fd82e", sequence: 218, timestamp: "2026-09-01T19:30:45.657816Z" }],
    },
    snapshotRows: {
      "mac-dev": { id: "01a05e71-e8d1-7a60-ba08-1db5469623df", sequence: 69132, timestamp: "2026-09-01T19:28:38.609917Z" },
      "odin-dev": { id: "01a05e71-f4da-7ba2-ae9c-1f0f54ffcb5d", sequence: 17853, timestamp: "2026-09-01T19:28:41.690004655Z" },
      frigg: { id: "01a05e71-f4e1-7f11-93cd-97ebeae682b0", sequence: 2249, timestamp: "2026-09-01T19:28:41.697091246Z" },
      fulla: { id: "01a05e71-f52e-7253-94a9-01cc4e7802bf", sequence: 217, timestamp: "2026-09-01T19:28:41.774008Z" },
    },
    tagFiles: {
      before: "M2.4-e21-tag98-before-mac-dev.json",
      after: "M2.4-e21-tag98-after-mac-dev.json",
    },
    dumpFile: "M2.4-e21-dump-epoch21.json",
    verifySnapshotFile: "M2.4-e21-verify-snapshot-21.txt",
    verifySetFile: "M2.4-e21-verify-set-3.json",
  },
};

const ceremonyFiles = (spec, seats = CEREMONY_SEATS) => [
  `${spec.prefix}-ceremony.txt`,
  ...Object.values(spec.tagFiles),
  spec.dumpFile,
  spec.verifySnapshotFile,
  spec.verifySetFile,
  ...seats.flatMap((seat) => [
    `${spec.prefix}-set-installed-${seat}.jsonl`,
    `${spec.prefix}-snapshot-installed-${seat}.jsonl`,
  ]),
];

function ceremonyOwner(sidecars, spec, seats) {
  const owners = ceremonyFiles(spec, seats).map((file) => {
    const matches = Object.entries(sidecars).filter(([, sidecar]) => sidecar.evidence_files.includes(file));
    assert.equal(matches.length, 1, `${spec.label}: ${file} must have exactly one fleet-sidecar owner`);
    return matches[0];
  });
  assert.equal(new Set(owners.map(([name]) => name)).size, 1, `${spec.label}: ceremony bundle is split across fleet sidecars`);
  assert.equal(owners[0][0], spec.sidecar, `${spec.label}: standing ceremony sidecar owner`);
  return owners[0];
}

function memberIdentity(member) {
  return {
    device_uuid: member.device_uuid,
    endpoint_id: member.endpoint_id,
    capability_pubkey: member.capability_pubkey,
  };
}

function stableTagMember(member) {
  return {
    ...memberIdentity(member),
    key_binding_words: member.key_binding_words,
    user_id: member.user_id,
  };
}

function assertCeremonyTag98(tag, label, { epoch, localUuid, expectedUuids, dump = null }) {
  assertExactFields(tag, CEREMONY_TAG98_FIELDS, `${label}: tag98`);
  assert.equal(tag.enabled, true, `${label}: mesh enabled`);
  assert.equal(tag.installed_epoch, epoch, `${label}: installed epoch`);
  assert.equal(tag.device_uuid, localUuid, `${label}: local seat identity`);
  assert(CEREMONY_UUID_RE.test(tag.device_uuid ?? ""), `${label}: device_uuid`);
  assert(CEREMONY_HEX64_RE.test(tag.endpoint_id ?? ""), `${label}: endpoint_id`);

  assertExactFields(tag.key_binding, CEREMONY_TAG98_KEY_BINDING_FIELDS, `${label}: key_binding`);
  assert.equal(tag.key_binding.rotation_pending, false, `${label}: rotation_pending`);
  assert.equal(tag.key_binding.installed_words, tag.key_binding.live_words, `${label}: installed/live key binding`);

  assert(Array.isArray(tag.members), `${label}: members`);
  assert.equal(tag.members.length, expectedUuids.length, `${label}: member cardinality`);
  assert.deepEqual(tag.members.map((member) => member.device_uuid), expectedUuids, `${label}: standing member identities/order`);
  for (const [i, member] of tag.members.entries()) {
    assertExactFields(member, CEREMONY_TAG98_MEMBER_FIELDS, `${label}: member ${i + 1}`);
    assert(CEREMONY_UUID_RE.test(member.device_uuid ?? ""), `${label}: member ${i + 1} device_uuid`);
    assert(CEREMONY_HEX64_RE.test(member.endpoint_id ?? ""), `${label}: member ${i + 1} endpoint_id`);
    assert(CEREMONY_HEX64_RE.test(member.capability_pubkey ?? ""), `${label}: member ${i + 1} capability_pubkey`);
    assert.equal(member.user_id, "operator", `${label}: member ${i + 1} user_id`);
    assert(typeof member.key_binding_words === "string" && member.key_binding_words !== "", `${label}: member ${i + 1} key binding`);
    assertIso(member.not_after, `${label}: member ${i + 1} not_after`);
  }
  assert.equal(new Set(tag.members.map((member) => member.device_uuid)).size, tag.members.length, `${label}: duplicate member`);
  assert.equal(new Set(tag.members.map((member) => member.endpoint_id)).size, tag.members.length, `${label}: duplicate member endpoint`);
  assert.equal(new Set(tag.members.map((member) => member.capability_pubkey)).size, tag.members.length, `${label}: duplicate member capability key`);
  const own = tag.members.filter((member) => member.device_uuid === localUuid);
  assert.equal(own.length, 1, `${label}: local membership`);
  assert.equal(own[0].endpoint_id, tag.endpoint_id, `${label}: local endpoint joins membership`);
  assert.equal(own[0].key_binding_words, tag.key_binding.live_words, `${label}: local key binding joins membership`);
  if (dump != null) {
    assert.deepEqual(tag.members.map(memberIdentity), dump.members, `${label}: tag membership does not join the offline dump`);
  }

  assertExactFields(tag.coordinator, CEREMONY_TAG98_COORDINATOR_FIELDS, `${label}: coordinator`);
  assert.equal(tag.coordinator.served_epoch, epoch, `${label}: coordinator served_epoch`);
  assert.equal(tag.coordinator.serving, false, `${label}: coordinator serving`);
  assert(Array.isArray(tag.coordinator.connections), `${label}: coordinator connections`);
  assert.equal(tag.coordinator.connections.length, 1, `${label}: coordinator connection cardinality`);
  const connection = tag.coordinator.connections[0];
  assertExactFields(connection, CEREMONY_TAG98_CONNECTION_FIELDS, `${label}: coordinator connection`);
  assert.equal(connection.connected, true, `${label}: coordinator connection state`);
  assert.equal(connection.origin, "static", `${label}: coordinator connection origin`);
  const coordinatorMember = tag.members.find((member) => member.device_uuid === CEREMONY_COORDINATOR_UUID);
  assert(coordinatorMember != null, `${label}: coordinator is not a member`);
  assert.equal(connection.endpoint_id, coordinatorMember.endpoint_id, `${label}: coordinator endpoint identity`);

  assert(Array.isArray(tag.peers), `${label}: peers`);
  assert.equal(tag.peers.length, tag.members.length - 1, `${label}: peer cardinality`);
  for (const [i, peer] of tag.peers.entries()) {
    assertExactFields(peer, CEREMONY_TAG98_PEER_FIELDS, `${label}: peer ${i + 1}`);
    assert(CEREMONY_UUID_RE.test(peer.device_uuid ?? ""), `${label}: peer ${i + 1} device_uuid`);
    assert(CEREMONY_HEX64_RE.test(peer.endpoint_id ?? ""), `${label}: peer ${i + 1} endpoint_id`);
    assert.equal(typeof peer.advertises_inference, "boolean", `${label}: peer ${i + 1} advertises_inference`);
    assert(peer.gone_reason == null || typeof peer.gone_reason === "string", `${label}: peer ${i + 1} gone_reason`);
    if (peer.last_transition_at != null) assertIso(peer.last_transition_at, `${label}: peer ${i + 1} last_transition_at`);
    assert(peer.path_kind == null || ["direct", "relay", "mixed"].includes(peer.path_kind), `${label}: peer ${i + 1} path_kind`);
    assert(["up", "gone"].includes(peer.presence), `${label}: peer ${i + 1} presence`);
    assert(peer.relay_url == null || typeof peer.relay_url === "string", `${label}: peer ${i + 1} relay_url`);
    assert(peer.rtt_ms == null || (typeof peer.rtt_ms === "number" && Number.isFinite(peer.rtt_ms) && peer.rtt_ms >= 0), `${label}: peer ${i + 1} rtt_ms`);
    const member = tag.members.find((candidate) => candidate.device_uuid === peer.device_uuid);
    assert(member != null && member.device_uuid !== localUuid, `${label}: peer ${i + 1} is not a remote member`);
    assert.equal(peer.endpoint_id, member.endpoint_id, `${label}: peer ${i + 1} endpoint identity`);
  }
  assert.deepEqual(
    tag.peers.map((peer) => peer.device_uuid).sort(),
    tag.members.filter((member) => member.device_uuid !== localUuid).map((member) => member.device_uuid).sort(),
    `${label}: peers are not exactly the remote members`,
  );

  assertExactFields(tag.relays, CEREMONY_TAG98_RELAYS_FIELDS, `${label}: relays`);
  assert(Array.isArray(tag.relays.authorized), `${label}: authorized relays`);
  assert.equal(tag.relays.authorized.length, 1, `${label}: authorized relay cardinality`);
  const authorized = tag.relays.authorized[0];
  assertExactFields(authorized, CEREMONY_TAG98_AUTHORIZED_FIELDS, `${label}: authorized relay`);
  assert(typeof authorized.name === "string" && authorized.name !== "", `${label}: authorized relay name`);
  assert(typeof authorized.region === "string" && authorized.region !== "", `${label}: authorized relay region`);
  assert(Number.isSafeInteger(authorized.roles) && authorized.roles >= 0, `${label}: authorized relay roles`);
  assert(typeof authorized.url === "string" && authorized.url !== "", `${label}: authorized relay url`);
  assert.deepEqual(tag.relays.bootstrap, [], `${label}: bootstrap relays`);
  assert.equal(tag.relays.bootstrap_active, false, `${label}: bootstrap_active`);
  assert(Array.isArray(tag.relays.effective), `${label}: effective relays`);
  assert.equal(tag.relays.effective.length, 1, `${label}: effective relay cardinality`);
  const effective = tag.relays.effective[0];
  assertExactFields(effective, CEREMONY_TAG98_EFFECTIVE_FIELDS, `${label}: effective relay`);
  assert(effective.gate_reason == null || typeof effective.gate_reason === "string", `${label}: relay gate_reason`);
  assert.equal(typeof effective.gated, "boolean", `${label}: relay gated`);
  assert.equal(effective.name, authorized.name, `${label}: authorized/effective relay name`);
  assert.equal(effective.url, authorized.url, `${label}: authorized/effective relay url`);
  assert(Number.isSafeInteger(effective.tier) && effective.tier >= 0, `${label}: relay tier`);
  assertIso(effective.tier_expiry, `${label}: relay tier_expiry`);
  assert.equal(tag.relays.selection, null, `${label}: relay selection`);
  assert.equal(tag.relays.staged_rebind, false, `${label}: staged_rebind`);
  return tag;
}

function readCeremonyDump(ctx, spec) {
  const dump = ctx.json(spec.dumpFile);
  assertExactFields(dump, CEREMONY_DUMP_FIELDS, `${spec.label}: offline dump`);
  assert.equal(dump.epoch, spec.epoch, `${spec.label}: dump epoch`);
  assert.equal(dump.format_version, 3, `${spec.label}: dump format_version`);
  assert.equal(dump.member_count, CEREMONY_MEMBER_UUIDS.length, `${spec.label}: dump member_count`);
  assert.deepEqual(dump.revoked_device_uuids, [], `${spec.label}: dump revoked_device_uuids`);
  assert(Array.isArray(dump.members), `${spec.label}: dump members`);
  assert.equal(dump.members.length, dump.member_count, `${spec.label}: dump member cardinality`);
  for (const [i, member] of dump.members.entries()) {
    assertExactFields(member, CEREMONY_DUMP_MEMBER_FIELDS, `${spec.label}: dump member ${i + 1}`);
    assert(CEREMONY_UUID_RE.test(member.device_uuid ?? ""), `${spec.label}: dump member ${i + 1} device_uuid`);
    assert(CEREMONY_HEX64_RE.test(member.endpoint_id ?? ""), `${spec.label}: dump member ${i + 1} endpoint_id`);
    assert(CEREMONY_HEX64_RE.test(member.capability_pubkey ?? ""), `${spec.label}: dump member ${i + 1} capability_pubkey`);
  }
  assert.equal(new Set(dump.members.map((member) => member.device_uuid)).size, dump.members.length, `${spec.label}: duplicate dump member`);
  assert.equal(new Set(dump.members.map((member) => member.endpoint_id)).size, dump.members.length, `${spec.label}: duplicate dump endpoint`);
  assert.equal(new Set(dump.members.map((member) => member.capability_pubkey)).size, dump.members.length, `${spec.label}: duplicate dump capability key`);
  assert.deepEqual(dump.members.map((member) => member.device_uuid), CEREMONY_MEMBER_UUIDS, `${spec.label}: standing dump identities/order`);
  assert.deepEqual(
    dump.members,
    CEREMONY_MEMBERS.map(({ capability_pubkey, device_uuid, endpoint_id }) => ({ capability_pubkey, device_uuid, endpoint_id })),
    `${spec.label}: standing dump membership/key identities`,
  );
  return dump;
}

function readCeremonySnapshotVerification(ctx, spec, dump) {
  const text = ctx.text(spec.verifySnapshotFile);
  let verified;
  try {
    verified = JSON.parse(text);
  } catch (error) {
    assert.fail(`${spec.label}: verify-snapshot text is not one JSON value: ${error.message}`);
  }
  assertExactFields(verified, CEREMONY_VERIFY_SNAPSHOT_FIELDS, `${spec.label}: verify-snapshot`);
  assert.equal(verified.verified, true, `${spec.label}: snapshot verified`);
  assert.equal(verified.policy, "production", `${spec.label}: snapshot verifier policy`);
  assert.equal(verified.epoch, spec.epoch, `${spec.label}: verified snapshot epoch`);
  assert.equal(verified.member_count, dump.member_count, `${spec.label}: verified snapshot member_count`);
  assert(Array.isArray(verified.admitted), `${spec.label}: admitted members`);
  assert.equal(verified.admitted.length, verified.member_count, `${spec.label}: admitted cardinality`);
  for (const [i, admitted] of verified.admitted.entries()) {
    assertExactFields(admitted, CEREMONY_ADMITTED_FIELDS, `${spec.label}: admitted member ${i + 1}`);
    assert(CEREMONY_UUID_RE.test(admitted.device_uuid ?? ""), `${spec.label}: admitted member ${i + 1} device_uuid`);
    assert(/^[a-z]+(?:-[a-z]+){3}$/.test(admitted.confirmation_words ?? ""), `${spec.label}: admitted member ${i + 1} confirmation_words`);
  }
  assert.equal(new Set(verified.admitted.map((member) => member.device_uuid)).size, verified.admitted.length, `${spec.label}: duplicate admitted member`);
  assert.equal(new Set(verified.admitted.map((member) => member.confirmation_words)).size, verified.admitted.length, `${spec.label}: duplicate confirmation words`);
  const expectedAdmitted = CEREMONY_MEMBERS
    .map(({ device_uuid, confirmation_words }) => ({ confirmation_words, device_uuid }))
    .sort((a, b) => a.device_uuid.localeCompare(b.device_uuid));
  assert.deepEqual(verified.admitted, expectedAdmitted, `${spec.label}: admitted identities/confirmation words`);
  assert.deepEqual(
    verified.admitted.map((member) => member.device_uuid).sort(),
    dump.members.map((member) => member.device_uuid).sort(),
    `${spec.label}: verifier admission does not join the dump membership`,
  );
  return verified;
}

function readCeremonySetVerification(ctx, spec) {
  const verified = ctx.json(spec.verifySetFile);
  assertExactFields(verified, CEREMONY_VERIFY_SET_FIELDS, `${spec.label}: verify-set`);
  assert.equal(verified.verified, true, `${spec.label}: grant set verified`);
  assert.equal(verified.seq, spec.seq, `${spec.label}: verified grant seq`);
  assert.equal(verified.issued_at_unix, spec.issuedAt, `${spec.label}: grant-set issued_at_unix`);
  assert.equal(verified.record_count, spec.records.length, `${spec.label}: grant record_count`);
  assert.deepEqual(verified.dropped_duplicate_ids, [], `${spec.label}: verifier dropped_duplicate_ids`);
  assert.equal(verified.dropped_unverifiable, 0, `${spec.label}: verifier dropped_unverifiable`);
  assert.equal(verified.refresh_interval_secs, null, `${spec.label}: verifier refresh_interval_secs`);
  assert.equal(verified.scope_device_uuid, null, `${spec.label}: verifier scope_device_uuid`);
  assert(Array.isArray(verified.records), `${spec.label}: verifier records`);
  assert.equal(verified.records.length, verified.record_count, `${spec.label}: verifier record cardinality`);
  for (const [i, record] of verified.records.entries()) {
    assertExactFields(record, CEREMONY_GRANT_HEADER_FIELDS, `${spec.label}: grant header ${i + 1}`);
    assert(["inference-egress", "ssh-admission"].includes(record.class), `${spec.label}: grant header ${i + 1} class`);
    assert(Number.isSafeInteger(record.not_before_unix) && record.not_before_unix > 0, `${spec.label}: grant header ${i + 1} not_before_unix`);
    assert(Number.isSafeInteger(record.expires_at_unix) && record.expires_at_unix > record.not_before_unix, `${spec.label}: grant header ${i + 1} expires_at_unix`);
    assert(typeof record.grant_id === "string" && record.grant_id !== "", `${spec.label}: grant header ${i + 1} grant_id`);
    assert.equal(record.human_in_loop, false, `${spec.label}: grant header ${i + 1} human_in_loop`);
    assert(CEREMONY_UUID_RE.test(record.seat_device_uuid ?? ""), `${spec.label}: grant header ${i + 1} seat_device_uuid`);
    assert(CEREMONY_UUID_RE.test(record.subject_user ?? ""), `${spec.label}: grant header ${i + 1} subject_user`);
    assert(record.use_count == null || (Number.isSafeInteger(record.use_count) && record.use_count > 0), `${spec.label}: grant header ${i + 1} use_count`);
  }
  assert.equal(new Set(verified.records.map((record) => record.grant_id)).size, verified.records.length, `${spec.label}: duplicate grant id`);
  assert.deepEqual(verified.records, spec.records, `${spec.label}: exact verifier-emitted grant headers/order`);
  return verified;
}

function assertCeremonyAuditRow(row, expected, eventKind, payloadFields, label) {
  assertExactFields(row, CEREMONY_AUDIT_ROW_FIELDS, label);
  assert.equal(row.id, expected.id, `${label}: standing audit id`);
  assert.equal(row.sequence, expected.sequence, `${label}: standing audit sequence`);
  assert.equal(row.timestamp, expected.timestamp, `${label}: standing audit timestamp`);
  assertIso(row.timestamp, `${label}: timestamp`);
  assert.equal(row.event_kind, eventKind, `${label}: event_kind`);
  for (const actor of ["actor_sandbox", "actor_session", "actor_task", "actor_user"]) {
    assert.equal(row[actor], null, `${label}: ${actor}`);
  }
  assertExactFields(row.payload, payloadFields, `${label}: payload`);
}

function readCeremonyAudit(ctx, spec, verifySnapshot, verifySet, seats) {
  const perSeat = {};
  const timestamps = [];
  const ids = [];
  for (const seat of seats) {
    const setFile = `${spec.prefix}-set-installed-${seat}.jsonl`;
    const setRows = ctx.jsonl(setFile);
    const expectedSetRows = spec.setRows[seat];
    assert.equal(setRows.length, expectedSetRows.length, `${spec.label} ${seat}: exact set harvest cardinality`);
    for (const [i, row] of setRows.entries()) {
      const expected = expectedSetRows[i];
      const label = `${spec.label} ${seat}: set row ${i + 1}`;
      assertCeremonyAuditRow(row, expected, "grant.set_installed", CEREMONY_SET_PAYLOAD_FIELDS, label);
      assert.equal(row.payload.authority_key_hex, CEREMONY_AUTHORITY_KEY_HEX, `${label}: authority root`);
      assert.equal(row.payload.seat_device_uuid, CEREMONY_SEAT_UUIDS[seat], `${label}: seat identity`);
      assert.equal(row.payload.source, "file", `${label}: source`);
      if (expected.legacySeq1 === true) {
        assert.deepEqual(row.payload, {
          authority_key_hex: CEREMONY_AUTHORITY_KEY_HEX,
          dropped_duplicate_ids: [],
          dropped_unverifiable: 0,
          issued_at_unix: 1787096972,
          records_verified: 1,
          refresh_interval_secs: 2592000,
          revoked_grant_ids: [],
          scope_device_uuid: "",
          seat_device_uuid: CEREMONY_SEAT_UUIDS.fulla,
          seq: 1,
          source: "file",
        }, `${label}: exact pre-existing fulla seq-1 install`);
      } else {
        assert.equal(row.payload.seq, verifySet.seq, `${label}: seq joins verifier header`);
        assert.equal(row.payload.issued_at_unix, verifySet.issued_at_unix, `${label}: issued_at joins verifier header`);
        assert.equal(row.payload.records_verified, verifySet.record_count, `${label}: record count joins verifier header`);
        assert.deepEqual(row.payload.dropped_duplicate_ids, verifySet.dropped_duplicate_ids, `${label}: duplicate drops join verifier header`);
        assert.equal(row.payload.dropped_unverifiable, verifySet.dropped_unverifiable, `${label}: unverifiable drops join verifier header`);
        // The watcher encodes an absent fleet-wide scope/refresh as ""/0;
        // the offline verifier emits null. Pin both emitted forms.
        assert.equal(row.payload.refresh_interval_secs, verifySet.refresh_interval_secs ?? 0, `${label}: refresh normalization`);
        assert.equal(row.payload.scope_device_uuid, verifySet.scope_device_uuid ?? "", `${label}: scope normalization`);
        assert.deepEqual(row.payload.revoked_grant_ids, spec.revoked, `${label}: exact revoked grant ids`);
      }
      ids.push(row.id);
      timestamps.push(row.timestamp);
    }
    for (let i = 1; i < setRows.length; i++) {
      assert(setRows[i].sequence > setRows[i - 1].sequence, `${spec.label} ${seat}: set sequence order`);
      assert(compareIso(setRows[i].timestamp, setRows[i - 1].timestamp) > 0, `${spec.label} ${seat}: set timestamp order`);
    }

    const snapshotFile = `${spec.prefix}-snapshot-installed-${seat}.jsonl`;
    const snapshotRows = ctx.jsonl(snapshotFile);
    assert.equal(snapshotRows.length, 1, `${spec.label} ${seat}: exact snapshot harvest cardinality`);
    const snapshot = snapshotRows[0];
    const label = `${spec.label} ${seat}: snapshot row`;
    assertCeremonyAuditRow(snapshot, spec.snapshotRows[seat], "mesh.snapshot_installed", CEREMONY_SNAPSHOT_PAYLOAD_FIELDS, label);
    assert.equal(snapshot.payload.authority_key_hex, CEREMONY_AUTHORITY_KEY_HEX, `${label}: authority root`);
    assert.equal(snapshot.payload.epoch, verifySnapshot.epoch, `${label}: epoch joins snapshot verifier`);
    assert.equal(snapshot.payload.members, verifySnapshot.member_count, `${label}: membership joins snapshot verifier`);
    assert.equal(snapshot.payload.source, spec.snapshotSources[seat], `${label}: source`);
    ids.push(snapshot.id);
    timestamps.push(snapshot.timestamp);
    perSeat[seat] = { grant: setRows.at(-1), grantRows: setRows, snapshot };
  }
  assert.equal(new Set(ids).size, ids.length, `${spec.label}: duplicate per-seat audit id`);
  return { perSeat, timestamps };
}

function readCeremony(ctx, o, sidecars, spec) {
  const seats = spec.label === "E20" ? o.e20Seats : o.e21Seats;
  assert(Array.isArray(seats) && seats.length > 0, `${spec.label}: no configured install seats`);
  assert.equal(new Set(seats).size, seats.length, `${spec.label}: duplicate configured install seat`);
  for (const seat of seats) {
    assert(Object.hasOwn(CEREMONY_SEAT_UUIDS, seat), `${spec.label}: unknown standing install seat ${seat}`);
  }
  assert(seats.includes("mac-dev"), `${spec.label}: mac-dev is required for the one-clock wall-clock observation`);
  const ceremonyFile = `${spec.prefix}-ceremony.txt`;
  const t0 = parseT0(ctx.text(ceremonyFile), ceremonyFile, spec.t0);
  const dump = readCeremonyDump(ctx, spec);
  const verifySnapshot = readCeremonySnapshotVerification(ctx, spec, dump);
  const verifySet = readCeremonySetVerification(ctx, spec);
  const audit = readCeremonyAudit(ctx, spec, verifySnapshot, verifySet, seats);
  const [sidecarName, owner] = ceremonyOwner(sidecars, spec, seats);
  const issuedAt = new Date(verifySet.issued_at_unix * 1000).toISOString();
  assert(compareIso(issuedAt, t0) >= 0, `${spec.label}: signing precedes its compose stamp`);
  assert(compareIso(issuedAt, audit.perSeat["mac-dev"].grant.timestamp) <= 0, `${spec.label}: mac-dev install precedes signing`);
  const windowStamps = [t0, issuedAt, ...audit.timestamps];
  for (const [i, stamp] of windowStamps.entries()) {
    assert(
      compareIso(stamp, owner.started) >= 0 && compareIso(stamp, owner.ended) <= 0,
      `${spec.label}: timestamp ${i + 1} is outside owning sidecar ${sidecarName}'s window`,
    );
  }
  // Tag/dump/verifier files have no capture stamp. Sidecar ownership proves
  // provenance, but it cannot manufacture an intra-run observation time.
  return { t0, dump, verifySnapshot, verifySet, seats, ...audit };
}

function deriveE20(ctx, o, sidecars) {
  assert.equal(o.membersBefore, 8, "E20: exact pre-ceremony member count");
  assert.equal(o.membersAfter, 9, "E20: exact post-ceremony member count");
  const spec = CEREMONY_SPECS.e20;
  const c = readCeremony(ctx, o, sidecars, spec);
  const before = assertCeremonyTag98(ctx.json(spec.tagFiles.before), spec.tagFiles.before, {
    epoch: 19,
    localUuid: CEREMONY_SEAT_UUIDS["mac-dev"],
    expectedUuids: CEREMONY_MEMBER_UUIDS.slice(0, -1),
  });
  const after = assertCeremonyTag98(ctx.json(spec.tagFiles.after), spec.tagFiles.after, {
    epoch: 20,
    localUuid: CEREMONY_SEAT_UUIDS["mac-dev"],
    expectedUuids: CEREMONY_MEMBER_UUIDS,
    dump: c.dump,
  });
  const afterFulla = assertCeremonyTag98(ctx.json(spec.tagFiles.afterFulla), spec.tagFiles.afterFulla, {
    epoch: 20,
    localUuid: CEREMONY_SEAT_UUIDS.fulla,
    expectedUuids: CEREMONY_MEMBER_UUIDS,
    dump: c.dump,
  });
  assert.deepEqual(afterFulla.members, after.members, "E20: mac-dev/fulla tag membership agrees");
  assert(before.members.every((member) => member.not_after === o.certNotAfter), "E20: epoch-19 expiry baseline");
  assert(after.members.every((member) => member.not_after === CEREMONY_E20_NOT_AFTER), "E20: exact refreshed expiry");
  assert.equal(
    unixMs(CEREMONY_E20_NOT_AFTER, "E20 refreshed expiry"),
    (CEREMONY_SPECS.e20.issuedAt + 30 * 24 * 60 * 60) * 1000,
    "E20: refreshed expiry is not exactly 30 days after signing",
  );
  assert(unixMs(CEREMONY_E20_NOT_AFTER, "E20 refreshed expiry") > unixMs(o.certNotAfter, "E20 expiry cutoff"), "E20: refreshed expiry does not outlive epoch 19");
  assert.deepEqual(
    before.members.map(stableTagMember),
    after.members.slice(0, -1).map(stableTagMember),
    "E20: carried membership/key identities changed during refresh",
  );
  const joined = after.members.filter((member) => !before.members.some((old) => old.device_uuid === member.device_uuid));
  assert.deepEqual(joined.map((member) => member.device_uuid), [CEREMONY_SEAT_UUIDS.fulla], "E20: exact one-member fulla addition");
  assert.deepEqual(c.verifySet.records, CEREMONY_E20_GRANT_HEADERS, "E20: exact seq-2 four-record headers");
  assert.deepEqual(spec.revoked, o.revokedAtSeq2, "E20: exact seq-2 revocation setting");
  const installedAt = unixMs(c.perSeat["mac-dev"].grant.timestamp, "E20 mac-dev set_installed timestamp");
  const t0Ms = unixMs(c.t0, "E20 t0");
  assert(installedAt >= t0Ms, "E20: the install precedes its own compose stamp");
  return { ...c, before, after, afterFulla, wallClockMs: installedAt - t0Ms, joinedUuid: joined[0].device_uuid };
}

function deriveE21(ctx, o, sidecars, e20) {
  const spec = CEREMONY_SPECS.e21;
  const c = readCeremony(ctx, o, sidecars, spec);
  const before = assertCeremonyTag98(ctx.json(spec.tagFiles.before), spec.tagFiles.before, {
    epoch: 20,
    localUuid: CEREMONY_SEAT_UUIDS["mac-dev"],
    expectedUuids: CEREMONY_MEMBER_UUIDS,
    dump: e20.dump,
  });
  const after = assertCeremonyTag98(ctx.json(spec.tagFiles.after), spec.tagFiles.after, {
    epoch: 21,
    localUuid: CEREMONY_SEAT_UUIDS["mac-dev"],
    expectedUuids: CEREMONY_MEMBER_UUIDS,
    dump: c.dump,
  });
  assert.deepEqual(before.members, e20.after.members, "E21: pre-ceremony tag does not continue E20 membership/keys");
  assert.deepEqual(c.dump.members, e20.dump.members, "E21: dump membership/keys do not continue E20");
  assert.deepEqual(c.verifySnapshot.admitted, e20.verifySnapshot.admitted, "E21: verifier admission identities changed from E20");
  assert.deepEqual(before.members.map(stableTagMember), after.members.map(stableTagMember), "E21: membership/key identity changed during refresh");
  assert(before.members.every((member) => member.not_after === CEREMONY_E20_NOT_AFTER), "E21: exact epoch-20 expiry baseline");
  assert(after.members.every((member) => member.not_after === CEREMONY_E21_NOT_AFTER), "E21: exact refreshed expiry");
  assert.equal(
    unixMs(CEREMONY_E21_NOT_AFTER, "E21 refreshed expiry"),
    (CEREMONY_SPECS.e21.issuedAt + 30 * 24 * 60 * 60) * 1000,
    "E21: refreshed expiry is not exactly 30 days after signing",
  );
  assert(unixMs(CEREMONY_E21_NOT_AFTER, "E21 refreshed expiry") > unixMs(CEREMONY_E20_NOT_AFTER, "E21 expiry baseline"), "E21: validity window was not refreshed");

  const oldById = new Map(e20.verifySet.records.map((record) => [record.grant_id, record]));
  const nextById = new Map(c.verifySet.records.map((record) => [record.grant_id, record]));
  const removed = [...oldById.keys()].filter((id) => !nextById.has(id));
  const added = [...nextById.keys()].filter((id) => !oldById.has(id));
  const carried = [...oldById.keys()].filter((id) => nextById.has(id));
  assert.deepEqual(removed, [o.revokedAtSeq3], "E21: exact removed verifier header");
  assert.deepEqual(added, CEREMONY_E21_ADDED_HEADERS.map((record) => record.grant_id), "E21: exact added verifier headers");
  assert.deepEqual(carried, [
    "offload-hosted-fallback-mac-dev-2",
    "ssh-frigg-from-mac-dev",
    "ssh-odin-dev-from-mac-dev",
  ], "E21: exact carried verifier headers");
  for (const id of carried) {
    assert.deepEqual(nextById.get(id), oldById.get(id), `E21: carried verifier header ${id} changed`);
  }
  assert.deepEqual(c.verifySet.records, CEREMONY_E21_GRANT_HEADERS, "E21: exact seq-3 five-record headers");
  assert.deepEqual(spec.revoked, [o.revokedAtSeq3], "E21: exact seq-3 audit revocation");
  const installedAt = unixMs(c.perSeat["mac-dev"].grant.timestamp, "E21 mac-dev set_installed timestamp");
  const t0Ms = unixMs(c.t0, "E21 t0");
  assert(installedAt >= t0Ms, "E21: the install precedes its own compose stamp");
  return { ...c, before, after, wallClockMs: installedAt - t0Ms };
}

// ---- G1: the stock-client matrix ----
const G1_REQUIRED_LEGS = [
  "ssh-true",
  "ssh-cat-roundtrip",
  "scp-up-down",
  "sftp-put-get",
  "rsync-up-down",
  "cleanup",
];
const G1_TIMED_LEGS = new Set(G1_REQUIRED_LEGS.slice(0, -1));
const G1_TRANSFER_LEGS = new Set(["ssh-cat-roundtrip", "scp-up-down", "sftp-put-get", "rsync-up-down"]);
const G1_UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const G1_NULL_AUDIT_TAG = "M2.4-g1-frigg-odin";
// The daemon's last close row and the collector's `ended` stamp race on the
// last leg: both are millisecond-truncated wall clocks in two processes, and
// every committed matrix's final close landed in the SAME millisecond as
// `ended` (0.4–0.7 ms past it in the raw stamps). A row in the next
// millisecond is the same close; a row seconds later is another session.
// G6 bounds the identical shape with the same 2 s window.
const G1_CLOSE_TOLERANCE_MS = 2_000;
const G1_SPECS = {
  "M2.4-g1-lan": { alias: "odin-dev", vscodeRequired: true },
  "M2.4-g1-cgnat": { alias: "mac-dev", vscodeRequired: true },
  "M2.4-g1-frigg": { alias: "frigg-mesh", vscodeRequired: false },
  "M2.4-g1-frigg-odin": { alias: "frigg-mesh", vscodeRequired: false },
};

function deriveG1Audit(g1, tag, started, ended, failed, skipped) {
  if (g1.audit == null) {
    assert.equal(
      tag,
      G1_NULL_AUDIT_TAG,
      `${tag}: audit read-back is required; only the immutable ${G1_NULL_AUDIT_TAG} artifact may carry audit:null`,
    );
    return { present: false, peer: null };
  }
  assert(typeof g1.audit === "object" && !Array.isArray(g1.audit), `${tag}: audit read-back must be an object`);
  assert(Array.isArray(g1.audit.rows) && g1.audit.rows.length > 0, `${tag}: audit read-back has no matrix rows`);
  const peers = new Set();
  const pathKinds = {};
  const dialKinds = [];
  let bytesUpTotal = 0;
  let bytesDownTotal = 0;
  let previousSequence = null;
  let previousTimestamp = null;
  for (const [i, row] of g1.audit.rows.entries()) {
    assert(row != null && typeof row === "object" && !Array.isArray(row), `${tag}: audit row ${i + 1} is not an object`);
    assert(typeof row.id === "string" && row.id !== "", `${tag}: audit row ${i + 1} has no id`);
    assert(Number.isSafeInteger(row.sequence) && row.sequence >= 0, `${tag}: audit row ${i + 1} has no safe sequence`);
    if (previousSequence != null) {
      assert(row.sequence > previousSequence, `${tag}: audit rows do not advance at sequence ${previousSequence} -> ${row.sequence}`);
    }
    previousSequence = row.sequence;
    const timestamp = unixMs(row.timestamp, `${tag}: audit row ${i + 1} timestamp`);
    assert(timestamp >= started && timestamp <= ended + G1_CLOSE_TOLERANCE_MS, `${tag}: audit row ${i + 1} timestamp is outside the matrix window`);
    if (previousTimestamp != null) {
      assert(timestamp >= previousTimestamp, `${tag}: audit row timestamps go backwards at row ${i + 1}`);
    }
    previousTimestamp = timestamp;
    assert.equal(row.event_kind, "ssh.stream_closed", `${tag}: audit row ${i + 1} event kind`);
    const payload = row.payload;
    assert(payload != null && typeof payload === "object" && !Array.isArray(payload), `${tag}: audit row ${i + 1} has no payload`);
    assert.equal(payload.direction, "dialed", `${tag}: audit row ${i + 1} direction`);
    assert.equal(payload.target_service, "ssh", `${tag}: audit row ${i + 1} target service`);
    const peer = payload.peer_device_uuid;
    assert(G1_UUID_RE.test(peer ?? ""), `${tag}: audit row ${i + 1} has no canonical peer uuid`);
    assert(Number.isSafeInteger(payload.bytes_up) && payload.bytes_up >= 0, `${tag}: audit row ${i + 1} bytes_up`);
    assert(Number.isSafeInteger(payload.bytes_down) && payload.bytes_down >= 0, `${tag}: audit row ${i + 1} bytes_down`);
    assert(Number.isSafeInteger(payload.duration_ms) && payload.duration_ms >= 0, `${tag}: audit row ${i + 1} duration_ms`);
    assert(["direct", "relay", "mixed"].includes(payload.path_kind), `${tag}: audit row ${i + 1} path_kind`);
    assert(["cold", "warm"].includes(payload.dial_kind), `${tag}: audit row ${i + 1} dial_kind`);
    assert.equal(typeof payload.clean, "boolean", `${tag}: audit row ${i + 1} clean`);
    peers.add(peer);
    pathKinds[payload.path_kind] = (pathKinds[payload.path_kind] ?? 0) + 1;
    dialKinds.push(payload.dial_kind);
    bytesUpTotal += payload.bytes_up;
    bytesDownTotal += payload.bytes_down;
  }
  assert.equal(peers.size, 1, `${tag}: matrix audit rows name more than one peer (${[...peers].join(", ")})`);
  assert(Number.isSafeInteger(bytesUpTotal), `${tag}: audit bytes_up_total exceeds the safe integer range`);
  assert(Number.isSafeInteger(bytesDownTotal), `${tag}: audit bytes_down_total exceeds the safe integer range`);
  if (failed.length === 0) {
    // A completed matrix creates six sessions without rsync and eight with
    // it: ssh true, cat, two scp, one sftp, two rsync, and cleanup.
    const expectedRows = skipped.length === 0 ? 8 : 6;
    assert.equal(g1.audit.rows.length, expectedRows, `${tag}: completed matrix audit row count`);
  }
  assert.equal(g1.audit.dialed_rows, g1.audit.rows.length, `${tag}: audit dialed_rows does not match rows`);
  assert.deepEqual(g1.audit.path_kinds, pathKinds, `${tag}: audit path_kinds does not recompute from rows`);
  assert.deepEqual(g1.audit.dial_kinds, dialKinds, `${tag}: audit dial_kinds does not recompute from rows`);
  assert.equal(g1.audit.bytes_up_total, bytesUpTotal, `${tag}: audit bytes_up_total does not recompute from rows`);
  assert.equal(g1.audit.bytes_down_total, bytesDownTotal, `${tag}: audit bytes_down_total does not recompute from rows`);
  return { present: true, peer: [...peers][0] };
}

function vscodePeer(text, tag) {
  const peers = new Set();
  const re = /Authenticated to ([0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12})\.mesh \(via proxy\)/g;
  for (const match of text.matchAll(re)) peers.add(match[1]);
  assert(peers.size > 0, `${tag}-vscode.txt: no 'Authenticated to <uuid>.mesh (via proxy)' proof line`);
  assert.equal(peers.size, 1, `${tag}-vscode.txt: proof lines name more than one peer (${[...peers].join(", ")})`);
  return [...peers][0];
}

function deriveG1(ctx, tag) {
  const spec = G1_SPECS[tag];
  assert(spec != null, `${tag}: no G1 tag contract`);
  const g1 = ctx.json(`${tag}-g1.json`);
  assert.equal(g1.leg, "g1-client-matrix", `${tag}: leg`);
  assert.equal(g1.tag, tag, `${tag}: tag`);
  assert.equal(g1.alias, spec.alias, `${tag}: alias`);
  assert(Number.isSafeInteger(g1.size_bytes) && g1.size_bytes > 0, `${tag}: size_bytes must be a positive safe integer`);
  assert(/^[0-9a-f]{64}$/.test(g1.payload_sha256 ?? ""), `${tag}: payload_sha256 must be lowercase sha256 hex`);
  const started = unixMs(g1.started, `${tag}.started`);
  const ended = unixMs(g1.ended, `${tag}.ended`);
  assert(ended >= started, `${tag}: ended precedes started`);
  assert(g1.clients != null && typeof g1.clients === "object", `${tag}: clients`);
  assert(typeof g1.clients.ssh === "string" && g1.clients.ssh.trim() !== "", `${tag}: ssh client version`);
  assert(Array.isArray(g1.legs), `${tag}: legs must be a list`);
  assert.deepEqual(g1.legs.map((l) => l?.leg), G1_REQUIRED_LEGS, `${tag}: the six required legs, in collection order`);
  for (const leg of g1.legs) {
    assert(["pass", "fail", "skipped"].includes(leg.status), `${tag} ${leg.leg}: status must be pass|fail|skipped`);
    assert(typeof leg.detail === "string", `${tag} ${leg.leg}: detail must be a string`);
    if (leg.status === "pass") {
      assert.equal(leg.exit_code, 0, `${tag} ${leg.leg}: a passing leg exits 0`);
    } else if (leg.status === "fail") {
      // A failed leg is not always a nonzero exit: the sha256-both-ends
      // check fails a leg whose client exited 0 with different bytes (the
      // very thing it exists to catch), and a signal-killed client reports
      // null. The status is the verdict; `detail` says why.
      assert(leg.exit_code === null || Number.isSafeInteger(leg.exit_code), `${tag} ${leg.leg}: a failed leg has an integer or null exit code`);
    } else {
      assert.equal(leg.leg, "rsync-up-down", `${tag}: only rsync may be skipped`);
      assert.equal(leg.exit_code, null, `${tag} rsync-up-down: a skipped leg has a null exit code`);
    }
    if (G1_TIMED_LEGS.has(leg.leg) && leg.status !== "skipped") {
      assert(typeof leg.ms === "number" && Number.isFinite(leg.ms) && leg.ms >= 0, `${tag} ${leg.leg}: ms must be finite and nonnegative`);
    } else {
      assert(!Object.hasOwn(leg, "ms"), `${tag} ${leg.leg}: this outcome has no elapsed-time field`);
    }
    if (G1_TRANSFER_LEGS.has(leg.leg) && leg.status === "pass") {
      assert.equal(leg.bytes, g1.size_bytes, `${tag} ${leg.leg}: successful bytes must equal size_bytes`);
    } else if (Object.hasOwn(leg, "bytes")) {
      assert(
        G1_TRANSFER_LEGS.has(leg.leg) && Number.isSafeInteger(leg.bytes) && leg.bytes === g1.size_bytes,
        `${tag} ${leg.leg}: bytes, when present, must be the transferred size_bytes`,
      );
    }
  }
  const failed = g1.legs.filter((l) => l.status === "fail").map((l) => l.leg);
  const skipped = g1.legs.filter((l) => l.status === "skipped").map((l) => l.leg);
  const passed = g1.legs.every((l) => l.status === "pass");
  assert.equal(
    g1.all_passed,
    passed,
    `${tag}: all_passed ${g1.all_passed} contradicts the required leg statuses`,
  );
  assert.deepEqual(g1.skipped, skipped, `${tag}: the skipped list does not match the leg statuses`);
  if (skipped.length > 0) assert.equal(g1.clients.rsync, null, `${tag}: skipped rsync must be absent from clients`);
  else assert(typeof g1.clients.rsync === "string" && g1.clients.rsync.trim() !== "", `${tag}: exercised rsync has no client version`);
  const audit = deriveG1Audit(g1, tag, started, ended, failed, skipped);

  const vscode = spec.vscodeRequired ? ctx.text(`${tag}-vscode.txt`) : ctx.optionalText(`${tag}-vscode.txt`);
  let authenticatedPeer = null;
  if (vscode != null) {
    authenticatedPeer = vscodePeer(vscode, tag);
    assert(audit.present, `${tag}: VS Code proof has no matrix audit read-back`);
    assert.equal(authenticatedPeer, audit.peer, `${tag}: VS Code authenticated peer does not match the matrix audit peer`);
  }
  return { g1, failed, skipped, passed, audit, vscode, authenticatedPeer };
}

function g1Sentence(tag, leg) {
  const passes = leg.g1.legs.filter((l) => l.status === "pass").map((l) => l.leg);
  const skipped = leg.g1.skipped;
  const client = leg.g1.clients.ssh ?? "ssh (version unread)";
  return (
    `transcripts/${tag}-g1.json (${client}${leg.g1.clients.rsync == null ? ", rsync absent" : `, ${leg.g1.clients.rsync}`}, ` +
    `${int(leg.g1.size_bytes)} B payload, sha256 both ends): ${passes.length} leg(s) passed (${passes.join(", ") || "none"})` +
    `${skipped.length ? `, ${skipped.length} skipped and NAMED (${skipped.join(", ")}) — a skipped leg is a client absent on that box, never a pass` : ""}` +
    `${leg.failed.length ? `, FAILED: ${leg.failed.join(", ")}` : ""}. ` +
    `VS Code Remote-SSH: ${leg.vscode == null ? "not run" : `run, its authenticated-via-proxy line in transcripts/${tag}-vscode.txt is bound to audit peer ${leg.authenticatedPeer}`}` +
    (leg.audit.present ? "" :
      "; audit read-back absent — M2.4-only ratification item: the derivation accepted a null without a deferral; " +
      "the six client outcomes remain ratified smoke, but lack matrix-scoped hash-chain target/path binding, a limitation " +
      "that does not invalidate the observed client behavior; future G1 collections require the three audit arguments")
  );
}

// ---- G2: the fleet gate scan ----
const G2_FLEET = {
  thor: "macos",
  odin: "linux",
  frigg: "linux",
  fulla: "macos",
  mjolnir: "windows",
  baldur: "windows",
};
const G2_EXTERNAL_STATES = new Set(["open", "closed", "absent", "unresolved", "error"]);
const G2_ON_NODE_STATES = new Set(["loopback", "wildcard", "lan", "none", "no-listener-or-unreachable", "error"]);
const G2_SCAN_FIELDS = ["mode", "port", "probe", "seats"];
const G2_SEAT_FIELDS = ["external_v4", "external_v6", "name", "on_node_class", "os"];

function deriveG2(ctx) {
  const scan = ctx.json("M2.4-g2-scan-gate.json");
  const text = ctx.text("M2.4-g2-scan-gate.txt");
  assertExactFields(scan, G2_SCAN_FIELDS, "G2: scan");
  assert.equal(scan.probe, "ssh-exposure", "G2: probe");
  assert.equal(scan.port, 22, "G2: the fleet gate is specifically the SSH port-22 scan");
  assert.equal(scan.mode, "gate", "G2: the committed scan must be a --expect-loopback GATE run, not a record run");
  assert(Array.isArray(scan.seats), "G2: seats is not a list");
  assert.equal(scan.seats.length, Object.keys(G2_FLEET).length, "G2: the exact standing six-seat roster");
  assert.deepEqual(
    Object.fromEntries(scan.seats.map(({ name, os }) => [name, os])),
    G2_FLEET,
    "G2: the exact standing six-seat roster and OS mapping",
  );
  assert.equal(text, expectedScanText(scan), "G2: the class-only scan text matches its JSON");
  const findings = [];
  for (const s of scan.seats) {
    assertExactFields(s, G2_SEAT_FIELDS, `G2: seat ${s?.name ?? "<unnamed>"}`);
    for (const [family, state] of [["v4", s.external_v4], ["v6", s.external_v6]]) {
      assert(
        G2_EXTERNAL_STATES.has(state),
        `G2: ${s.name} external_${family} must be open|closed|absent|unresolved|error`,
      );
    }
    if (s.os === "windows") {
      assert.equal(s.on_node_class, "n/a-windows", `G2: ${s.name} is the Windows carve-out`);
      continue;
    }
    assert(
      G2_ON_NODE_STATES.has(s.on_node_class),
      `G2: ${s.name} on_node_class must be loopback|wildcard|lan|none|no-listener-or-unreachable|error; n/a-windows belongs only to Windows`,
    );
    if (s.on_node_class !== "loopback") findings.push(`${s.name} classifies '${s.on_node_class}'`);
    if (s.external_v4 === "absent" && s.external_v6 === "absent") {
      findings.push(`${s.name} resolves no external address family (inconclusive — fails closed)`);
    }
    for (const [family, state] of [["v4", s.external_v4], ["v6", s.external_v6]]) {
      if (state === "open") findings.push(`${s.name} answers externally (${family}=open)`);
      else if (state === "unresolved" || state === "error") findings.push(`${s.name} external ${family}=${state} (inconclusive — fails closed)`);
    }
  }
  return { scan, findings };
}

// ---- G3: the flip ----
const G3_DIALER_UUID = "47a22b92-ecae-4dfc-8e0b-028ea98c47c9";
const G3_TARGET_UUID = "c41d6486-5f89-4b3e-9e51-357baef8e1da";
const G3_SUMMARY_FIELDS = [
  "actions", "cmd", "echoed", "echoes_lost", "ended_iso", "exit", "first_echo_after_flip_ms",
  "host", "interval_ms", "interrupted_signal", "keystrokes", "marks", "max_inter_echo_gap_ms",
  "max_sample_rtt_ms", "platform", "probe", "relay", "rows_recorded", "rows_truncated", "rtt_ms",
  "runtime", "started_iso", "survived",
];
const G3_CONTEXT_FIELDS = {
  a: [
    "carrier", "d2_negative_control", "dialer", "first_echo_after_flip_ms", "flip", "max_inter_echo_gap_ms",
    "mechanism", "rows_file", "rows_note", "survived", "target", "tether", "tunnel_down_verified", "tunnel_note",
  ],
  b: [
    "carrier", "d2_negative_control", "dialer", "direct_block_mechanism", "finding",
    "first_echo_after_flip_ms", "max_inter_echo_gap_ms", "mechanism", "relay_geography_note", "rows_file",
    "rows_note", "survived", "target", "tether", "tunnel_down_verified", "tunnel_note",
  ],
};
const G3_AUDIT_FIELDS = [
  "actor_sandbox", "actor_session", "actor_task", "actor_user", "event_kind", "id", "payload", "sequence", "timestamp",
];
const G3_AUDIT_PAYLOAD_FIELDS = [
  "bytes_down", "bytes_up", "clean", "dial_kind", "direction", "duration_ms", "path_kind", "peer_device_uuid",
  "target_service",
];

function assertExactFields(value, fields, label) {
  assert(value != null && typeof value === "object" && !Array.isArray(value), `${label}: expected an object`);
  assert.deepEqual(Object.keys(value).sort(), [...fields].sort(), `${label}: fields`);
}

function deriveG3Rtt(summary, samples, phases, tag, mech) {
  assertExactFields(summary, G3_SUMMARY_FIELDS, `${tag}: summary`);
  assert.equal(summary.probe, "rtt", `${tag}: not an rtt-probe summary`);
  assert.equal(summary.cmd, "ssh odin-dev cat", `${tag}: sampled command`);
  assert.equal(summary.interval_ms, 100, `${tag}: the G3 cadence is 100 ms`);
  assert.equal(summary.relay, "managed", `${tag}: the flip runs declare relay: managed`);
  assert.equal(summary.host, "thor", `${tag}: the probe ran on the dialing seat thor`);
  assert.equal(summary.platform, "darwin", `${tag}: the dialing seat platform`);
  assert(typeof summary.runtime === "string" && summary.runtime.trim() !== "", `${tag}: runtime`);
  const startedMs = unixMs(summary.started_iso, `${tag}: started_iso`);
  const endedMs = unixMs(summary.ended_iso, `${tag}: ended_iso`);
  assert(endedMs >= startedMs, `${tag}: ended_iso precedes started_iso`);
  assert.equal(typeof summary.survived, "boolean", `${tag}: survived is boolean`);
  assert(
    summary.interrupted_signal == null || ["SIGINT", "SIGTERM", "SIGHUP"].includes(summary.interrupted_signal),
    `${tag}: interrupted_signal`,
  );
  assertExactFields(summary.rtt_ms, ["max", "n", "p50", "p95"], `${tag}: rtt_ms`);
  assert(summary.exit != null && typeof summary.exit === "object" && !Array.isArray(summary.exit), `${tag}: exit`);
  assertExactFields(
    summary.exit,
    ["code", "signal", ...(Object.hasOwn(summary.exit, "error") ? ["error"] : [])],
    `${tag}: exit`,
  );
  assert(summary.exit.code == null || Number.isInteger(summary.exit.code), `${tag}: exit code`);
  assert(summary.exit.signal == null || typeof summary.exit.signal === "string", `${tag}: exit signal`);
  if (Object.hasOwn(summary.exit, "error")) {
    assert(typeof summary.exit.error === "string" && summary.exit.error !== "", `${tag}: exit error`);
  }
  assert.equal(
    [summary.exit.code != null, summary.exit.signal != null, Object.hasOwn(summary.exit, "error")].filter(Boolean).length,
    1,
    `${tag}: exit must record exactly one of code, signal or error`,
  );

  assert.equal(summary.rows_truncated, 0, `${tag}: --max-rows truncated the sample file; the recomputation cannot be complete`);
  assert.equal(samples.length, summary.rows_recorded, `${tag}: sample rows`);
  assert.equal(samples.length, summary.keystrokes, `${tag}: one raw row per attempted keystroke`);
  const echoed = [];
  const lost = [];
  let priorMono = null;
  let priorUnix = null;
  for (let i = 0; i < samples.length; i++) {
    const row = samples[i];
    assertExactFields(row, ["i", "mono_ms", "rtt_ms", "unix_ms"], `${tag}: sample ${i}`);
    assert.equal(row.i, i, `${tag}: sample indices are contiguous from zero`);
    if (row.rtt_ms == null) {
      assert.equal(row.unix_ms, null, `${tag}: lost sample ${i} unix_ms`);
      assert.equal(row.mono_ms, null, `${tag}: lost sample ${i} mono_ms`);
      lost.push(row);
      continue;
    }
    assert(typeof row.rtt_ms === "number" && Number.isFinite(row.rtt_ms) && row.rtt_ms >= 0, `${tag}: sample ${i} rtt_ms`);
    assert(Number.isSafeInteger(row.unix_ms) && row.unix_ms >= 0, `${tag}: sample ${i} unix_ms`);
    assert(typeof row.mono_ms === "number" && Number.isFinite(row.mono_ms) && row.mono_ms >= 0, `${tag}: sample ${i} mono_ms`);
    assert(
      Math.abs(row.unix_ms - startedMs - row.mono_ms) <= 10,
      `${tag}: sample ${i} wall and monotonic timestamps do not share the summary's origin`,
    );
    if (priorMono != null) assert(row.mono_ms >= priorMono, `${tag}: echoed sample mono_ms is not ordered`);
    if (priorUnix != null) assert(row.unix_ms >= priorUnix, `${tag}: echoed sample unix_ms is not ordered`);
    priorMono = row.mono_ms;
    priorUnix = row.unix_ms;
    echoed.push(row);
  }
  assert.equal(echoed.length, summary.echoed, `${tag}: echoed rows`);
  assert.equal(lost.length, summary.echoes_lost, `${tag}: lost rows`);
  assert.equal(summary.echoed + summary.echoes_lost, summary.keystrokes, `${tag}: echoed + lost does not equal keystrokes`);
  const rtt = assertStats(summary.rtt_ms, echoed.map((row) => row.rtt_ms), `${tag}.rtt_ms`);
  assert(
    Math.abs(finite(summary.max_sample_rtt_ms, `${tag}: max_sample_rtt_ms`) - rtt.max) < EXACT,
    `${tag}: max_sample_rtt_ms does not recompute from the raw samples`,
  );
  let maxGap = 0;
  for (let i = 1; i < echoed.length; i++) maxGap = Math.max(maxGap, echoed[i].mono_ms - echoed[i - 1].mono_ms);
  assert(
    Math.abs(maxGap - finite(summary.max_inter_echo_gap_ms, `${tag}: max_inter_echo_gap_ms`)) < GAP_TOLERANCE_MS,
    `${tag}: max_inter_echo_gap_ms ${summary.max_inter_echo_gap_ms} != recomputed ${maxGap} from the raw samples`,
  );

  assert(Array.isArray(phases) && phases.length >= 1, `${tag}: no phase rows`);
  let priorPhaseMono = null;
  let priorPhaseUnix = null;
  for (let i = 0; i < phases.length; i++) {
    const phase = phases[i];
    assertExactFields(phase, ["iso", "mark", "mono_ms", "note", "unix"], `${tag}: phase ${i}`);
    assert(typeof phase.mark === "string" && phase.mark !== "", `${tag}: phase ${i} mark`);
    assert(typeof phase.note === "string" && phase.note !== "", `${tag}: phase ${i} note`);
    assert(typeof phase.mono_ms === "number" && Number.isFinite(phase.mono_ms) && phase.mono_ms >= 0, `${tag}: phase ${i} mono_ms`);
    assert(typeof phase.unix === "number" && Number.isFinite(phase.unix), `${tag}: phase ${i} unix`);
    const phaseUnixMs = unixMs(phase.iso, `${tag}: phase ${i} iso`);
    assert(Math.abs(phaseUnixMs - phase.unix * 1000) <= 1, `${tag}: phase ${i} unix and iso disagree`);
    assert(
      Math.abs(phaseUnixMs - startedMs - phase.mono_ms) <= 10,
      `${tag}: phase ${i} wall and monotonic timestamps do not share the summary's origin`,
    );
    if (priorPhaseMono != null) assert(phase.mono_ms >= priorPhaseMono, `${tag}: phase mono_ms is not ordered`);
    if (priorPhaseUnix != null) assert(phase.unix >= priorPhaseUnix, `${tag}: phase unix is not ordered`);
    priorPhaseMono = phase.mono_ms;
    priorPhaseUnix = phase.unix;
  }
  assert.deepEqual(summary.marks, phases, `${tag}: summary marks do not match the raw phase rows`);

  assert(Array.isArray(summary.actions), `${tag}: actions is not a list`);
  assert.deepEqual(summary.actions.map((action) => action?.mark), ["flip", "restore"], `${tag}: one flip and one paired restore action`);
  const actionParts = new Map();
  for (const action of summary.actions) {
    assert(action != null && typeof action === "object" && !Array.isArray(action), `${tag}: ${action?.mark} action`);
    assertExactFields(
      action,
      [
        "code", "mark", "signal", "started_mono_ms",
        ...(Object.hasOwn(action, "effect_mono_ms") ? ["effect_mono_ms"] : []),
        ...(Object.hasOwn(action, "error") ? ["error"] : []),
      ],
      `${tag}: ${action.mark} action`,
    );
    assert(typeof action.started_mono_ms === "number" && Number.isFinite(action.started_mono_ms), `${tag}: ${action.mark} action start`);
    assert(action.code == null || Number.isInteger(action.code), `${tag}: ${action.mark} action code`);
    assert(action.signal == null || typeof action.signal === "string", `${tag}: ${action.mark} action signal`);
    if (Object.hasOwn(action, "error")) {
      assert(typeof action.error === "string" && action.error !== "", `${tag}: ${action.mark} action error`);
    }
    assert.equal(
      [action.code != null, action.signal != null, Object.hasOwn(action, "error")].filter(Boolean).length,
      1,
      `${tag}: ${action.mark} action must record exactly one of code, signal or error`,
    );
    const startRows = phases.filter((phase) => phase.mark === `${action.mark}-start`);
    const effectRows = phases.filter((phase) => phase.mark === action.mark);
    const doneRows = phases.filter((phase) => phase.mark === `${action.mark}-done`);
    assert.equal(startRows.length, 1, `${tag}: ${action.mark} has exactly one start phase`);
    assert.equal(doneRows.length, 1, `${tag}: ${action.mark} has exactly one done phase`);
    assert.equal(action.started_mono_ms, startRows[0].mono_ms, `${tag}: ${action.mark} action start does not join its phase`);
    const succeeded = action.code === 0 && action.signal == null && !Object.hasOwn(action, "error");
    if (succeeded) {
      assert.equal(effectRows.length, 1, `${tag}: successful ${action.mark} has exactly one effect phase`);
      assert(
        typeof action.effect_mono_ms === "number" && Number.isFinite(action.effect_mono_ms),
        `${tag}: ${action.mark} action effect`,
      );
      assert.equal(action.effect_mono_ms, effectRows[0].mono_ms, `${tag}: ${action.mark} action effect does not join its phase`);
      assert.equal(doneRows[0].mono_ms, effectRows[0].mono_ms, `${tag}: ${action.mark} done does not join its effect phase`);
      assert.equal(doneRows[0].note, "exit 0", `${tag}: ${action.mark} done note`);
      assert.equal(startRows[0].note, effectRows[0].note, `${tag}: ${action.mark} command changed between start and effect`);
    } else {
      assert.equal(effectRows.length, 0, `${tag}: failed ${action.mark} still has an effect phase`);
      assert(!Object.hasOwn(action, "effect_mono_ms"), `${tag}: failed ${action.mark} has an effect time`);
      const doneNote = Object.hasOwn(action, "error") ? action.error : `exit ${action.code}`;
      assert.equal(doneRows[0].note, doneNote, `${tag}: ${action.mark} done note does not record its outcome`);
    }
    assert(doneRows[0].mono_ms >= startRows[0].mono_ms, `${tag}: ${action.mark} completed before it started`);
    actionParts.set(action.mark, { action, start: startRows[0], effect: effectRows[0] ?? null, done: doneRows[0], succeeded });
  }
  const flip = actionParts.get("flip");
  const restore = actionParts.get("restore");
  const actionMarks = ({ succeeded, action }) => [`${action.mark}-start`, ...(succeeded ? [action.mark] : []), `${action.mark}-done`];
  const expectedMarks = mech === "a"
    ? ["start", ...actionMarks(flip), ...actionMarks(restore), "end"]
    : ["start", ...actionMarks(flip), "end", ...actionMarks(restore)];
  assert.deepEqual(phases.map((phase) => phase.mark), expectedMarks, `${tag}: phase order for mechanism ${mech.toUpperCase()}`);
  const startPhase = phases[0];
  const endPhase = phases.find((phase) => phase.mark === "end");
  assert(endPhase != null, `${tag}: no end mark was stamped`);
  assert.equal(startPhase.note, summary.cmd, `${tag}: start phase does not name the sampled command`);
  assert.equal(endPhase.note, `keystrokes ${summary.keystrokes} echoed ${summary.echoed}`, `${tag}: end phase counts`);
  assert(Math.abs(unixMs(startPhase.iso, `${tag}: start phase`) - startedMs) <= 2_000, `${tag}: start phase is not in the summary window`);
  assert(Math.abs(unixMs(endPhase.iso, `${tag}: end phase`) - endedMs) <= 2_000, `${tag}: end phase is not in the summary window`);
  assert(echoed.every((row) => row.mono_ms >= startPhase.mono_ms && row.mono_ms <= endPhase.mono_ms), `${tag}: an echo falls outside the phase window`);

  let firstAfterFlipMs = null;
  if (flip.succeeded) {
    const before = echoed.filter((row) => row.mono_ms <= flip.effect.mono_ms).at(-1);
    const after = echoed.find((row) => row.mono_ms > flip.effect.mono_ms);
    assert(before != null && after != null, `${tag}: successful flip is not bracketed by echoes`);
    firstAfterFlipMs = after.mono_ms - flip.effect.mono_ms;
    assert(
      Math.abs(firstAfterFlipMs - finite(summary.first_echo_after_flip_ms, `${tag}: first_echo_after_flip_ms`)) < GAP_TOLERANCE_MS,
      `${tag}: first_echo_after_flip_ms ${summary.first_echo_after_flip_ms} != recomputed ${firstAfterFlipMs}`,
    );
    // The run's largest gap is the stall the criterion measures wherever it
    // falls (g3-flip.md): a restore that stalls longer than the flip is an
    // observation the sentence renders, never a refusal.
  } else {
    assert.equal(summary.first_echo_after_flip_ms, null, `${tag}: failed flip has a first echo after its nonexistent effect`);
  }
  // The phase rows are the retained clock for the measured window. The
  // summary wall stamps only corroborate that clock; they cannot lengthen a
  // short run by themselves.
  const ranFullWindow = endPhase.mono_ms - startPhase.mono_ms >= 180_000;
  // Mirror rtt-probe's visible survival inputs. A SIGTERM after stdin closed
  // is its bounded teardown, not an early child death; whether the required
  // 180 s criterion window ran is a separate hard-gate reason below.
  const exitOk =
    !Object.hasOwn(summary.exit, "error") &&
    (summary.exit.code === 0 || summary.exit.signal === "SIGTERM");
  const survived =
    summary.interrupted_signal == null &&
    summary.echoed > 0 &&
    summary.echoes_lost === 0 &&
    flip.succeeded &&
    restore.succeeded &&
    firstAfterFlipMs != null &&
    exitOk;
  assert.equal(summary.survived, survived, `${tag}: survived does not recompute from the raw run outcome`);
  return { echoed, lost, maxGap, firstAfterFlipMs, flip, restore, startPhase, endPhase, ranFullWindow };
}

function deriveG3Rows(rows, rtt, summary, tag) {
  assert.equal(rows.length, 2, `${tag}: exactly one dialed and one served row`);
  for (let i = 0; i < rows.length; i++) {
    const row = rows[i];
    assertExactFields(row, G3_AUDIT_FIELDS, `${tag}: audit row ${i + 1}`);
    assertExactFields(row.payload, G3_AUDIT_PAYLOAD_FIELDS, `${tag}: audit row ${i + 1} payload`);
    assert(G1_UUID_RE.test(row.id ?? ""), `${tag}: audit row ${i + 1} id`);
    assert(Number.isSafeInteger(row.sequence) && row.sequence >= 0, `${tag}: audit row ${i + 1} sequence`);
    assertIso(row.timestamp, `${tag}: audit row ${i + 1} timestamp`);
    assert.equal(row.event_kind, "ssh.stream_closed", `${tag}: audit row ${i + 1} event_kind`);
    assert.equal(row.actor_sandbox, null, `${tag}: audit row ${i + 1} actor_sandbox`);
    assert.equal(row.actor_task, null, `${tag}: audit row ${i + 1} actor_task`);
    assert(["dialed", "served"].includes(row.payload.direction), `${tag}: audit row ${i + 1} direction`);
    assert.equal(row.payload.target_service, "ssh", `${tag}: audit row ${i + 1} target_service`);
    assert(G1_UUID_RE.test(row.payload.peer_device_uuid ?? ""), `${tag}: audit row ${i + 1} peer uuid`);
    for (const field of ["bytes_up", "bytes_down"]) {
      assert(Number.isSafeInteger(row.payload[field]) && row.payload[field] > 0, `${tag}: audit row ${i + 1} ${field}`);
    }
    assert(Number.isSafeInteger(row.payload.duration_ms) && row.payload.duration_ms > 0, `${tag}: audit row ${i + 1} duration_ms`);
    assert(["direct", "relay", "mixed"].includes(row.payload.path_kind), `${tag}: audit row ${i + 1} path_kind`);
    assert.equal(typeof row.payload.clean, "boolean", `${tag}: audit row ${i + 1} clean`);
  }
  assert.equal(new Set(rows.map((row) => row.id)).size, rows.length, `${tag}: duplicate audit row id`);
  const dialedRows = rows.filter((row) => row.payload.direction === "dialed");
  const servedRows = rows.filter((row) => row.payload.direction === "served");
  assert.equal(dialedRows.length, 1, `${tag}: exactly one dialed row`);
  assert.equal(servedRows.length, 1, `${tag}: exactly one served row`);
  const dialed = dialedRows[0];
  const served = servedRows[0];
  assert(G1_UUID_RE.test(dialed.actor_session ?? ""), `${tag}: dialed actor_session`);
  assert(G1_UUID_RE.test(dialed.actor_user ?? ""), `${tag}: dialed actor_user`);
  assert.equal(served.actor_session, null, `${tag}: served actor_session`);
  assert.equal(served.actor_user, null, `${tag}: served actor_user`);
  assert.equal(dialed.payload.peer_device_uuid, G3_TARGET_UUID, `${tag}: dialed peer is odin-dev`);
  assert.equal(served.payload.peer_device_uuid, G3_DIALER_UUID, `${tag}: served peer is mac-dev`);
  assert.equal(dialed.payload.path_kind, "direct", `${tag}: the measured stream opened direct`);
  assert.equal(dialed.payload.dial_kind, "warm", `${tag}: dialed row is the warmed measured session`);
  assert.equal(served.payload.dial_kind, "", `${tag}: served row has no dial classification`);
  assert.equal(dialed.payload.clean, false, `${tag}: collector teardown closes the dialed wrapper non-cleanly`);
  if (summary.survived) assert.equal(served.payload.clean, true, `${tag}: a survived session closes cleanly at the target`);
  for (const field of ["bytes_up", "bytes_down"]) {
    assert.equal(served.payload[field], dialed.payload[field], `${tag}: the two ends disagree on ${field}`);
  }
  assert(
    Math.abs(served.payload.duration_ms - dialed.payload.duration_ms) <= 2_000,
    `${tag}: the two ends' durations do not describe one stream`,
  );
  const startMs = unixMs(rtt.startPhase.iso, `${tag}: start phase`);
  const endMs = unixMs(rtt.endPhase.iso, `${tag}: end phase`);
  for (const [side, row] of [["dialed", dialed], ["served", served]]) {
    const closeMs = unixMs(row.timestamp, `${tag}: ${side} close timestamp`);
    const openMs = closeMs - row.payload.duration_ms;
    // The probe stamps `end` after the child's exit and pipe close, while
    // the dialed close row is appended by the audit pump when the
    // ProxyCommand stream drops: the two can land on either side of each
    // other, so the bound is symmetric, as G6's twin check is.
    assert(Math.abs(closeMs - endMs) <= 2_000, `${tag}: ${side} close is not the measured phase-window close`);
    assert(Math.abs(openMs - startMs) <= 2_000, `${tag}: ${side} duration does not reach the measured phase-window start`);
  }
  return { dialed, served };
}

function deriveG3(ctx, o, mech) {
  const tag = `M2.4-g3-${mech}`;
  const summary = ctx.json(`${tag}.json`);
  const samples = ctx.jsonl(`${tag}-samples.jsonl`);
  const phases = ctx.jsonl(`${tag}-phases.jsonl`);
  const rows = ctx.jsonl(`${tag}-rows.jsonl`);
  const context = ctx.json(`${tag}-context.json`);

  const rtt = deriveG3Rtt(summary, samples, phases, tag, mech);
  assertExactFields(context, G3_CONTEXT_FIELDS[mech], `${tag}: context`);
  assert.equal(context.mechanism, mech.toUpperCase(), `${tag}: context mechanism`);
  assert.equal(context.tunnel_down_verified, true, `${tag}: the M1.4 rule — a measured window with the homelab tunnel up measures nothing`);
  for (const field of ["carrier", "d2_negative_control", "dialer", "rows_note", "target", "tether", "tunnel_note"]) {
    assert(typeof context[field] === "string" && context[field].trim() !== "", `${tag}: context.${field}`);
  }
  assert.equal(context.dialer, "mac-dev (thor)", `${tag}: context dialer`);
  assert.equal(context.target, "odin-dev (odin)", `${tag}: context target`);
  assert.equal(context.rows_file, `${tag}-rows.jsonl`, `${tag}: context rows_file`);
  assert.equal(context.max_inter_echo_gap_ms, summary.max_inter_echo_gap_ms, `${tag}: context max_inter_echo_gap_ms`);
  assert.equal(context.first_echo_after_flip_ms, summary.first_echo_after_flip_ms, `${tag}: context first_echo_after_flip_ms`);
  assert.equal(context.survived, summary.survived, `${tag}: context survived`);
  if (mech === "b") {
    for (const field of ["direct_block_mechanism", "finding", "relay_geography_note"]) {
      assert(typeof context[field] === "string" && context[field].trim() !== "", `${tag}: context.${field}`);
    }
  } else {
    assert(typeof context.flip === "string" && context.flip.trim() !== "", `${tag}: context.flip`);
  }
  const pair = deriveG3Rows(rows, rtt, summary, tag);
  const restore = rtt.restore.action;
  const restoreOk = rtt.restore.succeeded;

  const gapMs = summary.max_inter_echo_gap_ms;
  const reasons = [];
  if (summary.survived !== true) reasons.push(`survived=false (interrupted ${summary.interrupted_signal ?? "no"}, ${summary.echoes_lost} echo(es) lost)`);
  if (!rtt.flip.succeeded) reasons.push(`the flip action exited ${rtt.flip.action.code}${rtt.flip.action.signal ? ` on ${rtt.flip.action.signal}` : ""}`);
  if (restoreOk === false) reasons.push(`the paired restore exited ${restore.code}${restore.signal ? ` on ${restore.signal}` : ""} — the host was left in the measurement state`);
  if (!rtt.ranFullWindow) reasons.push("the probe ended before the required 180 s measurement window");
  if (mech === "b" && !["mixed", "relay"].includes(pair.served.payload.path_kind)) {
    reasons.push(`the target's served row stayed ${pair.served.payload.path_kind} — the direct-path block did not prove migration`);
  }
  if (gapMs > o.g3TargetS * 1000) reasons.push(`the stall ${ms(gapMs)} ms exceeds the [target ${o.g3TargetS}] s bracket`);
  // The stall bracket is a PROPOSED number ("[target N] s"); survival, the
  // paired restore and the migration proof are hard. A leg unmet on the
  // bracket alone is a finding, not a failed gate.
  const overBracketOnly = reasons.length === 1 && gapMs > o.g3TargetS * 1000;
  return { tag, summary, context, servedRow: pair.served, dialedRow: pair.dialed, restore, restoreOk, gapMs, reasons, overBracketOnly };
}

function g3Sentence(leg, o) {
  const s = leg.summary;
  return (
    `mechanism ${leg.context.mechanism} (${leg.context.dialer} → ${leg.context.target}, carrier ${leg.context.carrier}, ` +
    `tunnel_down_verified true${leg.context.direct_block_mechanism ? `; block \`${leg.context.direct_block_mechanism}\`` : ""}): ` +
    `max_inter_echo_gap_ms ${ms(leg.gapMs)} against the [target ${o.g3TargetS}] s bracket, ` +
    `first_echo_after_flip_ms ${ms(s.first_echo_after_flip_ms)}, survived ${s.survived}, ` +
    `${s.echoed}/${s.keystrokes} echoed (${s.echoes_lost} lost), RTT ${tri(s.rtt_ms)} recomputed from transcripts/${leg.tag}-samples.jsonl; ` +
    `the paired restore ${leg.restore == null ? "did not run (no restore command)" : `exited ${leg.restore.code}`} — the actions[] entry, not the printed summary line, is the restoration signal. ` +
    `The TARGET's served row records path_kind ${JSON.stringify(leg.servedRow.payload.path_kind)} (the migration proof; the dialed row's ${JSON.stringify(leg.dialedRow.payload.path_kind)} records open time only)` +
    `${leg.reasons.length ? `. FINDING: ${leg.reasons.join("; ")}` : ""}`
  );
}

// ---- G4: revocation → close-audit append on the real fleet ----
const G4_FILES = {
  context: "M2.4-g4-context.json",
  install: "M2.4-g4-set-installed-mac-dev.jsonl",
  close: "M2.4-g4-served-mac-dev.jsonl",
  heldTopology: "M2.4-g4-tag98-held.json",
  e21Install: "M2.4-e21-set-installed-mac-dev.jsonl",
};
const G4_CONTEXT_FIELDS = ["client_exit_code", "client_stderr", "t_drop", "t_exit"];
const G4_INSTALL_FIELDS = [
  "actor_sandbox", "actor_session", "actor_task", "actor_user", "event_kind", "id", "payload", "sequence",
  "timestamp",
];
const G4_INSTALL_PAYLOAD_FIELDS = [
  "authority_key_hex", "dropped_duplicate_ids", "dropped_unverifiable", "issued_at_unix", "records_verified",
  "refresh_interval_secs", "revoked_grant_ids", "scope_device_uuid", "seat_device_uuid", "seq", "source",
];
const G4_CLOSE_FIELDS = [
  "actor_sandbox", "actor_session", "actor_task", "actor_user", "event_kind", "id", "payload", "sequence",
  "timestamp",
];
const G4_CLOSE_PAYLOAD_FIELDS = [
  "bytes_down", "bytes_up", "clean", "dial_kind", "direction", "duration_ms", "path_kind", "peer_device_uuid",
  "target_service",
];
const G4_TAG98_FIELDS = [
  "coordinator", "device_uuid", "enabled", "endpoint_id", "installed_epoch", "key_binding", "members", "peers",
  "relays",
];
const G4_TAG98_COORDINATOR_FIELDS = ["connections", "served_epoch", "serving"];
const G4_TAG98_CONNECTION_FIELDS = ["connected", "endpoint_id", "origin"];
const G4_TAG98_KEY_BINDING_FIELDS = ["installed_words", "live_words", "rotation_pending"];
const G4_TAG98_MEMBER_FIELDS = [
  "capability_pubkey", "device_uuid", "endpoint_id", "key_binding_words", "not_after", "user_id",
];
const G4_TAG98_PEER_FIELDS = [
  "advertises_inference", "device_uuid", "endpoint_id", "gone_reason", "last_transition_at", "path_kind", "presence",
  "relay_url", "rtt_ms",
];
const G4_TAG98_RELAYS_FIELDS = [
  "authorized", "bootstrap", "bootstrap_active", "effective", "selection", "staged_rebind",
];
const G4_TAG98_AUTHORIZED_FIELDS = ["name", "region", "roles", "url"];
const G4_TAG98_EFFECTIVE_FIELDS = ["gate_reason", "gated", "name", "tier", "tier_expiry", "url"];
// Standing G4 pair, independent of G3's lane mapping: mac-dev is the target
// whose hash chain carries both appends; odin-dev is the held client.
const G4_TARGET_UUID = "47a22b92-ecae-4dfc-8e0b-028ea98c47c9";
const G4_CLIENT_UUID = "c41d6486-5f89-4b3e-9e51-357baef8e1da";

function g4Owner(sidecars) {
  const names = Object.values(G4_FILES);
  const owners = names.map((file) => {
    const matches = Object.entries(sidecars).filter(([, sidecar]) => sidecar.evidence_files.includes(file));
    assert.equal(matches.length, 1, `G4: ${file} must have exactly one fleet-sidecar owner`);
    return matches[0];
  });
  assert.equal(new Set(owners.map(([name]) => name)).size, 1, "G4: its causal files are split across fleet sidecars");
  return owners[0];
}

function assertG4Tag98(tag98, install, peerUuid) {
  const label = G4_FILES.heldTopology;
  assertExactFields(tag98, G4_TAG98_FIELDS, `${label}: tag98`);
  assert.equal(tag98.enabled, true, `${label}: mesh enabled`);
  assert.equal(tag98.installed_epoch, 20, `${label}: snapshot is the pre-revocation epoch`);
  assert.equal(tag98.device_uuid, install.payload.seat_device_uuid, `${label}: device is the target mac-dev seat`);
  assert.equal(tag98.device_uuid, G4_TARGET_UUID, `${label}: target identity is mac-dev`);
  assert(G1_UUID_RE.test(tag98.device_uuid ?? ""), `${label}: device_uuid`);
  assert(/^[0-9a-f]{64}$/.test(tag98.endpoint_id ?? ""), `${label}: endpoint_id`);

  assertExactFields(tag98.key_binding, G4_TAG98_KEY_BINDING_FIELDS, `${label}: key_binding`);
  assert(typeof tag98.key_binding.live_words === "string" && tag98.key_binding.live_words !== "", `${label}: live key binding`);
  assert.equal(tag98.key_binding.installed_words, tag98.key_binding.live_words, `${label}: installed/live key binding`);
  assert.equal(tag98.key_binding.rotation_pending, false, `${label}: key rotation is not pending`);

  assertExactFields(tag98.coordinator, G4_TAG98_COORDINATOR_FIELDS, `${label}: coordinator`);
  assert.equal(tag98.coordinator.served_epoch, 20, `${label}: coordinator served epoch`);
  assert.equal(tag98.coordinator.serving, false, `${label}: coordinator serving`);
  assert(Array.isArray(tag98.coordinator.connections), `${label}: coordinator connections`);
  assert.equal(tag98.coordinator.connections.length, 1, `${label}: coordinator connection cardinality`);
  for (const [i, connection] of tag98.coordinator.connections.entries()) {
    assertExactFields(connection, G4_TAG98_CONNECTION_FIELDS, `${label}: coordinator connection ${i + 1}`);
    assert.equal(typeof connection.connected, "boolean", `${label}: coordinator connection ${i + 1} connected`);
    assert(/^[0-9a-f]{64}$/.test(connection.endpoint_id ?? ""), `${label}: coordinator connection ${i + 1} endpoint_id`);
    assert.equal(connection.origin, "static", `${label}: coordinator connection ${i + 1} origin`);
  }

  assert(Array.isArray(tag98.members) && tag98.members.length === 9, `${label}: exact nine-member epoch-20 topology`);
  for (const [i, member] of tag98.members.entries()) {
    assertExactFields(member, G4_TAG98_MEMBER_FIELDS, `${label}: member ${i + 1}`);
    assert(G1_UUID_RE.test(member.device_uuid ?? ""), `${label}: member ${i + 1} device_uuid`);
    assert(/^[0-9a-f]{64}$/.test(member.endpoint_id ?? ""), `${label}: member ${i + 1} endpoint_id`);
    assert(/^[0-9a-f]{64}$/.test(member.capability_pubkey ?? ""), `${label}: member ${i + 1} capability_pubkey`);
    assert(typeof member.key_binding_words === "string" && member.key_binding_words !== "", `${label}: member ${i + 1} key binding`);
    assert(typeof member.user_id === "string" && member.user_id !== "", `${label}: member ${i + 1} user_id`);
    assertIso(member.not_after, `${label}: member ${i + 1} not_after`);
  }
  assert.equal(new Set(tag98.members.map((member) => member.device_uuid)).size, tag98.members.length, `${label}: duplicate member device_uuid`);
  const ownMembers = tag98.members.filter((member) => member.device_uuid === tag98.device_uuid);
  const peerMembers = tag98.members.filter((member) => member.device_uuid === peerUuid);
  assert.equal(ownMembers.length, 1, `${label}: target membership`);
  assert.equal(peerMembers.length, 1, `${label}: held peer membership`);
  assert.equal(ownMembers[0].endpoint_id, tag98.endpoint_id, `${label}: target member endpoint`);

  assert(Array.isArray(tag98.peers) && tag98.peers.length === 8, `${label}: exact eight remote peers`);
  for (const [i, peer] of tag98.peers.entries()) {
    assertExactFields(peer, G4_TAG98_PEER_FIELDS, `${label}: peer ${i + 1}`);
    assert(G1_UUID_RE.test(peer.device_uuid ?? ""), `${label}: peer ${i + 1} device_uuid`);
    assert(/^[0-9a-f]{64}$/.test(peer.endpoint_id ?? ""), `${label}: peer ${i + 1} endpoint_id`);
    assert.equal(typeof peer.advertises_inference, "boolean", `${label}: peer ${i + 1} advertises_inference`);
    assert(peer.gone_reason == null || typeof peer.gone_reason === "string", `${label}: peer ${i + 1} gone_reason`);
    if (peer.last_transition_at != null) assertIso(peer.last_transition_at, `${label}: peer ${i + 1} last_transition_at`);
    assert(peer.path_kind == null || ["direct", "relay", "mixed"].includes(peer.path_kind), `${label}: peer ${i + 1} path_kind`);
    assert(["up", "gone"].includes(peer.presence), `${label}: peer ${i + 1} presence`);
    assert(peer.relay_url == null || typeof peer.relay_url === "string", `${label}: peer ${i + 1} relay_url`);
    assert(peer.rtt_ms == null || (typeof peer.rtt_ms === "number" && Number.isFinite(peer.rtt_ms) && peer.rtt_ms >= 0), `${label}: peer ${i + 1} rtt_ms`);
  }
  assert.equal(new Set(tag98.peers.map((peer) => peer.device_uuid)).size, tag98.peers.length, `${label}: duplicate peer device_uuid`);
  assert.deepEqual(
    tag98.peers.map((peer) => peer.device_uuid).sort(),
    tag98.members.filter((member) => member.device_uuid !== tag98.device_uuid).map((member) => member.device_uuid).sort(),
    `${label}: peers are not exactly the remote members`,
  );
  const heldPeers = tag98.peers.filter((peer) => peer.device_uuid === peerUuid);
  assert.equal(heldPeers.length, 1, `${label}: exactly one topology row for the held peer`);
  assert.equal(heldPeers[0].presence, "up", `${label}: held peer topology is up`);
  assert.equal(heldPeers[0].path_kind, "direct", `${label}: held peer topology is direct`);
  assert.equal(heldPeers[0].endpoint_id, peerMembers[0].endpoint_id, `${label}: held peer member endpoint`);

  assertExactFields(tag98.relays, G4_TAG98_RELAYS_FIELDS, `${label}: relays`);
  assert(Array.isArray(tag98.relays.authorized), `${label}: authorized relays`);
  assert.equal(tag98.relays.authorized.length, 1, `${label}: authorized relay cardinality`);
  for (const [i, relay] of tag98.relays.authorized.entries()) {
    assertExactFields(relay, G4_TAG98_AUTHORIZED_FIELDS, `${label}: authorized relay ${i + 1}`);
    assert(typeof relay.name === "string" && relay.name !== "", `${label}: authorized relay ${i + 1} name`);
    assert(typeof relay.region === "string" && relay.region !== "", `${label}: authorized relay ${i + 1} region`);
    assert(Number.isSafeInteger(relay.roles) && relay.roles >= 0, `${label}: authorized relay ${i + 1} roles`);
    assert(typeof relay.url === "string" && relay.url !== "", `${label}: authorized relay ${i + 1} url`);
  }
  assert.deepEqual(tag98.relays.bootstrap, [], `${label}: bootstrap relays`);
  assert.equal(tag98.relays.bootstrap_active, false, `${label}: bootstrap_active`);
  assert(Array.isArray(tag98.relays.effective), `${label}: effective relays`);
  assert.equal(tag98.relays.effective.length, 1, `${label}: effective relay cardinality`);
  for (const [i, relay] of tag98.relays.effective.entries()) {
    assertExactFields(relay, G4_TAG98_EFFECTIVE_FIELDS, `${label}: effective relay ${i + 1}`);
    assert(relay.gate_reason == null || typeof relay.gate_reason === "string", `${label}: effective relay ${i + 1} gate_reason`);
    assert.equal(typeof relay.gated, "boolean", `${label}: effective relay ${i + 1} gated`);
    assert(typeof relay.name === "string" && relay.name !== "", `${label}: effective relay ${i + 1} name`);
    assert(Number.isSafeInteger(relay.tier) && relay.tier >= 0, `${label}: effective relay ${i + 1} tier`);
    assertIso(relay.tier_expiry, `${label}: effective relay ${i + 1} tier_expiry`);
    assert(typeof relay.url === "string" && relay.url !== "", `${label}: effective relay ${i + 1} url`);
  }
  assert.equal(tag98.relays.selection, null, `${label}: relay selection`);
  assert.equal(tag98.relays.staged_rebind, false, `${label}: staged_rebind`);
  // This row corroborates only that the peer topology was up/direct. Tag 98
  // carries no SSH stream/session identifier and cannot identify the held
  // stream or timestamp its teardown.
  return heldPeers[0];
}

function deriveG4(ctx, o, sidecars) {
  const context = ctx.json(G4_FILES.context);
  const installRows = ctx.jsonl(G4_FILES.install);
  const e21InstallRows = ctx.jsonl(G4_FILES.e21Install);
  const closeRows = ctx.jsonl(G4_FILES.close);
  const heldTopology = ctx.json(G4_FILES.heldTopology);
  const [sidecarName, owner] = g4Owner(sidecars);

  assertExactFields(context, G4_CONTEXT_FIELDS, "G4: context");
  assert.equal(installRows.length, 1, "G4: set harvest contains exactly one row");
  assert.equal(e21InstallRows.length, 1, "G4: E21 mac-dev set harvest contains exactly one row");
  assert.deepEqual(installRows[0], e21InstallRows[0], "G4: set row is not field-for-field the E21 mac-dev install row");
  const install = installRows[0];
  assertExactFields(install, G4_INSTALL_FIELDS, "G4: install row");
  assertExactFields(install.payload, G4_INSTALL_PAYLOAD_FIELDS, "G4: install payload");
  assert(G1_UUID_RE.test(install.id ?? ""), "G4: install id");
  assert(Number.isSafeInteger(install.sequence) && install.sequence >= 0, "G4: install sequence");
  assertIso(install.timestamp, "G4: install timestamp");
  for (const field of ["actor_sandbox", "actor_session", "actor_task", "actor_user"]) {
    assert.equal(install[field], null, `G4: install ${field}`);
  }
  assert.equal(install.event_kind, "grant.set_installed", "G4: install event_kind");
  assert.equal(install.payload.seq, 3, "G4: the revoking install is grant seq 3");
  assert.deepEqual(install.payload.revoked_grant_ids, [o.revokedAtSeq3], "G4: exact revoked grant ids");
  assert.equal(install.payload.records_verified, 5, "G4: seq 3 verified the exact five-record set");
  assert.equal(install.payload.dropped_unverifiable, 0, "G4: dropped_unverifiable");
  assert.deepEqual(install.payload.dropped_duplicate_ids, [], "G4: dropped_duplicate_ids");
  assert.equal(install.payload.refresh_interval_secs, 0, "G4: refresh_interval_secs");
  assert.equal(install.payload.scope_device_uuid, "", "G4: scope_device_uuid");
  assert.equal(install.payload.source, "file", "G4: install source");
  assert(G1_UUID_RE.test(install.payload.seat_device_uuid ?? ""), "G4: install seat_device_uuid");
  assert.equal(install.payload.seat_device_uuid, G4_TARGET_UUID, "G4: install target identity is mac-dev");
  assert(/^[0-9a-f]{130}$/.test(install.payload.authority_key_hex ?? ""), "G4: install authority_key_hex");
  assert(Number.isSafeInteger(install.payload.issued_at_unix) && install.payload.issued_at_unix > 0, "G4: install issued_at_unix");

  assert.equal(closeRows.length, 4, "G4: close harvest contains exactly three dialed rows and one served row");
  assert.deepEqual(closeRows.map((row) => row?.payload?.direction), ["dialed", "dialed", "dialed", "served"], "G4: close row directions/order");
  let priorSequence = null;
  let priorTimestamp = null;
  for (const [i, row] of closeRows.entries()) {
    const label = `G4: close row ${i + 1}`;
    assertExactFields(row, G4_CLOSE_FIELDS, label);
    assertExactFields(row.payload, G4_CLOSE_PAYLOAD_FIELDS, `${label} payload`);
    assert(G1_UUID_RE.test(row.id ?? ""), `${label} id`);
    assert(Number.isSafeInteger(row.sequence) && row.sequence >= 0, `${label} sequence`);
    assertIso(row.timestamp, `${label} timestamp`);
    if (priorSequence != null) assert(row.sequence > priorSequence, `${label} sequence order`);
    if (priorTimestamp != null) assert(compareIso(row.timestamp, priorTimestamp) > 0, `${label} timestamp order`);
    priorSequence = row.sequence;
    priorTimestamp = row.timestamp;
    assert.equal(row.event_kind, "ssh.stream_closed", `${label} event_kind`);
    assert.equal(row.actor_sandbox, null, `${label} actor_sandbox`);
    assert.equal(row.actor_task, null, `${label} actor_task`);
    assert.equal(row.payload.target_service, "ssh", `${label} target_service`);
    assert(G1_UUID_RE.test(row.payload.peer_device_uuid ?? ""), `${label} peer_device_uuid`);
    for (const field of ["bytes_up", "bytes_down", "duration_ms"]) {
      assert(Number.isSafeInteger(row.payload[field]) && row.payload[field] > 0, `${label} ${field}`);
    }
    assert.equal(row.payload.path_kind, "direct", `${label} path_kind`);
    assert.equal(row.payload.clean, false, `${label} clean`);
    if (i < 3) {
      assert(G1_UUID_RE.test(row.actor_session ?? ""), `${label} actor_session`);
      assert(G1_UUID_RE.test(row.actor_user ?? ""), `${label} actor_user`);
      assert.equal(row.payload.dial_kind, "warm", `${label} dial_kind`);
    } else {
      assert.equal(row.actor_session, null, `${label} actor_session`);
      assert.equal(row.actor_user, null, `${label} actor_user`);
      assert.equal(row.payload.dial_kind, "", `${label} dial_kind`);
    }
  }
  assert.equal(new Set(closeRows.map((row) => row.id)).size, closeRows.length, "G4: duplicate close-row id");
  assert.equal(new Set(closeRows.slice(0, 3).map((row) => row.actor_user)).size, 1, "G4: the three dialed rows have different actor_user values");
  assert.equal(new Set(closeRows.slice(0, 3).map((row) => row.actor_session)).size, 3, "G4: the three dialed rows reuse an actor_session");
  assert.equal(new Set(closeRows.map((row) => row.payload.peer_device_uuid)).size, 1, "G4: close rows do not name one peer identity");
  const served = closeRows[3];
  assert.equal(served.payload.peer_device_uuid, G4_CLIENT_UUID, "G4: held client identity is odin-dev");
  assert(closeRows[2].sequence < install.sequence, "G4: the prior close sequence does not precede the install append");
  assert(compareIso(closeRows[2].timestamp, install.timestamp) < 0, "G4: the prior close timestamp does not precede the install append");
  assert.equal(served.sequence, install.sequence + 1, "G4: served-close append is not sequence-adjacent to the install append");
  assert.equal(new Set([install.id, ...closeRows.map((row) => row.id)]).size, 5, "G4: install and close rows reuse an audit id");

  assert(
    Number.isSafeInteger(context.client_exit_code) && context.client_exit_code >= 1 && context.client_exit_code <= 255,
    "G4: held client exit code is an integer in 1..255",
  );
  assert(typeof context.client_stderr === "string" && !/[\r\n]/.test(context.client_stderr), "G4: client_stderr is exactly one line");
  const stderrMatch = /^proxenos-ssh: relay closed: error \(([0-9]+) B up, ([0-9]+) B down\)$/.exec(context.client_stderr);
  assert(stderrMatch != null, "G4: client_stderr is not the bridge close line");
  const contextBytesUp = Number(stderrMatch[1]);
  const contextBytesDown = Number(stderrMatch[2]);
  assert(Number.isSafeInteger(contextBytesUp), "G4: context bytes_up is not a safe integer");
  assert(Number.isSafeInteger(contextBytesDown), "G4: context bytes_down is not a safe integer");
  assert.equal(contextBytesUp, served.payload.bytes_up, "G4: context bytes_up does not join the served row");
  assert.equal(contextBytesDown, served.payload.bytes_down, "G4: context bytes_down does not join the served row");
  assertIso(context.t_drop, "G4: t_drop");
  assertIso(context.t_exit, "G4: t_exit");

  const tInstall = unixMs(install.timestamp, "G4 install append timestamp");
  const tClose = unixMs(served.timestamp, "G4 served-close append timestamp");
  const tDrop = unixMs(context.t_drop, "G4 t_drop");
  const tInstallNs = unixNs(install.timestamp, "G4 install append timestamp");
  const tCloseNs = unixNs(served.timestamp, "G4 served-close append timestamp");
  const tDropNs = unixNs(context.t_drop, "G4 t_drop");
  assert(tCloseNs > tInstallNs, "G4: served-close append does not follow the install append");
  assert(tInstallNs > tDropNs, "G4: install append does not follow the file-drop stamp that carried it");
  assert(
    tCloseNs - BigInt(served.payload.duration_ms) * 1_000_000n < tDropNs,
    "G4: served duration does not reach before t_drop, so the row does not prove a held stream",
  );

  const peerUuid = served.payload.peer_device_uuid;
  assertG4Tag98(heldTopology, install, peerUuid);
  const windowStamps = [context.t_drop, context.t_exit, install.timestamp, ...closeRows.map((row) => row.timestamp)];
  for (const [i, stamp] of windowStamps.entries()) {
    assert(
      compareIso(stamp, owner.started) >= 0 && compareIso(stamp, owner.ended) <= 0,
      `G4: timestamp ${i + 1} is outside owning sidecar ${sidecarName}'s window`,
    );
  }

  // Sequence adjacency and the exact fractional delta prove serialized audit
  // append order only. Neither event timestamp is the actual teardown time;
  // t_exit is an odin clock and is deliberately never ordered against them.
  return {
    context,
    install,
    served,
    installToCloseAppendMs: tClose - tInstall,
    deliveryToCloseAppendMs: tClose - tDrop,
    rawAppendSpacingMs: Number(tCloseNs - tInstallNs) / 1e6,
    deliveryToInstallAppendExactMs: Number(tInstallNs - tDropNs) / 1e6,
    deliveryToCloseAppendExactMs: Number(tCloseNs - tDropNs) / 1e6,
  };
}

// ---- G5: cold and warm dials on the real pair ----
function traceBoolean(value, label) {
  assert(["true", "false"].includes(value), `${label}: expected true|false, got ${JSON.stringify(value)}`);
  return value === "true";
}

function joinG5Evidence(g5, rows, logText, tag, expectPath) {
  assert(Array.isArray(g5.samples), `${tag}: samples is not an array`);
  const lines = logText.endsWith("\n") ? logText.slice(0, -1).split("\n") : logText.split("\n");
  assert(!lines.some((line) => line === ""), `${tag}: the matched tracing file contains a blank line`);
  assert.equal(rows.length, g5.samples.length, `${tag}: the harvested rows do not pair 1:1 with the samples`);
  assert.equal(lines.length, g5.samples.length, `${tag}: the matched tracing lines do not pair 1:1 with the samples`);
  assert.equal(new Set(rows.map((row) => row.id)).size, rows.length, `${tag}: duplicate raw row id`);

  const joined = [];
  let priorSequence = null;
  let priorLogMs = null;
  for (let i = 0; i < g5.samples.length; i++) {
    const sample = g5.samples[i];
    const row = rows[i];
    const line = lines[i];
    const where = `${tag}: sample #${i + 1}`;
    assert(Number.isInteger(row.sequence), `${where}: raw row sequence is not an integer`);
    if (priorSequence != null) assert(row.sequence > priorSequence, `${where}: raw rows are not in ascending sequence order`);
    priorSequence = row.sequence;
    assertIso(row.timestamp, `${where}: raw row timestamp`);
    assert.equal(row.event_kind, "ssh.stream_closed", `${where}: raw row event_kind`);
    assert.equal(row.payload?.peer_device_uuid, g5.peer_device_uuid, `${where}: raw row peer`);
    assert.equal(row.payload?.direction, "dialed", `${where}: raw row direction`);
    assert.equal(row.payload?.target_service, "ssh", `${where}: raw row target_service`);
    assert.equal(row.payload?.path_kind, expectPath, `${where}: raw row path_kind`);
    assert.equal(row.payload?.clean, false, `${where}: measured G5 rows close by collector teardown`);

    const logTimestamp = line.split(/\s+/, 1)[0];
    const logMs = Date.parse(assertIso(logTimestamp, `${where}: tracing timestamp`));
    if (priorLogMs != null) assert(logMs >= priorLogMs, `${where}: tracing lines are not in timestamp order`);
    priorLogMs = logMs;
    const fields = parseTracingFields(line);
    assert.equal(fields.peer_device_uuid, g5.peer_device_uuid, `${where}: tracing peer`);
    assert.equal(fields.target_service, "ssh", `${where}: tracing target_service`);
    assert.equal(Number(fields.bytes_up), row.payload.bytes_up, `${where}: tracing/raw bytes_up`);
    assert.equal(Number(fields.bytes_down), row.payload.bytes_down, `${where}: tracing/raw bytes_down`);
    assert.equal(Number(fields.duration_ms), row.payload.duration_ms, `${where}: tracing/raw duration_ms`);
    assert.equal(fields.path_kind, row.payload.path_kind, `${where}: tracing/raw path_kind`);
    assert.equal(fields.dial_kind, row.payload.dial_kind, `${where}: tracing/raw dial_kind`);
    assert.equal(traceBoolean(fields.clean, `${where}: tracing clean`), row.payload.clean, `${where}: tracing/raw clean`);
    const dialUs = Number(fields.dial_us);
    assert(Number.isFinite(dialUs) && dialUs >= 0, `${where}: tracing dial_us is not a non-negative number`);

    const {
      row_seq: _rowSeq,
      row_timestamp: _rowTimestamp,
      dial_kind: _dialKind,
      path_kind: _pathKind,
      bytes_up: _bytesUp,
      bytes_down: _bytesDown,
      duration_ms: _durationMs,
      clean: _clean,
      dial_us: _dialUs,
      log_line: _logLine,
      ...measurement
    } = sample;
    const derived = {
      ...measurement,
      row_seq: row.sequence,
      row_timestamp: row.timestamp,
      dial_kind: row.payload.dial_kind,
      path_kind: row.payload.path_kind,
      bytes_up: row.payload.bytes_up,
      bytes_down: row.payload.bytes_down,
      duration_ms: row.payload.duration_ms,
      clean: row.payload.clean,
      dial_us: dialUs,
      log_line: line,
    };
    assert.deepEqual(sample, derived, `${where}: summary sample does not rejoin from its raw row and tracing line`);

    if (sample.kind === "ssh") {
      assert.equal(sample.exit_code, 0, `${where}: ssh client exit`);
      assert(row.payload.bytes_up > 0, `${where}: ssh client row sent no bytes`);
    } else {
      assert(["dial", "gap"].includes(sample.kind), `${where}: unknown sample kind ${JSON.stringify(sample.kind)}`);
      assert.equal(sample.banner, true, `${where}: dial saw no SSH banner`);
      assert.equal(sample.timed_out, false, `${where}: dial timed out`);
      assert.equal(row.payload.bytes_up, 0, `${where}: dial-only row sent payload bytes`);
    }
    joined.push(derived);
  }
  return joined;
}

function deriveG5(ctx, tag, expectPath) {
  const g5 = ctx.json(`${tag}-g5.json`);
  const rows = ctx.jsonl(`${tag}-g5-rows.jsonl`);
  const logLines = ctx.text(`${tag}-g5-log-lines.txt`);
  assert.equal(g5.leg, "g5-real-pair", `${tag}: leg`);
  assert.equal(g5.expect_path, expectPath, `${tag}: expect_path`);
  assert(Number.isInteger(g5.boots) && g5.boots > 0, `${tag}: boots`);
  assert(Number.isInteger(g5.warm_per_boot) && g5.warm_per_boot >= 0, `${tag}: warm_per_boot`);
  assert(Number.isInteger(g5.client_warm_per_boot) && g5.client_warm_per_boot >= 0, `${tag}: client_warm_per_boot`);
  assert(Array.isArray(g5.settle_ms) && g5.settle_ms.length === g5.boots, `${tag}: one settle time per boot`);
  assert(g5.settle_ms.every((value) => typeof value === "number" && Number.isFinite(value) && value >= 0), `${tag}: settle times`);
  const joined = joinG5Evidence(g5, rows, logLines, tag, expectPath);
  const cold = joined.filter((s) => s.kind === "dial" && s.expected_dial_kind === "cold");
  const warm = joined.filter((s) => s.kind === "dial" && s.expected_dial_kind === "warm");
  const client = joined.filter((s) => s.kind === "ssh");
  const gaps = joined.filter((s) => s.kind === "gap");
  assert.equal(cold.length, g5.boots, `${tag}: one cold dial per boot`);
  assert(cold.every((s) => s.dial_kind === "cold"), `${tag}: a first-after-restart dial is not cold`);
  assert(warm.every((s) => s.dial_kind === "warm"), `${tag}: a later dial is not warm`);
  for (let boot = 1; boot <= g5.boots; boot++) {
    const dials = joined.filter((s) => s.boot === boot && s.kind === "dial");
    const ssh = joined.filter((s) => s.boot === boot && s.kind === "ssh");
    assert.deepEqual(dials.map((s) => s.i), Array.from({ length: g5.warm_per_boot + 1 }, (_, i) => i + 1), `${tag}: boot ${boot} dial indices`);
    assert.deepEqual(dials.map((s) => s.expected_dial_kind), ["cold", ...Array(g5.warm_per_boot).fill("warm")], `${tag}: boot ${boot} cold/warm cohort`);
    assert.deepEqual(ssh.map((s) => s.i), Array.from({ length: g5.client_warm_per_boot }, (_, i) => i + 1), `${tag}: boot ${boot} ssh indices`);
    assert(ssh.every((s) => s.expected_dial_kind === "warm"), `${tag}: boot ${boot} ssh sample is not warm`);
  }
  assert(gaps.every((s) => s.boot === g5.boots && s.i == null && s.expected_dial_kind == null), `${tag}: gap samples belong after the final boot`);
  const coldFirstByte = assertStats(g5.cold.spawn_to_first_byte_ms, cold.map((s) => s.spawn_to_first_byte_ms), `${tag}.cold.spawn_to_first_byte_ms`);
  const coldDialUs = assertStats(g5.cold.dial_us, cold.map((s) => s.dial_us), `${tag}.cold.dial_us`);
  const warmFirstByte = assertStats(g5.warm.spawn_to_first_byte_ms, warm.map((s) => s.spawn_to_first_byte_ms), `${tag}.warm.spawn_to_first_byte_ms`);
  const warmDialUs = assertStats(g5.warm.dial_us, warm.map((s) => s.dial_us), `${tag}.warm.dial_us`);
  if (client.length > 0) {
    assertStats(g5.client_warm.spawn_to_exit_ms, client.map((s) => s.spawn_to_exit_ms), `${tag}.client_warm.spawn_to_exit_ms`);
    assertStats(g5.client_warm.dial_us, client.map((s) => s.dial_us), `${tag}.client_warm.dial_us`);
  }
  for (const gap of gaps) {
    assert(typeof gap.gap_s === "number" && Number.isFinite(gap.gap_s) && gap.gap_s > 0, `${tag}: gap_s must be a positive finite number`);
    assert(["cold", "warm"].includes(gap.dial_kind), `${tag}: gap dial_kind must be "cold" or "warm", got ${JSON.stringify(gap.dial_kind)}`);
  }
  const derivedGaps = gaps.map((s) => ({
    gap_s: s.gap_s,
    dial_kind: s.dial_kind,
    dial_us: s.dial_us,
    spawn_to_first_byte_ms: s.spawn_to_first_byte_ms,
  }));
  assert.deepEqual(g5.gaps, derivedGaps, `${tag}: gap summary does not derive from the joined samples`);
  return { tag, g5, coldFirstByte, coldDialUs, warmFirstByte, warmDialUs, clientWarm: g5.client_warm, gaps: derivedGaps };
}

// ---- G6: RTT + the byte model on the real pair ----
const G6_LEGACY_COLLECTION_HEAD = "e02e0a54560f768ecf6c9934ce644ac1184967a6";
const G6_LEGACY_TAGS = new Set(["M2.4-g6-direct", "M2.4-g6-relay"]);
const G6_SUMMARY_FIELDS = [
  "alias", "clean", "control_clean", "control_dial_kind", "control_row_seq", "cost_model", "dial_kind",
  "echoed", "echoes_lost", "ended", "expect_path", "gate", "interval_ms", "keystrokes", "leg",
  "marginal_bytes_per_keystroke_down", "marginal_bytes_per_keystroke_up", "max_inter_echo_gap_ms", "notes",
  "own_device_uuid", "path_kind", "peer_device_uuid", "probe_runtime", "raw_phases_file", "raw_rows_file",
  "raw_samples_file", "relay", "restart_settle_ms", "rtt", "sampled_row_seq", "sampled_session_bytes_down",
  "sampled_session_bytes_up", "served_clean", "served_path_kinds", "served_row_seqs", "started",
  "stream_duration_ms", "tag", "zero_input_control_bytes_down", "zero_input_control_bytes_up",
];
const G6_AUDIT_FIELDS = [
  "actor_sandbox", "actor_session", "actor_task", "actor_user", "event_kind", "id", "payload", "sequence", "timestamp",
];
const G6_AUDIT_PAYLOAD_FIELDS = [
  "bytes_down", "bytes_up", "clean", "dial_kind", "direction", "duration_ms", "path_kind", "peer_device_uuid",
  "target_service",
];
const G6_CLOSE_TOLERANCE_MS = 2_000;
const G6_UNQUOTED_SHELL_TOKEN = /^[A-Za-z0-9._@:=/-]+$/;

const renderG6ShellToken = (value) =>
  G6_UNQUOTED_SHELL_TOKEN.test(value) ? value : `'${value.replace(/'/g, "'\\''")}'`;

function assertG6SampleCommand(command, alias, tag) {
  const suffix = ` -o BatchMode=yes ${renderG6ShellToken(alias)} cat`;
  const plain = `ssh${suffix}`;
  if (command === plain) return command;
  const prefix = "ssh -F ";
  assert(command.startsWith(prefix) && command.endsWith(suffix), `${tag}: start phase does not name the collector's sampled command`);
  const token = command.slice(prefix.length, -suffix.length);
  const safe = G6_UNQUOTED_SHELL_TOKEN.test(token);
  let quoted = false;
  if (token.startsWith("'") && token.endsWith("'")) {
    const raw = token.slice(1, -1).replaceAll("'\\''", "'");
    quoted = raw !== "" && `'${raw.replace(/'/g, "'\\''")}'` === token;
  }
  assert(safe || quoted, `${tag}: -F value in the sampled command is not one collector-rendered shell token`);
  return command;
}

function deriveG6Phases(g6, phases, tag, startedMs, endedMs) {
  assert.equal(phases.length, 2, `${tag}: exactly one start and one end phase`);
  assert.deepEqual(phases.map((phase) => phase.mark), ["start", "end"], `${tag}: an unflipped G6 run has no flip marks`);
  const phaseUnixMs = [];
  let clockOrigin = null;
  for (let i = 0; i < phases.length; i++) {
    const phase = phases[i];
    assertExactFields(phase, ["iso", "mark", "mono_ms", "note", "unix"], `${tag}: phase ${i}`);
    assert(typeof phase.note === "string" && phase.note !== "", `${tag}: phase ${i} note`);
    assert(typeof phase.mono_ms === "number" && Number.isFinite(phase.mono_ms) && phase.mono_ms >= 0, `${tag}: phase ${i} mono_ms`);
    assert(typeof phase.unix === "number" && Number.isFinite(phase.unix), `${tag}: phase ${i} unix`);
    const wallMs = unixMs(phase.iso, `${tag}: phase ${i} iso`);
    assert(Math.abs(wallMs - phase.unix * 1000) <= 1, `${tag}: phase ${i} unix and iso disagree`);
    clockOrigin ??= wallMs - phase.mono_ms;
    assert(Math.abs(wallMs - phase.mono_ms - clockOrigin) <= 10, `${tag}: phase ${i} wall and monotonic clocks do not share one origin`);
    phaseUnixMs.push(wallMs);
  }
  const [start, end] = phases;
  assert(end.mono_ms > start.mono_ms, `${tag}: end phase does not follow start on the monotonic clock`);
  assert(phaseUnixMs[1] >= phaseUnixMs[0], `${tag}: end phase precedes start on the wall clock`);
  assertG6SampleCommand(start.note, g6.alias, tag);
  assert.equal(end.note, `keystrokes ${g6.keystrokes} echoed ${g6.echoed}`, `${tag}: end phase counts`);
  assert(phaseUnixMs[0] >= startedMs && phaseUnixMs[0] <= endedMs, `${tag}: start phase is outside the collector window`);
  assert(phaseUnixMs[1] >= startedMs && phaseUnixMs[1] <= endedMs, `${tag}: end phase is outside the collector window`);
  return { start, end, startUnixMs: phaseUnixMs[0], endUnixMs: phaseUnixMs[1], clockOrigin };
}

function deriveG6Samples(g6, samples, phase, tag) {
  assert.equal(samples.length, g6.keystrokes, `${tag}: one raw row per keystroke`);
  const echoed = [];
  const lost = [];
  let priorMono = null;
  let priorUnix = null;
  let priorSendMono = null;
  let priorSendIndex = null;
  for (let i = 0; i < samples.length; i++) {
    const row = samples[i];
    assertExactFields(row, ["i", "mono_ms", "rtt_ms", "unix_ms"], `${tag}: sample ${i}`);
    assert.equal(row.i, i, `${tag}: sample indices are contiguous from zero`);
    if (row.rtt_ms == null) {
      assert.equal(row.unix_ms, null, `${tag}: lost sample ${i} unix_ms`);
      assert.equal(row.mono_ms, null, `${tag}: lost sample ${i} mono_ms`);
      lost.push(row);
      continue;
    }
    assert(typeof row.rtt_ms === "number" && Number.isFinite(row.rtt_ms) && row.rtt_ms >= 0, `${tag}: sample ${i} rtt_ms`);
    assert(Number.isSafeInteger(row.unix_ms) && row.unix_ms >= 0, `${tag}: sample ${i} unix_ms`);
    assert(typeof row.mono_ms === "number" && Number.isFinite(row.mono_ms) && row.mono_ms >= 0, `${tag}: sample ${i} mono_ms`);
    assert(Math.abs(row.unix_ms - row.mono_ms - phase.clockOrigin) <= 10, `${tag}: sample ${i} wall and monotonic clocks do not share the phase origin`);
    assert(row.mono_ms >= phase.start.mono_ms && row.mono_ms <= phase.end.mono_ms, `${tag}: sample ${i} falls outside the phase window`);
    assert(row.unix_ms >= phase.startUnixMs - 1 && row.unix_ms <= phase.endUnixMs + 1, `${tag}: sample ${i} wall clock falls outside the phase window`);
    if (priorMono != null) assert(row.mono_ms >= priorMono, `${tag}: echoed sample mono_ms is not ordered`);
    if (priorUnix != null) assert(row.unix_ms >= priorUnix, `${tag}: echoed sample unix_ms is not ordered`);
    const sendMono = row.mono_ms - row.rtt_ms;
    assert(sendMono >= phase.start.mono_ms - 10, `${tag}: sample ${i} was sent before the sampled command started`);
    if (priorSendMono != null) {
      const expected = (i - priorSendIndex) * g6.interval_ms;
      assert(
        Math.abs(sendMono - priorSendMono - expected) <= Math.max(10, (i - priorSendIndex) * 10),
        `${tag}: sample ${i} send cadence does not match interval_ms`,
      );
    }
    priorMono = row.mono_ms;
    priorUnix = row.unix_ms;
    priorSendMono = sendMono;
    priorSendIndex = i;
    echoed.push(row);
  }
  assert.equal(echoed.length, g6.echoed, `${tag}: echoed rows`);
  assert.equal(lost.length, g6.echoes_lost, `${tag}: lost rows`);
  assert.equal(g6.echoed + g6.echoes_lost, g6.keystrokes, `${tag}: echoed + lost does not equal keystrokes`);
  assert(echoed.length > 0, `${tag}: no keystroke echoed`);
  const firstSendMono = echoed[0].mono_ms - echoed[0].rtt_ms;
  assert(firstSendMono - phase.start.mono_ms <= G6_CLOSE_TOLERANCE_MS, `${tag}: first send is not adjacent to the sampled phase start`);
  assert(phase.end.mono_ms - echoed.at(-1).mono_ms <= G6_CLOSE_TOLERANCE_MS, `${tag}: final echo is not adjacent to the sampled phase end`);
  const rtt = assertStats(
    { p50: g6.rtt.median_ms, p95: g6.rtt.p95_ms, max: g6.rtt.max_ms, n: g6.rtt.n },
    echoed.map((row) => row.rtt_ms),
    `${tag}.rtt`,
  );
  let maxGap = 0;
  for (let i = 1; i < echoed.length; i++) maxGap = Math.max(maxGap, echoed[i].mono_ms - echoed[i - 1].mono_ms);
  assert(
    Math.abs(maxGap - g6.max_inter_echo_gap_ms) < GAP_TOLERANCE_MS,
    `${tag}: max_inter_echo_gap_ms ${g6.max_inter_echo_gap_ms} != recomputed ${maxGap} from the raw samples`,
  );
  return { echoed, lost, rtt, maxGap };
}

function deriveG6Rows(g6, rows, phase, tag, expectPath, targetAuditTransport, startedMs, endedMs) {
  assert.equal(rows.length, 4, `${tag}: the four paired rows (dialed control + sampled, served control + sampled)`);
  const directions = ["dialed", "dialed", "served", "served"];
  for (let i = 0; i < rows.length; i++) {
    const row = rows[i];
    const peerOrigin = targetAuditTransport === "peer-audit" && i >= 2;
    assertExactFields(row, [...G6_AUDIT_FIELDS, ...(peerOrigin ? ["origin_device_uuid"] : [])], `${tag}: audit row ${i + 1}`);
    assertExactFields(row.payload, G6_AUDIT_PAYLOAD_FIELDS, `${tag}: audit row ${i + 1} payload`);
    assert(G1_UUID_RE.test(row.id ?? ""), `${tag}: audit row ${i + 1} id`);
    assert(Number.isSafeInteger(row.sequence) && row.sequence >= 0, `${tag}: audit row ${i + 1} sequence`);
    const closeMs = unixMs(row.timestamp, `${tag}: audit row ${i + 1} timestamp`);
    assert(closeMs >= startedMs && closeMs <= endedMs + G6_CLOSE_TOLERANCE_MS, `${tag}: audit row ${i + 1} closes outside the collector window`);
    assert.equal(row.event_kind, "ssh.stream_closed", `${tag}: audit row ${i + 1} event_kind`);
    assert.equal(row.actor_sandbox, null, `${tag}: audit row ${i + 1} actor_sandbox`);
    assert.equal(row.actor_task, null, `${tag}: audit row ${i + 1} actor_task`);
    assert.equal(row.payload.direction, directions[i], `${tag}: audit row ${i + 1} direction/order`);
    assert.equal(row.payload.target_service, "ssh", `${tag}: audit row ${i + 1} target_service`);
    assert.equal(row.payload.peer_device_uuid, i < 2 ? g6.peer_device_uuid : g6.own_device_uuid, `${tag}: audit row ${i + 1} peer uuid`);
    for (const field of ["bytes_up", "bytes_down", "duration_ms"]) {
      assert(Number.isSafeInteger(row.payload[field]) && row.payload[field] > 0, `${tag}: audit row ${i + 1} ${field}`);
    }
    assert(["direct", "relay", "mixed"].includes(row.payload.path_kind), `${tag}: audit row ${i + 1} path_kind`);
    assert.equal(typeof row.payload.clean, "boolean", `${tag}: audit row ${i + 1} clean`);
    assert.equal(row.payload.dial_kind === "cold" || row.payload.dial_kind === "warm", i < 2, `${tag}: audit row ${i + 1} dial_kind`);
    if (i < 2) {
      assert(G1_UUID_RE.test(row.actor_session ?? ""), `${tag}: audit row ${i + 1} actor_session`);
      assert(G1_UUID_RE.test(row.actor_user ?? ""), `${tag}: audit row ${i + 1} actor_user`);
    } else {
      assert.equal(row.actor_session, null, `${tag}: audit row ${i + 1} actor_session`);
      assert.equal(row.actor_user, null, `${tag}: audit row ${i + 1} actor_user`);
      assert.equal(row.payload.dial_kind, "", `${tag}: audit row ${i + 1} served dial_kind`);
      if (peerOrigin) assert.equal(row.origin_device_uuid, g6.peer_device_uuid, `${tag}: audit row ${i + 1} peer-audit origin`);
    }
  }
  assert.equal(new Set(rows.map((row) => row.id)).size, rows.length, `${tag}: duplicate audit row id`);
  for (const [side, pair] of [["dialed", rows.slice(0, 2)], ["served", rows.slice(2)]]) {
    assert(pair[1].sequence > pair[0].sequence, `${tag}: ${side} sequences do not advance control → sampled`);
    assert(compareIso(pair[0].timestamp, pair[1].timestamp) < 0, `${tag}: ${side} close timestamps do not advance control → sampled`);
  }
  const [dcRow, dsRow, scRow, ssRow] = rows;
  const [dc, ds, sc, ss] = rows.map((row) => row.payload);
  assert.equal(dsRow.actor_user, dcRow.actor_user, `${tag}: dialed control and sampled rows have different actor_user values`);
  assert.notEqual(dsRow.actor_session, dcRow.actor_session, `${tag}: dialed control and sampled rows reuse one actor_session`);
  assert.equal(g6.control_row_seq, dcRow.sequence, `${tag}: control_row_seq does not join the raw row`);
  assert.equal(g6.sampled_row_seq, dsRow.sequence, `${tag}: sampled_row_seq does not join the raw row`);
  assert.deepEqual(g6.served_row_seqs, [scRow.sequence, ssRow.sequence], `${tag}: served_row_seqs do not join the raw rows`);
  assert.equal(g6.path_kind, ds.path_kind, `${tag}: path_kind does not join the sampled dialed row`);
  assert.deepEqual(g6.served_path_kinds, [sc.path_kind, ss.path_kind], `${tag}: served_path_kinds do not join the raw rows`);
  assert.equal(g6.control_dial_kind, dc.dial_kind, `${tag}: control_dial_kind does not join the raw row`);
  assert.equal(g6.dial_kind, ds.dial_kind, `${tag}: dial_kind does not join the raw row`);
  assert.equal(g6.control_clean, dc.clean, `${tag}: control_clean does not join the raw row`);
  assert.equal(g6.clean, ds.clean, `${tag}: clean does not join the raw row`);
  assert.deepEqual(g6.served_clean, [sc.clean, ss.clean], `${tag}: served_clean does not join the raw rows`);
  for (const dir of ["up", "down"]) {
    assert.equal(g6[`zero_input_control_bytes_${dir}`], dc[`bytes_${dir}`], `${tag}: control ${dir} bytes do not join the raw row`);
    assert.equal(g6[`sampled_session_bytes_${dir}`], ds[`bytes_${dir}`], `${tag}: sampled ${dir} bytes do not join the raw row`);
    assert.equal(dc[`bytes_${dir}`], sc[`bytes_${dir}`], `${tag}: control ${dir} bytes disagree between the two ends`);
    assert.equal(ds[`bytes_${dir}`], ss[`bytes_${dir}`], `${tag}: sampled ${dir} bytes disagree between the two ends`);
  }
  assert.equal(g6.stream_duration_ms, ds.duration_ms, `${tag}: stream_duration_ms does not join the sampled raw row`);
  assert(Math.abs(dc.duration_ms - sc.duration_ms) <= G6_CLOSE_TOLERANCE_MS, `${tag}: control durations do not describe one stream`);
  assert(Math.abs(ds.duration_ms - ss.duration_ms) <= G6_CLOSE_TOLERANCE_MS, `${tag}: sampled durations do not describe one stream`);
  for (const [name, row] of [["dialed control", dcRow], ["served control", scRow]]) {
    assert(Math.abs(unixMs(row.timestamp, `${tag}: ${name} close`) - phase.startUnixMs) <= G6_CLOSE_TOLERANCE_MS, `${tag}: ${name} close is not adjacent to the sampled phase start`);
  }
  for (const [name, row] of [["dialed sampled", dsRow], ["served sampled", ssRow]]) {
    const closeMs = unixMs(row.timestamp, `${tag}: ${name} close`);
    assert(Math.abs(closeMs - phase.endUnixMs) <= G6_CLOSE_TOLERANCE_MS, `${tag}: ${name} close is not adjacent to the sampled phase end`);
    assert(Math.abs(closeMs - row.payload.duration_ms - phase.startUnixMs) <= G6_CLOSE_TOLERANCE_MS, `${tag}: ${name} duration does not reach the sampled phase start`);
  }
  const pathKinds = rows.map((row) => row.payload.path_kind);
  return { dc, ds, sc, ss, pathKinds, pathsOk: pathKinds.every((path) => path === expectPath) };
}

function g6OwningSidecar(sidecars, names, tag) {
  const owners = names.map((name) => {
    const matches = Object.entries(sidecars).filter(([, sidecar]) => sidecar.evidence_files.includes(name));
    assert.equal(matches.length, 1, `${tag}: ${name} must belong to exactly one sidecar`);
    return matches[0];
  });
  assert.equal(new Set(owners.map(([name]) => name)).size, 1, `${tag}: one G6 run is split across fleet sidecars`);
  return owners[0];
}

function deriveG6(ctx, tag, expectPath, collectionHead, sidecars) {
  const names = {
    summary: `${tag}-g6.json`,
    samples: `${tag}-g6-rtt-samples.jsonl`,
    phases: `${tag}-g6-rtt-phases.jsonl`,
    rows: `${tag}-g6-rows.jsonl`,
  };
  const g6 = ctx.json(names.summary);
  const samples = ctx.jsonl(names.samples);
  const phases = ctx.jsonl(names.phases);
  const rows = ctx.jsonl(names.rows);
  const hasTransport = Object.hasOwn(g6, "target_audit_transport");
  const legacyTransport = !hasTransport && collectionHead === G6_LEGACY_COLLECTION_HEAD && G6_LEGACY_TAGS.has(tag);
  assert(hasTransport || legacyTransport, `${tag}: target_audit_transport is required outside the exact immutable legacy collection`);
  assertExactFields(g6, [...G6_SUMMARY_FIELDS, ...(hasTransport ? ["target_audit_transport"] : [])], `${tag}: summary`);
  const targetAuditTransport = hasTransport ? g6.target_audit_transport : "ssh";
  assert(["ssh", "peer-audit"].includes(targetAuditTransport), `${tag}: target_audit_transport must be ssh|peer-audit`);
  assert.equal(g6.leg, `g6-real-pair-${expectPath}`, `${tag}: leg`);
  assert.equal(g6.tag, tag, `${tag}: tag`);
  assert.equal(g6.gate, "G6, the real pair: RTT + the fixed/marginal byte model, both ends' rows", `${tag}: gate`);
  assert(typeof g6.alias === "string" && /^[A-Za-z0-9._~/@:=+-]+$/.test(g6.alias), `${tag}: alias`);
  assert(G1_UUID_RE.test(g6.peer_device_uuid ?? ""), `${tag}: peer_device_uuid`);
  assert(G1_UUID_RE.test(g6.own_device_uuid ?? ""), `${tag}: own_device_uuid`);
  assert.notEqual(g6.peer_device_uuid, g6.own_device_uuid, `${tag}: the pair uses one device uuid twice`);
  assert.equal(g6.expect_path, expectPath, `${tag}: expect_path`);
  assert(["direct", "relay", "mixed"].includes(g6.path_kind), `${tag}: path_kind`);
  assert.equal(g6.relay, expectPath === "relay" ? "managed" : "none", `${tag}: relay declaration`);
  const startedMs = unixMs(g6.started, `${tag}: started`);
  const endedMs = unixMs(g6.ended, `${tag}: ended`);
  assert(endedMs >= startedMs, `${tag}: ended precedes started`);
  assert(Number.isSafeInteger(g6.interval_ms) && g6.interval_ms >= 1, `${tag}: interval_ms`);
  assert(Number.isSafeInteger(g6.keystrokes) && g6.keystrokes >= 10, `${tag}: keystrokes`);
  for (const field of ["echoed", "echoes_lost", "control_row_seq", "sampled_row_seq", "stream_duration_ms", "zero_input_control_bytes_up", "zero_input_control_bytes_down", "sampled_session_bytes_up", "sampled_session_bytes_down"]) {
    assert(Number.isSafeInteger(g6[field]) && g6[field] >= 0, `${tag}: ${field}`);
  }
  assertExactFields(g6.rtt, ["max_ms", "median_ms", "n", "p95_ms"], `${tag}: rtt`);
  for (const field of ["median_ms", "p95_ms", "max_ms"]) finite(g6.rtt[field], `${tag}: rtt.${field}`);
  assert(Number.isSafeInteger(g6.rtt.n) && g6.rtt.n > 0, `${tag}: rtt.n`);
  finite(g6.max_inter_echo_gap_ms, `${tag}: max_inter_echo_gap_ms`);
  assert(g6.max_inter_echo_gap_ms >= 0, `${tag}: max_inter_echo_gap_ms`);
  for (const field of ["marginal_bytes_per_keystroke_up", "marginal_bytes_per_keystroke_down"]) {
    assert(finite(g6[field], `${tag}: ${field}`) >= 0, `${tag}: ${field}`);
  }
  assert(["cold", "warm"].includes(g6.control_dial_kind), `${tag}: control_dial_kind`);
  assert(["cold", "warm"].includes(g6.dial_kind), `${tag}: dial_kind`);
  assert.equal(typeof g6.control_clean, "boolean", `${tag}: control_clean`);
  assert.equal(typeof g6.clean, "boolean", `${tag}: clean`);
  assert(Array.isArray(g6.served_clean) && g6.served_clean.length === 2 && g6.served_clean.every((v) => typeof v === "boolean"), `${tag}: served_clean`);
  assert(Array.isArray(g6.served_path_kinds) && g6.served_path_kinds.length === 2, `${tag}: served_path_kinds`);
  assert(Array.isArray(g6.served_row_seqs) && g6.served_row_seqs.length === 2 && g6.served_row_seqs.every((v) => Number.isSafeInteger(v) && v >= 0), `${tag}: served_row_seqs`);
  assert(typeof g6.probe_runtime === "string" && g6.probe_runtime !== "", `${tag}: probe_runtime`);
  assert.equal(g6.raw_samples_file, names.samples, `${tag}: raw_samples_file`);
  assert.equal(g6.raw_phases_file, names.phases, `${tag}: raw_phases_file`);
  assert.equal(g6.raw_rows_file, names.rows, `${tag}: raw_rows_file`);
  assertExactFields(g6.cost_model, ["formula"], `${tag}: cost_model`);
  assert(typeof g6.cost_model.formula === "string" && g6.cost_model.formula !== "", `${tag}: cost_model.formula`);
  assert(Array.isArray(g6.notes) && g6.notes.length === 4 && g6.notes.every((note) => typeof note === "string" && note !== ""), `${tag}: notes`);
  if (g6.restart_settle_ms != null) {
    assert(finite(g6.restart_settle_ms, `${tag}: restart_settle_ms`) >= 0, `${tag}: restart_settle_ms`);
    assert.equal(g6.control_dial_kind, "cold", `${tag}: a post-restart control must be the cold dial`);
  }
  assert.equal(g6.dial_kind, "warm", `${tag}: sampled session uses the live cached connection`);

  const [sidecarName, owner] = g6OwningSidecar(sidecars, Object.values(names), tag);
  assert(compareIso(owner.started, g6.started) <= 0 && compareIso(g6.ended, owner.ended) <= 0, `${tag}: collector window falls outside owning sidecar ${sidecarName}`);
  const phase = deriveG6Phases(g6, phases, tag, startedMs, endedMs);
  const sample = deriveG6Samples(g6, samples, phase, tag);
  const pair = deriveG6Rows(g6, rows, phase, tag, expectPath, targetAuditTransport, startedMs, endedMs);
  for (const [i, row] of rows.entries()) {
    assert(
      compareIso(owner.started, row.timestamp) <= 0 && compareIso(row.timestamp, owner.ended) <= 0,
      `${tag}: audit row ${i + 1} timestamp falls outside owning sidecar ${sidecarName}`,
    );
  }
  for (const dir of ["up", "down"]) {
    const control = pair.dc[`bytes_${dir}`];
    const sampled = pair.ds[`bytes_${dir}`];
    assert(control < sampled, `${tag}: control ${dir} < sampled`);
    // The collector records the coefficient at three decimals
    // (g6-real-pair.mjs `marginal` → `r3`), so the recomputation compares at
    // that resolution — 29,668 B over 600 keystrokes is 49.446…, and the
    // file says 49.447.
    assert(
      Math.abs((sampled - control) / g6.keystrokes - g6[`marginal_bytes_per_keystroke_${dir}`]) < 5e-4,
      `${tag}: the marginal ${dir} coefficient does not recompute from the raw byte tallies`,
    );
  }
  const fixed = pair.dc.bytes_up + pair.dc.bytes_down;
  const marginal = g6.marginal_bytes_per_keystroke_up + g6.marginal_bytes_per_keystroke_down;
  const pathsOk = pair.pathsOk && sample.lost.length === 0;
  return { tag, g6, fixed, marginal, pathsOk, command: phase.start.note, targetAuditTransport };
}

function assertG6TwinContract(direct, relay) {
  for (const field of ["alias", "peer_device_uuid", "own_device_uuid", "interval_ms", "keystrokes"]) {
    assert.equal(relay.g6[field], direct.g6[field], `G6 direct/relay ${field}: the twin runs disagree`);
  }
  assert.equal(relay.command, direct.command, "G6 direct/relay sampled command: the twin runs disagree");
  for (const dir of ["up", "down"]) {
    assert.equal(
      relay.g6[`zero_input_control_bytes_${dir}`],
      direct.g6[`zero_input_control_bytes_${dir}`],
      `G6 direct/relay fixed control ${dir}: the twin runs disagree`,
    );
  }
  return relay;
}

// ---- provenance: the per-fleet-session sidecars ----
function readSidecars(dir, o) {
  const sidecars = {};
  const legs = new Set();
  for (const name of o.sidecars) {
    const path = join(dir, name);
    assert(existsSync(path), `missing run sidecar: ${name}`);
    const s = validateSidecar(readJson(path));
    assert(!legs.has(s.leg), `${name}: duplicate sidecar leg ${s.leg}`);
    legs.add(s.leg);
    if (!o.allowDirty) {
      // This record's standard: the numbers were collected on a committed tree.
      assert.equal(s.tools.tree_clean, true, `${name}: the collection tree must be clean`);
    }
    sidecars[name] = s;
  }
  same(Object.values(sidecars).map((s) => s.tools.head), "the tools HEAD across the fleet sessions");
  const chronological = Object.entries(sidecars).sort(([, a], [, b]) => compareIso(a.started, b.started));
  for (let i = 1; i < chronological.length; i++) {
    const [previousName, previous] = chronological[i - 1];
    const [name, current] = chronological[i];
    assert(
      compareIso(previous.ended, current.started) <= 0,
      `${name}: session starts before ${previousName} ended`,
    );
  }
  return sidecars;
}

function provenance(sidecars) {
  const seats = {};
  for (const s of Object.values(sidecars)) {
    for (const [name, seat] of Object.entries(s.seats)) {
      const entry = (seats[name] ??= { os: seat.os, kernel: new Set(), ssh: new Set(), proxd: new Set(), node: new Set() });
      assert.equal(entry.os, seat.os, `${name}: os changes across fleet sidecars`);
      entry.kernel.add(seat.kernel);
      entry.ssh.add(seat.ssh);
      // A basename: the state dir's absolute path is operator-local, the
      // build identity is what the record pins.
      entry.proxd.add(seat.proxd_current.split("/").pop());
      entry.node.add(seat.node);
    }
  }
  return seats;
}

const listOf = (set) => [...set].join(" / ");

// ---- the record ----
export function resolveOptions(overrides = {}) {
  return { sidecars: SIDECARS, defer: {}, allowDirty: false, ...DEFAULTS, ...overrides };
}

/**
 * Read `dir`, recompute everything, and return the whole record. The prose
 * is this function's template, so the validator's re-derivation is a
 * byte-equal comparison against the committed file.
 */
export function deriveRecord(dir, options = {}) {
  const o = resolveOptions(options);
  const deferred = o.defer;
  for (const id of Object.keys(deferred)) {
    assert(CRITERIA_IDS.includes(id), `--defer names ${id}, which is not an M2.4 criterion`);
  }
  const e20Deferred = Object.hasOwn(deferred, "E20.validity_refresh_fulla_join_seq2");
  const e21Deferred = Object.hasOwn(deferred, "E21.seq3_ceremony_wall_clock");
  assert(
    !(e20Deferred && !e21Deferred),
    "E21 depends on E20's raw member/grant continuity; defer both E20 and E21",
  );
  const ctx = makeCtx(dir);
  const sidecars = readSidecars(dir, o);
  const seats = provenance(sidecars);

  // Lazy per-leg readers: a deferred criterion does not invoke its reader,
  // and a file shared by several criteria is read once if any evaluated row
  // needs it. E21's reader intentionally consumes E20 for raw continuity;
  // the dependency guard above therefore requires their deferral as a pair.
  const memo = new Map();
  const once = (key, fn) => {
    if (!memo.has(key)) memo.set(key, fn());
    return memo.get(key);
  };
  const e20 = () => once("e20", () => deriveE20(ctx, o, sidecars));
  const e21 = () => once("e21", () => deriveE21(ctx, o, sidecars, e20()));
  const g2 = () => once("g2", () => deriveG2(ctx));
  const g3 = (m) => once(`g3-${m}`, () => deriveG3(ctx, o, m));
  const g4 = () => once("g4", () => deriveG4(ctx, o, sidecars));
  const g1 = (tag) => once(`g1-${tag}`, () => deriveG1(ctx, tag));
  const g5 = (tag, path) => once(`g5-${tag}`, () => deriveG5(ctx, tag, path));
  const g5direct = () => {
    const legs = o.g5Hosts.map((h) => g5(`M2.4-g5-direct-${h}`, "direct"));
    // The direct rows render the cohort shape from the first host, so a
    // coherent per-host rewrite must refuse here, as the relay row's does.
    same(legs.map((l) => l.g5.boots), "G5 direct boots across configured hosts");
    same(legs.map((l) => l.g5.warm_per_boot), "G5 direct warm dials per boot across configured hosts");
    same(legs.map((l) => l.g5.client_warm_per_boot), "G5 direct client dials per boot across configured hosts");
    return legs;
  };
  const g5relay = () => o.g5Hosts.map((h) => g5(`M2.4-g5-relay-${h}`, "relay"));
  const collectionHead = Object.values(sidecars)[0].tools.head;
  const g6 = (tag, path) => once(`g6-${tag}`, () => deriveG6(ctx, tag, path, collectionHead, sidecars));
  const g6Twins = () => once(
    "g6-twins",
    () => assertG6TwinContract(g6("M2.4-g6-direct", "direct"), g6("M2.4-g6-relay", "relay")),
  );

  // The gate prose, hoisted out of the builders: a DEFERRED criterion
  // still carries its real expected text, and reads none of its files.
  const EXPECTED = {
    "E20.validity_refresh_fulla_join_seq2":
          "the epoch-20 ceremony on the real fleet: every cert re-minted past the epoch-19 expiry, fulla joins as the ninth member, and grant seq 2 installs on every live seat (3 ssh-admission records + the re-carried inference-egress grant, the seq-1 id revoked by omission); the compose → mac-dev-install wall clock recorded as the M8 metric",
    "G1.client_matrix_mac_dev_to_odin_dev":
          "unmodified ssh, scp, sftp and rsync reach odin-dev from mac-dev over the LAN through `ProxyCommand proxenos-ssh dial`, each leg moving real bytes checked by sha256 at both ends; VS Code Remote-SSH recorded as the fifth, manual client",
    "G1.client_matrix_odin_dev_to_mac_dev_cgnat":
          "the same matrix in the reverse direction while the dialing seat is behind CGNAT (mac-dev on the iPhone tether): the bridge does not depend on a routable address on either side",
    "G1.frigg_target_smoke":
 "frigg answers as a TARGET from both dialers (mac-dev and odin-dev) — the third seat, admitted by its own seq-2 record",
    "G2.loopback_only_fleet_gate":
          "after the per-seat P2-16 flips, no Linux/macOS seat's sshd answers on port 22 from off the box and every one binds loopback only — the SAME scanner as the BEFORE picture, in --expect-loopback gate mode, where an inconclusive leg (unresolved/error) FAILS rather than reading as not-exposed",
    "G3.flip_stall_mechanism_a":
 `a live ssh session through the ProxyCommand survives an INTERFACE flip on the dialing seat (Wi-Fi dropped, traffic moves to the iPhone tether) with a keystroke stall ≤ [target ${o.g3TargetS}] s, the flip executed and stamped by the probe at its command's EXIT`,
    "G3.flip_stall_mechanism_b":
 `the same survival under a forced direct→relay migration (UDP to the target blocked on BOTH families), stall ≤ [target ${o.g3TargetS}] s; the migration proved by the TARGET's served row, never the dialer's`,
    "E21.seq3_ceremony_wall_clock":
          "the epoch-21 ceremony: 9 existing members unchanged, grant seq 3 the steady-state set — `ssh-mac-dev-from-odin-dev` REVOKED by omission (that revocation IS G4) and fulla's record added; the compose → install wall clock recorded",
    "G4.revocation_teardown_real_fleet":
 `the M2.3 in-process bracket on the REAL fleet at N = 1: the seq-3 install revokes a HELD cross-seat session and the target's sweep closes it — install → teardown ≤ [target ${o.g4TargetMs}] ms, both stamps on the target's own clock; delivery → teardown recorded beside it`,
    "G5.cold_dial_direct_real_pair":
 `the real-pair cold dial 2.3 left bracketed: the first dial after the DIALER's proxd restarts (the only event that drops the cached QUIC connection — iroh keep-alives mean no idle gap ever yields one), client spawn → sshd's banner byte, direct path, ≤ [target ${o.g5ColdTargetMs}] ms p95 on both directions`,
    "G5.warm_stream_open_real_pair":
 `a stream opened on the already-live cached connection: the door's own dial_us ≤ [target ${o.g5WarmTargetUs / 1000}] ms p95 on the real pair, labelled warm BY the audit row and required to be so`,
    "G5.idle_close_edge":
 "the edge 2.3 could not measure: does an idle gap ever drop the cached ssh connection? Recorded, not gated — a dial after each of several idle gaps, labelled by the audit row",
    "G5.cold_dial_relay_real_pair":
 "the same cold dial with the direct path blocked, so every dial rides fsn1: RECORDED as the relay bound, not gated (the direct bracket does not carry the relay's RTT)",
    "G6.direct_rtt_real_pair":
 "keystroke RTT and the fixed + marginal SSH byte model on the REAL pair over the direct path, both ends' rows agreeing on every tally; the raw per-keystroke samples retained",
    "G6.relay_rtt_real_pair":
 "the relay column M2.3 could not fill: the same probe through fsn1, against the direct twin — RECORDED, not gated (the PRD's G6 wording)",
    "G6.relay_cost_model_monthly":
 "the per-seat monthly relay figure published from the measured fixed + marginal model against the provider allowance (ADR 0028's H3c rule: the relay's budget is the allowance), under a DECLARED usage profile",
  };

  const builders = {
    "E20.validity_refresh_fulla_join_seq2": () => {
      const e = e20();
      const minutes = e.wallClockMs / 60_000;
      return {
        actual:
          `phone-rooted ceremony (v5 request; runbook §1–§7): membership ${e.before.members.length} → ${e.after.members.length}, ` +
          `the NEW member ${e.joinedUuid} (fulla); every epoch-20 member's not_after outlives the epoch-19 expiry ${o.certNotAfter} — ` +
          `the refresh, read back over tag 98 (transcripts/M2.4-e20-tag98-{before,after}-mac-dev.json). ` +
          `grant.set_installed seq 2 on ${e.seats.length} seats (${e.seats.join(", ")}), records_verified 4, dropped_unverifiable 0, ` +
          `revoked ${JSON.stringify(o.revokedAtSeq2)} (a widening in time is omit + a new id under mint_compare, never an edit); ` +
          `mesh.snapshot_installed epoch 20 / members ${o.membersAfter} on each. ` +
          `Wall clock t0 (compose) → mac-dev's own set_installed row = ${minutes.toFixed(1)} min on ONE clock ` +
          `(the M1.1-d baseline was 17.3 min without a join) — recorded, never gated`,
        pass: true,
      };
    },
    "G1.client_matrix_mac_dev_to_odin_dev": () => {
      const leg = g1("M2.4-g1-lan");
      return {
        actual: `LAN, mac-dev → odin-dev: ${g1Sentence("M2.4-g1-lan", leg)}`,
        pass: leg.passed,
      };
    },
    "G1.client_matrix_odin_dev_to_mac_dev_cgnat": () => {
      const leg = g1("M2.4-g1-cgnat");
      return {
        actual: `CGNAT, odin-dev → mac-dev (mac-dev on pure cellular, Wi-Fi off): ${g1Sentence("M2.4-g1-cgnat", leg)}`,
        pass: leg.passed,
      };
    },
    "G1.frigg_target_smoke": () => {
      const fromThor = g1("M2.4-g1-frigg");
      const fromOdin = g1("M2.4-g1-frigg-odin");
      return {
        actual:
          `from mac-dev: ${g1Sentence("M2.4-g1-frigg", fromThor)}. ` +
          `From odin-dev: ${g1Sentence("M2.4-g1-frigg-odin", fromOdin)}`,
        pass: fromThor.passed && fromOdin.passed,
      };
    },
    "G2.loopback_only_fleet_gate": () => {
      const { scan, findings } = g2();
      const nonWindows = scan.seats.filter((s) => s.os !== "windows");
      const windows = scan.seats.filter((s) => s.os === "windows");
      return {
        actual:
          `tools/fleet/scan-ssh-exposure.sh --expect-loopback (port ${scan.port}, mode "${scan.mode}"; transcripts/M2.4-g2-scan-gate.{json,txt}, the text rendered from the JSON): ` +
          `${nonWindows.length} non-Windows seat(s) — ${nonWindows.map((s) => `${s.name} external[v4=${s.external_v4} v6=${s.external_v6}] on-node[${s.on_node_class}]`).join("; ")}; ` +
          `${windows.length} Windows seat(s) carve out (${windows.map((s) => s.name).join(", ") || "none"}). ` +
          `The BEFORE picture (M2.3, transcripts/M2.3-g2-scan-before.*) had 3 seats binding wildcard and 5 answering externally` +
          `${findings.length ? `. FINDING: ${findings.join("; ")}` : " — the gate run exits 0"}`,
        pass: findings.length === 0,
      };
    },
    "G3.flip_stall_mechanism_a": () => {
      const leg = g3("a");
      return {
        actual: g3Sentence(leg, o),
        pass: leg.reasons.length === 0,
        bracketOnly: leg.overBracketOnly,
      };
    },
    "G3.flip_stall_mechanism_b": () => {
      const leg = g3("b");
      return {
        actual: g3Sentence(leg, o),
        pass: leg.reasons.length === 0,
        bracketOnly: leg.overBracketOnly,
      };
    },
    "E21.seq3_ceremony_wall_clock": () => {
      const e = e21();
      const minutes = e.wallClockMs / 60_000;
      return {
        actual:
          `phone-rooted, 9 existing / 0 new: grant.set_installed seq 3 on ${e.seats.length} seats (${e.seats.join(", ")}), ` +
          `revoking ${o.revokedAtSeq3}; tag 98 after the install reads epoch 21 with ${e.after.members.length} members ` +
          `(transcripts/M2.4-e21-tag98-after-mac-dev.json). Wall clock t0 → mac-dev's set_installed row = ${minutes.toFixed(1)} min, ONE clock. ` +
          `The fleet's next validity refresh is due 30 d after this signing`,
        pass: true,
      };
    },
    "G4.revocation_teardown_real_fleet": () => {
      const g = g4();
      return {
        actual:
          `the held odin-dev → mac-dev session, torn down by the epoch-21 install (mac-dev is compose host, target and the one clock): ` +
          `install → teardown ${ms(g.installToCloseAppendMs)} ms (mac-dev's grant.set_installed seq 3 row → its served ssh.stream_closed row, clean=false; ` +
          `both from mac-dev's hash chain, so ONE clock at the audit timestamp's millisecond resolution). ` +
          `delivery → teardown ${ms(g.deliveryToCloseAppendMs)} ms from t_drop (the file drop, also stamped on mac-dev). ` +
          `The held client exited ${g.context.client_exit_code} with one stderr line \`${g.context.client_stderr}\` at ${g.context.t_exit} — ` +
          `stamped on ODIN's clock and therefore recorded, never differenced against a mac-dev stamp (cross-seat). ` +
          `N = 1: a single real-fleet sample ratifies the bracket if it sits inside, and MOVES it otherwise — never a re-collection trigger` +
          `${g.installToCloseAppendMs > o.g4TargetMs ? `. FINDING: ${ms(g.installToCloseAppendMs)} ms exceeds the [target ${o.g4TargetMs}] ms bracket` : ""}`,
        pass: g.installToCloseAppendMs <= o.g4TargetMs,
        bracketOnly: g.installToCloseAppendMs > o.g4TargetMs,
      };
    },
    "G5.cold_dial_direct_real_pair": () => {
      const legs = g5direct();
      const over = legs.filter((l) => l.coldFirstByte.p95 > o.g5ColdTargetMs);
      return {
        actual:
          `g5-real-pair.mjs, ${legs[0].g5.boots} boots × (1 cold + ${legs[0].g5.warm_per_boot} warm dials + ${legs[0].g5.client_warm_per_boot} \`ssh <alias> true\`) per direction, ` +
          `every row \`direct\` and every cohort cold-first/warm-rest BY the audit row (a reconnect fails the run instead of relabelling): ` +
          `${legs.map((l) => `${l.tag.replace("M2.4-g5-direct-", "")} ${tri(l.coldFirstByte)}`).join("; ")} spawn → first byte ` +
          `(door-side dial_us ${legs.map((l) => `${l.tag.replace("M2.4-g5-direct-", "")} ${triUs(l.coldDialUs)}`).join("; ")}, off the dialing seat's tracing line — never the audit row). ` +
          `The M2.3 loopback FLOOR was 14.8 / 9.33 ms p95; this number carries discovery and path setup` +
          `${over.length ? `. FINDING: ${over.map((l) => `${l.tag} p95 ${ms(l.coldFirstByte.p95)} ms`).join("; ")} outside the bracket` : ""}`,
        pass: over.length === 0,
        bracketOnly: over.length > 0,
      };
    },
    "G5.warm_stream_open_real_pair": () => {
      const legs = g5direct();
      const over = legs.filter((l) => l.warmDialUs.p95 > o.g5WarmTargetUs);
      return {
        actual:
          `${legs.map((l) => `${l.tag.replace("M2.4-g5-direct-", "")} dial_us ${triUs(l.warmDialUs)} (n=${l.warmDialUs.n}), client spawn → first byte ${tri(l.warmFirstByte)}`).join("; ")}. ` +
          `The cold − warm p50 delta is the dial's own cost on the real path: ` +
          `${legs.map((l) => `${l.tag.replace("M2.4-g5-direct-", "")} ${ms(l.coldFirstByte.p50 - l.warmFirstByte.p50)} ms`).join("; ")}` +
          `${over.length ? `. FINDING: ${over.map((l) => `${l.tag} dial_us p95 ${us(l.warmDialUs.p95)} µs`).join("; ")} outside the bracket` : ""}`,
        pass: over.length === 0,
        bracketOnly: over.length > 0,
      };
    },
    "G5.idle_close_edge": () => {
      const legs = g5direct();
      assert(legs.length > 0, "G5 idle: no configured direct hosts");
      const missing = legs.filter((l) => l.gaps.length === 0).map((l) => l.tag.replace("M2.4-g5-direct-", ""));
      assert.equal(missing.length, 0, `G5 idle: missing gap series for configured host(s): ${missing.join(", ")}`);
      const series = legs
        .map((l) => `${l.tag.replace("M2.4-g5-direct-", "")} ${l.gaps.map((g) => `${g.gap_s}s→${g.dial_kind}`).join(", ")}`)
        .join("; ");
      const cold = legs.flatMap((l) => l.gaps
        .filter((g) => g.dial_kind === "cold")
        .map((g) => `${l.tag.replace("M2.4-g5-direct-", "")} ${g.gap_s}s`));
      const conclusion = cold.length === 0
        ? "every post-gap dial is WARM, which is the documented consequence of iroh heartbeating each cached QUIC connection while the supervisor never idle-closes the ssh conn — `cold` on this fleet follows a dialer proxd RESTART and nothing else"
        : `${cold.length} post-gap dial(s) were COLD (${cold.join(", ")}); an idle gap therefore coincided with a cached-connection drop on this fleet, but the series does not locate the exact close edge`;
      return {
        actual:
          `the gap series ${series}: ${conclusion}. Recorded; the 2.3 note "the cache's idle-close edge is unmeasured" is discharged`,
        pass: true,
      };
    },
    "G5.cold_dial_relay_real_pair": () => {
      const relays = g5relay();
      assert(relays.length > 0, "G5 relay: no configured relay hosts");
      same(relays.map((l) => l.g5.boots), "G5 relay boots across configured hosts");
      same(relays.map((l) => l.g5.warm_per_boot), "G5 relay warm dials per boot across configured hosts");
      same(relays.map((l) => l.g5.client_warm_per_boot), "G5 relay client dials per boot across configured hosts");
      // The signed-off row historically renders the first configured host;
      // both directions are published in the narrative and validated here.
      const relay = relays[0];
      return {
        actual:
          `under the mechanism-B block, ${relay.g5.boots} boots: cold spawn → first byte ${tri(relay.coldFirstByte)}, door dial_us ${triUs(relay.coldDialUs)}; ` +
          `warm ${tri(relay.warmFirstByte)} / dial_us ${triUs(relay.warmDialUs)}. Every row's path_kind is \`relay\` and every first-after-restart row \`cold\`. ` +
          `Recorded as the relay bound — the [target ${o.g5ColdTargetMs}] ms p95 bracket is ratified QUALIFIED to the direct path`,
        pass: true,
      };
    },
    "G6.direct_rtt_real_pair": () => {
      const d = g6("M2.4-g6-direct", "direct");
      return {
        actual:
          `rtt-probe over \`ssh <alias> cat\` through the real ProxyCommand, ${d.g6.keystrokes} keystrokes at ${d.g6.interval_ms} ms, ` +
          `after a zero-input control session with the same command: RTT median ${ms(d.g6.rtt.median_ms)} / p95 ${ms(d.g6.rtt.p95_ms)} / max ${ms(d.g6.rtt.max_ms)} ms ` +
          `recomputed from transcripts/M2.4-g6-direct-g6-rtt-samples.jsonl (${d.g6.rtt.n} rows), ${d.g6.echoed}/${d.g6.keystrokes} echoed, ${d.g6.echoes_lost} lost. ` +
          `Bytes at the door: control ${int(d.g6.zero_input_control_bytes_up)} up / ${int(d.g6.zero_input_control_bytes_down)} down B (fixed KEX + session setup), ` +
          `MARGINAL ${d.g6.marginal_bytes_per_keystroke_up.toFixed(1)} / ${d.g6.marginal_bytes_per_keystroke_down.toFixed(1)} B per keystroke; ` +
          `the served rows on the TARGET record path_kind ${JSON.stringify(d.g6.served_path_kinds)} and pair the dialer's tallies exactly. ` +
          `The M2.3 local twin read ≈ 87 / 88 B marginal (thor / odin)`,
        pass: d.pathsOk,
      };
    },
    "G6.relay_rtt_real_pair": () => {
      const d = g6("M2.4-g6-direct", "direct");
      const r = g6Twins();
      const overhead = r.g6.rtt.median_ms - d.g6.rtt.median_ms;
      return {
        actual:
          `same pair, same command, the direct path blocked so every byte rides fsn1 (relay: managed — never a URL): ` +
          `RTT median ${ms(r.g6.rtt.median_ms)} / p95 ${ms(r.g6.rtt.p95_ms)} / max ${ms(r.g6.rtt.max_ms)} ms over ${r.g6.keystrokes} keystrokes, ` +
          `${r.g6.echoed} echoed / ${r.g6.echoes_lost} lost; the relay's interactive OVERHEAD against the direct twin is ${ms(overhead)} ms at the median. ` +
          `Bytes: control ${int(r.g6.zero_input_control_bytes_up)} up / ${int(r.g6.zero_input_control_bytes_down)} down B, ` +
          `marginal ${r.g6.marginal_bytes_per_keystroke_up.toFixed(1)} / ${r.g6.marginal_bytes_per_keystroke_down.toFixed(1)} B per keystroke; ` +
          `the target's served rows record ${JSON.stringify(r.g6.served_path_kinds)} — the migration proof`,
        pass: r.pathsOk,
      };
    },
    "G6.relay_cost_model_monthly": () => {
      const r = g6("M2.4-g6-relay", "relay");
      const p = o.usageProfile;
      assert(
        p != null && Number.isFinite(p.sessions) && Number.isFinite(p.keystrokes),
        "G6.relay_cost_model_monthly needs --usage-profile sessions=N,keystrokes=N (the figure is an extrapolation and must declare its profile)",
      );
      const monthlyBytes = p.sessions * r.fixed + p.keystrokes * r.marginal;
      const allowanceBytes = o.allowanceTb * 1e12;
      const ratio = monthlyBytes / allowanceBytes;
      return {
        actual:
          `from the relay leg: fixed ${int(r.fixed)} B per session (up+down) + ${r.marginal.toFixed(1)} B per keystroke (up+down). ` +
          `Under the DECLARED profile ${int(p.sessions)} sessions/month × ${int(p.keystrokes)} keystrokes/month: ` +
          `${int(monthlyBytes)} B ≈ ${(monthlyBytes / 1e6).toFixed(1)} MB per seat per month, ` +
          `${(ratio * 100).toPrecision(3)} % of the ${o.allowanceTb} TB fsn1 allowance (≈ €4/mo, ADR 0028). ` +
          `An EXTRAPOLATION, stated as one: no metering exists, the profile is declared rather than measured, and SSH keystroke traffic is the only stream modelled — recorded, never gated`,
        pass: true,
      };
    },
  };

  // Which unmet rows are unmet on a PROPOSED bracket alone (the PRD's
  // "[target N]" numbers, ratified or retained at the close) — the record's
  // third verdict value lives on this distinction, so it is structural here
  // and round-tripped through the derivation block, never inferred from prose.
  const bracketOnlyById = new Map();
  const criteria = CRITERIA_IDS.map((id) => {
    const expected = EXPECTED[id];
    assert(typeof expected === "string" && expected !== "", `${id}: expected prose`);
    if (Object.hasOwn(deferred, id)) {
      // The honest escape: this criterion does not invoke its reader. An
      // evaluated criterion may still consume an explicitly shared file.
      const reason = deferred[id];
      return { id, expected, actual: `not evaluated in gortyn/2.4: ${reason}`, pass: null, status: `deferred (${reason})`, gate: o.deferGate };
    }
    const build = builders[id];
    assert(build != null, `no builder for criterion ${id}`);
    const { actual, pass, bracketOnly = false } = build();
    assert(typeof actual === "string" && actual !== "", `${id}: actual prose`);
    assert(typeof pass === "boolean", `${id}: pass must be a boolean on an evaluated row`);
    assert(typeof bracketOnly === "boolean", `${id}: bracketOnly must be a boolean`);
    assert(!(bracketOnly && pass), `${id}: a row cannot be unmet on its bracket and pass`);
    bracketOnlyById.set(id, bracketOnly);
    return { id, expected, actual, pass, status: "evaluated" };
  });

  const deferredCount = criteria.filter((c) => c.pass == null).length;
  const failed = criteria.filter((c) => c.pass === false).map((c) => c.id);
  const bracketUnmet = failed.filter((id) => bracketOnlyById.get(id) === true);
  const hardFailed = failed.filter((id) => bracketOnlyById.get(id) !== true);
  // PASS: every evaluated row met. FINDINGS: every unmet row is a proposed
  // bracket, carried as a finding in its row (the number is still the
  // number; the bracket is ratified or retained by hand at the close). FAIL:
  // a hard gate is unmet — a client leg, the loopback scan, a ceremony, a
  // non-survival, a restore that failed, a migration the block did not force.
  const verdict = hardFailed.length ? "FAIL" : bracketUnmet.length ? "FINDINGS" : "PASS";
  const head = Object.values(sidecars)[0].tools.head;
  const started = [...Object.values(sidecars)].map((s) => s.started).sort()[0];
  const seatNames = Object.keys(seats).sort();

  const record = {
    hypothesis: "M2.4",
    run_id: `${started.slice(0, 10).replaceAll("-", "")}-real-fleet`,
    host: `${seatNames.map((n) => `${n} (${seats[n].os}, ${listOf(seats[n].kernel)}, ${listOf(seats[n].ssh)})`).join("; ")} — the live gortyn fleet, epoch 21 / grant seq 3 at the close`,
    pin: `tools/gortyn-m24 + tools/gortyn-m23 at ${head}${o.allowDirty ? "" : " (clean trees on every fleet session)"}; per-seat proxd ${seatNames.map((n) => `${n}=${listOf(seats[n].proxd)}`).join(", ")}; node ${seatNames.map((n) => `${n}=${listOf(seats[n].node)}`).join(", ")}; sidecars ${o.sidecars.join(", ")}; transcripts/M2.4-*`,
    derivation: {
      module: "tools/gortyn-m24/m24-evidence.mjs (deriveRecord)",
      assembler: "tools/gortyn-m24/assemble-m24-record.mjs",
      validator: "tools/gortyn-m24/validate-m24-evidence.mjs",
      g3_target_s: o.g3TargetS,
      g4_target_ms: o.g4TargetMs,
      g5_cold_target_ms: o.g5ColdTargetMs,
      g5_warm_target_us: o.g5WarmTargetUs,
      allowance_tb: o.allowanceTb,
      usage_profile: o.usageProfile ?? null,
      cert_not_after: o.certNotAfter,
      e20_seats: o.e20Seats,
      e21_seats: o.e21Seats,
      g5_hosts: o.g5Hosts,
      deferred,
      defer_gate: o.deferGate,
      bracket_unmet: bracketUnmet,
    },
    criteria,
    verdict,
    notes: [
      "Box ↔ seat, stated once: thor = the seat `mac-dev`, odin = `odin-dev`; frigg and fulla name both. The scanner's BEFORE/AFTER tables key on the BOX name (its LAN identity), the audit rows and grant records on the seat's device uuid.",
      "Enforcement posture is `off` on every seat throughout — ssh admission enforces at `off` by construction (the poller installs in every posture and the sweep is grant-gated); `audit` would make every gate meaningless because retention never tears down. Arming is post-close, per the arming runbook.",
      "Clocks: every latency here is a difference between two stamps from ONE seat's hash chain (G4's install → teardown and delivery → teardown are both mac-dev's; the ceremony wall clocks are the compose host's t0 → its own row). The one cross-seat observation — the held client's exit on odin — is RECORDED with its seat named and never differenced against a mac-dev stamp. Audit timestamps are RFC 3339 with the Z suffix; the derivation reads them at millisecond resolution.",
      "Assert vs. pass: a shape that does not recompute from its raw rows, a run whose homelab tunnel was up, or a held client that exited cleanly REFUSES the derivation — there is no evidence to record. A gate's own predicate over the measured number is `pass`, and a red is a FINDING carried in the row (g3-flip.md: a red number is still the number). `survived` and `echoes_lost` ride the pass predicate for that reason: a flip command that failed leaves a small inter-echo gap, which a gap-only predicate would read as a pass.",
      "p50 / p95 / max are nearest-rank over each series, recomputed here from the retained raw rows; at N = 30 p95 is the 2nd-largest sample, at N = 5 it is the max. Nothing is asserted about a latency — the brackets are ratified or moved by hand at the close, from these numbers (the house rule).",
      "The tunnel-down rule (byzantion/1 M1.4): the Mac's proxd never runs with the homelab WireGuard tunnel up inside a measured window — a LAN route masks the CGNAT leg entirely. Every G3 context records `tunnel_down_verified`, and the derivation refuses a run without it.",
      "G3's flip mark is the flip COMMAND's exit, so every flip command blocks until its own effect is observable (`until ! ifconfig … status: active`, `pfctl -a com.apple/g3 -sr | grep -q`); a mark stamped early reads `first_echo_after_flip_ms` LOW, in the gate's favour. After any run the restoration signal is the summary's `actions[]` entry with `code: 0`, never the printed summary line.",
      `Assembled by tools/gortyn-m24/assemble-m24-record.mjs from the transcripts through the ONE derivation in m24-evidence.mjs; tools/gortyn-m24/validate-m24-evidence.mjs RE-DERIVES from the same committed files and compares this record field by field. Verdict computed mechanically over the partition (${deferredCount} deferred row(s)): PASS = every evaluated row met; FINDINGS = every unmet row is a PROPOSED bracket (a "[target N]" the close ratifies or retains), carried as a finding in its row${bracketUnmet.length ? ` — here ${bracketUnmet.join(", ")}` : ""}; FAIL = a hard gate unmet${hardFailed.length ? ` — here ${hardFailed.join(", ")}` : ""}. The all-rows predicate jq -e '([.criteria[] | select(.status == "evaluated") | .pass] | all) and ([.criteria[] | select(.pass == null) | .status | startswith("deferred")] | all) and ([.criteria[] | select(.pass == null)] | length == ${deferredCount})' M2.4.jsonl ${failed.length ? `FAILS on ${failed.join(", ")} — a finding is not a pass, and the rows say so` : "PASSES at assembly"}; the verdict's classification is derivation.bracket_unmet, round-tripped by the validator. A hand edit to any row must leave the verdict unchanged and re-run the validator (the 171a3c8 single-criterion-edit discipline).`,
    ],
  };
  // The narrative's raw G4 figures (0.527 / 3,419.574 / 3,420.101 ms) are
  // the derivation's, so the digest prints them: the record keeps its
  // millisecond rendering and the raw stamps stay reproducible by tool.
  const g4Row = criteria.find((c) => c.id === "G4.revocation_teardown_real_fleet");
  const extra = [];
  if (g4Row?.status === "evaluated") {
    const g = g4();
    extra.push([
      "G4 raw append spacing",
      `install append → served-close append ${g.rawAppendSpacingMs.toFixed(3)} ms (${g.installToCloseAppendMs.toFixed(2)} ms at the row's ms resolution); ` +
        `t_drop → install append ${g.deliveryToInstallAppendExactMs.toFixed(3)} ms; t_drop → served-close append ${g.deliveryToCloseAppendExactMs.toFixed(3)} ms ` +
        "— audit-append stamps on one chain, never a teardown timer",
    ]);
  }
  return { record, digest: digestOf(record, sidecars, seats, extra), files: [...ctx.files].sort(), sidecars };
}


function digestOf(record, sidecars, seats, extra = []) {
  const lines = [];
  const L = (k, v) => lines.push(`${k.padEnd(48)} ${v}`);
  L("record", `${record.hypothesis} ${record.run_id} verdict ${record.verdict}`);
  for (const [name, s] of Object.entries(sidecars)) {
    L(`sidecar ${name}`, `${s.leg} ${s.started} → ${s.ended}, tools ${s.tools.head.slice(0, 7)} clean=${s.tools.tree_clean}, ${s.evidence_files.length} file(s)`);
  }
  for (const [name, seat] of Object.entries(seats)) {
    L(`seat ${name}`, `${seat.os}; ${listOf(seat.kernel)}; ${listOf(seat.ssh)}; proxd ${listOf(seat.proxd)}; node ${listOf(seat.node)}`);
  }
  for (const c of record.criteria) {
    L(c.id, `${c.status} pass=${c.pass}`);
  }
  for (const [k, v] of extra) L(k, v);
  return lines.join("\n") + "\n";
}

// ---- the synthetic fixture: one minimal valid file per criterion ----
// Small hand-made files in the shapes the collectors write (their own field
// names), so both scripts' self-tests exercise the REAL derivation rather
// than a mock of it. Every statistic is computed here with the same
// `stats()` the derivation recomputes with, so agreement is structural and
// a mutation of any stored number is caught.

const ISO = (ms) => new Date(ms).toISOString();
const T0 = Date.parse("2026-09-05T10:00:00.000Z");
const UUID = (n) => `0000000${n}-0000-4000-8000-00000000000${n}`;

function auditRow(sequence, kind, payload, atMs) {
  const dialed = kind === "ssh.stream_closed" && payload.direction === "dialed";
  return {
    actor_sandbox: null,
    actor_session: dialed ? UUID(9) : null,
    actor_task: null,
    actor_user: dialed ? UUID(8) : null,
    event_kind: kind,
    id: `00000000-0000-7000-8000-${String(sequence).padStart(12, "0")}`,
    payload,
    sequence,
    timestamp: ISO(atMs),
  };
}

function g1Audit(peer, path, sequenceBase, rowCount = 8) {
  const rows = Array.from({ length: rowCount }, (_, i) => auditRow(sequenceBase + i, "ssh.stream_closed", {
    peer_device_uuid: peer,
    direction: "dialed",
    target_service: "ssh",
    bytes_up: 100 + i,
    bytes_down: 200 + i,
    duration_ms: 10 + i,
    path_kind: path,
    clean: false,
    dial_kind: i === 0 ? "cold" : "warm",
  }, T0 + 1000 + i * 1000));
  return {
    dialed_rows: rows.length,
    path_kinds: { [path]: rows.length },
    dial_kinds: rows.map((r) => r.payload.dial_kind),
    bytes_up_total: rows.reduce((sum, r) => sum + r.payload.bytes_up, 0),
    bytes_down_total: rows.reduce((sum, r) => sum + r.payload.bytes_down, 0),
    rows,
  };
}

function g1Document(tag, alias, { rsync = true, failLeg = null, auditPeer = null, auditPath = "direct", auditSequence = 500 } = {}) {
  const legs = ["ssh-true", "ssh-cat-roundtrip", "scp-up-down", "sftp-put-get", "rsync-up-down", "cleanup"].map((leg) => {
    if (leg === "rsync-up-down" && !rsync) return { leg, status: "skipped", exit_code: null, detail: "rsync not installed on this client" };
    const timed = leg === "cleanup" ? {} : { ms: 12 };
    if (leg === failLeg) return { leg, ...timed, status: "fail", exit_code: 0, detail: "sha mismatch after the round trip" };
    const bytes = G1_TRANSFER_LEGS.has(leg) ? { bytes: 1_048_576 } : {};
    return { leg, ...timed, status: "pass", exit_code: 0, ...bytes, detail: "" };
  });
  return {
    leg: "g1-client-matrix",
    tag,
    alias,
    ssh_config: "the operator's own ~/.ssh/config",
    size_bytes: 1_048_576,
    payload_sha256: "0".repeat(64),
    clients: { ssh: "OpenSSH_10.3p1, LibreSSL 3.3.6", rsync: rsync ? "rsync  version 3.4.2" : null },
    started: ISO(T0),
    ended: ISO(T0 + 60_000),
    legs,
    all_passed: legs.every((l) => l.status === "pass"),
    skipped: legs.filter((l) => l.status === "skipped").map((l) => l.leg),
    audit: auditPeer == null ? null : g1Audit(auditPeer, auditPath, auditSequence, rsync ? 8 : 6),
    notes: ["synthetic fixture"],
  };
}

function rttSeries(n, baseMs, intervalMs, stallAt, stallMs, startedAt = T0, initialMono = 10) {
  const rows = [];
  let mono = initialMono;
  for (let i = 0; i < n; i++) {
    if (i === stallAt) mono += stallMs;
    else if (i > 0) mono += intervalMs;
    rows.push({ i, unix_ms: startedAt + Math.round(mono), mono_ms: Math.round(mono * 1000) / 1000, rtt_ms: baseMs + (i % 3) * 0.25 });
  }
  return rows;
}

function rttSummary(rows, { relay, mechanism, restoreAfterEnd = false }) {
  const echoed = rows.filter((r) => r.rtt_ms != null);
  const s = stats(echoed.map((r) => r.rtt_ms));
  let gap = -Infinity;
  let gapIndex = null;
  for (let i = 1; i < echoed.length; i++) {
    const candidate = echoed[i].mono_ms - echoed[i - 1].mono_ms;
    if (candidate > gap) {
      gap = candidate;
      gapIndex = i;
    }
  }
  const flipEffect = echoed[gapIndex - 1].mono_ms;
  const flipStart = flipEffect - 10;
  const end = 180_000;
  const restoreStart = restoreAfterEnd ? end + 1 : 120_000;
  const restoreEffect = restoreStart + 1;
  const flipCommand = mechanism === "A" ? "synthetic interface flip" : "synthetic direct-to-relay block";
  const restoreCommand = mechanism === "A" ? "synthetic interface restore" : "synthetic block restore";
  const phase = (mark, monoMs, note) => {
    const atMs = T0 + monoMs;
    return { mark, unix: atMs / 1000, iso: ISO(atMs), mono_ms: monoMs, note };
  };
  const flipMarks = [
    phase("flip-start", flipStart, flipCommand),
    phase("flip", flipEffect, flipCommand),
    phase("flip-done", flipEffect, "exit 0"),
  ];
  const restoreMarks = [
    phase("restore-start", restoreStart, restoreCommand),
    phase("restore", restoreEffect, restoreCommand),
    phase("restore-done", restoreEffect, "exit 0"),
  ];
  const startMark = phase("start", 0, "ssh odin-dev cat");
  const endMark = phase("end", end, `keystrokes ${rows.length} echoed ${echoed.length}`);
  const marks = restoreAfterEnd
    ? [startMark, ...flipMarks, endMark, ...restoreMarks]
    : [startMark, ...flipMarks, ...restoreMarks, endMark];
  return {
    summary: {
      probe: "rtt",
      cmd: "ssh odin-dev cat",
      interval_ms: 100,
      keystrokes: rows.length,
      echoed: echoed.length,
      echoes_lost: rows.length - echoed.length,
      rtt_ms: { p50: s.p50, p95: s.p95, max: s.max, n: s.n },
      max_inter_echo_gap_ms: Math.round(gap * 1000) / 1000,
      max_sample_rtt_ms: s.max,
      first_echo_after_flip_ms: Math.round((echoed[gapIndex].mono_ms - flipEffect) * 1000) / 1000,
      survived: true,
      interrupted_signal: null,
      rows_recorded: rows.length,
      rows_truncated: 0,
      marks,
      actions: [
        { mark: "flip", code: 0, signal: null, started_mono_ms: flipStart, effect_mono_ms: flipEffect },
        { mark: "restore", code: 0, signal: null, started_mono_ms: restoreStart, effect_mono_ms: restoreEffect },
      ],
      relay,
      host: "thor",
      platform: "darwin",
      runtime: "node v26.7.0",
      started_iso: ISO(T0),
      ended_iso: ISO(T0 + 180_000),
      exit: { code: 0, signal: null },
    },
    marks,
  };
}

function g5Document(tag, expectPath, { boots = 2, warm = 3, clientWarm = 2 } = {}) {
  const samples = [];
  let seq = 500;
  for (let boot = 1; boot <= boots; boot++) {
    for (let i = 0; i <= warm; i++) {
      const coldDial = i === 0;
      samples.push({
        boot, i: i + 1, kind: "dial",
        expected_dial_kind: coldDial ? "cold" : "warm",
        spawn_to_first_byte_ms: coldDial ? 120 + boot : 18 + i,
        banner: true, timed_out: false, exit_code: null, exit_signal: "SIGTERM", stderr: "",
        row_seq: ++seq, row_timestamp: ISO(T0 + seq),
        dial_kind: coldDial ? "cold" : "warm", path_kind: expectPath,
        bytes_up: 0, bytes_down: 14, duration_ms: 5, clean: false,
        dial_us: coldDial ? 90_000 + boot : 3_000 + i * 10,
        log_line: `ssh_stream_closed_dialed seq=${seq}`,
      });
    }
    for (let i = 0; i < clientWarm; i++) {
      samples.push({
        boot, i: i + 1, kind: "ssh", expected_dial_kind: "warm",
        spawn_to_exit_ms: 45 + i, exit_code: 0, stderr: "",
        row_seq: ++seq, row_timestamp: ISO(T0 + seq),
        dial_kind: "warm", path_kind: expectPath,
        bytes_up: 1200, bytes_down: 1500, duration_ms: 40, clean: false,
        dial_us: 3_500 + i, log_line: `ssh_stream_closed_dialed seq=${seq}`,
      });
    }
  }
  samples.push({
    boot: boots, i: null, kind: "gap", gap_s: 5, expected_dial_kind: null,
    spawn_to_first_byte_ms: 19, banner: true, timed_out: false, exit_code: null, exit_signal: "SIGTERM", stderr: "",
    row_seq: ++seq, row_timestamp: ISO(T0 + seq), dial_kind: "warm", path_kind: expectPath,
    bytes_up: 0, bytes_down: 14, duration_ms: 5, clean: false, dial_us: 3_100,
    log_line: `ssh_stream_closed_dialed seq=${seq}`,
  });
  for (const sample of samples) {
    sample.log_line =
      `${sample.row_timestamp}  INFO grants: ssh_stream_closed_dialed ` +
      `peer_device_uuid=${UUID(2)} target_service=ssh bytes_up=${sample.bytes_up} bytes_down=${sample.bytes_down} ` +
      `duration_ms=${sample.duration_ms} path_kind=${sample.path_kind} dial_kind="${sample.dial_kind}" ` +
      `dial_us=${sample.dial_us} clean=${sample.clean}`;
  }
  const pick = (f, p) => stats(samples.filter(f).map(p));
  const isDial = (k) => (s) => s.kind === "dial" && s.expected_dial_kind === k;
  const isSsh = (s) => s.kind === "ssh";
  return {
    document: {
      leg: "g5-real-pair", tag, peer_device_uuid: UUID(2), alias: "peer-alias", expect_path: expectPath,
      started: ISO(T0), ended: ISO(T0 + 600_000), boots, warm_per_boot: warm, client_warm_per_boot: clientWarm,
      settle_ms: Array.from({ length: boots }, (_, i) => 1200 + i * 100),
      cold: {
        spawn_to_first_byte_ms: pick(isDial("cold"), (s) => s.spawn_to_first_byte_ms),
        dial_us: pick(isDial("cold"), (s) => s.dial_us),
      },
      warm: {
        spawn_to_first_byte_ms: pick(isDial("warm"), (s) => s.spawn_to_first_byte_ms),
        dial_us: pick(isDial("warm"), (s) => s.dial_us),
      },
      client_warm: {
        spawn_to_exit_ms: pick(isSsh, (s) => s.spawn_to_exit_ms),
        dial_us: pick(isSsh, (s) => s.dial_us),
      },
      gaps: samples.filter((s) => s.kind === "gap").map((g) => ({
        gap_s: g.gap_s, dial_kind: g.dial_kind, dial_us: g.dial_us, spawn_to_first_byte_ms: g.spawn_to_first_byte_ms,
      })),
      samples,
      notes: ["synthetic fixture"],
    },
    rows: samples.map((s) => auditRow(s.row_seq, "ssh.stream_closed", {
      peer_device_uuid: UUID(2), direction: "dialed", target_service: "ssh",
      bytes_up: s.bytes_up, bytes_down: s.bytes_down, duration_ms: s.duration_ms,
      path_kind: s.path_kind, clean: s.clean, dial_kind: s.dial_kind,
    }, T0 + s.row_seq)),
    logLines: samples.map((s) => s.log_line),
  };
}

function g6Document(tag, expectPath, { keystrokes = 12, baseRtt = 2, fractional = false, startedAt = T0 } = {}) {
  const samples = rttSeries(keystrokes, baseRtt, 100, -1, 0, startedAt, Math.max(10, baseRtt + 5));
  const s = stats(samples.map((r) => r.rtt_ms));
  const controlUp = 3770, controlDown = 3866;
  // `fractional` makes the quotient non-terminating at three decimals, the
  // real relay leg's shape (the collector records `r3` of it).
  const sampledUp = controlUp + keystrokes * 44 + (fractional ? 1 : 0);
  const sampledDown = controlDown + keystrokes * 43 + (fractional ? 2 : 0);
  const r3 = (x) => Math.round(x * 1000) / 1000;
  const marginalUp = r3((sampledUp - controlUp) / keystrokes);
  const marginalDown = r3((sampledDown - controlDown) / keystrokes);
  const endMono = samples.at(-1).mono_ms + 5;
  const endAt = startedAt + endMono;
  const sampleDuration = Math.round(endMono + 10);
  let maxGap = 0;
  for (let i = 1; i < samples.length; i++) maxGap = Math.max(maxGap, samples[i].mono_ms - samples[i - 1].mono_ms);
  const controlDialKind = expectPath === "relay" ? "warm" : "cold";
  const rows = [
    auditRow(900, "ssh.stream_closed", { peer_device_uuid: UUID(2), direction: "dialed", target_service: "ssh", bytes_up: controlUp, bytes_down: controlDown, duration_ms: 5, path_kind: expectPath, clean: true, dial_kind: controlDialKind }, startedAt + 5),
    auditRow(901, "ssh.stream_closed", { peer_device_uuid: UUID(2), direction: "dialed", target_service: "ssh", bytes_up: sampledUp, bytes_down: sampledDown, duration_ms: sampleDuration, path_kind: expectPath, clean: true, dial_kind: "warm" }, endAt + 10),
    auditRow(902, "ssh.stream_closed", { peer_device_uuid: UUID(1), direction: "served", target_service: "ssh", bytes_up: controlUp, bytes_down: controlDown, duration_ms: 6, path_kind: expectPath, clean: true, dial_kind: "" }, startedAt + 6),
    auditRow(903, "ssh.stream_closed", { peer_device_uuid: UUID(1), direction: "served", target_service: "ssh", bytes_up: sampledUp, bytes_down: sampledDown, duration_ms: sampleDuration, path_kind: expectPath, clean: true, dial_kind: "" }, endAt + 11),
  ];
  rows[1].actor_session = UUID(7);
  return {
    document: {
      leg: `g6-real-pair-${expectPath}`, tag,
      gate: "G6, the real pair: RTT + the fixed/marginal byte model, both ends' rows",
      alias: "peer-alias", peer_device_uuid: UUID(2), own_device_uuid: UUID(1),
      target_audit_transport: "ssh",
      expect_path: expectPath, path_kind: expectPath, served_path_kinds: [expectPath, expectPath],
      relay: expectPath === "relay" ? "managed" : "none",
      started: ISO(startedAt), ended: ISO(endAt + 1000), restart_settle_ms: expectPath === "relay" ? null : 1200,
      interval_ms: 100, keystrokes, echoed: keystrokes, echoes_lost: 0,
      rtt: { median_ms: s.p50, p95_ms: s.p95, max_ms: s.max, n: s.n },
      max_inter_echo_gap_ms: maxGap,
      control_dial_kind: controlDialKind, dial_kind: "warm", control_clean: true, clean: true, served_clean: [true, true],
      zero_input_control_bytes_up: controlUp, zero_input_control_bytes_down: controlDown,
      sampled_session_bytes_up: sampledUp, sampled_session_bytes_down: sampledDown,
      marginal_bytes_per_keystroke_up: marginalUp, marginal_bytes_per_keystroke_down: marginalDown,
      stream_duration_ms: sampleDuration, control_row_seq: 900, sampled_row_seq: 901, served_row_seqs: [902, 903],
      probe_runtime: "node v26.7.0",
      raw_samples_file: `${tag}-g6-rtt-samples.jsonl`,
      raw_phases_file: `${tag}-g6-rtt-phases.jsonl`,
      raw_rows_file: `${tag}-g6-rows.jsonl`,
      cost_model: { formula: "synthetic fixture" },
      notes: ["synthetic fixture", "target rows prove the path", "paired byte tallies agree", "no RTT bracket is asserted"],
    },
    samples,
    phases: [
      { mark: "start", unix: startedAt / 1000, iso: ISO(startedAt), mono_ms: 0, note: "ssh -o BatchMode=yes peer-alias cat" },
      { mark: "end", unix: endAt / 1000, iso: ISO(endAt), mono_ms: endMono, note: `keystrokes ${keystrokes} echoed ${keystrokes}` },
    ],
    rows,
  };
}

/**
 * Write a complete, minimally valid M2.4 evidence directory. Returns the
 * options the derivation must be run with (the declared usage profile) and
 * the file names written.
 */
export function writeSyntheticFixture(dir, writeFile) {
  const names = [];
  const w = (name, text) => {
    writeFile(join(dir, name), text);
    names.push(name);
  };
  const json = (name, value) => w(name, `${JSON.stringify(value, null, 2)}\n`);
  const jsonl = (name, rows) => w(name, rows.map((r) => JSON.stringify(r)).join("\n") + "\n");
  const seats = DEFAULTS.e20Seats;

  // --- E20 / E21 ---
  const fixtureMembers = (notAfter, count = CEREMONY_MEMBERS.length) => CEREMONY_MEMBERS.slice(0, count).map((member) => ({
    capability_pubkey: member.capability_pubkey,
    device_uuid: member.device_uuid,
    endpoint_id: member.endpoint_id,
    key_binding_words: member.key_binding_words,
    not_after: notAfter,
    user_id: "operator",
  }));
  const tag98 = (epoch, members, localUuid = CEREMONY_SEAT_UUIDS["mac-dev"]) => {
    const local = members.find((member) => member.device_uuid === localUuid);
    assert(local != null, `synthetic tag98 local member ${localUuid}`);
    const coordinator = members.find((member) => member.device_uuid === CEREMONY_COORDINATOR_UUID);
    assert(coordinator != null, "synthetic tag98 coordinator member");
    return {
      coordinator: {
        connections: [{ connected: true, endpoint_id: coordinator.endpoint_id, origin: "static" }],
        served_epoch: epoch,
        serving: false,
      },
      device_uuid: localUuid,
      enabled: true,
      endpoint_id: local.endpoint_id,
      installed_epoch: epoch,
      key_binding: {
        installed_words: local.key_binding_words,
        live_words: local.key_binding_words,
        rotation_pending: false,
      },
      members,
      peers: members.filter((member) => member.device_uuid !== localUuid).map((member) => ({
        advertises_inference: false,
        device_uuid: member.device_uuid,
        endpoint_id: member.endpoint_id,
        gone_reason: null,
        last_transition_at: null,
        path_kind: null,
        presence: "gone",
        relay_url: null,
        rtt_ms: null,
      })),
      relays: {
        authorized: [{ name: "fixture", region: "fixture", roles: 1, url: "https://relay.example.invalid" }],
        bootstrap: [],
        bootstrap_active: false,
        effective: [{
          gate_reason: null,
          gated: false,
          name: "fixture",
          tier: 1,
          tier_expiry: "2026-10-10T00:00:00Z",
          url: "https://relay.example.invalid",
        }],
        selection: null,
        staged_rebind: false,
      },
    };
  };
  const fixedAuditRow = (expected, eventKind, payload) => ({
    actor_sandbox: null,
    actor_session: null,
    actor_task: null,
    actor_user: null,
    event_kind: eventKind,
    id: expected.id,
    payload,
    sequence: expected.sequence,
    timestamp: expected.timestamp,
  });
  const dumpMembers = CEREMONY_MEMBERS.map(({ capability_pubkey, device_uuid, endpoint_id }) => ({
    capability_pubkey,
    device_uuid,
    endpoint_id,
  }));
  const admitted = CEREMONY_MEMBERS
    .map(({ confirmation_words, device_uuid }) => ({ confirmation_words, device_uuid }))
    .sort((a, b) => a.device_uuid.localeCompare(b.device_uuid));
  const writeCeremonyAudit = (spec, verifySet) => {
    for (const seat of seats) {
      const setRows = spec.setRows[seat].map((expected) => {
        const payload = expected.legacySeq1 === true
          ? {
              authority_key_hex: CEREMONY_AUTHORITY_KEY_HEX,
              dropped_duplicate_ids: [],
              dropped_unverifiable: 0,
              issued_at_unix: 1787096972,
              records_verified: 1,
              refresh_interval_secs: 2592000,
              revoked_grant_ids: [],
              scope_device_uuid: "",
              seat_device_uuid: CEREMONY_SEAT_UUIDS.fulla,
              seq: 1,
              source: "file",
            }
          : {
              authority_key_hex: CEREMONY_AUTHORITY_KEY_HEX,
              dropped_duplicate_ids: [...verifySet.dropped_duplicate_ids],
              dropped_unverifiable: verifySet.dropped_unverifiable,
              issued_at_unix: verifySet.issued_at_unix,
              records_verified: verifySet.record_count,
              refresh_interval_secs: verifySet.refresh_interval_secs ?? 0,
              revoked_grant_ids: [...spec.revoked],
              scope_device_uuid: verifySet.scope_device_uuid ?? "",
              seat_device_uuid: CEREMONY_SEAT_UUIDS[seat],
              seq: verifySet.seq,
              source: "file",
            };
        return fixedAuditRow(expected, "grant.set_installed", payload);
      });
      jsonl(`${spec.prefix}-set-installed-${seat}.jsonl`, setRows);
      jsonl(`${spec.prefix}-snapshot-installed-${seat}.jsonl`, [fixedAuditRow(
        spec.snapshotRows[seat],
        "mesh.snapshot_installed",
        {
          authority_key_hex: CEREMONY_AUTHORITY_KEY_HEX,
          epoch: spec.epoch,
          members: CEREMONY_MEMBER_UUIDS.length,
          source: spec.snapshotSources[seat],
        },
      )]);
    }
  };

  const before8 = fixtureMembers(DEFAULTS.certNotAfter, 8);
  const after9 = fixtureMembers(CEREMONY_E20_NOT_AFTER);
  const e20Spec = CEREMONY_SPECS.e20;
  const e20VerifySet = {
    dropped_duplicate_ids: [],
    dropped_unverifiable: 0,
    issued_at_unix: e20Spec.issuedAt,
    record_count: e20Spec.records.length,
    records: e20Spec.records,
    refresh_interval_secs: null,
    scope_device_uuid: null,
    seq: e20Spec.seq,
    verified: true,
  };
  w("M2.4-e20-ceremony.txt", `epoch-20 ceremony (synthetic)\nt0=${e20Spec.t0}\ncomposed, signed, verified\n`);
  json(e20Spec.tagFiles.before, tag98(19, before8));
  json(e20Spec.tagFiles.after, tag98(20, after9));
  json(e20Spec.tagFiles.afterFulla, tag98(20, after9, CEREMONY_SEAT_UUIDS.fulla));
  json(e20Spec.dumpFile, {
    epoch: 20,
    format_version: 3,
    member_count: dumpMembers.length,
    members: dumpMembers,
    revoked_device_uuids: [],
  });
  json(e20Spec.verifySnapshotFile, {
    admitted,
    epoch: 20,
    member_count: admitted.length,
    policy: "production",
    verified: true,
  });
  json(e20Spec.verifySetFile, e20VerifySet);
  writeCeremonyAudit(e20Spec, e20VerifySet);

  const e21Spec = CEREMONY_SPECS.e21;
  const e21Members = fixtureMembers(CEREMONY_E21_NOT_AFTER);
  const e21VerifySet = {
    dropped_duplicate_ids: [],
    dropped_unverifiable: 0,
    issued_at_unix: e21Spec.issuedAt,
    record_count: e21Spec.records.length,
    records: e21Spec.records,
    refresh_interval_secs: null,
    scope_device_uuid: null,
    seq: e21Spec.seq,
    verified: true,
  };
  w("M2.4-e21-ceremony.txt", `epoch-21 ceremony (synthetic)\nt0=${e21Spec.t0}\n`);
  json(e21Spec.tagFiles.before, tag98(20, after9));
  json(e21Spec.tagFiles.after, tag98(21, e21Members));
  json(e21Spec.dumpFile, {
    epoch: 21,
    format_version: 3,
    member_count: dumpMembers.length,
    members: dumpMembers,
    revoked_device_uuids: [],
  });
  json(e21Spec.verifySnapshotFile, {
    admitted,
    epoch: 21,
    member_count: admitted.length,
    policy: "production",
    verified: true,
  });
  json(e21Spec.verifySetFile, e21VerifySet);
  writeCeremonyAudit(e21Spec, e21VerifySet);
  const e21MacInstall = fixedAuditRow(
    e21Spec.setRows["mac-dev"][0],
    "grant.set_installed",
    {
      authority_key_hex: CEREMONY_AUTHORITY_KEY_HEX,
      dropped_duplicate_ids: [],
      dropped_unverifiable: 0,
      issued_at_unix: e21Spec.issuedAt,
      records_verified: e21Spec.records.length,
      refresh_interval_secs: 0,
      revoked_grant_ids: [...e21Spec.revoked],
      scope_device_uuid: "",
      seat_device_uuid: CEREMONY_SEAT_UUIDS["mac-dev"],
      seq: e21Spec.seq,
      source: "file",
    },
  );

  // --- G1 ---
  json("M2.4-g1-lan-g1.json", g1Document("M2.4-g1-lan", "odin-dev", {
    auditPeer: UUID(2), auditSequence: 500,
  }));
  w("M2.4-g1-lan-vscode.txt", `Authenticated to ${UUID(2)}.mesh (via proxy) using "publickey".\n`);
  json("M2.4-g1-cgnat-g1.json", g1Document("M2.4-g1-cgnat", "mac-dev", {
    auditPeer: UUID(1), auditPath: "relay", auditSequence: 600,
  }));
  w("M2.4-g1-cgnat-vscode.txt", `Authenticated to ${UUID(1)}.mesh (via proxy) using "publickey".\n`);
  json("M2.4-g1-frigg-g1.json", g1Document("M2.4-g1-frigg", "frigg-mesh", {
    auditPeer: UUID(3), auditSequence: 700,
  }));
  json("M2.4-g1-frigg-odin-g1.json", g1Document("M2.4-g1-frigg-odin", "frigg-mesh"));

  // --- G2 ---
  const scan = {
    probe: "ssh-exposure", port: 22, mode: "gate",
    seats: [
      { name: "thor", os: "macos", external_v4: "closed", external_v6: "absent", on_node_class: "loopback" },
      { name: "odin", os: "linux", external_v4: "closed", external_v6: "absent", on_node_class: "loopback" },
      { name: "frigg", os: "linux", external_v4: "closed", external_v6: "absent", on_node_class: "loopback" },
      { name: "fulla", os: "macos", external_v4: "closed", external_v6: "absent", on_node_class: "loopback" },
      { name: "mjolnir", os: "windows", external_v4: "open", external_v6: "absent", on_node_class: "n/a-windows" },
      { name: "baldur", os: "windows", external_v4: "open", external_v6: "absent", on_node_class: "n/a-windows" },
    ],
  };
  json("M2.4-g2-scan-gate.json", scan);
  w("M2.4-g2-scan-gate.txt", expectedScanText(scan));

  // --- G3 ---
  for (const [mech, servedPath] of [["a", "direct"], ["b", "mixed"]]) {
    const rows = rttSeries(12, 2, 100, 6, 900);
    const mechanism = mech.toUpperCase();
    const { summary } = rttSummary(rows, { relay: "managed", mechanism, restoreAfterEnd: mech === "b" });
    json(`M2.4-g3-${mech}.json`, summary);
    jsonl(`M2.4-g3-${mech}-samples.jsonl`, rows);
    jsonl(`M2.4-g3-${mech}-phases.jsonl`, summary.marks);
    jsonl(`M2.4-g3-${mech}-rows.jsonl`, [
      auditRow(300, "ssh.stream_closed", { peer_device_uuid: G3_TARGET_UUID, direction: "dialed", target_service: "ssh", bytes_up: 5000, bytes_down: 5000, duration_ms: 180_000, path_kind: "direct", clean: false, dial_kind: "warm" }, T0 + 180_010),
      auditRow(301, "ssh.stream_closed", { peer_device_uuid: G3_DIALER_UUID, direction: "served", target_service: "ssh", bytes_up: 5000, bytes_down: 5000, duration_ms: 180_010, path_kind: servedPath, clean: true, dial_kind: "" }, T0 + 180_020),
    ]);
    const context = {
      carrier: "a carrier",
      d2_negative_control: "M2.4-g3-d2-control.txt: synthetic control passed",
      dialer: "mac-dev (thor)",
      first_echo_after_flip_ms: summary.first_echo_after_flip_ms,
      max_inter_echo_gap_ms: summary.max_inter_echo_gap_ms,
      mechanism,
      rows_file: `M2.4-g3-${mech}-rows.jsonl`,
      rows_note: "synthetic reciprocal audit pair with agreeing byte tallies",
      survived: summary.survived,
      target: "odin-dev (odin)",
      tether: "synthetic tether",
      tunnel_down_verified: true,
      tunnel_note: "synthetic tunnel-down verification",
    };
    if (mech === "a") {
      context.flip = "synthetic interface flip and restore";
    } else {
      context.direct_block_mechanism = "synthetic v4 and v6 direct-path block";
      context.finding = "synthetic bracket finding context";
      context.relay_geography_note = "synthetic relay geography context";
    }
    json(`M2.4-g3-${mech}-context.json`, context);
  }

  // --- G4 ---
  const tInstallMs = Date.parse(e21MacInstall.timestamp);
  const tDrop = tInstallMs - 40;
  json("M2.4-g4-context.json", {
    t_drop: ISO(tDrop), client_exit_code: 255,
    client_stderr: "proxenos-ssh: relay closed: error (6 B up, 6 B down)",
    t_exit: ISO(tDrop + 900),
  });
  jsonl("M2.4-g4-set-installed-mac-dev.jsonl", [e21MacInstall]);
  const g4CloseRows = [
    auditRow(350, "ssh.stream_closed", {
      peer_device_uuid: G4_CLIENT_UUID, direction: "dialed", target_service: "ssh",
      bytes_up: 30, bytes_down: 40, duration_ms: 20, path_kind: "direct", clean: false, dial_kind: "warm",
    }, tDrop - 30_000),
    auditRow(370, "ssh.stream_closed", {
      peer_device_uuid: G4_CLIENT_UUID, direction: "dialed", target_service: "ssh",
      bytes_up: 31, bytes_down: 41, duration_ms: 21, path_kind: "direct", clean: false, dial_kind: "warm",
    }, tDrop - 20_000),
    auditRow(390, "ssh.stream_closed", {
      peer_device_uuid: G4_CLIENT_UUID, direction: "dialed", target_service: "ssh",
      bytes_up: 32, bytes_down: 42, duration_ms: 22, path_kind: "direct", clean: false, dial_kind: "warm",
    }, tDrop - 10_000),
    auditRow(e21MacInstall.sequence + 1, "ssh.stream_closed", {
      peer_device_uuid: G4_CLIENT_UUID, direction: "served", target_service: "ssh",
      bytes_up: 6, bytes_down: 6, duration_ms: 4000, path_kind: "direct", clean: false, dial_kind: "",
    }, tInstallMs + 1),
  ];
  g4CloseRows.slice(0, 3).forEach((row, i) => { row.actor_session = UUID(4 + i); });
  g4CloseRows[3].timestamp = `${ISO(tInstallMs + 1).slice(0, -1)}101Z`;
  jsonl("M2.4-g4-served-mac-dev.jsonl", g4CloseRows);
  const g4Members = after9.map((member) => ({ ...member }));
  const g4Peers = g4Members.filter((member) => member.device_uuid !== G4_TARGET_UUID).map((member) => {
    const held = member.device_uuid === G4_CLIENT_UUID;
    return {
      advertises_inference: false,
      device_uuid: member.device_uuid,
      endpoint_id: member.endpoint_id,
      gone_reason: null,
      last_transition_at: held ? ISO(tDrop - 60_000) : null,
      path_kind: held ? "direct" : null,
      presence: held ? "up" : "gone",
      relay_url: held ? "https://relay.example.invalid/" : null,
      rtt_ms: held ? 5 : null,
    };
  });
  json("M2.4-g4-tag98-held.json", {
    ...tag98(20, g4Members, G4_TARGET_UUID),
    peers: g4Peers,
    relays: {
      authorized: [{ name: "fixture", region: "fixture", roles: 1, url: "https://relay.example.invalid" }],
      bootstrap: [],
      bootstrap_active: false,
      effective: [{
        gate_reason: null,
        gated: false,
        name: "fixture",
        tier: 1,
        tier_expiry: ISO(tDrop + 86_400_000),
        url: "https://relay.example.invalid",
      }],
      selection: null,
      staged_rebind: false,
    },
  });

  // --- G5 ---
  for (const [tag, path] of [["M2.4-g5-direct-thor", "direct"], ["M2.4-g5-direct-odin", "direct"], ["M2.4-g5-relay-thor", "relay"], ["M2.4-g5-relay-odin", "relay"]]) {
    const g = g5Document(tag, path);
    json(`${tag}-g5.json`, g.document);
    jsonl(`${tag}-g5-rows.jsonl`, g.rows);
    w(`${tag}-g5-log-lines.txt`, g.logLines.join("\n") + "\n");
  }

  // --- G6 ---
  for (const [tag, path, base] of [["M2.4-g6-direct", "direct", 2], ["M2.4-g6-relay", "relay", 34]]) {
    const g = g6Document(tag, path, {
      baseRtt: base,
      keystrokes: 12,
      fractional: path === "relay",
      startedAt: T0 + (path === "relay" ? 3_660_000 : 60_000),
    });
    json(`${tag}-g6.json`, g.document);
    jsonl(`${tag}-g6-rtt-samples.jsonl`, g.samples);
    jsonl(`${tag}-g6-rtt-phases.jsonl`, g.phases);
    jsonl(`${tag}-g6-rows.jsonl`, g.rows);
  }

  // --- the three sidecars: every transcript in exactly one evidence_files ---
  const probe = (os, kernel) => ({
    os, probed: "ssh", kernel, ssh: "OpenSSH_10.3p1, LibreSSL 3.3.6",
    proxd_current: "/Users/x/.proxenos/selfhost/bin/proxd-96b618f-20260827", node: "v26.7.0",
  });
  const seatMap = {
    thor: probe("macos", "Darwin 25.6.0"),
    odin: probe("linux", "Linux 7.1.7-200.fc44.x86_64"),
    frigg: probe("linux", "Linux 7.1.7-200.fc44.x86_64"),
    fulla: probe("macos", "Darwin 25.6.0"),
  };
  const buckets = [[], [], []];
  names.forEach((name, i) => buckets[i % 3].push(name));
  // One run is one provenance owner. The round-robin default keeps the rest
  // of this broad fixture varied; G6's four causal layers deliberately stay
  // together so the derivation can refuse a split collection.
  for (const [bucketIndex, prefix] of [[2, "M2.4-g6-direct-"], [2, "M2.4-g6-relay-"]]) {
    const group = names.filter((name) => name.startsWith(prefix));
    for (let i = 0; i < buckets.length; i++) buckets[i] = buckets[i].filter((name) => !group.includes(name));
    buckets[bucketIndex].push(...group);
  }
  for (const [bucketIndex, spec] of [[0, CEREMONY_SPECS.e20], [2, CEREMONY_SPECS.e21]]) {
    const group = ceremonyFiles(spec);
    for (let i = 0; i < buckets.length; i++) buckets[i] = buckets[i].filter((name) => !group.includes(name));
    buckets[bucketIndex].push(...group);
  }
  const g4Group = Object.values(G4_FILES);
  for (let i = 0; i < buckets.length; i++) buckets[i] = buckets[i].filter((name) => !g4Group.includes(name));
  buckets[2].push(...g4Group);
  const syntheticWindows = [
    ["2026-08-29T23:00:00.000Z", "2026-08-31T18:59:59.000Z"],
    ["2026-08-31T19:00:00.000Z", "2026-09-01T17:59:59.000Z"],
    ["2026-09-01T18:00:00.000Z", "2026-09-06T00:00:00.000Z"],
  ];
  SIDECARS.forEach((name, i) => {
    writeFile(join(dir, name), `${JSON.stringify({
      leg: ["s3-lan", "s4-tether", "s5-ceremony-2"][i],
      started: syntheticWindows[i][0],
      ended: syntheticWindows[i][1],
      tools: { head: "a".repeat(40), tree_clean: true, dirty: [] },
      seats: seatMap,
      evidence_files: buckets[i],
      notes: ["synthetic fixture; enforcement posture off everywhere"],
    }, null, 2)}\n`);
  });
  return { files: names, usageProfile: { sessions: 40, keystrokes: 20_000 } };
}
