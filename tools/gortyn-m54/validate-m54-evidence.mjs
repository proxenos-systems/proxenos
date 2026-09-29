#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/5.4 S4b — the M5.4 validator: every case of the two live legs
// (P5-11) and the live cap measurement (P5-7's clause 2) re-derives from the
// committed transcripts. Modes:
//
//   node tools/gortyn-m54/validate-m54-evidence.mjs --assemble --rev <sha>
//       run every check and print the `derivation` keys this tool owns, for
//       the referenced-record stub (`tools/evidence/evidence.mjs build`);
//   node tools/gortyn-m54/validate-m54-evidence.mjs
//       re-derive and compare, key by key, with `results/M5.4.jsonl`;
//   node tools/gortyn-m54/validate-m54-evidence.mjs --self-test
//       the baseline passes, and each escape-table mutation turns ITS check
//       red (README.md has the table).
//
// Case assertions read the HARVESTS (one contiguous audit page per seat) and
// the drivers' raw records; driver success flags are sanity checks, not proof
// of the cases. Joins never compare clocks across machines:
//   - a driver step binds to its exec rows by `argv_hash`, which is
//     sha256(argv joined by NUL) — so a CONNECT belongs to the step whose
//     exec window (on the dialer's own chain) contains it;
//   - a CONNECT's rows join by `event_id`;
//   - the dialer's `ssh.stream_closed` flow row joins its CONNECT by the
//     sandbox and the byte counts, and the target's served flow row joins
//     the dialer's by the byte counts, monotonically in sequence order. The
//     target attributes a stream by DEVICE only (by design), so its
//     admission rows are indistinguishable per stream: each matched close
//     claims one earlier admission for its dialer, and every claimed
//     admission must name the renewal the installed grant set binds.
// The one wall-clock difference taken (leg B's armed window) is on ONE
// seat's clock.
//
// Numbers are integers and strings only, so the record's raw-text round trip
// is byte-stable (tools/evidence/README.md). Zero-dependency; node >= 18.

import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..");
const TRANSCRIPTS = join(REPO, "docs/prds/gortyn/results/transcripts");
const RECORD = join(REPO, "docs/prds/gortyn/results/M5.4.jsonl");

// The fielded head: every leg ran on its build, and the record's pin proves
// no code changed between it and the record's rev.
const LEGS_HEAD = "7d72e465";
// P5-7: the static read at eb3f8b42 said remote-gate holds ONE `.mesh` stream
// at a time; a live peak above it re-opens the cap's number (clause 2).
const CAP_PEAK_BOUND = 1;
// invariants §Capabilities: a fresh owner session's capabilities_issued.
const STANDING_OWNER_SET = 7;
// R1 — the operator's ruling (2026-09-28, the S4b plan): a failed
// recorded-only read (decision 12's optional `$HOME` alias) is a FINDING, not
// a recorded negative. Q14 pre-registered "a recorded-only read fails" as a
// FINDINGS trigger; this is that ruling, kept as data.
const RECORDED_READ_FAILURE_IS_FINDING = true;
// The code paths whose diff since LEGS_HEAD must be empty. `proto/` is judged
// separately: P5-10 lands a comment-only mirror edit in proto/ipc.proto (R3).
const CODE_PATHS = ["crates", "app", "Cargo.lock", "Cargo.toml", "assets"];

const SEATS = {
  "mac-dev": "47a22b92-ecae-4dfc-8e0b-028ea98c47c9",
  "odin-dev": "c41d6486-5f89-4b3e-9e51-357baef8e1da",
  frigg: "6060a0f4-f377-446e-bf5f-0258acbb48f4",
  fulla: "9b412944-0cff-47cc-a1d8-9da529b81d41",
};
const mesh = (seat) => `${SEATS[seat]}.mesh`;

// Each driver step, in order: its case label and a marker its argv carries.
const STEPS = {
  a1: [["preflight", "== preflight"], ["allowed", "== a1-allowed:"], ["undeclared", "== a1-undeclared:"],
    ["root", "== a1-root:"], ["ungranted_user", "== a1-ungranted-user:"], ["cap", "== the cap"],
    ["alias_home", "== alias hypothesis"]],
  a1b: [["alias_home_root", "== where OpenSSH looks"]],
  a1c: [["alias_F_include", "== -F with the alias FIRST"]],
  a1g: [["remote_gate", "== remote-gate fast from the sandbox"]],
  a2: [["pins_in_guest", "== known_hosts files: fulla lines"], ["unpinned", "== a2-unpinned:"]],
  b1: [["preflight", "== preflight"], ["allowed", "== b1-allowed:"], ["refused", "== b1-refused:"]],
};
const RUNS = { a1: "a", a1b: "a", a1c: "a", a1g: "a", a2: "a", b1: "b" };

// The keys of `derivation` this tool owns; every other key is author prose.
const DERIVED_KEYS = ["harvests", "leg_a", "cap_peak", "leg_b", "recorded_reads", "remote_linux_measured", "code_diff_since_legs"];

function verdictFrom(checks, peak, failedReads) {
  if (checks.some((c) => !c.ok && c.kind === "evidence")) return "UNDETERMINED";
  if (checks.some((c) => !c.ok && c.kind === "case")) return "FAIL";
  return peak > CAP_PEAK_BOUND || (RECORDED_READ_FAILURE_IS_FINDING && failedReads.length) ? "FINDINGS" : "PASS";
}

// ------------------------------------------------------------------ inputs

export function loadInputs(dir = TRANSCRIPTS) {
  const text = (name) => readFileSync(join(dir, name), "utf8");
  const jsonl = (name) => text(name).split("\n").filter(Boolean).map((l) => JSON.parse(l));
  const runs = {};
  for (const [run, leg] of Object.entries(RUNS)) runs[run] = JSON.parse(text(`M5.4-${leg}-run-${run}.json`));
  const names = [
    "M5.4-a-bookmarks.txt", "M5.4-b-bookmarks.txt", "M5.4-a-a2-pins.txt", "M5.4-a-host-control-p54probe.txt",
    "M5.4-a-mac-dev-proxd-log-slice.txt", "M5.4-a-a1g-concurrency.txt", "M5.4-a-a1g-net-rows.json",
    "M5.4-a-recipes.txt", "M5.4-b-run-prearm.txt", "M5.4-b-run-prearm.err", "M5.4-b-prearm-posture.txt",
    "M5.4-b-arm.txt", "M5.4-b-disarm.txt", "M5.4-b-lock.txt",
    "M5.4-remote-linux-nextest.log", "M5.4-remote-linux-measure.txt", "M5.4-remote-linux-manifest-7d72e465.sha256",
    "M5.4-remote-linux-remote-gate-full-7d72e465.log",
  ];
  return {
    harvest: Object.fromEntries(Object.keys(SEATS).map((s) => [s, jsonl(`M5.4-harvest-${s}.jsonl`)])),
    runs,
    recipes: {
      a: JSON.parse(text("M5.4-a-recipe-gortyn-5.4-leg-a.json")),
      a2: JSON.parse(text("M5.4-a-recipe-gortyn-5.4-leg-a-unpinned.json")),
      b: JSON.parse(text("M5.4-b-recipe-gortyn-5.4-leg-b.json")),
    },
    sidecar: JSON.parse(text("M5-ops-sidecar.json")).leg_block,
    text: Object.fromEntries(names.map((n) => [n, text(n)])),
  };
}

// ------------------------------------------------------------------ helpers

const sha256 = (s) => createHash("sha256").update(s).digest("hex");

function isoNs(ts) {
  const m = /^(\d{4}-\d{2}-\d{2}T\d{2}:\d{2}:\d{2})(?:\.(\d{1,9}))?Z$/.exec(ts);
  if (!m) throw new Error(`not an RFC 3339 Z timestamp: ${ts}`);
  return BigInt(Date.parse(`${m[1]}Z`)) * 1_000_000n + BigInt((m[2] ?? "").padEnd(9, "0"));
}

