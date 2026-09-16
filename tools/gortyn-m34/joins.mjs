#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/3.4 S9b — the chain-order join layer over a harvested audit log.
//
// The M3.4 legs are judged from `proxenos-test-client query-audit` rows
// (`harvest-m34.mjs` writes them as JSONL, one row per line:
// `{sequence, event_kind, actor_*, payload}`), and those rows carry NO
// cross-field key that ties a signature to the exec step that caused it or
// to the verdict row the plane wrote for it: a sandbox's `grant.*` rows
// carry no sandbox id, `agent.request` is written AFTER the upstream reply,
// and wall clocks differ between the host-side driver and the daemon. What
// the log DOES carry is order — `sequence` is a total order the daemon
// assigns as it appends — and the daemon's own append discipline: an exec
// step is bracketed by `sandbox.exec_started{argv_hash}` … `exec_completed |
// exec_failed{argv_hash}`; the signing path awaits its `grant.allowed |
// grant.denied` append BEFORE it appends the `agent.request` row it judged;
// a connection's `agent.connection_closed.requests` counts the rows it
// wrote. Every join here is on that order and nothing else (the 3.4 plan,
// lens 1). Each function returns plain data and THROWS on a shape it cannot
// join — the validator turns a throw into the criterion's red.
//
// Zero-dependency; node >= 18. Import-only; `--self-test` runs the canned
// positive and negative cases.

import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { fileURLToPath } from "node:url";

/** The kinds the m34 validator reads; a length-only stub for any of them
 *  is an unreadable harvest (the m24 rule), refused by name. */
export const M34_KINDS = [
  "agent.request", "agent.connection_closed",
  "grant.allowed", "grant.denied", "grant.posture_resolved", "grant.set_aging",
  "grant.set_installed", "grant.set_rejected", "mesh.snapshot_installed",
  "network.connection_attempted", "network.connection_allowed",
  "network.connection_denied", "network.connection_closed",
  "sandbox.created", "sandbox.create_failed", "sandbox.exec_started",
  "sandbox.exec_completed", "sandbox.exec_failed", "sandbox.signal_sent",
  "sandbox.destroyed", "sandbox.unexpected_termination",
  "sandbox.orphan_reconciled", "recipe.launched",
];

/** The rows that change WHAT the plane would answer: a G4 denial is only
 *  attributable to the destination when none of these sits between the two
 *  served controls around it. */
export const PLANE_CHANGE_KINDS = [
  "grant.set_installed", "grant.set_rejected", "grant.posture_resolved", "mesh.snapshot_installed",
];

const SSH_AGENTC_SIGN_REQUEST = 13;
const SSH_AGENTC_EXTENSION_SESSION_BIND = 27;

/** `argv_hash` as the daemon computes it: hex SHA-256 over argv joined by
 *  0x00 (`control_channel.rs sha256_argv_hash`). */
export function sha256nul(argv) {
  assert(Array.isArray(argv) && argv.every((a) => typeof a === "string"), "argv must be a list of strings");
  const h = createHash("sha256");
  argv.forEach((a, i) => { if (i > 0) h.update(Buffer.from([0])); h.update(a, "utf8"); });
  return h.digest("hex");
}

/** The rows in sequence order, each with a numeric `sequence`, a string
 *  `event_kind` and an object `payload`; refuses a duplicate or descending
 *  sequence (a harvest that lost its order proves nothing). */
export function orderedRows(rows) {
  assert(Array.isArray(rows), "rows must be an array");
  let last = -1;
  for (const r of rows) {
    assert(Number.isSafeInteger(r?.sequence) && r.sequence >= 0, `row without a sequence: ${JSON.stringify(r).slice(0, 120)}`);
    assert(typeof r.event_kind === "string", `row ${r.sequence} without an event_kind`);
    assert(r.payload != null && typeof r.payload === "object", `row ${r.sequence} without a payload`);
    assert(r.sequence > last, `rows are not strictly ascending at sequence ${r.sequence} (after ${last})`);
    last = r.sequence;
  }
  return rows;
}

