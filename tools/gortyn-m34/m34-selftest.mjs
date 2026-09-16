// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/3.4 S9b — the M3.4 validator's hermetic self-test: a complete
// synthetic transcript set (the g3 rig leg, the two seat legs with a
// dogfood-shaped audit harvest each, the F1 import, the pins) assembles
// and validates, then every mutation in the table below is refused by the
// check that owns it. The count is asserted as a LITERAL: a mutation that
// stops being refused, or a check that stops being exercised, moves the
// number. The M3.2/M3.3 halves of G1.per_backend read the REAL committed
// records (they are green on the tree; a red there is a red here too).
//
// `validate-m34-evidence.mjs --self-test` runs it (as its own process — it
// imports the validator, so a cyclic dynamic import would deadlock);
// `node m34-selftest.mjs` runs it directly.

import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { SHA } from "../gortyn-evidence/g1-criteria.mjs";
import { sha256nul } from "./joins.mjs";
import { CRITERIA, derive, validate } from "./validate-m34-evidence.mjs";

const PREFIX = "M3.4";
const K = "SHA256:d0AFOTw1e9N93p99OATOS4Eq4rS262+Sj1ApvNjACBY";
const K2 = "SHA256:0W4tWCRtHtQS0CLX+SDq9jWSTUmdqCFTCEgmqR41Tuo";
const GH = ["SHA256:+DiY3wvvV6TuJJhbpZisF/zLDA0zPMSvHdkr4UvCOqU", "SHA256:p2QAMXNIC1TJYWeIOttrVc98/R1BUFWu3/LiyKgUfQM", "SHA256:uNiVztksCsDhcc0u9e8BujQXVUpKZIDTMczCvj3tD2s"];
const FRESH = "SHA256:Fr3shH0stK3yFr3shH0stK3yFr3shH0stK3yFr3shH0";
const G = "ssh-signing-mac-dev-github";
const F1_ISSUED = 1789407617;
const HEADS = { thor: "0123456789abcdef0123456789abcdef01234567", odin: "89abcdef0123456789abcdef0123456789abcdef", g3: "fedcba9876543210fedcba9876543210fedcba98", f1: "5276a33228fd8d404c2e7c78be3868d595748d8a" };
const SHAS = { thor: "aaaaaaaa11111111aaaaaaaa11111111aaaaaaaa", odin: "bbbbbbbb22222222bbbbbbbb22222222bbbbbbbb" };
const SEAT = { thor: "mac-dev", odin: "odin-dev" };
const KEY = { thor: K, odin: K2 };
const NEXTEST_ID = "82245a93-1d48-4497-928a-99155557e62f";
const BINDING = { allow_self_requester: true, requester_device_uuids: [], key_fingerprints: [K], kinds: ["userauth"], any_user: false, users: ["git"], any_destination: false, dest_hostkey_fingerprints: [...GH], allow_unbound_destination: false, sshsig_namespaces: [] };
const b64 = (s) => Buffer.from(s, "utf8").toString("base64");

const STEPS = {
  thor: ["ssh-add -l", "git clone git@github.com:proxenos-systems/agent-door-scratch.git w", "cd w && claude -p 'commit run-id and push' --output-format stream-json", "cd w && git rev-parse HEAD", "ssh -v -T -o BatchMode=yes -p 2222 git@localhost true"],
  odin: ["ssh-add -l", "git clone git@github.com:proxenos-systems/agent-door-scratch.git w", "cd w && claude -p 'commit run-id and push' --output-format stream-json", "cd w && git rev-parse HEAD"],
};
/// The delete's second launch (one step): after the first sandbox is gone.
const DELETE_STEP = {
  thor: "cd /workspace && git init -q d && cd d && git push git@github.com:proxenos-systems/agent-door-scratch.git --delete m34/mac-dev-r1",
  odin: "cd /workspace && git init -q d && cd d && git push git@github.com:proxenos-systems/agent-door-scratch.git --delete m34/odin-dev-r1",
};
const ROLES = {
  thor: { ssh_add: 0, clone: 1, harness: 2, head: 3, g4: 4, delete: 0 },
  odin: { ssh_add: 0, clone: 1, harness: 2, head: 3, delete: 0 },
};

/// A dogfood-shaped harvest for one seat: the boots, the sandbox, one
/// bracket per step, a bound agent connection per ssh dial with its
/// verdict row (at `on`) beside the sign, the egress chain around it; then
/// the delete's second launch after the first sandbox is destroyed.
export function seatRows(host) {
  const on = host === "thor";
  let sb = `sb-${host}`;
  let seq = host === "thor" ? 1000 : 2000;
  const rows = [];
  const row = (kind, payload) => { rows.push({ sequence: seq++, event_kind: kind, payload }); return rows.at(-1); };
  const sign = (conn, dest, ok) => ({ sandbox_id: sb, connection_id: conn, message_type: 13, outcome: ok ? "served" : "refused", reason: ok ? "" : "no_matching_grant", key_fingerprint: KEY[host], sign_kind: "userauth", user: "git", service: "ssh-connection", destination_fingerprint: dest, bound_by: "both", posture: on ? "on" : "off", key_covered: on ? true : null, grant_id: ok && on ? G : "", advisory_denial: "", duration_us: 900, client_capability: "destination_bound", bind_attempt: "", derived_device_uuid: "" });
  const bind = (conn, dest) => ({ sandbox_id: sb, connection_id: conn, message_type: 27, outcome: "served", bind_attempt: "verified", destination_fingerprint: dest, key_covered: null, posture: on ? "on" : "off" });
  const ids = (conn) => ({ sandbox_id: sb, connection_id: conn, message_type: 11, outcome: "served", identities_answered: 1, identities_withheld: 0, key_covered: null, posture: on ? "on" : "off" });
  let ev = 0;
  const dial = (conn, hostName, port, dest, ok) => {
    const id = `e-${host}-${ev++}`;
    row("network.connection_attempted", { sandbox_id: sb, recipe_id: "r1", destination_host: hostName, destination_port: port, protocol: "ssh", event_id: id });
    row("network.connection_allowed", { event_id: id, policy_capability_id: "cap-net" });
    row("agent.request", bind(conn, dest));
    row("agent.request", ids(conn));
    if (on) row(ok ? "grant.allowed" : "grant.denied", ok ? { grant_id: G, class: "ssh-signing", enforcement_point: "ssh_signing", counted: false, advisory: false, peer_device_uuid: "" } : { reason: "no_matching_grant", class: "ssh-signing", enforcement_point: "ssh_signing", advisory: false, peer_device_uuid: "", presenting_endpoint_id: "" });
    row("agent.request", sign(conn, dest, ok));
    row("agent.connection_closed", { sandbox_id: sb, connection_id: conn, reason: "eof", requests: 3, duration_us: 5000 });
    row("network.connection_closed", { event_id: id, bytes_uploaded: 1200, bytes_downloaded: 3400, duration_ms: 40, clean_close: true });
  };
  const step = (cmd, body, exit = 0) => {
    const hash = sha256nul(["/bin/sh", "-c", cmd]);
    row("sandbox.exec_started", { sandbox_id: sb, argv_hash: hash, authorizing_capability: "cap-exec", wall_time_ms: 30000, tty: false });
    body();
    if (exit === 0) row("sandbox.exec_completed", { sandbox_id: sb, argv_hash: hash, exit_code: 0, wall_time_elapsed_ms: 10, peak_memory_bytes: 0 });
    else row("sandbox.exec_failed", { sandbox_id: sb, argv_hash: hash, reason: "child_spawn", detail: `exit_code=${exit}` });
  };
  // An earlier boot at off with the seq-3 set, then the leg's boot.
  row("grant.posture_resolved", { posture: "off", max_set_staleness_secs: 7776000, subject_user: "u" });
  row("grant.set_installed", { seq: 3, issued_at_unix: 1788290771, records_verified: 5, revoked_grant_ids: [], seat_device_uuid: "seat", source: "file" });
  row("grant.posture_resolved", { posture: on ? "on" : "off", max_set_staleness_secs: 7776000, subject_user: "u" });
  row("grant.set_installed", { seq: 4, issued_at_unix: F1_ISSUED, records_verified: 6, revoked_grant_ids: [], seat_device_uuid: "seat", source: "file" });
  row("grant.set_aging", { seq: 4, issued_at_unix: F1_ISSUED, age_secs: 1, effective_ceiling_secs: 7776000, ceiling_source: "local", cert_not_after_unix: 1791999617 });
  // The operator's own mesh ssh session into the seat: an ADMISSION verdict,
  // written at every posture — the off seat's check must not count it.
  if (!on) row("grant.allowed", { grant_id: "ssh-odin-dev-from-mac-dev", class: "ssh-admission", enforcement_point: "ssh_admission", counted: false, advisory: false, peer_device_uuid: "47a22b92" });
  // The daemon's order: sandbox.created, then recipe.launched once setup ran.
  row("sandbox.created", { sandbox_id: sb, kind: on ? "native_macos_vm" : "native_linux", recipe_content_hash: `h-${host}` });
  row("recipe.launched", { recipe_id: "r1", name: "m34", sandbox_id: sb, recipe_content_hash: `h-${host}` });
  const S = STEPS[host];
  step(S[0], () => { row("agent.request", ids("c-add")); row("agent.connection_closed", { sandbox_id: sb, connection_id: "c-add", reason: "eof", requests: 1, duration_us: 100 }); });
  step(S[1], () => dial("c-clone", "github.com", 22, GH[0], true));
  step(S[2], () => { dial("c-fetch", "github.com", 22, GH[1], true); dial("c-push", "github.com", 22, GH[0], true); });
  step(S[3], () => {});
  if (on) step(S[4], () => dial("c-g4", "localhost", 2222, FRESH, false), 255);
  row("sandbox.destroyed", { sandbox_id: sb, reason: "recipe launch --exec driver finished", authorizing_capability: "cap-life" });
  // The host-side ls-remote happens here, between the two launches.
  sb = `sb-${host}-del`;
  row("sandbox.created", { sandbox_id: sb, kind: on ? "native_macos_vm" : "native_linux", recipe_content_hash: `h-${host}` });
  row("recipe.launched", { recipe_id: "r1", name: "m34", sandbox_id: sb, recipe_content_hash: `h-${host}` });
  step(DELETE_STEP[host], () => dial("c-del", "github.com", 22, GH[2], true));
  row("sandbox.destroyed", { sandbox_id: sb, reason: "recipe launch --exec driver finished", authorizing_capability: "cap-life-del" });
  return rows;
}