function bookmarks(text) {
  // The last line per seat wins: leg A's first mac-dev read hit the 10 000-row
  // page cap and was superseded by the floor-based line below it.
  const out = {};
  for (const line of text.split("\n")) {
    const m = /^(\S+)\s+(\{.*\})\s*$/.exec(line);
    if (m) out[m[1]] = JSON.parse(m[2]);
  }
  return out;
}

function stepOutput(step) {
  const dec = (b) => (b ? Buffer.from(b, "base64").toString("utf8") : "");
  return dec(step.stdout_base64) + dec(step.stderr_base64);
}

function execWindow(rows, sandbox, argv) {
  const hash = sha256(argv.join("\0"));
  const of = (kind) => rows.filter((r) => r.event_kind === kind && r.actor_sandbox === sandbox && r.payload.argv_hash === hash);
  const started = of("sandbox.exec_started");
  if (started.length !== 1) return null;
  const done = of("sandbox.exec_completed").find((r) => r.sequence > started[0].sequence);
  return done ? { started: started[0].sequence, completed: done.sequence, exit_code: done.payload.exit_code } : null;
}

function connectsIn(rows, sandbox, lo, hi) {
  return rows
    .filter((r) => r.event_kind === "network.connection_attempted" && r.actor_sandbox === sandbox && r.sequence > lo && r.sequence < hi)
    .map((a) => {
      const id = a.payload.event_id;
      const of = (kind) => rows.filter((r) => r.event_kind === kind && r.payload.event_id === id);
      const [allowed, denied, closed] = [of("network.connection_allowed"), of("network.connection_denied"), of("network.connection_closed")];
      return {
        event_id: id, attempted: a.sequence, host: a.payload.destination_host, port: a.payload.destination_port,
        allowed: allowed[0]?.sequence ?? null, denied: denied[0]?.sequence ?? null, reason: denied[0]?.payload.denial_reason ?? null,
        closed: closed[0]?.sequence ?? null, up: closed[0]?.payload.bytes_uploaded ?? null, down: closed[0]?.payload.bytes_downloaded ?? null,
        clean: closed[0]?.payload.clean_close ?? null, duration_ms: closed[0]?.payload.duration_ms ?? null,
        single: allowed.length <= 1 && denied.length <= 1 && closed.length <= 1 && allowed.length + denied.length === 1,
      };
    });
}

function refusal(c) {
  return { attempted: c.attempted, denied: c.denied, reason: c.reason, host: c.host };
}

// The rows a stream leaves on its dialer, joined without clocks (header).
function dialerStream(rows, sandbox, c, until, targetUuid, usedFlows) {
  const agent = rows.filter((r) => r.event_kind === "agent.request" && r.actor_sandbox === sandbox && r.sequence > c.allowed && r.sequence < until);
  const grants = rows.filter((r) => (r.event_kind === "grant.allowed" || r.event_kind === "grant.denied") && r.actor_sandbox === sandbox && r.sequence > c.allowed && r.sequence < until);
  // The flow pump may land after exec_completed (as it does at 390486),
  // but a later CONNECT after this close ends an unambiguous local join.
  // Do not borrow an equal-byte flow from a subsequent login.
  const nextAttempt = rows.find((r) => r.event_kind === "network.connection_attempted" && r.actor_sandbox === sandbox && r.sequence > c.closed)?.sequence ?? Infinity;
  const complete = c.single && c.allowed !== null && c.closed !== null && c.attempted < c.allowed && c.allowed < c.closed;
  const flow = !complete ? undefined : rows.find((r) => r.event_kind === "ssh.stream_closed" && r.actor_sandbox === sandbox && !usedFlows.has(r.sequence)
    && r.payload.direction === "dialed" && r.payload.peer_device_uuid === targetUuid
    && r.payload.bytes_up === c.up && r.payload.bytes_down === c.down && r.sequence > c.closed && r.sequence < nextAttempt);
  if (flow) usedFlows.add(flow.sequence);
  const sign = agent.find((r) => r.payload.message_type === 13);
  return {
    attempted: c.attempted, allowed: c.allowed, closed: c.closed, bytes_up: c.up, bytes_down: c.down, clean: c.clean,
    agent: agent.map((r) => [r.sequence, r.payload.message_type, r.payload.outcome, r.payload.reason ?? "", r.payload.user ?? ""]),
    grants: grants.map((r) => [r.sequence, r.event_kind, r.payload.grant_id || r.payload.reason]),
    sign: sign ? {
      seq: sign.sequence, outcome: sign.payload.outcome, reason: sign.payload.reason ?? "", user: sign.payload.user,
      key: sign.payload.key_fingerprint, destination: sign.payload.destination_fingerprint, derived_device: sign.payload.derived_device_uuid,
      grant_id: sign.payload.grant_id ?? "",
    } : null,
    flow_dialer: flow?.sequence ?? null,
  };
}

// The target's served flow row for a dialer stream (by bytes, monotone) and
// the admission it claims (the latest unclaimed one for that dialer before it).
function targetStream(tstate, targetRows, dialerUuid, s, dialerRows, targetUuid) {
  // Equal byte counts are not an identity. Refuse a join that could borrow
  // host-door traffic, and require the whole repeated-byte group to have
  // enough served closes. The four identical cap holds remain count claims,
  // not individually identified cross-seat streams.
  const matching = (r, direction, peer) => r.event_kind === "ssh.stream_closed" && r.payload.direction === direction
    && r.payload.peer_device_uuid === peer && r.payload.bytes_up === s.bytes_up && r.payload.bytes_down === s.bytes_down;
  const sources = dialerRows.filter((r) => matching(r, "dialed", targetUuid));
  const targets = targetRows.filter((r) => matching(r, "served", dialerUuid));
  if (!s.flow_dialer || sources.some((r) => !r.actor_sandbox) || targets.length !== sources.length) {
    return { flow_target: null, admission: null, admission_grant: null };
  }
  const close = targetRows.find((r) => r.event_kind === "ssh.stream_closed" && r.payload.direction === "served"
    && r.payload.peer_device_uuid === dialerUuid && r.payload.bytes_up === s.bytes_up && r.payload.bytes_down === s.bytes_down
    && r.sequence > tstate.cursor);
  if (!close) return { flow_target: null, admission: null, admission_grant: null };
  tstate.cursor = close.sequence;
  const admission = [...targetRows].reverse().find((r) => r.sequence < close.sequence && r.event_kind === "grant.allowed"
    && r.payload.class === "ssh-admission" && r.payload.peer_device_uuid === dialerUuid && !tstate.claimed.has(r.sequence));
  if (admission) tstate.claimed.add(admission.sequence);
  return { flow_target: close.sequence, admission: admission?.sequence ?? null, admission_grant: admission?.payload.grant_id ?? null };
}

function sessionIssued(rows) {
  const by = new Map();
  for (const r of rows) {
    if (!r.actor_session) continue;
    if (!by.has(r.actor_session)) by.set(r.actor_session, { opened: null, issued: [], launched: false });
    const s = by.get(r.actor_session);
    if (r.event_kind === "session.opened") s.opened = r.sequence;
    if (r.event_kind === "capability.issued") s.issued.push(r.payload.raw_payload_bytes);
    if (r.event_kind === "recipe.launched" || r.event_kind === "sandbox.created") s.launched = true;
  }
  for (const s of by.values()) s.issued.sort((a, b) => a - b);
  return by;
}

function gitIn(cwd, args, { encoding = "utf8", env } = {}) {
  const r = spawnSync("git", ["-C", cwd, ...args], { encoding, env, maxBuffer: 2 ** 31 });
  if (r.status !== 0) throw Object.assign(new Error(`git ${args.join(" ")}: ${(r.stderr || "").toString().trim()}`), { gap: true });
  return r.stdout;
}

// ------------------------------------------------------------------ the pin