/**
 * The exec brackets of a driver run, in step order. `steps` is the driver
 * record's `steps[]` (each with `argv`); the i-th bracket is the first
 * `sandbox.exec_started` for `sandboxId` with that step's `argv_hash` after
 * the previous bracket's end, closed by the next `exec_completed |
 * exec_failed` with the same hash. Identical steps hash identically, so
 * order is the disambiguation. A nonzero exit closes as `exec_failed`
 * (`reason: child_spawn`, `detail: exit_code=N`) — that IS a closed
 * bracket, recorded as `outcome: "failed"`.
 */
export function execBrackets(rows, sandboxId, steps) {
  orderedRows(rows);
  assert(Array.isArray(steps) && steps.length > 0, "steps must be a non-empty list");
  const execRows = rows.filter((r) => r.event_kind.startsWith("sandbox.exec_") && r.payload.sandbox_id === sandboxId);
  const brackets = [];
  let cursor = -1;
  steps.forEach((step, index) => {
    const hash = sha256nul(step.argv);
    const start = execRows.find((r) => r.sequence > cursor && r.event_kind === "sandbox.exec_started" && r.payload.argv_hash === hash);
    assert(start, `step ${index} (${JSON.stringify(step.argv.at(-1)).slice(0, 60)}): no sandbox.exec_started with argv_hash ${hash.slice(0, 12)}… after sequence ${cursor}`);
    const end = execRows.find((r) => r.sequence > start.sequence && (r.event_kind === "sandbox.exec_completed" || r.event_kind === "sandbox.exec_failed") && r.payload.argv_hash === hash);
    assert(end, `step ${index}: exec_started at ${start.sequence} never closed (no exec_completed/exec_failed with its hash)`);
    const nested = execRows.find((r) => r.sequence > start.sequence && r.sequence < end.sequence && r.event_kind === "sandbox.exec_started");
    assert(!nested, `step ${index}: another exec_started (${nested?.sequence}) sits inside the bracket ${start.sequence}..${end.sequence} — the driver runs steps one at a time`);
    brackets.push({
      index,
      argv_hash: hash,
      start_seq: start.sequence,
      end_seq: end.sequence,
      outcome: end.event_kind === "sandbox.exec_completed" ? "completed" : "failed",
      exit_code: end.event_kind === "sandbox.exec_completed" ? end.payload.exit_code : exitCodeOfFailure(end.payload),
    });
    cursor = end.sequence;
  });
  return brackets;
}

function exitCodeOfFailure(payload) {
  const m = /^exit_code=(-?\d+)$/.exec(payload?.detail ?? "");
  return m ? Number(m[1]) : null;
}

/** The rows with `lo < sequence < hi`. */
export function between(rows, lo, hi) {
  return rows.filter((r) => r.sequence > lo && r.sequence < hi);
}

/**
 * The agent connections of a sandbox: every `agent.request` grouped by
 * `connection_id`, with its `agent.connection_closed`. The close row's
 * `requests` must equal the request rows harvested for it (a lost row is a
 * refusal, not a gap), and a close by `sandbox_closed` means the sandbox
 * was torn down under the connection — its rows cannot be judged as a
 * complete conversation. `requireClosed = false` admits a still-open
 * connection (the count is then unproven and reported as such).
 */
export function connections(rows, sandboxId, { requireClosed = true } = {}) {
  orderedRows(rows);
  const byId = new Map();
  for (const r of rows) {
    if (r.event_kind !== "agent.request" || r.payload.sandbox_id !== sandboxId) continue;
    const id = r.payload.connection_id;
    assert(typeof id === "string" && id !== "", `agent.request at ${r.sequence} carries no connection_id`);
    if (!byId.has(id)) byId.set(id, { connection_id: id, requests: [], closed: null });
    byId.get(id).requests.push(r);
  }
  for (const r of rows) {
    if (r.event_kind !== "agent.connection_closed" || r.payload.sandbox_id !== sandboxId) continue;
    const c = byId.get(r.payload.connection_id) ?? { connection_id: r.payload.connection_id, requests: [], closed: null };
    assert(c.closed == null, `connection ${c.connection_id} closed twice (${c.closed?.sequence}, ${r.sequence})`);
    c.closed = r;
    byId.set(c.connection_id, c);
  }
  const out = [];
  for (const c of byId.values()) {
    if (c.closed == null) {
      assert(!requireClosed, `connection ${c.connection_id}: no agent.connection_closed row (${c.requests.length} requests harvested)`);
      out.push({ ...c, proven_complete: false });
      continue;
    }
    assert(c.closed.payload.reason !== "sandbox_closed", `connection ${c.connection_id} closed by sandbox_closed — torn down under it, not a complete conversation`);
    assert(c.closed.payload.requests === c.requests.length, `connection ${c.connection_id}: close row counts ${c.closed.payload.requests} requests, ${c.requests.length} harvested (a lost row)`);
    for (const r of c.requests) assert(r.sequence < c.closed.sequence, `connection ${c.connection_id}: request ${r.sequence} after its close ${c.closed.sequence}`);
    out.push({ ...c, proven_complete: true });
  }
  return out.sort((a, b) => (a.requests[0]?.sequence ?? a.closed.sequence) - (b.requests[0]?.sequence ?? b.closed.sequence));
}