function driver(host) {
  const on = host === "thor";
  const out = (i) => (i === 0 ? `256 ${KEY[host]} scratch (ED25519)\n` : i === 3 ? `${SHAS[host]}\n` : "");
  const err = (i) => (on && i === 4 ? `debug1: Server host key: ssh-ed25519 ${FRESH}\ndebug1: Server accepts key: agent-door-scratch ED25519 ${K} agent\nsign_and_send_pubkey: signing failed for ED25519 "agent-door-scratch" from agent: agent refused operation\ngit@localhost: Permission denied (publickey).\n` : "");
  const steps = STEPS[host].map((s, i) => ({ argv: ["/bin/sh", "-c", s], exit_code: on && i === 4 ? 255 : 0, termination_reason: "exited", stdout_base64: b64(out(i)), stderr_base64: b64(err(i)), wall_time_elapsed_ms: 10, peak_memory_bytes: 0, error: null, started_ns: 1, ended_ns: 2 }));
  return { launch: { sandbox_id: `sb-${host}`, kind: on ? "native_macos_vm" : "native_linux", lifecycle_capability_id: "cap-life", exec_capability_id: "cap-exec" }, steps, destroyed: true, kept: false, all_steps_ok: !on };
}

function driverDelete(host) {
  const on = host === "thor";
  const steps = [{ argv: ["/bin/sh", "-c", DELETE_STEP[host]], exit_code: 0, termination_reason: "exited", stdout_base64: b64(""), stderr_base64: b64(`To github.com:proxenos-systems/agent-door-scratch.git\n - [deleted]         m34/${SEAT[host]}-r1\n`), wall_time_elapsed_ms: 10, peak_memory_bytes: 0, error: null, started_ns: 1, ended_ns: 2 }];
  return { launch: { sandbox_id: `sb-${host}-del`, kind: on ? "native_macos_vm" : "native_linux", lifecycle_capability_id: "cap-life-del", exec_capability_id: "cap-exec-del" }, steps, destroyed: true, kept: false, all_steps_ok: true };
}

function recipe(host) {
  const dests = [{ host: "github.com", ports: [], protocols: ["ssh"] }];
  if (host === "thor") dests.push({ host: "localhost", ports: [2222], protocols: ["ssh"] });
  return { id: "r1", name: "m34", agent_brokering: true, network_policy: { allowed_destinations: dests, allow_http: false, mitm_enabled: false } };
}

function facts(host) {
  const f = { seat: SEAT[host], posture: host === "thor" ? "on" : "off", key_fingerprint: KEY[host], github_fingerprints: [...GH], branch: `m34/${SEAT[host]}-r1`, ls_remote_sha: SHAS[host], steps: { ...ROLES[host] }, delete_driver: `${PREFIX}-${host}-driver-delete.json` };
  if (host === "thor") Object.assign(f, { g4_host_key_fingerprint: FRESH, grant_id: G, audit_step: false, f1_issued_at_unix: F1_ISSUED, seq4_binding: structuredClone(BINDING) });
  return f;
}

const seatSidecar = (host, files, over = {}) => ({ leg: host, host, os: host === "thor" ? "macOS 26.6.2" : "aurora-dx 44", kernel: host === "thor" ? "Darwin 25.6.0" : "Linux 7.1.12", ssh: "OpenSSH_10.3p1", proxd_current: HEADS[host].slice(0, 7), head: HEADS[host], tree_clean: true, dirty: [], started: "2026-09-20T10:00:00Z", ended: "2026-09-20T10:30:00Z", sequence_range: [1, 2], evidence_files: files, ...over });

function g3Json() {
  const series = (posture, base) => {
    const brokered = Array.from({ length: 30 }, (_, i) => base + 500 + i * 10);
    const direct = Array.from({ length: 30 }, (_, i) => base + i * 5);
    const p = (v, q) => [...v].sort((a, b) => a - b)[Math.max(1, Math.ceil(q * v.length)) - 1];
    const stats = (v) => ({ p50: p(v, 0.5), p95: p(v, 0.95), max: Math.max(...v), n: v.length });
    return { n: 30, posture, sandbox_id: `sb-g3-${posture}`, recipe_content_hash: `h-${posture}`, key_fingerprint: "SHA256:rigkeyrigkeyrigkeyrigkeyrigkeyrigkeyrigkey0", samples_us: { brokered, direct }, brokered: stats(brokered), direct: stats(direct), delta_p95_us: stats(brokered).p95 - stats(direct).p95, served_sshsig_rows: 30 };
  };
  const off = series("off", 300);
  const on = { ...series("on", 320), grant_id: "g-e2e-g3-signing", grant_seq: 1, grant_allowed_rows: 30, posture_resolved_rows: 1 };
  return { ...off, on, verdict_cost_p95_us: on.delta_p95_us - off.delta_p95_us, notes: ["synthetic"] };
}
const g3Nextest = () => ` Nextest run ID ${NEXTEST_ID} with nextest profile: default\n        PASS [  14.356s] (1/1) proxenos-daemon::integration ssh_e2e::g1::g3_brokered_sign_latency_vs_direct_upstream\n     Summary [  14.357s] 1 test run: 1 passed, 205 skipped\n`;
const g3Run = (over = {}) => ({ leg: "run", host: "odin", os: "linux", kernel: "Linux 7.1.12-200.fc44.x86_64", head: HEADS.g3, tree_clean: true, dirty: [], rustc: "rustc 1.98.0", cargo_nextest: "cargo-nextest 0.9.143", ssh: "OpenSSH_10.2p1", js_runtime: "v22 (node)", started: "2026-09-19T20:00:00Z", ended: "2026-09-19T20:01:00Z", knobs: { PROXENOS_BASELINE_SAMPLES: 30, PROXENOS_BASELINE_BOOTS: 1 }, nextest_summary: "Summary 1 test run: 1 passed", evidence_files: ["g3.json"], ...over });