export function codeDiffSinceLegs(cwd, from, to, env) {
  const code = gitIn(cwd, ["diff", "--name-only", from, to, "--", ...CODE_PATHS], { env }).split("\n").filter(Boolean);
  const protoFiles = gitIn(cwd, ["diff", "--name-only", from, to, "--", "proto"], { env }).split("\n").filter(Boolean);
  const hunks = gitIn(cwd, ["diff", "-U0", from, to, "--", "proto"], { env }).split("\n");
  const changed = hunks.filter((l) => /^[+-]/.test(l) && !/^(\+\+\+|---) /.test(l));
  const nonComment = changed.filter((l) => !/^[+-]\s*(\/\/.*)?$/.test(l));
  return {
    from, to, code_paths: CODE_PATHS.join(" "), code_paths_changed: code,
    proto_files_changed: protoFiles, proto_changed_lines: changed.length, proto_non_comment_lines: nonComment.length,
  };
}

// ------------------------------------------------------------------ remote Linux

function remoteLinux(inputs, git) {
  const log = inputs.text["M5.4-remote-linux-nextest.log"].replace(/\x1b\[[0-9;]*m/g, "");
  const sm = /Summary \[\s*([\d.]+)s\] (\d+) tests? run: (\d+) passed(?:, (\d+) failed)?, (\d+) skipped/.exec(log);
  const deferred = {};
  const deferredVars = [];
  for (const m of log.matchAll(/DEFERRED\[([a-z-]+)\]: (.*)/g)) {
    deferred[m[1]] = (deferred[m[1]] ?? 0) + 1;
    deferredVars.push(/set (PROXENOS_[A-Z0-9_]+)=1/.exec(m[2])?.[1] ?? m[2]);
  }
  const otherSelfSkips = [...log.matchAll(/^\s*SKIPPED (\S+): set (PROXENOS_[A-Z0-9_]+)=1/gm)].map((m) => `${m[1]} (${m[2]})`);
  const measure = inputs.text["M5.4-remote-linux-measure.txt"];
  const manifestText = inputs.text["M5.4-remote-linux-manifest-7d72e465.sha256"];
  return {
    summary: sm ? `${sm[2]} tests run: ${sm[3]} passed, ${sm[5]} skipped` : null,
    failed: sm ? Number(sm[4] ?? 0) : null,
    deferred, deferred_vars: deferredVars.sort(), other_self_skips: otherSelfSkips,
    nextest_exit_zero: /^nextest exit=0$/m.test(measure),
    manifest_ok_in_lock: /^MANIFEST OK: 3016 tracked files hash-equal to 7d72e465$/m.test(measure),
    manifest: git ? manifestAgainstCommit(manifestText, git) : "not checked",
    full_gate: /^GATE: PASSED \(full\)$/m.test(inputs.text["M5.4-remote-linux-remote-gate-full-7d72e465.log"]),
  };
}

function manifestAgainstCommit(manifestText, git) {
  const man = new Map();
  for (const line of manifestText.split("\n").filter(Boolean)) {
    const m = /^([0-9a-f]{64}) {2}(.+)$/.exec(line);
    if (!m) return { files: man.size, equals_commit: false, why: `malformed line ${line}` };
    man.set(m[2], m[1]);
  }
  const entries = gitIn(REPO, ["ls-tree", "-r", "-z", LEGS_HEAD]).split("\0").filter(Boolean).map((e) => {
    const tab = e.indexOf("\t");
    const [mode, type, sha] = e.slice(0, tab).split(" ");
    return { mode, type, sha, path: e.slice(tab + 1) };
  }).filter((e) => !e.path.startsWith(".claude/"));
  const sameSet = entries.length === man.size && entries.every((e) => man.has(e.path) && e.type === "blob");
  if (!sameSet) return { files: man.size, equals_commit: false, why: "the manifest's path set is not the commit's outside .claude/" };
  const r = spawnSync("git", ["-C", REPO, "cat-file", "--batch"], { input: entries.map((e) => e.sha).join("\n") + "\n", maxBuffer: 2 ** 31 });
  if (r.status !== 0) throw Object.assign(new Error("git cat-file --batch failed"), { gap: true });
  const buf = r.stdout;
  let at = 0;
  for (const e of entries) {
    const nl = buf.indexOf(0x0a, at);
    const [, , size] = buf.subarray(at, nl).toString().split(" ");
    const body = buf.subarray(nl + 1, nl + 1 + Number(size));
    at = nl + 1 + Number(size) + 1;
    if (createHash("sha256").update(body).digest("hex") !== man.get(e.path)) {
      return { files: man.size, equals_commit: false, why: `hash differs: ${e.path}` };
    }
  }
  return { files: man.size, sha256: sha256(manifestText), equals_commit: true, commit: LEGS_HEAD };
}

// ------------------------------------------------------------------ derive

export function derive(inputs, { rev, cwd = REPO, env, git = true, record = null } = {}) {
  const checks = [];
  const ck = (id, ok, detail = "", kind = "case") => checks.push({ id, ok: Boolean(ok), detail, kind });
  const H = inputs.harvest;
  const mac = H["mac-dev"], odin = H["odin-dev"];
  const side = inputs.sidecar;

  // --- the installed set: the records the rows must name
  const recs = side.records;
  const admissionFor = (target, dialer) => recs.filter((r) => r.class === "ssh-admission" && r.seat_device_uuid === SEATS[target]
    && r.binding.dialer_device_uuids.includes(SEATS[dialer]));
  const signingFor = (dialer) => recs.filter((r) => r.class === "ssh-signing" && r.seat_device_uuid === SEATS[dialer]);
  const recOk = admissionFor("odin-dev", "mac-dev").length === 1 && admissionFor("frigg", "odin-dev").length === 1
    && admissionFor("fulla", "odin-dev").length === 1
    && recs.some((r) => r.grant_id === side.leg_a_record && r.seat_device_uuid === SEATS["mac-dev"])
    && recs.some((r) => r.grant_id === side.leg_b_record && r.seat_device_uuid === SEATS["odin-dev"])
    && Object.values(side.renewals).includes(admissionFor("odin-dev", "mac-dev")[0]?.grant_id);
  ck("fleet.records_match_the_installed_set", recOk, "one admission record per (target, dialer); the leg records on their seats", "evidence");
  const admOdin = admissionFor("odin-dev", "mac-dev")[0]?.grant_id;
  const admFrigg = admissionFor("frigg", "odin-dev")[0]?.grant_id;
  const admFulla = admissionFor("fulla", "odin-dev")[0]?.grant_id;
  const bindingJudges = (grantId, sign) => {
    const r = recs.find((x) => x.grant_id === grantId);
    return { destination_bound: r.binding.dest_hostkey_fingerprints.includes(sign.destination), user_bound: r.binding.users.includes(sign.user),
      key_bound: r.binding.key_fingerprints.includes(sign.key) };
  };

  // --- the harvests: contiguous pages that start right after the bookmark
  const bmA = bookmarks(inputs.text["M5.4-a-bookmarks.txt"]);
  const bmB = bookmarks(inputs.text["M5.4-b-bookmarks.txt"]);
  const harvests = {};
  for (const [seat, rows] of Object.entries(H)) {
    const first = rows[0].sequence, last = rows.at(-1).sequence;
    harvests[seat] = { first, last, rows: rows.length, contiguous: rows.every((r, i) => r.sequence === first + i), after_bookmark: bmA[seat].last };
    ck(`harvest.${seat}.contiguous_from_the_bookmark`, harvests[seat].contiguous && first === bmA[seat].last + 1, `${first}..${last}`, "evidence");
  }

  // --- every driver step binds to its exec rows
  const steps = {};
  for (const [run, labels] of Object.entries(STEPS)) {
    const rec = inputs.runs[run];
    const sandbox = rec.launch.sandbox_id;
    const rows = RUNS[run] === "a" ? mac : odin;
    ck(`${run}.driver_ran_every_step`, rec.all_steps_ok === true && rec.destroyed === true && rec.steps.length === labels.length, sandbox, "evidence");
    steps[run] = { sandbox, kind: rec.launch.kind };
    labels.forEach(([label, marker], i) => {
      const st = rec.steps[i];
      const w = st && st.argv.at(-1).includes(marker) ? execWindow(rows, sandbox, st.argv) : null;
      ck(`${run}.${label}.bound_by_argv_hash`, w && w.exit_code === st.exit_code, marker, "evidence");
      steps[run][label] = { window: w ?? { started: -1, completed: -1 }, out: st ? stepOutput(st) : "" };
    });
  }
  const conns = (run, label) => {
    const s = steps[run];
    return connectsIn(RUNS[run] === "a" ? mac : odin, s.sandbox, s[label].window.started, s[label].window.completed);
  };

  // ================================================================ leg A
  const A1 = steps.a1.sandbox;
  const flowsMac = new Set();
  const tOdin = { cursor: harvests["odin-dev"].first - 1, claimed: new Set() };
  const tFrigg = { cursor: harvests.frigg.first - 1, claimed: new Set() };
  const tFulla = { cursor: harvests.fulla.first - 1, claimed: new Set() };
  const macStream = (run, c, until, target, tstate) => {
    const s = dialerStream(mac, steps[run].sandbox, c, until, SEATS[target], flowsMac);
    return { ...s, ...targetStream(tstate, H[target], SEATS["mac-dev"], s, mac, SEATS[target]) };
  };
  const cases = {};

  // allowed
  {
    const cs = conns("a1", "allowed");
    const s = cs.length === 1 && cs[0].allowed ? macStream("a1", cs[0], cs[0].closed, "odin-dev", tOdin) : null;
    cases.allowed = s;
    const j = s?.sign ? bindingJudges(side.leg_a_record, s.sign) : {};
    const out = steps.a1.allowed.out;
    ck("allowed.reached_through_the_branch", s && cs[0].host === mesh("odin-dev") && s.flow_dialer && s.flow_target
      && s.admission_grant === admOdin && s.sign?.outcome === "served" && s.sign.grant_id === side.leg_a_record && s.sign.user === "dustin"
      && s.grants.some((g) => g[1] === "grant.allowed" && g[2] === side.leg_a_record) && j.destination_bound && j.user_bound && j.key_bound
      && s.sign.derived_device === SEATS["odin-dev"] && /REMOTE_OK odin dustin/.test(out) && /is known and matches the ED25519 host key/.test(out),
    "E3: dialer flow row carries the sandbox; target admission names the renewal; stream_closed on both seats; the signing grant.allowed");
  }
  // undeclared
  {
    const cs = conns("a1", "undeclared");
    cases.undeclared = cs.length === 1 ? refusal(cs[0]) : null;
    ck("undeclared.refused_locally", cs.length === 1 && cs[0].single && cs[0].host === mesh("frigg") && cs[0].reason === "destination_not_in_policy"
      && cs[0].allowed === null && /CONNECT \S+:22 refused: HTTP\/1\.1 403 Forbidden/.test(steps.a1.undeclared.out), "403 destination_not_in_policy, no allowed row");
  }
  // root@ — admitted, no sign
  {
    const cs = conns("a1", "root");
    const s = cs.length === 1 && cs[0].allowed ? macStream("a1", cs[0], cs[0].closed, "odin-dev", tOdin) : null;
    cases.root = s;
    const out = steps.a1.root.out;
    ck("root.reached_admission_without_a_sign", s && s.flow_dialer && s.flow_target && s.admission_grant === admOdin
      && s.grants.length === 0 && !s.agent.some((a) => a[1] === 13) && /root@\S+: Permission denied/.test(out) && !/Server accepts key/.test(out),
    "E5: target admission + close, and no grant.* and no sign request on the dialer in its window");
  }
  // an ungranted user (p54probe)
  {
    const cs = conns("a1", "ungranted_user");
    const s = cs.length === 1 && cs[0].allowed ? macStream("a1", cs[0], cs[0].closed, "odin-dev", tOdin) : null;
    cases.ungranted_user = s;
    const out = steps.a1.ungranted_user.out;
    const host = inputs.text["M5.4-a-host-control-p54probe.txt"];
    const j = s?.sign ? bindingJudges(side.leg_a_record, s.sign) : {};
    if (s) s.binding = j;
    ck("ungranted_user.refused_by_the_door", s && s.flow_dialer && s.flow_target && s.admission_grant === admOdin
      && /^debug1: Server accepts key: .*SHA256:17bkgg4GkplbXTl5l6mNCaIp5awE7\/xjB2DXNPk3vVw/m.test(host)
      && s.grants.length === 1 && s.grants[0][1] === "grant.denied" && s.grants[0][2] === "no_matching_grant"
      && s.sign?.outcome === "refused" && s.sign.reason === "no_matching_grant" && s.sign.user === "p54probe"
      && j.destination_bound && !j.user_bound && /Server accepts key[\s\S]*agent refused operation/.test(out),
    "E4: the host control's PK_OK AND grant.denied{no_matching_grant} inside the sandbox's stream");
  }
  // the cap
  {
    const cs = conns("a1", "cap");
    const [h1, h2, h3, h4, fifth, after] = cs;
    const holds = [h1, h2, h3, h4];
    const closedBeforeFifth = cs.length === 6 ? holds.filter((h) => h.closed !== null && h.closed < fifth.attempted).length : -1;
    const holdStreams = cs.length === 6 ? holds.map((h, i) => macStream("a1", h, i < 3 ? holds[i + 1].attempted : fifth.attempted, "odin-dev", tOdin)) : [];
    const afterStream = cs.length === 6 && after.allowed ? macStream("a1", after, after.closed, "odin-dev", tOdin) : null;
    const out = steps.a1.cap.out;
    cases.cap = cs.length === 6 ? {
      holds: holdStreams, fifth: refusal(fifth), hold_closes_before_fifth: closedBeforeFifth,
      hold_closes: holds.map((h) => h.closed), after_release: afterStream,
    } : null;
    ck("cap.fifth_refused_while_four_held", cs.length === 6 && holds.every((h) => h.single && h.allowed !== null && h.attempted < h.allowed
      && h.allowed < fifth.attempted && h.host === mesh("odin-dev"))
      && closedBeforeFifth === 0 && fifth.reason === "mesh_stream_limit" && fifth.allowed === null && fifth.single
      && fifth.attempted < fifth.denied && fifth.closed === null
      && holds.every((h) => h.closed > fifth.denied) && /holding before the 5th: 4/.test(out) && /holding after the 5th: 4/.test(out),
    "E2: four allowed with no close before the 5th's attempt; the 5th mesh_stream_limit");
    ck("cap.after_release_logs_in", afterStream && afterStream.allowed > Math.max(...holds.map((h) => h.closed)) && afterStream.sign?.outcome === "served"
      && afterStream.flow_dialer && afterStream.flow_target && afterStream.admission_grant === admOdin && /AFTER_RELEASE_OK/.test(out), "a slot frees on close");
    if (cases.cap) {
      const lo = cases.ungranted_user?.flow_target ?? Infinity, hi = afterStream?.flow_target ?? -1;
      const adm = odin.filter((r) => r.sequence > lo && r.sequence < hi && r.event_kind === "grant.allowed"
        && r.payload.class === "ssh-admission" && r.payload.peer_device_uuid === SEATS["mac-dev"]).length;
      cases.cap.target_admissions_between = adm;
      ck("cap.target_admission_count_agrees", adm === holds.length + 1, `${adm} admissions for mac-dev, consistent with 4 holds + the after-release login`);
      ck("cap.holds_reached_the_target", holdStreams.every((s) => s.flow_dialer && s.flow_target && s.admission_grant === admOdin), "each hold: both flow rows");
    }
  }
  // the unpinned seat (a2)
  {
    const cs = conns("a2", "unpinned");
    const a2 = steps.a2.sandbox;
    const log = inputs.text["M5.4-a-mac-dev-proxd-log-slice.txt"];
    const warn = log.split("\n").some((l) => / WARN proxenos_sandbox::ssh_plumbing: /.test(l) && l.includes(`declared fleet seat ${mesh("fulla")} has no pinned host key`) && l.includes(`sandbox_id=${a2}`));
    const plumb = log.split("\n").find((l) => l.includes("sandbox ssh plumbing prepared") && l.includes(`sandbox_id=${a2}`)) ?? "";
    const declares = inputs.recipes.a2.network_policy.allowed_destinations.some((d) => d.host === mesh("fulla") && d.protocols.includes("ssh"));
    const launched = mac.find((r) => r.event_kind === "recipe.launched" && r.payload.sandbox_id === a2);
    const rid = /RID_A2=(\S+)/.exec(inputs.text["M5.4-a-recipes.txt"])?.[1];
    cases.unpinned = cs.length === 1 ? { sandbox: a2, ...refusal(cs[0]), recipe: launched?.payload.name ?? null, plumbing: /ordinary=\d+ pins=\d+/.exec(plumb)?.[0] ?? null } : null;
    ck("unpinned.refused_as_unpinned", cs.length === 1 && cs[0].single && cs[0].host === mesh("fulla") && cs[0].reason === "mesh_seat_unpinned"
      && cs[0].allowed === null && declares && inputs.recipes.a2.id === rid && launched?.payload.recipe_id === rid && warn && /pins=0 /.test(plumb)
      && /^0$/m.test(steps.a2.pins_in_guest.out), "E1: mesh_seat_unpinned AND a2's policy lists fulla AND the create-time WARN names fulla");
    const pins = inputs.text["M5.4-a-a2-pins.txt"];
    const before = /pins before: sha256 ([0-9a-f]{64}), fulla lines (\d+)/.exec(pins);
    const aside = /pins aside \S+: sha256 ([0-9a-f]{64}), fulla lines (\d+)/.exec(pins);
    const restored = /pins restored \S+: sha256 ([0-9a-f]{64}), fulla lines (\d+)/.exec(pins);
    cases.pins = before && aside && restored ? { before: before[1], aside: aside[1], restored: restored[1], fulla_lines: [Number(before[2]), Number(aside[2]), Number(restored[2])] } : null;
    ck("unpinned.pins_restored_byte_identical", before && aside && restored && before[1] === restored[1] && aside[1] !== before[1]
      && aside[2] === "0" && before[2] === restored[2] && Number(before[2]) > 0, "E7: sha before == after; the aside file had no fulla line");
  }
  // target silence for the local refusals: recorded, never the proof
  const silence = (seat) => {
    const rows = H[seat].filter((r) => r.sequence > bmA[seat].last && r.sequence <= bmB[seat].last);
    const adm = rows.filter((r) => r.event_kind === "grant.allowed");
    const readerFollows = adm.every((a) => rows.some((r) => r.event_kind === "session.opened" && r.sequence > a.sequence && r.sequence <= a.sequence + 2
      && r.payload.client_name === "proxenos-test-client"));
    return { window: [bmA[seat].last + 1, bmB[seat].last], admissions: adm.length, each_the_bookmark_readers_own: readerFollows,
      from_odin_dev: rows.filter((r) => r.payload?.peer_device_uuid === SEATS["odin-dev"]).length };
  };
  cases.target_side_recorded = { frigg: silence("frigg"), fulla: silence("fulla") };

  // recorded-only reads: decision 12's alias
  const recorded = {};
  {
    const csHome = conns("a1", "alias_home");
    const outHome = steps.a1.alias_home.out;
    const csRoot = conns("a1b", "alias_home_root");
    const outRoot = steps.a1b.alias_home_root.out;
    recorded.alias_in_home = {
      hypothesis: "a guest-side Host alias in $HOME/.ssh/config resolves to the seat",
      held: false,
      ssh_G: /hostname odin-dev-alias/.test(outHome) ? "hostname odin-dev-alias (the alias was not read)" : "resolved",
      connects: [...csHome, ...csRoot].map(refusal),
      passwd_home: /root:x:0:0:root:\/root:/.test(outRoot) ? "/root" : null,
      home_env: /HOME=\/harness/.test(outRoot) ? "/harness" : null,
      root_writable: !/\/root NOT writable/.test(outRoot),
    };
    const failed = csHome.length === 1 && csRoot.length === 1 && [...csHome, ...csRoot].every((c) => c.reason === "destination_not_in_policy" && c.host === "odin-dev-alias");
    ck("alias_home.observed_as_recorded", failed && recorded.alias_in_home.passwd_home === "/root" && recorded.alias_in_home.home_env === "/harness"
      && recorded.alias_in_home.root_writable === false, "the hypothesis failed the same way in a1 and a1b", "evidence");
    const cs = conns("a1c", "alias_F_include");
    const s = cs.length === 1 && cs[0].allowed ? macStream("a1c", cs[0], cs[0].closed, "odin-dev", tOdin) : null;
    const out = steps.a1c.alias_F_include.out;
    recorded.alias_F_include = { hypothesis: "ssh -F <file> with the Host alias FIRST, then Include /etc/ssh/ssh_config", held: Boolean(s && s.sign?.outcome === "served"
      && s.flow_dialer && s.flow_target && s.admission_grant === admOdin
      && /ALIAS_OK odin dustin/.test(out) && /proxycommand \/usr\/local\/bin\/proxenos-agent-entrypoint/.test(out)
      && /globalknownhostsfile \/run\/proxenos\/known_hosts/.test(out)), stream: s };
    ck("alias_F.reached_through_the_branch", recorded.alias_F_include.held,
      "the documented -F remedy has a sandbox-attributed dialer flow and the target renewal");
  }
  const legA = { sandbox: A1, kind: steps.a1.kind, a2: steps.a2.sandbox, a1b: steps.a1b.sandbox, a1c: steps.a1c.sandbox, cases };

  // ================================================================ the cap, measured (clause 2)
  let capPeak;
  {
    const cs = conns("a1g", "remote_gate");
    const meshCs = cs.filter((c) => c.host.endsWith(".mesh"));
    const events = [];
    for (const c of meshCs) {
      if (c.allowed !== null) events.push([c.allowed, +1]);
      if (c.closed !== null) events.push([c.closed, -1]);
    }
    events.sort((a, b) => a[0] - b[0]);
    let cur = 0, peak = 0;
    for (const [, d] of events) { cur += d; peak = Math.max(peak, cur); }
    const streams = meshCs.map((c) => macStream("a1g", c, c.closed, "odin-dev", tOdin));
    const out = steps.a1g.remote_gate.out;
    capPeak = {
      sandbox: steps.a1g.sandbox, method: "AUDIT network.connection_allowed -> network.connection_closed pairs by event_id, swept in the dialer's sequence order",
      streams: streams.map((s, i) => ({ ...s, duration_ms: meshCs[i].duration_ms })), connects_other: cs.length - meshCs.length,
      denied: meshCs.filter((c) => c.denied !== null).length, peak, bound: CAP_PEAK_BOUND,
      staged_head: /^([0-9a-f]{40})$/m.exec(out)?.[1] ?? null, rsync: /^\/harness\/opt\/rsync\/rsync$/m.test(out) ? "/harness/opt/rsync/rsync" : null,
      gate: /^GATE: PASSED \(fast\)$/m.test(out) && /remote-gate exit=0/.test(out) ? "PASSED (fast)" : "not passed",
    };
    const net = JSON.parse(inputs.text["M5.4-a-a1g-net-rows.json"]);
    const bySeq = new Map(mac.map((r) => [r.sequence, r]));
    const txtPeak = /PEAK concurrent \.mesh streams[^:]*: (\d+)/.exec(inputs.text["M5.4-a-a1g-concurrency.txt"]);
    ck("clause2.complete_stream_lifecycles", meshCs.length > 0 && meshCs.every((c) => c.single && c.allowed !== null
      && c.closed !== null && c.attempted < c.allowed && c.allowed < c.closed) && cur === 0,
    "each measured stream has exactly one allow and one later close", "evidence");
    ck("clause2.gate_passed_on_the_fielded_head", capPeak.gate === "PASSED (fast)" && capPeak.staged_head === side.fielded.head && capPeak.denied === 0
      && streams.every((s) => s.flow_dialer && s.flow_target && s.admission_grant === admOdin), "remote-gate fast from the sandbox");
    ck("clause2.transcript_peak_agrees", txtPeak && Number(txtPeak[1]) === peak
      && net.every((r) => JSON.stringify(r) === JSON.stringify(bySeq.get(r.sequence))), "the committed summaries agree with the audit-derived peak", "evidence");
  }

  // ================================================================ leg B
  const flowsOdin = new Set();
  const odinStream = (c, target, tstate) => {
    const s = dialerStream(odin, steps.b1.sandbox, c, c.closed, SEATS[target], flowsOdin);
    return { ...s, ...targetStream(tstate, H[target], SEATS["odin-dev"], s, odin, SEATS[target]) };
  };
  let legB;
  {
    // the pre-arm refusal
    const err = inputs.text["M5.4-b-run-prearm.err"];
    const postureBefore = JSON.parse(inputs.text["M5.4-b-prearm-posture.txt"].split("\n").find((l) => l.startsWith("{")));
    const postures = odin.filter((r) => r.event_kind === "grant.posture_resolved");
    const armed = postures.find((r) => r.payload.posture === "on");
    const disarmed = postures.find((r) => armed && r.sequence > armed.sequence && r.payload.posture === "off");
    const sessions = sessionIssued(odin);
    const lo = bmB["odin-dev"].last;
    const inWindow = (s) => s.opened !== null && s.opened >= lo && armed && s.opened < armed.sequence;
    const windowSessions = [...sessions.entries()].filter(([, s]) => inWindow(s));
    // The standing owner set's byte-length fingerprint comes from the plain
    // sessions OUTSIDE the window, so the window is judged against a
    // reference it cannot move (the payloads are lengths only in a harvest).
    const plain = [...sessions.values()].filter((s) => s.opened !== null && !inWindow(s) && !s.launched).map((s) => JSON.stringify(s.issued));
    const standing = plain.length && plain.every((p) => p === plain[0]) ? JSON.parse(plain[0]) : null;
    const launchesBeforeArm = odin.filter((r) => armed && r.sequence < armed.sequence && ["sandbox.created", "recipe.launched", "sandbox.exec_started"].includes(r.event_kind)).length;
    const prearm = {
      message: /message=(.*)$/m.exec(err)?.[1] ?? null, code: /code=(\w+)/.exec(err)?.[1] ?? null,
      posture_row: postureBefore.sequence, posture: postureBefore.payload.posture,
      sessions_in_window: windowSessions.map(([id, s]) => [id, s.opened, s.issued.length]), launches_before_arm: launchesBeforeArm,
      standing_set_bytes: standing,
    };
    ck("prearm.refused_on_posture_before_any_mint", prearm.code === "bad_request" && /this seat is `off`/.test(prearm.message ?? "")
      && /launch exit=1/.test(inputs.text["M5.4-b-run-prearm.txt"]) && postureBefore.payload.posture === "off"
      && postureBefore.sequence < harvests["odin-dev"].first && postures[0] === armed && standing?.length === STANDING_OWNER_SET
      && windowSessions.length > 0 && windowSessions.every(([, s]) => JSON.stringify(s.issued) === JSON.stringify(standing)) && launchesBeforeArm === 0,
    "E6: names the posture `off` AND every session before the arm issued only the standing 7 AND nothing launched");

    // arm, the logins, disarm
    const arm = inputs.text["M5.4-b-arm.txt"], disarm = inputs.text["M5.4-b-disarm.txt"], lock = inputs.text["M5.4-b-lock.txt"];
    const cfgBefore = /^([0-9a-f]{64}) {2}\S+config\.toml$/m.exec(arm)?.[1];
    ck("legb.armed_then_key", armed && arm.indexOf('"posture":"on"') !== -1 && arm.indexOf('"posture":"on"') < arm.indexOf("Identity added")
      && /proxd-7d72e46$/m.test(arm), "posture `on` read back before the key entered the agent; odin runs proxd-7d72e46");
    ck("legb.disarmed_key_first_config_restored", disarmed && disarm.indexOf("All identities removed.") < disarm.indexOf("config.toml restored byte-identical")
      && disarm.includes(`${cfgBefore}  `) && /"posture":"off"/.test(disarm), "the key out first; config sha back to the pre-arm value; posture `off`");
    ck("legb.fleet_lock_held_and_released", /Running as unit: gortyn54-legB-lock\.service/.test(lock) && /^started: {2}2026-09-28T22:13:49Z$/m.test(lock)
      && /lock released\s*$/.test(lock) && /fleet lock free/.test(disarm), "the transient unit held the lock across the window", "evidence");

    const pre = steps.b1.preflight.out;
    const ca = conns("b1", "allowed"), cr = conns("b1", "refused");
    const allowed = ca.length === 1 && ca[0].allowed ? odinStream(ca[0], "frigg", tFrigg) : null;
    const refused = cr.length === 1 && cr[0].allowed ? odinStream(cr[0], "fulla", tFulla) : null;
    const ja = allowed?.sign ? bindingJudges(side.leg_b_record, allowed.sign) : {};
    const jr = refused?.sign ? bindingJudges(side.leg_b_record, refused.sign) : {};
    if (refused) refused.binding = jr;
    ck("legb.allowed_login", allowed && ca[0].host === mesh("frigg") && allowed.flow_dialer && allowed.flow_target && allowed.admission_grant === admFrigg
      && allowed.sign?.outcome === "served" && allowed.sign.grant_id === side.leg_b_record && allowed.sign.user === "core"
      && allowed.grants.some((g) => g[1] === "grant.allowed" && g[2] === side.leg_b_record) && ja.destination_bound && ja.user_bound
      && armed && allowed.attempted > armed.sequence && disarmed && allowed.closed < disarmed.sequence && /REMOTE_OK frigg core/.test(steps.b1.allowed.out),
    "container tier at `on`: the leg-B record signs core@frigg; both flow rows; frigg's admission names its renewal");
    ck("legb.refused_login", refused && cr[0].host === mesh("fulla") && refused.flow_dialer && refused.flow_target && refused.admission_grant === admFulla
      && refused.grants.length === 1 && refused.grants[0][1] === "grant.denied" && refused.grants[0][2] === "no_matching_grant"
      && refused.sign?.outcome === "refused" && refused.sign.user === "proxenos" && !jr.destination_bound && !jr.user_bound
      && /Server accepts key[\s\S]*agent refused operation/.test(steps.b1.refused.out),
    "proxenos@fulla: admitted at fulla, the sign refused on odin-dev (destination AND user)");
    const agentList = /== agent[^\n]*\n([\s\S]*?)ssh-add exit=0/.exec(pre)?.[1] ?? "";
    ck("legb.agent_holds_only_the_leg_key", /^256 SHA256:0hhsMx649DBePcMjdKXs9EvgZ5BBC3UWMFwGKcgcfYg /m.test(agentList)
      && (agentList.match(/^\d+ SHA256:/gm) ?? []).length === 1, "the brokered agent lists exactly the covered key");

    legB = {
      sandbox: steps.b1.sandbox, kind: steps.b1.kind, prearm,
      armed: armed ? { seq: armed.sequence, ts: armed.timestamp } : null, disarmed: disarmed ? { seq: disarmed.sequence, ts: disarmed.timestamp } : null,
      armed_window_ms: armed && disarmed ? Number((isoNs(disarmed.timestamp) - isoNs(armed.timestamp)) / 1_000_000n) : null,
      config_sha256: cfgBefore ?? null, allowed, refused,
    };
  }

  // the tiers the legs' sandboxes ran on
  const tiers = [...new Set([...mac, ...odin].filter((r) => r.event_kind === "sandbox.created").map((r) => r.payload.kind))].sort();
  legA.tiers_seen = tiers;

  // ================================================================ remote Linux + pin
  const rl = remoteLinux(inputs, git);
  ck("remote_linux.measured_not_read_from_a_gate_log", rl.summary === "2858 tests run: 2858 passed, 15 skipped" && rl.failed === 0
    && rl.nextest_exit_zero && rl.manifest_ok_in_lock && (rl.manifest === "not checked" || rl.manifest.equals_commit) && rl.full_gate
    && Object.keys(rl.deferred).join() === "opt-in", "the immediate-output log, its manifest, and the full gate", "evidence");
  if (record) {
    const prose = record.derivation?.gates_local?.remote_linux ?? "";
    const n = /^(\d+) tests run: (\d+) passed, (\d+) skipped$/.exec(rl.summary ?? "") ?? [];
    ck("remote_linux.record_cites_the_measurement", [`${n[1]} tests run`, `${n[2]} passed`, `${n[3]} skipped`, `${rl.deferred["opt-in"]} DEFERRED[opt-in]`]
      .every((p) => prose.includes(p)), "E9: the record's remote_linux states the counts this log yields");
  }
  let pin = null;
  if (git) {
    pin = codeDiffSinceLegs(cwd, LEGS_HEAD, rev, env);
    ck("pin.no_code_change_after_the_legs", pin.code_paths_changed.length === 0 && pin.proto_non_comment_lines === 0
      && pin.proto_files_changed.every((f) => f === "proto/ipc.proto"), "E10: crates app Cargo.* assets unchanged; proto comment-only");
  }

  // ================================================================ verdict
  const failedReads = Object.entries(recorded).filter(([, r]) => !r.held).map(([k]) => k);
  const verdict = verdictFrom(checks, capPeak.peak, failedReads);

  const derivation = {
    harvests, leg_a: legA, cap_peak: capPeak, leg_b: legB,
    recorded_reads: { ...recorded, failed: failedReads, failed_read_is_finding: RECORDED_READ_FAILURE_IS_FINDING },
    remote_linux_measured: rl, code_diff_since_legs: pin,
  };
  return { derivation, checks, verdict };
}

// ------------------------------------------------------------------ self-test

function selfTest() {
  const base = loadInputs();
  const prose = "2858 tests run: 2858 passed, 15 skipped; 7 DEFERRED[opt-in] and 0 of any other kind";
  const fakeRecord = { derivation: { gates_local: { remote_linux: prose } } };
  const run = (inputs, record = fakeRecord) => derive(inputs, { rev: "HEAD", record });
  let failures = 0;
  const say = (ok, msg) => { console.log(`${ok ? "ok  " : "FAIL"} ${msg}`); if (!ok) failures++; };

  const b = run(base);
  const red = b.checks.filter((c) => !c.ok);
  say(red.length === 0, `baseline: all ${b.checks.length} checks pass${red.length ? ` — red: ${red.map((c) => c.id).join(", ")}` : ""}`);
  say(b.verdict === "FINDINGS" && b.derivation.cap_peak.peak === 1 && b.derivation.recorded_reads.failed.join() === "alias_in_home",
    `baseline verdict ${b.verdict}, peak ${b.derivation.cap_peak.peak} (R1: the failed $HOME alias is a FINDING)`);

  const seqRow = (inputs, seat, seq) => inputs.harvest[seat].find((r) => r.sequence === seq);
  const mutate = (label, check, fn, extra) => {
    const m = structuredClone(base);
    let record = fakeRecord;
    const r = fn(m);
    if (r && r.record) record = r.record;
    const got = run(m, record);
    const hit = got.checks.find((c) => c.id === check);
    const ok = hit && !hit.ok && (!extra || extra(got));
    say(ok, `${label} -> ${check} ${hit ? (hit.ok ? "stayed GREEN" : "red") : "missing"}`);
  };
  const a1 = base.runs.a1.launch.sandbox_id;
  const b1 = b.derivation;
  mutate("E1 the unpinned refusal carries another reason", "unpinned.refused_as_unpinned", (m) => {
    seqRow(m, "mac-dev", b1.leg_a.cases.unpinned.denied).payload.denial_reason = "destination_not_in_policy";
  });
  mutate("E2 a hold closes before the 5th's attempt", "cap.fifth_refused_while_four_held", (m) => {
    seqRow(m, "mac-dev", b1.leg_a.cases.cap.hold_closes[0]).sequence = b1.leg_a.cases.cap.fifth.attempted - 0.5;
  });
  mutate("E2 a hold is allowed only AFTER the 5th's attempt", "cap.fifth_refused_while_four_held", (m) => {
    const hold = seqRow(m, "mac-dev", b1.leg_a.cases.cap.holds[3].allowed);
    const fifth = seqRow(m, "mac-dev", b1.leg_a.cases.cap.fifth.attempted);
    const a = structuredClone(hold), z = structuredClone(fifth);
    Object.assign(hold, z, { sequence: a.sequence });
    Object.assign(fifth, a, { sequence: z.sequence });
  });
  mutate("E2 the fifth denial precedes its attempt", "cap.fifth_refused_while_four_held", (m) => {
    const attempt = seqRow(m, "mac-dev", b1.leg_a.cases.cap.fifth.attempted);
    const denial = seqRow(m, "mac-dev", b1.leg_a.cases.cap.fifth.denied);
    const a = structuredClone(attempt), z = structuredClone(denial);
    Object.assign(attempt, z, { sequence: a.sequence });
    Object.assign(denial, a, { sequence: z.sequence });
  });
  mutate("E3 the allowed login's flow row names no sandbox", "allowed.reached_through_the_branch", (m) => {
    seqRow(m, "mac-dev", b1.leg_a.cases.allowed.flow_dialer).actor_sandbox = null;
  });
  mutate("E3 a later equal-byte flow cannot replace the allowed login's", "allowed.reached_through_the_branch", (m) => {
    const s = b1.leg_a.cases.allowed;
    seqRow(m, "mac-dev", s.flow_dialer).actor_sandbox = null;
    const later = seqRow(m, "mac-dev", b1.leg_a.cases.cap.after_release.flow_dialer);
    later.payload.bytes_up = s.bytes_up;
    later.payload.bytes_down = s.bytes_down;
  });
  mutate("E3 the after-release flow belongs to the host door", "cap.after_release_logs_in", (m) => {
    seqRow(m, "mac-dev", b1.leg_a.cases.cap.after_release.flow_dialer).actor_sandbox = null;
  });
  mutate("E3 the alias flow belongs to the host door", "alias_F.reached_through_the_branch", (m) => {
    seqRow(m, "mac-dev", b1.recorded_reads.alias_F_include.stream.flow_dialer).actor_sandbox = null;
  });
  mutate("E3 competing equal-byte host traffic makes the target join ambiguous", "allowed.reached_through_the_branch", (m) => {
    const s = b1.leg_a.cases.allowed;
    const host = m.harvest["mac-dev"].find((r) => r.event_kind === "ssh.stream_closed" && r.payload.direction === "dialed"
      && r.payload.peer_device_uuid === SEATS["odin-dev"] && !r.actor_sandbox);
    host.payload.bytes_up = s.bytes_up;
    host.payload.bytes_down = s.bytes_down;
  });
  mutate("E3 one equal-byte target close cannot prove two sandbox streams", "allowed.reached_through_the_branch", (m) => {
    seqRow(m, "odin-dev", b1.leg_a.cases.allowed.flow_target).payload.bytes_up++;
  });
  mutate("E4 no host-control PK_OK for the ungranted user", "ungranted_user.refused_by_the_door", (m) => {
    m.text["M5.4-a-host-control-p54probe.txt"] = m.text["M5.4-a-host-control-p54probe.txt"].replace(/^debug1: Server accepts key[^\n]*\n/m, "");
  });
  mutate("E5 a grant row inside root's stream", "root.reached_admission_without_a_sign", (m) => {
    const s = b1.leg_a.cases.root;
    m.harvest["mac-dev"].push({ actor_sandbox: a1, actor_session: null, event_kind: "grant.denied", payload: { reason: "no_matching_grant" }, sequence: s.allowed + 0.5, timestamp: "2026-09-28T22:05:37.1Z" });
    m.harvest["mac-dev"].sort((x, y) => x.sequence - y.sequence);
  });
  mutate("E6 the pre-arm session minted an eighth capability", "prearm.refused_on_posture_before_any_mint", (m) => {
    const [sid, opened] = b1.leg_b.prearm.sessions_in_window.at(-1);
    m.harvest["odin-dev"].push({ actor_sandbox: null, actor_session: sid, event_kind: "capability.issued", payload: { raw_payload_bytes: 150 }, sequence: opened + 0.5, timestamp: "2026-09-28T22:08:13.2Z" });
    m.harvest["odin-dev"].sort((x, y) => x.sequence - y.sequence);
  });
  mutate("E6 the reference and pre-arm standing sets both shrink", "prearm.refused_on_posture_before_any_mint", (m) => {
    const seen = new Set();
    for (const r of m.harvest["odin-dev"]) {
      if (r.event_kind === "capability.issued" && !seen.has(r.actor_session)) {
        seen.add(r.actor_session);
        r.event_kind = "test.withheld_capability_issue";
      }
    }
  });
  mutate("E7 the restored pin file differs", "unpinned.pins_restored_byte_identical", (m) => {
    m.text["M5.4-a-a2-pins.txt"] = m.text["M5.4-a-a2-pins.txt"].replace(/(pins restored \S+: sha256 )[0-9a-f]/, "$1f");
  });
  mutate("E8 the audit shows two streams overlapping (the summaries still say 1)", "clause2.transcript_peak_agrees", (m) => {
    const [s1, s2] = b1.cap_peak.streams;
    seqRow(m, "mac-dev", s1.closed).sequence = s2.allowed + 0.5;
    m.harvest["mac-dev"].sort((x, y) => x.sequence - y.sequence);
  }, (got) => got.derivation.cap_peak.peak === 2);
  mutate("E8 a measured stream has no allowed row", "clause2.complete_stream_lifecycles", (m) => {
    seqRow(m, "mac-dev", b1.cap_peak.streams[0].allowed).event_kind = "test.withheld_allow";
  });
  {
    // If BOTH summaries agree with a real overlap, the check should stay
    // green and the AUDIT peak must still trigger FINDINGS (not PASS).
    const m = structuredClone(base);
    const [s1, s2] = b1.cap_peak.streams;
    seqRow(m, "mac-dev", s1.closed).sequence = s2.allowed + 0.1;
    seqRow(m, "mac-dev", s1.flow_dialer).sequence = s2.allowed + 0.2;
    const rows = m.harvest["mac-dev"].sort((a, z) => a.sequence - z.sequence);
    const first = rows[0].sequence;
    rows.forEach((r, i) => { r.sequence = first + i; });
    m.text["M5.4-a-a1g-net-rows.json"] = JSON.stringify(rows.filter((r) => r.actor_sandbox === b1.cap_peak.sandbox && r.event_kind.startsWith("network.connection_")));
    m.text["M5.4-a-a1g-concurrency.txt"] = m.text["M5.4-a-a1g-concurrency.txt"].replace(/(PEAK concurrent \.mesh streams[^:]*: )1/, "$12");
    const got = run(m);
    say(got.checks.every((c) => c.ok) && got.derivation.cap_peak.peak === 2 && got.verdict === "FINDINGS"
      && verdictFrom(got.checks, got.derivation.cap_peak.peak, []) === "FINDINGS",
      "E8 agreeing summaries do not hide an audit peak of 2: FINDINGS");
  }
  mutate("E9 the record's remote_linux read from a gate log", "remote_linux.record_cites_the_measurement", () => ({
    record: { derivation: { gates_local: { remote_linux: "GATE: PASSED (full); zero DEFERRED[ lines in its log" } } },
  }));

  // E10, in a throwaway repository: a comment-only proto edit passes; a field does not.
  const dir = mkdtempSync(join(tmpdir(), "m54-pin-"));
  try {
    const env = { ...process.env };
    for (const k of Object.keys(env)) if (k.startsWith("GIT_")) delete env[k];
    const g = (...a) => gitIn(dir, ["-c", "user.name=m54", "-c", "user.email=m54@example.invalid", "-c", "commit.gpgsign=false", ...a], { env });
    g("init", "-q");
    mkdirSync(join(dir, "proto")); mkdirSync(join(dir, "crates"));
    writeFileSync(join(dir, "proto/ipc.proto"), "// the ladder: uuid -> service -> seam\nmessage SshDial {\n  string target = 1;\n}\n");
    writeFileSync(join(dir, "crates/lib.rs"), "pub fn f() {}\n");
    g("add", "-A"); g("commit", "-q", "-m", "legs");
    const legs = g("rev-parse", "HEAD").trim();
    writeFileSync(join(dir, "proto/ipc.proto"), "// the ladder: uuid -> service -> self -> seam\n//\nmessage SshDial {\n  string target = 1;\n}\n");
    g("commit", "-q", "-am", "comment");
    const comment = g("rev-parse", "HEAD").trim();
    writeFileSync(join(dir, "proto/ipc.proto"), "// the ladder: uuid -> service -> self -> seam\n//\nmessage SshDial {\n  string target = 1;\n  bool self = 2;\n}\n");
    g("commit", "-q", "-am", "field");
    const field = g("rev-parse", "HEAD").trim();
    const okC = codeDiffSinceLegs(dir, legs, comment, env);
    say(okC.proto_non_comment_lines === 0 && okC.code_paths_changed.length === 0 && okC.proto_changed_lines === 3, "E10 baseline: a comment-only proto edit is comment-only");
    const bad = codeDiffSinceLegs(dir, legs, field, env);
    say(bad.proto_non_comment_lines === 1, `E10 a proto field after the legs -> pin.no_code_change_after_the_legs ${bad.proto_non_comment_lines === 1 ? "red" : "stayed GREEN"}`);
    writeFileSync(join(dir, "proto/ipc.proto"), '// the ladder: uuid -> service -> self -> seam\n//\nmessage SshDial {\n  string target = 1;\n}\noption java_package = "https://example.invalid";\n');
    g("commit", "-q", "-am", "a string containing slashes is code");
    const stringEdit = codeDiffSinceLegs(dir, legs, "HEAD", env);
    say(stringEdit.proto_non_comment_lines === 1, "E10 // inside a string literal is still a code change");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
  console.log(failures ? `self-test: ${failures} FAILED` : "self-test: every check discriminates");
  return failures ? 1 : 0;
}

// ------------------------------------------------------------------ main

function main(argv) {
  if (argv.includes("--self-test")) return selfTest();
  const assemble = argv.includes("--assemble");
  let record = null, rev;
  if (assemble) {
    rev = argv[argv.indexOf("--rev") + 1];
    if (!argv.includes("--rev") || !rev) { console.error("usage: --assemble --rev <sha>"); return 2; }
  } else {
    if (!existsSync(RECORD)) { console.error(`no record at ${RECORD}; use --assemble --rev <sha> first`); return 2; }
    record = JSON.parse(readFileSync(RECORD, "utf8"));
    rev = record.criteria_source.rev;
  }
  const { derivation, checks, verdict } = derive(loadInputs(), { rev, record });
  for (const c of checks) console.error(`${c.ok ? "ok  " : "FAIL"} ${c.id}${c.ok ? "" : ` — ${c.detail}`}`);
  console.error(`verdict: ${verdict}`);
  const red = checks.filter((c) => !c.ok);
  if (assemble) {
    console.log(JSON.stringify(derivation, null, 2));
    return red.length ? 1 : 0;
  }
  let drift = 0;
  for (const k of DERIVED_KEYS) {
    if (JSON.stringify(derivation[k]) !== JSON.stringify(record.derivation[k])) { console.error(`DRIFT derivation.${k}`); drift++; }
  }
  if (!String(record.verdict).startsWith(verdict)) { console.error(`DRIFT verdict: the record says "${String(record.verdict).slice(0, 40)}…", derived ${verdict}`); drift++; }
  console.error(red.length || drift ? "M5.4: NOT re-derived" : "M5.4: every derived key re-derives");
  return red.length || drift ? 1 : 0;
}

try {
  process.exitCode = main(process.argv.slice(2));
} catch (e) {
  console.error(e.message);
  process.exitCode = e.gap ? 2 : 1;
}