/** The sign rows (type 13) of a connection, served or refused. */
export function signRows(connection) {
  return connection.requests.filter((r) => r.payload.message_type === SSH_AGENTC_SIGN_REQUEST);
}

/** The served type-27 session-bind row of a connection, if any. */
export function bindRow(connection) {
  return connection.requests.find((r) => r.payload.message_type === SSH_AGENTC_EXTENSION_SESSION_BIND && r.payload.outcome === "served") ?? null;
}

/**
 * Pair every sign row of a connection with the ssh-signing verdict row
 * written for it: the ONE `grant.allowed | grant.denied {class
 * ssh-signing}` whose sequence lies strictly between the connection's
 * previous request row (or its served bind row, whichever is later — a
 * verdict is never written before the bind that proves the destination)
 * and the sign row. The daemon awaits the verdict append before the
 * request append, so the pair is adjacent; zero candidates means no
 * verdict was written (posture off, or a pre-check refusal — which is
 * exactly what a G4 criterion must NOT accept as "the verdict refused
 * it"), two means concurrent signs interleaved and the pairing is not
 * provable. A candidate must also fit NO OTHER sign window anywhere in
 * this seat's boot, including sandboxes outside the evaluated launches.
 * A connection-local search alone can lend one verdict to two signs.
 * Returns `[{sign, grant, lower_seq}]` with `grant: null` for a
 * sign that no verdict row precedes; the caller decides which is a red.
 */
export function pairGrantToSign(rows, connection) {
  orderedRows(rows);
  const previous = new Map();
  const windows = [];
  let boot = -1;
  for (const r of rows) {
    if (r.event_kind === "grant.posture_resolved") {
      boot = r.sequence;
      previous.clear();
    }
    if (r.event_kind !== "agent.request") continue;
    const key = JSON.stringify([r.payload.sandbox_id, r.payload.connection_id]);
    if (r.payload.message_type === SSH_AGENTC_SIGN_REQUEST) windows.push({ sign: r, lower: previous.get(key) ?? boot });
    previous.set(key, r.sequence);
  }
  const pairs = [];
  for (const sign of signRows(connection)) {
    const window = windows.find((w) => w.sign.sequence === sign.sequence);
    assert(window, `sign ${sign.sequence} is not in the seat harvest`);
    const { lower } = window;
    const candidates = between(rows, lower, sign.sequence).filter(
      (r) => (r.event_kind === "grant.allowed" || r.event_kind === "grant.denied") && r.payload.class === "ssh-signing",
    );
    assert(candidates.length <= 1, `sign ${sign.sequence}: ${candidates.length} ssh-signing verdict rows between ${lower} and it (${candidates.map((c) => c.sequence).join(",")}) — the pairing is not provable`);
    const grant = candidates[0] ?? null;
    if (grant) {
      const competitors = windows.filter((w) => w.sign.sequence !== sign.sequence && w.lower < grant.sequence && grant.sequence < w.sign.sequence);
      assert(competitors.length === 0, `sign ${sign.sequence}: verdict ownership is ambiguous — grant ${grant.sequence} also fits sign(s) ${competitors.map((w) => w.sign.sequence).join(",")}`);
    }
    if (grant && grant.event_kind === "grant.allowed" && sign.payload.grant_id) {
      assert(grant.payload.grant_id === sign.payload.grant_id, `sign ${sign.sequence}: grant.allowed at ${grant.sequence} names ${grant.payload.grant_id}, the row names ${sign.payload.grant_id}`);
    }
    if (grant && grant.event_kind === "grant.denied" && sign.payload.outcome === "refused") {
      assert(grant.payload.reason === sign.payload.reason, `sign ${sign.sequence}: grant.denied at ${grant.sequence} says ${grant.payload.reason}, the row says ${sign.payload.reason}`);
    }
    pairs.push({ sign, grant, lower_seq: lower });
  }
  return pairs;
}