function f1Files() {
  const installRow = (seq, sequence, issued, verified) => ({ sequence, event_kind: "grant.set_installed", payload: { seq, issued_at_unix: issued, records_verified: verified, revoked_grant_ids: [], seat_device_uuid: "47a22b92-ecae-4dfc-8e0b-028ea98c47c9", source: "file" } });
  const other = (id, cls) => ({ grant_id: id, class: cls, seat_device_uuid: "x", subject_user: "u", binding: {} });
  const verify = { dropped_duplicate_ids: [], dropped_unverifiable: 0, issued_at_unix: F1_ISSUED, record_count: 6, records: [other("a", "ssh-admission"), other("b", "ssh-admission"), other("c", "inference-egress"), other("d", "ssh-admission"), other("e", "ssh-admission"), { grant_id: G, class: "ssh-signing", seat_device_uuid: "47a22b92-ecae-4dfc-8e0b-028ea98c47c9", subject_user: "656beaca", binding: structuredClone(BINDING), not_before_unix: 1789406817, expires_at_unix: 1792862817, human_in_loop: false }], seq: 4 };
  const meta = { ssh_key_fingerprints: { SHA256_ECDSA: GH[1].slice(7), SHA256_ED25519: GH[0].slice(7), SHA256_RSA: GH[2].slice(7) } };
  const tag98 = { device_uuid: "47a22b92-ecae-4dfc-8e0b-028ea98c47c9", enabled: true, installed_epoch: 22, members: Array.from({ length: 9 }, (_, i) => ({ device_uuid: `m-${i}`, not_after: "2026-10-14T17:40:17Z" })) };
  return {
    [`${PREFIX}-f1-set-installed-mac-dev.jsonl`]: [installRow(3, 76132, 1788290771, 5), installRow(4, 103257, F1_ISSUED, 6)].map((r) => JSON.stringify(r)).join("\n") + "\n",
    [`${PREFIX}-f1-posture-resolved-mac-dev.json`]: [{ sequence: 76130, event_kind: "grant.posture_resolved", payload: { raw_payload_bytes: 48 } }],
    [`${PREFIX}-f1-verify-set-4.json`]: verify,
    [`${PREFIX}-f1-github-meta.json`]: meta,
    [`${PREFIX}-f1-tag98-after-mac-dev.json`]: tag98,
    [`${PREFIX}-f1-fingerprints.txt`]: "manifest destinations == FRESH api.github.com/meta : MATCH\n",
    [`${PREFIX}-f1-ceremony.txt`]: "F1 ceremony 2026-09-14 (synthetic)\n",
    [`${PREFIX}-f1-run.json`]: seatSidecar("f1", [`${PREFIX}-f1-set-installed-mac-dev.jsonl`, `${PREFIX}-f1-posture-resolved-mac-dev.json`, `${PREFIX}-f1-verify-set-4.json`, `${PREFIX}-f1-github-meta.json`, `${PREFIX}-f1-tag98-after-mac-dev.json`, `${PREFIX}-f1-fingerprints.txt`, `${PREFIX}-f1-ceremony.txt`], { host: "thor", proxd_current: HEADS.f1.slice(0, 7), head: HEADS.f1, started: "2026-09-14T16:55:39Z", ended: "2026-09-15T03:36:00Z" }),
  };
}

// Independent witnesses, not computed from the validator's pin table.
const PIN_BODIES = [
  ["a6898b0d", "test(agent): the fleet-shaped verdict-refusal door pin\n\nProof: panoptest discriminate run 20260915-043418Z-43183-000000, met, red at agent/tests.rs:1345 (kind 14 served vs 5)."],
  ["6923c01b", "feat(daemon): the P3-10 upstream-socket startup line, probe-connecting"],
  ["ca45fe90", "test(daemon): the G3 rig measures posture on beside off\n\nProof, on odin: nextest run 82245a93-1d48-4497-928a-99155557e62f PASS. Two hand-splices, each red, the tree restored."],
];
const pins = () => PIN_BODIES.map(([sha, body]) => `${sha}${"0".repeat(32)}\n${body}\n----\n`).join("");