/**
 * The egress chains of a sandbox to `host:port`: each
 * `network.connection_attempted` with its `allowed | denied` and `closed`
 * rows by `payload.event_id` (the only key those thin rows carry). A chain
 * "reached" its destination only through what happened INSIDE it — the
 * `allowed` row is written before the dial — so the caller pairs a chain
 * with the agent connection it encloses (a VERIFIED bind row between the
 * attempt and the close is the proof the container answered).
 */
export function connectChains(rows, sandboxId, host, port) {
  orderedRows(rows);
  const chains = [];
  for (const a of rows) {
    if (a.event_kind !== "network.connection_attempted" || a.payload.sandbox_id !== sandboxId) continue;
    if (a.payload.destination_host !== host || a.payload.destination_port !== port) continue;
    const id = a.payload.event_id;
    assert(typeof id === "string" && id !== "", `attempt at ${a.sequence} carries no event_id`);
    const later = rows.filter((r) => r.sequence > a.sequence && r.payload.event_id === id);
    const allowed = later.find((r) => r.event_kind === "network.connection_allowed") ?? null;
    const denied = later.find((r) => r.event_kind === "network.connection_denied") ?? null;
    const closed = later.find((r) => r.event_kind === "network.connection_closed") ?? null;
    assert(!(allowed && denied), `chain ${id}: both allowed (${allowed?.sequence}) and denied (${denied?.sequence})`);
    chains.push({
      event_id: id,
      protocol: a.payload.protocol,
      attempted_seq: a.sequence,
      verdict: allowed ? "allowed" : denied ? "denied" : null,
      verdict_seq: (allowed ?? denied)?.sequence ?? null,
      denial_reason: denied?.payload.denial_reason ?? null,
      closed_seq: closed?.sequence ?? null,
      bytes_uploaded: closed?.payload.bytes_uploaded ?? null,
      bytes_downloaded: closed?.payload.bytes_downloaded ?? null,
      clean_close: closed?.payload.clean_close ?? null,
    });
  }
  return chains;
}

/** The connections (from `connections()`) whose rows all lie inside a
 *  chain's `attempted_seq .. closed_seq` window. */
export function connectionsInsideChain(chain, conns) {
  assert(chain.closed_seq != null, `chain ${chain.event_id} never closed — no window to enclose a connection`);
  return conns.filter((c) => {
    const seqs = [...c.requests.map((r) => r.sequence), ...(c.closed ? [c.closed.sequence] : [])];
    return seqs.length > 0 && seqs.every((s) => s > chain.attempted_seq && s < chain.closed_seq);
  });
}

/** The boot boundaries: every `grant.posture_resolved` row (one per boot,
 *  in every posture), in order. */
export function bootBoundaries(rows) {
  orderedRows(rows);
  return rows.filter((r) => r.event_kind === "grant.posture_resolved");
}

/** No plane-changing row strictly between `lo` and `hi` — so what the
 *  plane answered at `hi` it would also have answered at `lo`. Returns the
 *  offending rows (empty = the window is quiet). */
export function planeChangesBetween(rows, lo, hi) {
  return between(rows, lo, hi).filter((r) => PLANE_CHANGE_KINDS.includes(r.event_kind));
}

/** The `agent.request` rows for `sandboxId` whose sequence lies inside a
 *  bracket (or any `{start_seq, end_seq}` window). */
export function rowsInside(rows, bracket, predicate = () => true) {
  return between(rows, bracket.start_seq, bracket.end_seq).filter(predicate);
}

// --- self-test --------------------------------------------------------------

function row(sequence, event_kind, payload) {
  return { sequence, event_kind, payload };
}