/// The whole synthetic transcript set as `{name: content}` (objects are
/// written as JSON, arrays of rows as JSONL when the name ends `.jsonl`).
export function syntheticTranscripts() {
  const T = {};
  for (const host of ["thor", "odin"]) {
    const files = [`${PREFIX}-${host}-audit.jsonl`, `${PREFIX}-${host}-driver.json`, `${PREFIX}-${host}-driver-delete.json`, `${PREFIX}-${host}-recipe.json`, `${PREFIX}-${host}-facts.json`];
    if (host === "thor") files.push(`${PREFIX}-thor-backends.json`);
    T[`${PREFIX}-${host}-audit.jsonl`] = seatRows(host);
    T[`${PREFIX}-${host}-driver.json`] = driver(host);
    T[`${PREFIX}-${host}-driver-delete.json`] = driverDelete(host);
    T[`${PREFIX}-${host}-recipe.json`] = recipe(host);
    T[`${PREFIX}-${host}-facts.json`] = facts(host);
    T[`${PREFIX}-${host}-run.json`] = seatSidecar(host, files);
  }
  T[`${PREFIX}-thor-backends.json`] = [{ id: "b1", node: "thor", kind: "mlx" }];
  T[`${PREFIX}-odin-g3.json`] = g3Json();
  T[`${PREFIX}-odin-g3-nextest.txt`] = g3Nextest();
  T[`${PREFIX}-odin-g3-run.json`] = g3Run();
  T[`${PREFIX}-odin-g3-host.txt`] = "aurora-dx-nvidia-open 44.20260902.1 (kernel 7.1.12-200.fc44); OpenSSH_10.2p1\n";
  T[`${PREFIX}-g3-run.json`] = seatSidecar("g3", [`${PREFIX}-odin-g3.json`, `${PREFIX}-odin-g3-nextest.txt`, `${PREFIX}-odin-g3-run.json`, `${PREFIX}-odin-g3-host.txt`], { host: "odin", proxd_current: HEADS.g3.slice(0, 7), head: HEADS.g3 });
  Object.assign(T, f1Files());
  T[`${PREFIX}-pins.txt`] = pins();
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

// --- the mutation table -----------------------------------------------------------

const rowsOf = (T, host) => T[`${PREFIX}-${host}-audit.jsonl`];
const findRow = (T, host, pred) => rowsOf(T, host).find(pred);
// Dropping a row renumbers what follows: the harvest stays contiguous, so
// the JOIN that misses the row is what fires, not the gap check.
const dropRow = (T, host, pred) => { const kept = rowsOf(T, host).filter((r) => !pred(r)); kept.forEach((r, i) => { r.sequence = kept[0].sequence + i; }); T[`${PREFIX}-${host}-audit.jsonl`] = kept; };
const sign = (r) => r.event_kind === "agent.request" && r.payload.message_type === 13;
const served = (r) => sign(r) && r.payload.outcome === "served";
const refused = (r) => sign(r) && r.payload.outcome === "refused";
const conn = (id) => (r) => r.payload?.connection_id === id;
const g4 = (T) => findRow(T, "thor", refused);
const facts_ = (T, host) => T[`${PREFIX}-${host}-facts.json`];
const driver_ = (T, host) => T[`${PREFIX}-${host}-driver.json`];
const driverDelete_ = (T, host) => T[`${PREFIX}-${host}-driver-delete.json`];
const recipe_ = (T, host) => T[`${PREFIX}-${host}-recipe.json`];
const run_ = (T, host) => T[`${PREFIX}-${host}-run.json`];
const g3_ = (T) => T[`${PREFIX}-odin-g3.json`];
const f1 = (T, what) => T[`${PREFIX}-f1-${what}`];
const insertAfter = (T, host, pred, kind, payload) => { const rows = rowsOf(T, host); const i = rows.findIndex(pred); rows.splice(i + 1, 0, { sequence: rows[i].sequence + 1, event_kind: kind, payload }); for (let j = i + 2; j < rows.length; j++) rows[j].sequence++; };

/** `[label, edit(T), needle]` — the needle names the check that owns it. */
export const MUTATIONS = [
  // A JSON null must not short-circuit derivation into an empty problem list.
  ...["odin-g3", "odin-g3-run", "thor-driver", "thor-driver-delete", "thor-recipe", "thor-facts", "thor-run", "thor-backends", "odin-driver", "odin-driver-delete", "odin-recipe", "odin-facts", "odin-run", "f1-verify-set-4", "f1-github-meta", "f1-tag98-after-mac-dev", "f1-run"].map((name) => [
    `${name} is JSON null`, (T) => { T[`${PREFIX}-${name}.json`] = null; }, "required evidence leg did not derive",
  ]),
  // The record itself (edits applied to the record line, see `RECORD_MUTATIONS`).
  // Partition + content root.
  ["an unclaimed M3.4 file on disk", (T) => { T[`${PREFIX}-stray.txt`] = "x\n"; }, "claimed by no sidecar"],
  ["a claimed file missing", (T) => { delete T[`${PREFIX}-thor-backends.json`]; }, "thor pre-arm backend list missing"],
  ["a file claimed twice", (T) => { run_(T, "odin").evidence_files.push(`${PREFIX}-thor-facts.json`); }, "claimed by both"],
  ["a sidecar claimed as a payload", (T) => { run_(T, "odin").evidence_files.push(`${PREFIX}-thor-run.json`); }, "claims the sidecar"],
  ["a fifth sidecar exempts itself from ownership", (T) => { T[`${PREFIX}-extra-run.json`] = { leg: "g3", evidence_files: [] }; }, "unexpected M3.4 sidecar"],
  ["G3 claims the excluded pins file", (T) => { run_(T, "g3").evidence_files.push(`${PREFIX}-pins.txt`); }, "outside the payload set"],
  ["G3 claims a non-M3.4 file", (T) => { T["outside.txt"] = "unhashed\n"; run_(T, "g3").evidence_files.push("outside.txt"); }, "outside the payload set"],
  ["G3 outer sidecar is null", (T) => { T[`${PREFIX}-g3-run.json`] = null; }, "sidecar is not an object"],
  ["G3 outer sidecar is dirty", (T) => { run_(T, "g3").tree_clean = false; run_(T, "g3").dirty = ["x"]; }, "tree_clean is false"],
  // Seat sidecars.
  ["thor head abbreviated", (T) => { run_(T, "thor").head = HEADS.thor.slice(0, 7); }, "sidecar head is not a full sha"],
  ["thor proxd_current is another build", (T) => { run_(T, "thor").proxd_current = "deadbee"; }, "is not a prefix"],
  ["odin tree dirty", (T) => { run_(T, "odin").tree_clean = false; run_(T, "odin").dirty = ["x"]; }, "tree_clean is false"],
  ["odin sidecar leg mislabelled", (T) => { run_(T, "odin").leg = "thor"; }, "odin sidecar leg is"],
  ["thor evidence_files empty", (T) => { run_(T, "thor").evidence_files = []; }, "evidence_files must be a non-empty list"],
  ["thor ssh probe empty", (T) => { run_(T, "thor").ssh = ""; }, "sidecar ssh must be a non-empty string"],
  // Facts.
  ["thor facts name the wrong seat", (T) => { facts_(T, "thor").seat = "odin-dev"; }, "thor facts: seat"],
  ["odin facts claim posture on", (T) => { facts_(T, "odin").posture = "on"; }, "odin facts: posture"],
  ["thor key fingerprint malformed", (T) => { facts_(T, "thor").key_fingerprint = "MD5:aa"; }, "key_fingerprint is not an OpenSSH SHA256 fingerprint"],
  ["thor lists two GitHub fingerprints", (T) => { facts_(T, "thor").github_fingerprints = GH.slice(0, 2); }, "github_fingerprints must be GitHub's three"],
  ["odin branch not the seat's", (T) => { facts_(T, "odin").branch = "m34/mac-dev-r1"; }, "odin facts: branch"],
  ["thor ls_remote_sha abbreviated", (T) => { facts_(T, "thor").ls_remote_sha = "aaaaaaa"; }, "ls_remote_sha is not a full sha"],
  ["the G4 host key is one of GitHub's", (T) => { facts_(T, "thor").g4_host_key_fingerprint = GH[0]; }, "not uncovered by construction"],
  ["thor grant_id missing", (T) => { delete facts_(T, "thor").grant_id; }, "grant_id (the seq-4 signing grant) missing"],
  ["odin declares a g4 step", (T) => { facts_(T, "odin").steps.g4 = 4; }, "a g4 step on the off seat"],
  ["thor head role missing", (T) => { delete facts_(T, "thor").steps.head; }, "steps.head is not a step index"],
  ["thor audit_step not a boolean", (T) => { facts_(T, "thor").audit_step = "yes"; }, "audit_step must be a boolean"],
  // Recipe.
  ["thor recipe without agent_brokering", (T) => { recipe_(T, "thor").agent_brokering = false; }, "agent_brokering is not true"],
  ["odin recipe allows http", (T) => { recipe_(T, "odin").network_policy.allow_http = true; }, "allow_http is not false"],
  ["odin recipe without github", (T) => { recipe_(T, "odin").network_policy.allowed_destinations = []; }, "no {github.com, ssh} destination"],
  ["thor recipe without the G4 sshd", (T) => { recipe_(T, "thor").network_policy.allowed_destinations.pop(); }, "no {localhost:2222, ssh} destination"],
  ["odin recipe with a localhost destination", (T) => { recipe_(T, "odin").network_policy.allowed_destinations.push({ host: "localhost", ports: [2222], protocols: ["ssh"] }); }, "a localhost destination on the off seat"],
  ["the recipe on file without an id", (T) => { delete recipe_(T, "thor").id; }, "thor recipe: no id"],
  ["the launch ran another recipe", (T) => { findRow(T, "odin", (r) => r.event_kind === "recipe.launched" && r.payload.sandbox_id === "sb-odin").payload.recipe_id = "r2"; }, "not the recipe on file"],
  ["a recipe.launched without a hash", (T) => { delete findRow(T, "thor", (r) => r.event_kind === "recipe.launched" && r.payload.sandbox_id === "sb-thor").payload.recipe_content_hash; }, "carries no recipe_content_hash"],
  ["sandbox.created's hash differs from recipe.launched's", (T) => { findRow(T, "thor", (r) => r.event_kind === "sandbox.created" && r.payload.sandbox_id === "sb-thor-del").payload.recipe_content_hash = "h-other"; }, "!= its recipe.launched hash"],
  ["the two launches ran different recipe contents", (T) => { for (const r of rowsOf(T, "odin")) if ((r.event_kind === "recipe.launched" || r.event_kind === "sandbox.created") && r.payload.sandbox_id === "sb-odin-del") r.payload.recipe_content_hash = "h-other"; }, "ran different recipe contents"],
  ["thor recipe with mitm", (T) => { recipe_(T, "thor").network_policy.mitm_enabled = true; }, "mitm_enabled"],
  // Driver record.
  ["odin launched as a VM", (T) => { driver_(T, "odin").launch.kind = "native_linux_vm"; }, "launch kind"],
  ["a step not run through sh -c", (T) => { driver_(T, "thor").steps[1].argv = ["git", "clone", "x"]; }, "argv is not [/bin/sh, -c, STEP]"],
  ["a step with a transport error", (T) => { driver_(T, "odin").steps[2].error = "connection reset"; }, "carries a transport error"],
  ["the clone exited 1", (T) => { driver_(T, "thor").steps[1].exit_code = 1; }, "(clone) exited 1, not 0"],
  ["the G4 ssh exited 0", (T) => { driver_(T, "thor").steps[4].exit_code = 0; }, "(g4) exited 0, not 255"],
  ["the sandbox kept", (T) => { driver_(T, "thor").destroyed = false; driver_(T, "thor").kept = true; }, "was not destroyed"],
  ["two roles on one step", (T) => { facts_(T, "odin").steps.head = 2; }, "two roles name the same step"],
  ["ssh-add -l inside lists two keys", (T) => { driver_(T, "thor").steps[0].stdout_base64 = b64(`256 ${K} a\n256 ${K2} b\n`); }, "ssh-add -l inside lists 2 key(s)"],
  ["the sandbox HEAD differs from ls-remote", (T) => { driver_(T, "odin").steps[3].stdout_base64 = b64(`${HEADS.odin}\n`); }, "!= the host-side ls-remote sha"],
  // The delete's second launch.
  ["the delete launch's record missing", (T) => { delete T[`${PREFIX}-odin-driver-delete.json`]; }, "odin delete driver record missing"],
  ["facts name the first launch as the delete record", (T) => { facts_(T, "thor").delete_driver = `${PREFIX}-thor-driver.json`; }, "thor facts: delete_driver"],
  ["the delete role missing", (T) => { delete facts_(T, "odin").steps.delete; }, "steps.delete is not a step index"],
  ["the delete exited 1", (T) => { driverDelete_(T, "thor").steps[0].exit_code = 1; }, "delete driver: step 0 (delete) exited 1, not 0"],
  ["the delete launch kept", (T) => { driverDelete_(T, "odin").destroyed = false; driverDelete_(T, "odin").kept = true; }, "delete driver: the sandbox was not destroyed"],
  ["the delete launch with a second step", (T) => { const dd = driverDelete_(T, "odin"); dd.steps.push({ ...dd.steps[0] }); }, "delete driver: 2 steps, not exactly one"],
  ["the delete launch as a VM on the container seat", (T) => { driverDelete_(T, "odin").launch.kind = "native_linux_vm"; }, "delete driver: launch kind"],
  ["the delete rides the first sandbox", (T) => { driverDelete_(T, "thor").launch.sandbox_id = "sb-thor"; }, "reuses the first launch's sandbox"],
  ["the delete launch created before the first sandbox is destroyed", (T) => { const first = findRow(T, "odin", (r) => r.event_kind === "sandbox.destroyed" && r.payload.sandbox_id === "sb-odin"); dropRow(T, "odin", (r) => r === first); insertAfter(T, "odin", (r) => r.event_kind === "sandbox.created" && r.payload.sandbox_id === "sb-odin-del", "sandbox.destroyed", first.payload); }, "precedes the first launch's sandbox.destroyed"],
  ["a boot between the two launches", (T) => { insertAfter(T, "odin", (r) => r.event_kind === "sandbox.destroyed" && r.payload.sandbox_id === "sb-odin", "grant.posture_resolved", { posture: "off", max_set_staleness_secs: 7776000, subject_user: "u" }); }, "a boot between the two launches"],
  // The harvest's shape.
  ["G4 audit exit succeeds while its driver reports refusal", (T) => {
    const r = findRow(T, "thor", (r) => r.event_kind === "sandbox.exec_failed");
    r.event_kind = "sandbox.exec_completed";
    r.payload.exit_code = 0;
    delete r.payload.reason; delete r.payload.detail;
  }, "audit outcome disagrees with driver"],
  ["clone audit exit fails while its driver reports success", (T) => {
    const r = findRow(T, "odin", (r) => r.event_kind === "sandbox.exec_completed" && r.payload.argv_hash === sha256nul(["/bin/sh", "-c", STEPS.odin[1]]));
    r.event_kind = "sandbox.exec_failed";
    r.payload.reason = "child_spawn"; r.payload.detail = "exit_code=1";
    delete r.payload.exit_code;
  }, "audit outcome disagrees with driver"],
  ["delete audit exit fails while its driver reports success", (T) => {
    const r = findRow(T, "thor", (r) => r.event_kind === "sandbox.exec_completed" && r.payload.sandbox_id === "sb-thor-del");
    r.event_kind = "sandbox.exec_failed";
    r.payload.reason = "child_spawn"; r.payload.detail = "exit_code=1";
    delete r.payload.exit_code;
  }, "audit outcome disagrees with driver"],
  ["G4 audit failure has no exit status", (T) => {
    const r = findRow(T, "thor", (r) => r.event_kind === "sandbox.exec_failed");
    r.payload.reason = "timeout"; r.payload.detail = "deadline elapsed";
  }, "audit outcome disagrees with driver"],
  ["G4 completed kind carries the driver's nonzero exit", (T) => {
    const r = findRow(T, "thor", (r) => r.event_kind === "sandbox.exec_failed");
    r.event_kind = "sandbox.exec_completed"; r.payload.exit_code = 255;
    delete r.payload.reason; delete r.payload.detail;
  }, "audit outcome disagrees with driver"],
  ["a sequence gap in the harvest", (T) => { rowsOf(T, "thor")[5].sequence += 10; for (let i = 6; i < rowsOf(T, "thor").length; i++) rowsOf(T, "thor")[i].sequence += 10; }, "harvest: gap"],
  ["a descending sequence", (T) => { rowsOf(T, "odin")[4].sequence = 1; }, "not strictly ascending"],
  ["an exec bracket never closed", (T) => { dropRow(T, "odin", (r) => r.event_kind === "sandbox.exec_completed" && r.payload.argv_hash === sha256nul(["/bin/sh", "-c", STEPS.odin[1]])); }, "never closed"],
  ["a lost agent row", (T) => { dropRow(T, "thor", (r) => r.event_kind === "agent.request" && r.payload.connection_id === "c-push" && r.payload.message_type === 11); }, "a lost row"],
  ["a connection closed by sandbox_closed", (T) => { findRow(T, "odin", (r) => r.event_kind === "agent.connection_closed" && conn("c-del")(r)).payload.reason = "sandbox_closed"; }, "sandbox_closed"],
  ["no sandbox.destroyed", (T) => { dropRow(T, "odin", (r) => r.event_kind === "sandbox.destroyed"); }, "no sandbox.destroyed"],
  // Served signs, conjunct by conjunct.
  ["a served sign with another key", (T) => { findRow(T, "thor", (r) => served(r) && conn("c-push")(r)).payload.key_fingerprint = K2; }, "not SHA256:d0AF"],
  ["a served sign for another user", (T) => { findRow(T, "odin", (r) => served(r) && conn("c-clone")(r)).payload.user = "root"; }, "not git"],
  ["a served sign to a non-GitHub destination", (T) => { findRow(T, "thor", (r) => served(r) && conn("c-del")(r)).payload.destination_fingerprint = FRESH; }, "is not one of GitHub's"],
  ["a served sign at the other posture", (T) => { findRow(T, "thor", (r) => served(r) && conn("c-fetch")(r)).payload.posture = "audit"; }, "posture audit, not on"],
  ["a served sign with bound_by none", (T) => { findRow(T, "odin", (r) => served(r) && conn("c-push")(r)).payload.bound_by = "none"; }, "the destination was not proved"],
  ["no sign in the clone bracket", (T) => { const r = findRow(T, "odin", (r) => served(r) && conn("c-clone")(r)); r.payload.outcome = "refused"; r.payload.reason = "upstream_unavailable"; }, "no served sign inside the clone bracket"],
  ["no sign in the delete bracket", (T) => { const r = findRow(T, "thor", (r) => served(r) && conn("c-del")(r)); r.payload.outcome = "refused"; r.payload.reason = "upstream_unavailable"; }, "no served sign inside the delete bracket"],
  ["a harness fetch without a sign", (T) => { const r = findRow(T, "odin", (r) => served(r) && conn("c-fetch")(r)); r.payload.outcome = "refused"; r.payload.reason = "upstream_unavailable"; }, "signs inside the harness bracket vs"],
  ["a github.com:443 attempt", (T) => { insertAfter(T, "thor", (r) => r.event_kind === "sandbox.exec_started" && r.payload.argv_hash === sha256nul(["/bin/sh", "-c", STEPS.thor[2]]), "network.connection_attempted", { sandbox_id: "sb-thor", destination_host: "github.com", destination_port: 443, protocol: "https", event_id: "e-https" }); }, "github.com:443 attempt(s)"],
  ["a github chain denied", (T) => { const r = findRow(T, "odin", (r) => r.event_kind === "network.connection_allowed" && r.payload.event_id === "e-odin-2"); r.event_kind = "network.connection_denied"; r.payload = { event_id: "e-odin-2", denial_reason: "destination_not_in_policy" }; }, "denied, closed"],
  ["an identities answer with two keys", (T) => { findRow(T, "odin", (r) => r.event_kind === "agent.request" && r.payload.message_type === 11 && conn("c-clone")(r)).payload.identities_answered = 2; }, "answered 2, not 1"],
  // ARM.mac_dev_on.
  ["a non-local backend and no audit step", (T) => { T[`${PREFIX}-thor-backends.json`].push({ id: "b2", node: "thor", kind: "anthropic" }); }, "non-local backends"],
  ["two on-posture boots", (T) => { findRow(T, "thor", (r) => r.event_kind === "grant.posture_resolved" && r.payload.posture === "off").payload.posture = "on"; }, "rows in the harvest, not exactly one"],
  ["the boot before the sandbox at off", (T) => { findRow(T, "thor", (r) => r.event_kind === "grant.posture_resolved" && r.payload.posture === "on").payload.posture = "off"; }, "not on"],
  ["no seq-4 install in the armed boot", (T) => { findRow(T, "thor", (r) => r.event_kind === "grant.set_installed" && r.payload.seq === 4).payload.seq = 5; }, "no grant.set_installed{seq 4} in the armed boot"],
  ["the armed boot's seq-4 issued_at differs from F1's", (T) => { findRow(T, "thor", (r) => r.event_kind === "grant.set_installed" && r.payload.seq === 4).payload.issued_at_unix += 1; }, "F1's is"],
  ["the positive control's grant.allowed missing", (T) => { dropRow(T, "thor", (r) => r.event_kind === "grant.allowed" && rowsOf(T, "thor").indexOf(r) < rowsOf(T, "thor").findIndex((x) => served(x) && conn("c-clone")(x))); }, "positive control"],
  // DOGFOOD.avf_on.
  ["a served sign naming another grant", (T) => { findRow(T, "thor", (r) => served(r) && conn("c-push")(r)).payload.grant_id = "other"; }, "grant_id \"other\""],
  ["a served sign at on without a coverage check", (T) => { findRow(T, "thor", (r) => served(r) && conn("c-fetch")(r)).payload.key_covered = null; }, "key_covered null, not true"],
  ["a grant.allowed that was advisory", (T) => { const rows = rowsOf(T, "thor"); const i = rows.findIndex((r) => served(r) && conn("c-push")(r)); rows[i - 1].payload.advisory = true; }, "advisory false}"],
  // G4.
  ...["before", "after"].flatMap((order) => [false, true].map((sameSandbox) => [
    `G4's denial also fits another connection ${order} G4 (${sameSandbox ? "same" : "other"} sandbox)`,
    (T) => {
      const rows = rowsOf(T, "thor");
      const judged = g4(T);
      const extraSign = structuredClone(judged);
      extraSign.payload.connection_id = "c-other";
      if (!sameSandbox) extraSign.payload.sandbox_id = "sb-unrelated";
      const extraBind = structuredClone(rows.find((r) => r.event_kind === "agent.request" && r.payload.message_type === 27 && conn("c-g4")(r)));
      Object.assign(extraBind.payload, { connection_id: "c-other", sandbox_id: extraSign.payload.sandbox_id });
      rows.splice(rows.findIndex((r) => r.event_kind === "grant.denied"), 0, extraBind);
      rows.splice(rows.indexOf(judged) + (order === "after" ? 1 : 0), 0, extraSign,
        { sequence: 0, event_kind: "agent.connection_closed", payload: { connection_id: "c-other", sandbox_id: extraSign.payload.sandbox_id, requests: 2, reason: "eof" } });
      rows.forEach((r, i) => { r.sequence = 1000 + i; });
    },
    "verdict ownership is ambiguous",
  ])),
  ["two refused signs in the G4 bracket", (T) => { insertAfter(T, "thor", refused, "agent.request", { ...g4(T).payload }); findRow(T, "thor", (r) => r.event_kind === "agent.connection_closed" && conn("c-g4")(r)).payload.requests = 4; }, "expected exactly one refused"],
  ["G4 served instead of refused", (T) => { const r = g4(T); r.payload.outcome = "served"; r.payload.reason = ""; }, "expected exactly one refused"],
  ["the client never saw the fresh host key", (T) => { driver_(T, "thor").steps[4].stderr_base64 = b64("debug1: Server accepts key\nagent refused operation\n"); }, "does not name the fresh host key"],
  ["no PK_OK in the client's stderr", (T) => { driver_(T, "thor").steps[4].stderr_base64 = b64(`debug1: Server host key: ssh-ed25519 ${FRESH}\nagent refused operation\n`); }, "no PK_OK"],
  ["no agent refusal in the client's stderr", (T) => { driver_(T, "thor").steps[4].stderr_base64 = b64(`debug1: Server host key: ssh-ed25519 ${FRESH}\ndebug1: Server accepts key\n`); }, "no 'agent refused operation'"],
  ["the fresh host key seen before the bracket", (T) => { findRow(T, "thor", (r) => served(r) && conn("c-clone")(r)).payload.destination_fingerprint = FRESH; }, "not one of GitHub's"],
  ["the fresh host key bound before the bracket", (T) => { findRow(T, "thor", (r) => r.event_kind === "agent.request" && r.payload.message_type === 27 && conn("c-clone")(r)).payload.destination_fingerprint = FRESH; }, "already appears"],
  ["G4 refused for another reason", (T) => { g4(T).payload.reason = "grant_expired"; findRow(T, "thor", (r) => r.event_kind === "grant.denied").payload.reason = "grant_expired"; }, "not no_matching_grant"],
  ["G4 at posture off", (T) => { g4(T).payload.posture = "off"; }, "G4: posture off"],
  ["G4 refused by the pre-check (key_covered false)", (T) => { g4(T).payload.key_covered = false; }, "not the pre-check's"],
  ["G4 hostbound only", (T) => { g4(T).payload.bound_by = "hostbound"; }, "not both"],
  ["G4 destination is not the fresh key", (T) => { g4(T).payload.destination_fingerprint = GH[0]; }, "is not the fresh host key"],
  ["G4 without a served bind row", (T) => { dropRow(T, "thor", (r) => r.event_kind === "agent.request" && r.payload.message_type === 27 && conn("c-g4")(r)); findRow(T, "thor", (r) => r.event_kind === "agent.connection_closed" && conn("c-g4")(r)).payload.requests = 2; }, "no served type-27 bind row"],
  ["G4's bind not verified", (T) => { findRow(T, "thor", (r) => r.event_kind === "agent.request" && r.payload.message_type === 27 && conn("c-g4")(r)).payload.bind_attempt = "refused"; }, "not verified"],
  ["G4's bind names another host", (T) => { findRow(T, "thor", (r) => r.event_kind === "agent.request" && r.payload.message_type === 27 && conn("c-g4")(r)).payload.destination_fingerprint = GH[0]; }, "the bind row names"],
  ["G4 without an adjacent grant.denied", (T) => { dropRow(T, "thor", (r) => r.event_kind === "grant.denied"); }, "no ADJACENT grant.denied"],
  ["G4's grant.denied advisory", (T) => { findRow(T, "thor", (r) => r.event_kind === "grant.denied").payload.advisory = true; }, "advisory true}"],
  ["no served control after G4", (T) => { const r = findRow(T, "thor", (r) => served(r) && conn("c-del")(r)); r.payload.outcome = "refused"; r.payload.reason = "upstream_unavailable"; }, "no served sign inside the delete bracket"],
  ["a set install between the controls", (T) => { insertAfter(T, "thor", refused, "grant.set_installed", { seq: 5, issued_at_unix: F1_ISSUED + 1, records_verified: 6, revoked_grant_ids: [] }); }, "plane-changing rows between the controls"],
  ["the control before differs in user", (T) => { findRow(T, "thor", (r) => served(r) && conn("c-push")(r)).payload.user = "root"; }, "not git"],
  ["the control after shares G4's destination", (T) => { findRow(T, "thor", (r) => served(r) && conn("c-del")(r)).payload.destination_fingerprint = FRESH; }, "is not one of GitHub's"],
  ["the control before with client_capability unbound", (T) => { findRow(T, "thor", (r) => served(r) && conn("c-push")(r)).payload.client_capability = "destination_unbound"; }, "differs from G4 in client_capability"],
  ["the binding re-evaluated covers any destination", (T) => { facts_(T, "thor").seq4_binding.any_destination = true; }, "every conjunct must hold except dest_ok"],
  ["the binding re-evaluated covers another key", (T) => { facts_(T, "thor").seq4_binding.key_fingerprints = [K2]; }, "every conjunct must hold except dest_ok"],
  ["the decoded binding missing from the facts", (T) => { delete facts_(T, "thor").seq4_binding; }, "seq4_binding (the decoded ssh-signing binding) missing"],
  // DOGFOOD.container_off.
  ["a verdict row on the off seat", (T) => { insertAfter(T, "odin", (r) => r.event_kind === "sandbox.created", "grant.allowed", { grant_id: "x", class: "ssh-signing", enforcement_point: "ssh_signing", advisory: false }); }, "ssh-signing verdict row(s) at off"],
  ["the admission verdict relabelled ssh-signing", (T) => { findRow(T, "odin", (r) => r.event_kind === "grant.allowed" && r.payload.class === "ssh-admission").payload.class = "ssh-signing"; }, "ssh-signing verdict row(s) at off"],
  ["an admission-class verdict at the signing enforcement point", (T) => { findRow(T, "odin", (r) => r.event_kind === "grant.allowed" && r.payload.class === "ssh-admission").payload.enforcement_point = "ssh_signing"; }, "ssh-signing verdict row(s) at off"],
  ["an unnamed grant kind on the off seat", (T) => { findRow(T, "odin", (r) => r.event_kind === "grant.allowed" && r.payload.class === "ssh-admission").event_kind = "grant.observed"; }, "ssh-signing verdict row(s) at off"],
  ["key_covered present on the off seat", (T) => { findRow(T, "odin", (r) => served(r) && conn("c-clone")(r)).payload.key_covered = true; }, "the field must be ABSENT"],
  ["the odin boot at on", (T) => { for (const r of rowsOf(T, "odin")) if (r.event_kind === "grant.posture_resolved") r.payload.posture = "on"; }, "not off"],
  // F1.
  ["F1 boot inventory empty", (T) => { T[`${PREFIX}-f1-posture-resolved-mac-dev.json`] = []; }, "F1: no boot boundary before the seq-3 install"],
  ["F1 boot inventory not an array", (T) => { T[`${PREFIX}-f1-posture-resolved-mac-dev.json`] = {}; }, "F1 posture inventory: rows must be an array"],
  ["F1 boot boundary only after both installs", (T) => { f1(T, "posture-resolved-mac-dev.json")[0].sequence = 103258; }, "F1: no boot boundary before the seq-3 install"],
  ["F1 boot row relabelled", (T) => { f1(T, "posture-resolved-mac-dev.json")[0].event_kind = "grant.set_aging"; }, "F1 posture inventory: non-posture row"],
  ["F1 boot inventory descending", (T) => { f1(T, "posture-resolved-mac-dev.json").push({ sequence: 76129, event_kind: "grant.posture_resolved", payload: {} }); }, "F1 posture inventory: rows are not strictly ascending"],
  ["the seq-3 install row missing", (T) => { T[`${PREFIX}-f1-set-installed-mac-dev.jsonl`] = T[`${PREFIX}-f1-set-installed-mac-dev.jsonl`].split("\n").filter((l) => !l.includes('"seq":3')).join("\n"); }, "must carry seq 3 and seq 4"],
  ["the installs out of order", (T) => { T[`${PREFIX}-f1-set-installed-mac-dev.jsonl`] = T[`${PREFIX}-f1-set-installed-mac-dev.jsonl`].replace("76132", "203257"); }, "does not precede"],
  ["a boot between the installs", (T) => { f1(T, "posture-resolved-mac-dev.json").push({ sequence: 90000, event_kind: "grant.posture_resolved", payload: {} }); }, "boot(s) between"],
  ["seq 4 verified five records", (T) => { T[`${PREFIX}-f1-set-installed-mac-dev.jsonl`] = T[`${PREFIX}-f1-set-installed-mac-dev.jsonl`].replace('"records_verified":6', '"records_verified":5'); }, "records_verified 5, not 6"],
  ["seq 4 revoked something", (T) => { T[`${PREFIX}-f1-set-installed-mac-dev.jsonl`] = T[`${PREFIX}-f1-set-installed-mac-dev.jsonl`].replace(`${F1_ISSUED},"records_verified":6,"revoked_grant_ids":[]`, `${F1_ISSUED},"records_verified":6,"revoked_grant_ids":["x"]`); }, "revoked something"],
  ["verify-set-4 counts five", (T) => { f1(T, "verify-set-4.json").record_count = 5; }, "verify-set-4 record_count 5"],
  ["verify-set-4 issued_at differs from the install", (T) => { f1(T, "verify-set-4.json").issued_at_unix += 1; }, "!= the install row's"],
  ["thor facts' F1 issued_at differs", (T) => { facts_(T, "thor").f1_issued_at_unix += 1; findRow(T, "thor", (r) => r.event_kind === "grant.set_installed" && r.payload.seq === 4).payload.issued_at_unix += 1; }, "thor facts f1_issued_at_unix"],
  ["two signing records", (T) => { const v = f1(T, "verify-set-4.json"); v.records.push({ ...v.records[5], grant_id: "dup" }); }, "ssh-signing records in the seq-4 set, not 1"],
  ["the record's destinations differ from GitHub's", (T) => { const v = f1(T, "verify-set-4.json"); v.records[5].binding.dest_hostkey_fingerprints[0] = FRESH; facts_(T, "thor").seq4_binding.dest_hostkey_fingerprints[0] = FRESH; }, "!= GitHub's declared"],
  ["GitHub meta declares two keys", (T) => { delete f1(T, "github-meta.json").ssh_key_fingerprints.SHA256_RSA; }, "declares 2 fingerprints"],
  ["the record's key is not K", (T) => { const v = f1(T, "verify-set-4.json"); v.records[5].binding.key_fingerprints = [K2]; facts_(T, "thor").seq4_binding.key_fingerprints = [K2]; }, "is not thor's K"],
  ["the record's id differs from thor's facts", (T) => { f1(T, "verify-set-4.json").records[5].grant_id = "other"; }, "thor facts name"],
  ["thor's decoded binding differs from the verified record", (T) => { facts_(T, "thor").seq4_binding.users.push("root"); }, "seq4_binding != the verified record's binding"],
  ["the signing record on another seat", (T) => { f1(T, "verify-set-4.json").records[5].seat_device_uuid = "other"; }, "not the installing seat"],
  ["tag 98 at epoch 21", (T) => { f1(T, "tag98-after-mac-dev.json").installed_epoch = 21; }, "installed_epoch 21"],
  ["tag 98 with eight members", (T) => { f1(T, "tag98-after-mac-dev.json").members.pop(); }, "lists 8 members"],
  ["a cert expiring before the close window", (T) => { f1(T, "tag98-after-mac-dev.json").members[3].not_after = "2026-09-30T00:00:00Z"; }, "cert(s) not past"],
  ["the F1 sidecar leg mislabelled", (T) => { f1(T, "run.json").leg = "ceremony"; }, "F1 sidecar leg is"],
  // G3.
  ["G3 off samples missing", (T) => { delete g3_(T).samples_us.direct; }, "off direct samples missing"],
  ["G3 on n differs from off", (T) => { g3_(T).on.n = 29; }, "!= the off series'"],
  ["G3 off p95 edited (index 28: nearest-rank p95 at N = 30 is the second-largest)", (T) => { g3_(T).samples_us.brokered[28] = 99999; }, "the file's p95"],
  ["G3 on posture mislabelled", (T) => { g3_(T).on.posture = "audit"; }, "G3 on: posture is"],
  ["G3 on served rows short", (T) => { g3_(T).on.served_sshsig_rows = 29; }, "served sshsig rows 29"],
  ["G3 off delta edited", (T) => { g3_(T).delta_p95_us += 1; }, "G3 off: delta"],
  ["G3 on grant.allowed rows short", (T) => { g3_(T).on.grant_allowed_rows = 29; }, "grant.allowed rows 29"],
  ["G3 on two posture_resolved rows", (T) => { g3_(T).on.posture_resolved_rows = 2; }, "grant.posture_resolved rows, not 1"],
  ["G3 on without a grant id", (T) => { g3_(T).on.grant_id = ""; }, "G3 on: no grant_id"],
  ["G3 verdict cost edited", (T) => { g3_(T).verdict_cost_p95_us += 1; }, "G3 verdict cost"],
  ["G3 nextest without the PASS line", (T) => { T[`${PREFIX}-odin-g3-nextest.txt`] = T[`${PREFIX}-odin-g3-nextest.txt`].replace("PASS", "SKIP"); }, "no PASS line"],
  ["G3 nextest with a skip: line", (T) => { T[`${PREFIX}-odin-g3-nextest.txt`] += "skip: g3_brokered_sign_latency_vs_direct_upstream: no sshd\n"; }, "carries a skip: line"],
  ["G3 nextest with a skipping line", (T) => { T[`${PREFIX}-odin-g3-nextest.txt`] += "skipping g1_avf: LaunchRecipe failed\n"; }, "carries a skipping line"],
  ["G3 nextest with a FAIL line", (T) => { T[`${PREFIX}-odin-g3-nextest.txt`] += "        FAIL [  1.0s] (1/1) proxenos-daemon::integration other\n"; }, "carries a FAIL line"],
  ["G3 sidecar head abbreviated", (T) => { T[`${PREFIX}-odin-g3-run.json`].head = "fedcba9"; }, "sidecar head is not a full sha"],
  ["G3 sidecar samples knob differs", (T) => { T[`${PREFIX}-odin-g3-run.json`].knobs.PROXENOS_BASELINE_SAMPLES = 10; }, "samples knob 10"],
  ["G3 sidecar without g3.json", (T) => { T[`${PREFIX}-odin-g3-run.json`].evidence_files = ["g1.json"]; }, "does not list g3.json"],
  ["G3 host line empty", (T) => { T[`${PREFIX}-odin-g3-host.txt`] = "\n"; }, "G3 host line is empty"],
  // Pins.
  ["a pin's proof missing", (T) => { T[`${PREFIX}-pins.txt`] = T[`${PREFIX}-pins.txt`].replace(NEXTEST_ID, "deleted"); }, "ca45fe90 lacks proof run 82245a93"],
  ["a proof moved into another commit", (T) => { T[`${PREFIX}-pins.txt`] = T[`${PREFIX}-pins.txt`].replace("20260915-043418Z-43183-000000", "deleted") + "\n20260915-043418Z-43183-000000\n"; }, "a6898b0d lacks proof run"],
  ["a splice observation contradicted", (T) => { T[`${PREFIX}-pins.txt`] = T[`${PREFIX}-pins.txt`].replace("each red", "each green"); }, "ca45fe90 lacks image observation"],
  ["a pin occurring twice", (T) => { T[`${PREFIX}-pins.txt`] += T[`${PREFIX}-pins.txt`]; }, "must occur exactly once"],
  ["the pins transcript missing", (T) => { delete T[`${PREFIX}-pins.txt`]; }, "3.4 pins transcript missing"],
];

/** Edits to the assembled record line; each must be refused by `compare`. */
export const RECORD_MUTATIONS = [
  ...CRITERIA.map((id) => [`criterion ${id} deleted`, (r) => { r.criteria = r.criteria.filter((c) => c.id !== id); }, `missing required criterion ${id}`]),
  ["all criteria deleted", (r) => { r.criteria = []; }, "missing required criterion"],
  ["a criterion replaced", (r) => { r.criteria[0].id = "F1.replacement"; }, "unknown criterion id F1.replacement"],
  ["a duplicate criterion id", (r) => { r.criteria[1].id = r.criteria[0].id; }, "duplicate criterion id"],
  ["a pass flag flipped", (r) => { r.criteria.find((c) => c.id === "DOGFOOD.avf_on").pass = false; }, "pass is false, derived true"],
  ["the recorded row promoted to evaluated", (r) => { const c = r.criteria.find((c) => c.id === "CHECKPOINT.inputs"); c.status = "evaluated"; c.pass = true; }, "status is evaluated, not recorded"],
  ["prose disagreeing with the derivation", (r) => { const c = r.criteria.find((c) => c.id === "G4.denied_uncovered_destination"); c.actual = c.actual.replace("no_matching_grant", "grant_expired"); }, "G4.denied_uncovered_destination actual disagrees"],
  ["wrong host provenance", (r) => { r.host = "Windows"; }, "host disagrees"],
  ["pin prose contradicts the sidecars", (r) => { r.pin += " The tree was dirty."; }, "pin disagrees"],
  ["the verdict reworded", (r) => { r.verdict = "PASS"; }, "verdict"],
  ["the content root edited", (r) => { r.derivation.content_root = "0".repeat(64); }, "derivation disagrees"],
  ["the run id edited", (r) => { r.run_id = "M3.4-other"; }, "run_id"],
  ["the hypothesis edited", (r) => { r.hypothesis = "M3.3"; }, "hypothesis is"],
];

export const EXPECTED_MUTATIONS = 208;

export function selfTest() {
  const root = mkdtempSync(join(tmpdir(), "m34-"));
  const T = join(root, "t");
  const opts = { record: join(root, "record.jsonl"), transcripts: T };
  const build = (fixture) => { writeTranscripts(T, fixture); return derive(T); };
  try {
    const clean = build(syntheticTranscripts());
    if (clean.problems.length) throw new Error(`self-test: the clean fixture does not derive: ${JSON.stringify(clean.problems)}`);
    writeFileSync(opts.record, `${JSON.stringify(clean.record)}\n`);
    const p0 = validate(opts);
    if (p0.length) throw new Error(`self-test: the clean fixture failed: ${JSON.stringify(p0)}`);
    if (clean.record.criteria.length !== CRITERIA.length) throw new Error(`self-test: ${clean.record.criteria.length} criteria, not ${CRITERIA.length}`);
    if (clean.record.verdict.split(" ")[0] !== "PASS") throw new Error(`self-test: the clean verdict is ${clean.record.verdict}`);
    if (!SHA.test(clean.record.derivation.content_root.slice(0, 40))) throw new Error("self-test: no content root");
    if (!clean.record.run_id.includes("thor@0123456") || !clean.record.run_id.includes("g3@fedcba9")) throw new Error(`self-test: run_id ${clean.record.run_id}`);
    // The bracket: an unmet G3 is FINDINGS with pass false, still a valid record.
    {
      const fx = syntheticTranscripts();
      const g = fx[`${PREFIX}-odin-g3.json`];
      g.on.samples_us.brokered = g.on.samples_us.brokered.map((x) => x + 6000);
      const p = (v, q) => [...v].sort((a, b) => a - b)[Math.max(1, Math.ceil(q * v.length)) - 1];
      g.on.brokered = { p50: p(g.on.samples_us.brokered, 0.5), p95: p(g.on.samples_us.brokered, 0.95), max: Math.max(...g.on.samples_us.brokered), n: 30 };
      g.on.delta_p95_us = g.on.brokered.p95 - g.on.direct.p95;
      g.verdict_cost_p95_us = g.on.delta_p95_us - g.delta_p95_us;
      const { problems, record } = build(fx);
      if (problems.length) throw new Error(`self-test: the unmet-bracket fixture does not derive: ${JSON.stringify(problems)}`);
      if (record.criteria.find((c) => c.id === "G3.ratification").pass !== false || !record.verdict.startsWith("FINDINGS")) throw new Error(`self-test: an unmet G3 bracket must be FINDINGS with pass false, got ${record.verdict}`);
      // And the audit-step branch: a non-local backend with the step recorded passes.
      const fy = syntheticTranscripts();
      fy[`${PREFIX}-thor-backends.json`].push({ id: "b2", node: "thor", kind: "anthropic" });
      fy[`${PREFIX}-thor-facts.json`].audit_step = true;
      const r2 = build(fy);
      if (r2.problems.length) throw new Error(`self-test: the audit-step branch does not derive: ${JSON.stringify(r2.problems)}`);
    }
    let mutations = 0;
    for (const [label, edit, needle] of MUTATIONS) {
      const fx = syntheticTranscripts();
      edit(fx);
      const { problems } = build(fx);
      if (!problems.some((m) => m.includes(needle))) throw new Error(`self-test: ${label} was not refused by ${JSON.stringify(needle)} (problems: ${JSON.stringify(problems)})`);
      if (validate(opts).length === 0) throw new Error(`self-test: ${label} validated despite refused derivation`);
      mutations++;
    }
    build(syntheticTranscripts());
    for (const [label, edit, needle] of RECORD_MUTATIONS) {
      const r = structuredClone(clean.record);
      edit(r);
      writeFileSync(opts.record, `${JSON.stringify(r)}\n`);
      const problems = validate(opts);
      if (!problems.some((m) => m.includes(needle))) throw new Error(`self-test: ${label} was not refused by ${JSON.stringify(needle)} (problems: ${JSON.stringify(problems)})`);
      mutations++;
    }
    writeFileSync(opts.record, `${JSON.stringify(clean.record)}\n${JSON.stringify(clean.record)}\n`);
    if (!validate(opts).some((m) => m.includes("exactly one JSON line"))) throw new Error("self-test: a two-line record was not refused");
    mutations++;
    if (mutations !== EXPECTED_MUTATIONS) throw new Error(`self-test: ${mutations} mutations, expected ${EXPECTED_MUTATIONS}`);
    console.log(`self-test: the clean synthetic M3.4 transcript set assembles, validates (PASS; FINDINGS on an unmet G3 bracket; the audit-step branch), and ${mutations} mutations are refused`);
  } finally { rmSync(root, { recursive: true, force: true }); }
}

const isMain = process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) selfTest();