/** A canned dogfood-shaped log: one sandbox, two exec steps (the second
 *  failing), one github chain enclosing a bound connection with an
 *  identities request and a served sign preceded by its grant.allowed,
 *  then a G4-shaped chain whose sign is refused with an adjacent
 *  grant.denied. */
export function syntheticRows() {
  const sb = "sb-1";
  const s1 = ["/bin/sh", "-c", "git clone x"];
  const s2 = ["/bin/sh", "-c", "ssh -p 2222 git@localhost true"];
  return [
    row(10, "grant.posture_resolved", { posture: "on", max_set_staleness_secs: 7776000, subject_user: "u" }),
    row(11, "grant.set_installed", { seq: 4, records_verified: 6 }),
    row(12, "sandbox.created", { sandbox_id: sb, kind: "native_macos_vm" }),
    row(13, "sandbox.exec_started", { sandbox_id: sb, argv_hash: sha256nul(s1) }),
    row(14, "network.connection_attempted", { sandbox_id: sb, destination_host: "github.com", destination_port: 22, protocol: "ssh", event_id: "e-1" }),
    row(15, "network.connection_allowed", { event_id: "e-1", policy_capability_id: "cap" }),
    row(16, "agent.request", { sandbox_id: sb, connection_id: "c-1", message_type: 27, outcome: "served", bind_attempt: "verified", destination_fingerprint: "SHA256:gh" }),
    row(17, "agent.request", { sandbox_id: sb, connection_id: "c-1", message_type: 11, outcome: "served", identities_answered: 1 }),
    row(18, "grant.allowed", { grant_id: "G", class: "ssh-signing", enforcement_point: "ssh_signing", counted: false, advisory: false }),
    row(19, "agent.request", { sandbox_id: sb, connection_id: "c-1", message_type: 13, outcome: "served", sign_kind: "userauth", grant_id: "G", posture: "on", key_covered: true, bound_by: "both", destination_fingerprint: "SHA256:gh" }),
    row(20, "agent.connection_closed", { sandbox_id: sb, connection_id: "c-1", reason: "eof", requests: 3 }),
    row(21, "network.connection_closed", { event_id: "e-1", bytes_uploaded: 10, bytes_downloaded: 20, clean_close: true }),
    row(22, "sandbox.exec_completed", { sandbox_id: sb, argv_hash: sha256nul(s1), exit_code: 0 }),
    row(23, "sandbox.exec_started", { sandbox_id: sb, argv_hash: sha256nul(s2) }),
    row(24, "network.connection_attempted", { sandbox_id: sb, destination_host: "localhost", destination_port: 2222, protocol: "ssh", event_id: "e-2" }),
    row(25, "network.connection_allowed", { event_id: "e-2", policy_capability_id: "cap" }),
    row(26, "agent.request", { sandbox_id: sb, connection_id: "c-2", message_type: 27, outcome: "served", bind_attempt: "verified", destination_fingerprint: "SHA256:fresh" }),
    row(27, "grant.denied", { reason: "no_matching_grant", class: "ssh-signing", enforcement_point: "ssh_signing", advisory: false }),
    row(28, "agent.request", { sandbox_id: sb, connection_id: "c-2", message_type: 13, outcome: "refused", reason: "no_matching_grant", sign_kind: "userauth", posture: "on", key_covered: true, bound_by: "both", destination_fingerprint: "SHA256:fresh" }),
    row(29, "agent.connection_closed", { sandbox_id: sb, connection_id: "c-2", reason: "eof", requests: 2 }),
    row(30, "network.connection_closed", { event_id: "e-2", bytes_uploaded: 5, bytes_downloaded: 6, clean_close: true }),
    row(31, "sandbox.exec_failed", { sandbox_id: sb, argv_hash: sha256nul(s2), reason: "child_spawn", detail: "exit_code=255" }),
    row(32, "sandbox.destroyed", { sandbox_id: sb, reason: "recipe launch --exec driver finished" }),
  ];
}

export const SYNTHETIC_STEPS = [
  { argv: ["/bin/sh", "-c", "git clone x"] },
  { argv: ["/bin/sh", "-c", "ssh -p 2222 git@localhost true"] },
];

function selfTest() {
  let checks = 0;
  const ok = (cond, what) => { assert(cond, what); checks++; };
  const refuses = (fn, needle) => {
    let threw = null;
    try { fn(); } catch (e) { threw = e.message; }
    assert(threw != null && threw.includes(needle), `expected a refusal mentioning ${JSON.stringify(needle)}, got ${JSON.stringify(threw)}`);
    checks++;
  };
  const rows = syntheticRows();
  const sb = "sb-1";

  // sha256nul: the daemon's NUL-joined digest, not space- or JSON-joined.
  ok(sha256nul(["a", "b"]) === createHash("sha256").update("a\0b").digest("hex"), "sha256nul joins by 0x00");
  ok(sha256nul(["a", "b"]) !== sha256nul(["a b"]), "a space is not a NUL");
  refuses(() => sha256nul("a b"), "list of strings");

  // Brackets, in order; the failed step is a closed bracket with its exit.
  const br = execBrackets(rows, sb, SYNTHETIC_STEPS);
  ok(br.length === 2 && br[0].start_seq === 13 && br[0].end_seq === 22 && br[0].outcome === "completed" && br[0].exit_code === 0, "bracket 0");
  ok(br[1].start_seq === 23 && br[1].end_seq === 31 && br[1].outcome === "failed" && br[1].exit_code === 255, "bracket 1 (exec_failed carries the exit)");
  refuses(() => execBrackets(rows, sb, [SYNTHETIC_STEPS[1], SYNTHETIC_STEPS[0]]), "no sandbox.exec_started");
  refuses(() => execBrackets(rows.filter((r) => r.sequence !== 22), sb, SYNTHETIC_STEPS), "never closed");
  refuses(() => execBrackets(rows, "other", SYNTHETIC_STEPS), "no sandbox.exec_started");
  {
    const nested = [...rows, row(15.5, "sandbox.exec_started", { sandbox_id: sb, argv_hash: "zz" })].sort((a, b) => a.sequence - b.sequence);
    // A fractional sequence is not a real one — orderedRows refuses it before the nesting check.
    refuses(() => execBrackets(nested, sb, SYNTHETIC_STEPS), "without a sequence");
    const nested2 = rows.map((r) => (r.sequence === 17 ? row(17, "sandbox.exec_started", { sandbox_id: sb, argv_hash: "zz" }) : r));
    refuses(() => execBrackets(nested2, sb, SYNTHETIC_STEPS), "sits inside the bracket");
  }
  refuses(() => orderedRows([row(2, "x", {}), row(2, "x", {})]), "not strictly ascending");

  // Connections: complete, counted, ordered.
  const conns = connections(rows, sb);
  ok(conns.length === 2 && conns[0].connection_id === "c-1" && conns[0].requests.length === 3 && conns[0].proven_complete, "c-1 complete");
  ok(bindRow(conns[0])?.sequence === 16 && signRows(conns[0]).length === 1, "c-1 bind + sign");
  refuses(() => connections(rows.filter((r) => r.sequence !== 17), sb), "a lost row");
  refuses(() => connections(rows.map((r) => (r.sequence === 20 ? row(20, "agent.connection_closed", { ...r.payload, reason: "sandbox_closed" }) : r)), sb), "sandbox_closed");
  refuses(() => connections(rows.filter((r) => r.sequence !== 20), sb), "no agent.connection_closed");
  ok(connections(rows.filter((r) => r.sequence !== 20), sb, { requireClosed: false }).find((c) => c.connection_id === "c-1").proven_complete === false, "open connection admitted when asked, unproven");

  // Grant ↔ sign adjacency.
  const p1 = pairGrantToSign(rows, conns[0]);
  ok(p1.length === 1 && p1[0].grant?.sequence === 18 && p1[0].sign.sequence === 19 && p1[0].lower_seq === 17, "served sign paired with its grant.allowed");
  const p2 = pairGrantToSign(rows, conns[1]);
  ok(p2[0].grant?.sequence === 27 && p2[0].grant.event_kind === "grant.denied" && p2[0].lower_seq === 26, "refused sign paired with its grant.denied");
  ok(pairGrantToSign(rows.filter((r) => r.sequence !== 18), connections(rows.filter((r) => r.sequence !== 18), sb)[0])[0].grant === null, "no verdict row → null, not a guess");
  refuses(() => pairGrantToSign(rows.map((r) => (r.sequence === 18 ? row(18, "grant.allowed", { ...r.payload, grant_id: "OTHER" }) : r)), conns[0]), "names OTHER");
  refuses(() => pairGrantToSign(rows.map((r) => (r.sequence === 27 ? row(27, "grant.denied", { ...r.payload, reason: "grant_expired" }) : r)), conns[1]), "says grant_expired");
  {
    // Two verdict rows in one window: not provable.
    const dup = rows.flatMap((r) => (r.sequence === 18 ? [row(17.5, "grant.allowed", r.payload), r] : [r]));
    refuses(() => pairGrantToSign(dup, conns[0]), "without a sequence");
    // Shift everything from 18 up by one and put a second verdict row at 18.
    const dup2 = [
      ...rows.filter((r) => r.sequence < 18),
      row(18, "grant.allowed", { grant_id: "G", class: "ssh-signing" }),
      ...rows.filter((r) => r.sequence >= 18).map((r) => row(r.sequence + 1, r.event_kind, r.payload)),
    ];
    refuses(() => pairGrantToSign(dup2, connections(dup2, sb)[0]), "not provable");
  }

  // One verdict cannot belong to another sign, even outside this sandbox.
  for (const kind of ["grant.allowed", "grant.denied"]) {
    for (const order of ["before", "after"]) {
      const interleaved = structuredClone(rows);
      const i = interleaved.findIndex((r) => r.event_kind === kind);
      const judged = interleaved[i + 1];
      const extra = structuredClone(judged);
      extra.payload.sandbox_id = "sb-other";
      // Deliberately reuse the connection id: sandbox identity is part of
      // the key, and foreign launches must participate in ownership checks.
      const prior = row(0, "agent.request", { ...extra.payload, message_type: 11 });
      interleaved.splice(i, 0, prior);
      interleaved.splice(interleaved.indexOf(judged) + (order === "after" ? 1 : 0), 0, extra);
      interleaved.forEach((r, j) => { r.sequence = 10 + j; });
      const target = connections(interleaved, sb).find((c) => c.connection_id === judged.payload.connection_id);
      refuses(() => pairGrantToSign(interleaved, target), "verdict ownership is ambiguous");
    }
  }

  // The egress chain and what it encloses.
  const gh = connectChains(rows, sb, "github.com", 22);
  ok(gh.length === 1 && gh[0].verdict === "allowed" && gh[0].closed_seq === 21 && gh[0].bytes_downloaded === 20, "github chain");
  ok(connectionsInsideChain(gh[0], conns).map((c) => c.connection_id).join() === "c-1", "c-1 inside the github chain");
  const g4 = connectChains(rows, sb, "localhost", 2222);
  ok(g4.length === 1 && connectionsInsideChain(g4[0], conns)[0].connection_id === "c-2", "c-2 inside the G4 chain");
  ok(connectChains(rows, sb, "github.com", 443).length === 0, "no 443 chain");
  refuses(() => connectChains([...rows, row(33, "network.connection_denied", { event_id: "e-1", denial_reason: "x" })], sb, "github.com", 22), "both allowed");
  refuses(() => connectionsInsideChain({ event_id: "e", attempted_seq: 1, closed_seq: null }, conns), "never closed");

  // Boot boundaries and plane quiet windows.
  ok(bootBoundaries(rows).map((r) => r.sequence).join() === "10", "one boot");
  ok(planeChangesBetween(rows, 12, 32).length === 0, "quiet between the sandbox's create and destroy");
  ok(planeChangesBetween(rows, 10, 12).map((r) => r.sequence).join() === "11", "the install sits before the sandbox");
  ok(rowsInside(rows, br[0], (r) => r.event_kind === "agent.request" && r.payload.message_type === 13).length === 1, "one sign inside bracket 0");

  console.log(`joins self-test: ${checks} checks, OK`);
}

const isMain = process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1];
if (isMain) {
  if (process.argv[2] === "--self-test") selfTest();
  else { console.error("usage: joins.mjs --self-test  (import-only otherwise)"); process.exit(2); }
}
