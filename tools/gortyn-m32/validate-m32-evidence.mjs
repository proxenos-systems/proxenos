#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/3.2 S8 — the M3.2 record: assembled FROM the odin transcripts and
// checked AGAINST them.
//
// docs/prds/gortyn/results/M3.2.jsonl is prose ABOUT measurements (the G1
// rig's clone/push/refusal/revocation evidence, the G3 latency samples, the
// nextest transcript, the run sidecar, the S7 pins), so nothing in `cargo
// nextest` can check it. The record is DERIVED: `--assemble` builds the one
// JSON line from the transcripts, and the default mode rebuilds it the same
// way and refuses a committed record whose derived fields (including host
// and pin provenance) are not byte-equal to what the files say now. A
// hand edit to a number, a pass flag, or a criterion's prose is therefore a
// red here, as is a transcript that no longer supports the record.
//
// Inputs (results/transcripts/<prefix>-*, prefix `M3.2-<host>` from the
// record's derivation, default M3.2-odin):
// - <prefix>-g1.json    the G1 rig's evidence (clone/push, `ssh -G`, the
//                       refusal, the held-connection revocation, the audit
//                       rows for that sandbox);
// - <prefix>-g3.json    the G3 samples (raw µs per leg; p95 recomputed
//                       nearest-rank here, never trusted from the file);
// - <prefix>-nextest.txt the teed `--no-capture` transcript (both tests
//                       PASS, no `skip:`, no `FAIL [`);
// - <prefix>-run.json   the collection sidecar (HEAD == the record's pin,
//                       tree clean, the samples knob);
// - M3.2-s7-pins.txt    `git log` bodies of the S7 network-path commits (every
//                       pinned sha and run id the record cites present).
//
//   node tools/gortyn-m32/validate-m32-evidence.mjs               # check the committed record
//   node tools/gortyn-m32/validate-m32-evidence.mjs --assemble    # print the derived record line
//   node tools/gortyn-m32/validate-m32-evidence.mjs --self-test   # hermetic
//     [--record FILE] [--transcripts DIR]
//
// Exit 0 on success, 1 on a failed check, 2 on a usage error. Not in gate.sh
// or CI (node is not a gate prerequisite); registered as the panoptest
// `m32-evidence` suite in the `evidence` gate so "did it run" is recorded.
// Zero-dependency; node >= 18.

import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..");
const DEFAULTS = {
  record: join(REPO, "docs/prds/gortyn/results/M3.2.jsonl"),
  transcripts: join(REPO, "docs/prds/gortyn/results/transcripts"),
};
const PREFIX = "M3.2-odin";
const NEXTEST_RUN_ID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const SHA = /^[0-9a-f]{40}$/;
// The S7 network-path commits (96e9c81..8a37ffa) the record pins, each with
// witnesses its own body records. The image-only commit has manual image
// observations instead of nextest discriminate run ids.
const S7_PINS = [
  { sha: "48004a3", item: "P3-19a admitting_protocol + the proxy's one policy read", proofs: ["3c5058b5", "eff62ee0", "38e8a9fd"] },
  { sha: "a2fa38d", item: "P3-19b --egress-connect", proofs: ["e377ed56", "91756fb8"] },
  { sha: "be74d84", item: "P3-19c the Containerfile drop-in", observations: [
    "verified in the rebuilt image on odin",
    "a missing include target is ignored:",
    "`ssh -g example.com` exits 0.",
    "with the stanza present, `ssh -g` reports",
  ] },
  { sha: "32eb4e4", item: "P3-19d ssh_plumbing (stanza + derived known_hosts)", proofs: ["c8c377ff", "a46e7059", "152de386"] },
  { sha: "f04cafe", item: "P3-19e the .ssh-bind WARN", proofs: ["2c24d817", "5e445092"] },
  { sha: "cc8235c", item: "P3-14b SandboxSummary.recipe_content_hash", proofs: ["2241857c", "81ce2241"] },
];
const G1_TEST = "ssh_e2e::g1::g1_container_clone_push_refusal_and_revocation";
const G3_TEST = "ssh_e2e::g1::g3_brokered_sign_latency_vs_direct_upstream";
const G3_BRACKET_US = 5000;
// M3.2 is evaluated as a whole: omission of a criterion cannot erase its duty.
const CRITERIA = [
  "G1.clone-push", "G1.plumbing", "G1.refusal", "G1.revocation",
  "G1.broker-audit", "G3.proposal", "P3-19.pins",
];

function parseArgs(argv) {
  const opts = { ...DEFAULTS, selfTest: false, assemble: false };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--self-test") opts.selfTest = true;
    else if (a === "--assemble") opts.assemble = true;
    else if (a.startsWith("--") && a.slice(2) in DEFAULTS && i + 1 < argv.length) opts[a.slice(2)] = resolve(argv[++i]);
    else { console.error("usage: validate-m32-evidence.mjs [--assemble | --self-test] [--record F] [--transcripts D]"); process.exit(2); }
  }
  return opts;
}

/// Nearest-rank percentile (baselines.rs `stats`: rank = ceil(p·n), 1-based).
function nearestRank(values, p) {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.max(1, Math.ceil(p * sorted.length)) - 1];
}
const us = (v) => `${Math.round(v)} µs`;

function readJson(path, fail, what) {
  if (!existsSync(path)) { fail(`${what} missing: ${path}`); return null; }
  try { return JSON.parse(readFileSync(path, "utf8")); } catch (e) { fail(`${what} is not JSON: ${e.message}`); return null; }
}

// Derive everything the record says from the transcripts. Every check pushes
// a line to `problems`; the derived `record` is meaningful only when the list
// stays empty.
export function derive(transcripts, prefix = PREFIX) {
  const problems = [];
  const fail = (m) => problems.push(m);
  const g1 = readJson(join(transcripts, `${prefix}-g1.json`), fail, "G1 evidence");
  const g3 = readJson(join(transcripts, `${prefix}-g3.json`), fail, "G3 evidence");
  const run = readJson(join(transcripts, `${prefix}-run.json`), fail, "run sidecar");
  const nextestPath = join(transcripts, `${prefix}-nextest.txt`);
  const pinsPath = join(transcripts, "M3.2-s7-pins.txt");
  const nextest = existsSync(nextestPath) ? readFileSync(nextestPath, "utf8") : (fail(`nextest transcript missing: ${nextestPath}`), "");
  const pins = existsSync(pinsPath) ? readFileSync(pinsPath, "utf8") : (fail(`S7 pins transcript missing: ${pinsPath}`), "");
  if (!g1 || !g3 || !run) return { problems, record: null };

  // The nextest transcript: both legs PASS, nothing skipped, nothing failed.
  const runIdLine = nextest.match(/Nextest run ID ([0-9a-f-]+)/);
  const nextestRunId = runIdLine ? runIdLine[1] : (fail("nextest transcript names no run id"), "");
  if (nextestRunId && !NEXTEST_RUN_ID.test(nextestRunId)) fail(`malformed nextest run id: ${nextestRunId}`);
  for (const t of [G1_TEST, G3_TEST]) {
    if (!new RegExp(`^\\s*PASS \\[[^\\]]*\\] \\(\\d+/\\d+\\) proxenos-daemon::integration ${t.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}\\s*$`, "m").test(nextest)) fail(`nextest transcript has no PASS line for ${t}`);
  }
  if (/^\s*skip:/m.test(nextest)) fail("nextest transcript carries a skip: line (a leg self-skipped)");
  if (/^\s*FAIL \[/m.test(nextest)) fail("nextest transcript carries a FAIL line");

  // The sidecar: the tree the numbers came from.
  const head = String(run.head ?? "");
  if (!SHA.test(head)) fail(`sidecar head is not a full sha: ${JSON.stringify(run.head)}`);
  if (run.tree_clean !== true) fail(`sidecar tree_clean is ${JSON.stringify(run.tree_clean)}, not true`);
  const samplesKnob = run.knobs?.PROXENOS_BASELINE_SAMPLES;

  // G1's declaration is evidence too: the collected recipe must be the
  // brokered localhost/ssh-only fixture the clone and refusal claims name.
  const policy = g1.recipe_policy ?? {};
  if (policy.agent_brokering !== true) fail("recipe_policy.agent_brokering is not true");
  if (policy.allow_http !== false) fail("recipe_policy.allow_http is not false");
  const destinations = Array.isArray(policy.allowed_destinations) ? policy.allowed_destinations : [];
  if (destinations.length !== 1) fail("recipe_policy must declare exactly one destination");
  const destination = destinations[0] ?? {};
  if (destination.host !== 'Exact("localhost")') fail("recipe_policy destination is not exact localhost");
  if (!Number.isInteger(g1.sshd_port) || g1.sshd_port < 1 || g1.sshd_port > 65535) fail("sshd_port is not a valid port");
  if (JSON.stringify(destination.ports) !== JSON.stringify([g1.sshd_port])) fail("recipe_policy ports do not match the sshd port");
  if (JSON.stringify(destination.protocols) !== '["ssh"]') fail("recipe_policy protocols are not exactly ssh");

  // G1.clone-push
  const cp = g1.clone_push ?? {};
  if (cp.clone_exit !== 0) fail(`clone exit ${cp.clone_exit}, not 0`);
  if (cp.push_exit !== 0) fail(`push exit ${cp.push_exit}, not 0`);
  if (!cp.pushed_commit || cp.pushed_commit !== cp.bare_head) fail(`pushed commit ${cp.pushed_commit} != the bare repo's head ${cp.bare_head}`);
  const cloneTarget = String(cp.url ?? "").match(/^ssh:\/\/[^@]+@localhost:(\d+)\//);
  if (!cloneTarget) fail(`clone url is not ssh://<user>@localhost:<p>/...: ${cp.url}`);
  else if (Number(cloneTarget[1]) !== g1.sshd_port) fail("clone url port does not match the sshd port");

  // G1.plumbing
  const sg = g1.ssh_g ?? {};
  if (!/--egress-connect %h %p$/.test(String(sg.proxycommand ?? ""))) fail(`ssh -G proxycommand: ${sg.proxycommand}`);
  if (sg.identityagent !== "/run/proxenos/agent.sock") fail(`ssh -G identityagent: ${sg.identityagent}`);
  if (sg.globalknownhostsfile !== "/run/proxenos/known_hosts") fail(`ssh -G globalknownhostsfile: ${sg.globalknownhostsfile}`);
  if (sg.userknownhostsfile !== "/dev/null") fail(`ssh -G userknownhostsfile: ${sg.userknownhostsfile}`);
  if (sg.stricthostkeychecking !== "true") fail(`ssh -G stricthostkeychecking: ${sg.stricthostkeychecking}`);
  const addBefore = g1.ssh_add_l_before ?? {};
  if (addBefore.exit !== 0) fail(`ssh-add -l inside (before) exit ${addBefore.exit}, not 0`);
  const identities = String(addBefore.stdout ?? "").trim().split(/\r?\n/);
  if (identities.length !== 1) fail(`ssh-add -l inside lists ${identities.length} identities, not exactly one`);
  if (!g1.agent_key_fingerprint || identities[0].trim().split(/\s+/)[1] !== g1.agent_key_fingerprint) fail("ssh-add -l inside does not list the agent key");

  // G1.refusal
  const rf = g1.refusal ?? {};
  if (rf.exit !== 255) fail(`undeclared-port ssh exit ${rf.exit}, not 255`);
  if (rf.helper_line_present !== true) fail("the helper's refusal line was not present");
  if (!new RegExp(`CONNECT localhost:${rf.port} refused: HTTP/1\\.1 403`).test(String(rf.output ?? ""))) fail("refusal output lacks the 403 CONNECT line for the undeclared port");
  if ([22, 80, 443].includes(rf.port) || rf.port === g1.sshd_port) fail(`undeclared port ${rf.port} collides with a declared or scheme-default port`);

  // G1.revocation
  const rv = g1.revocation ?? {};
  if (rv.held_identities_kind !== 12) fail(`held connection REQUEST_IDENTITIES answered ${rv.held_identities_kind}, not 12`);
  if (rv.held_sign_kind_before !== 14) fail(`held connection sign before the revoke answered ${rv.held_sign_kind_before}, not 14`);
  if (rv.held_sign_kind_after !== 5) fail(`held connection sign after the revoke answered ${rv.held_sign_kind_after}, not 5 (FAILURE)`);
  if (rv.held_connection_eof !== true) fail("the held connection was not closed after the refusal");
  if (rv.upstream_kinds_seen_after !== rv.upstream_kinds_seen_before) fail(`the upstream saw ${rv.upstream_kinds_seen_after - rv.upstream_kinds_seen_before} more message(s) across the refused sign`);
  if (rv.cascade_count !== 1) fail(`revoke cascade count ${rv.cascade_count}, not 1`);
  if (rv.sandbox_still_active !== true) fail("the sandbox did not stay active across the revoke");
  if (!(Number.isInteger(rv.ssh_add_l_after?.exit) && rv.ssh_add_l_after.exit !== 0)) fail(`ssh-add -l inside after the revoke exited ${rv.ssh_add_l_after?.exit}, not non-zero`);

  // G1.broker-audit (+ the revocation's audit half)
  const au = g1.audit ?? {};
  const rows = Array.isArray(au.agent_rows) ? au.agent_rows : (fail("audit.agent_rows missing"), []);
  const presence = String(g1.presence_capability ?? "");
  const servedUserauth = rows.filter((r) => r.message_type === 13 && r.sign_kind === "userauth" && r.outcome === "served");
  if (servedUserauth.length < 2) fail(`served userauth rows: ${servedUserauth.length}, want >= 2 (clone + push)`);
  if (au.agent_served_userauth !== servedUserauth.length) fail(`audit.agent_served_userauth ${au.agent_served_userauth} != the rows' ${servedUserauth.length}`);
  for (const r of servedUserauth) {
    if (r.key_fingerprint !== g1.agent_key_fingerprint) fail(`a served userauth row carries key ${r.key_fingerprint}, not the agent key`);
    if (r.presence_capability !== presence) fail("a served userauth row carries another presence capability");
    if (r.destination_fingerprint !== g1.sshd_host_key_fingerprint) fail(`a served userauth row is bound to ${r.destination_fingerprint}, not the sshd host key`);
    if (r.client_capability !== "destination_bound") fail(`a served userauth row's client_capability is ${r.client_capability}`);
    if (!r.bound_by) fail("a served userauth row has an empty bound_by");
    if (r.posture !== "off") fail(`a served userauth row's posture is ${r.posture}`);
  }
  const denied = rows.filter((r) => r.reason === "capability_denied");
  const heldDenied = denied.filter((r) => r.message_type === 13);
  const freshDenied = denied.filter((r) => r.message_type === 11);
  if (heldDenied.length !== 1) fail(`capability_denied rows with message type 13: ${heldDenied.length}, want exactly 1 (the held connection)`);
  if (freshDenied.length < 1) fail("no capability_denied row with message type 11 (ssh-add -l inside after the revoke)");
  for (const r of denied) {
    if (r.posture !== "off") fail(`a capability_denied row's posture is ${r.posture}`);
    if (r.presence_capability !== presence) fail("a capability_denied row names another presence capability");
    if (r.outcome !== "refused") fail(`a capability_denied row's outcome is ${r.outcome}`);
  }
  if (heldDenied[0] && freshDenied.some((r) => r.connection_id === heldDenied[0].connection_id)) fail("the fresh connection's refusal shares the held connection's id");
  if (au.held_connection_closed_reason !== "capability_denied") fail(`the held connection closed with reason ${au.held_connection_closed_reason}`);
  if (au.engine_capability_denied_revoked !== true) fail("no engine capability.denied row with reason revoked for the revoked capability");
  const attempted = Array.isArray(au.network_attempted) ? au.network_attempted : (fail("audit.network_attempted missing"), []);
  const deniedNet = Array.isArray(au.network_denied) ? au.network_denied : (fail("audit.network_denied missing"), []);
  const sshAttempts = attempted.filter((a) => a.host === "localhost" && a.port === g1.sshd_port);
  if (sshAttempts.length < 2) fail(`network attempts at the declared port: ${sshAttempts.length}, want >= 2`);
  for (const a of sshAttempts) if (a.protocol !== "ssh") fail(`a declared-port attempt row carries protocol ${a.protocol}, not ssh`);
  if (deniedNet.length !== 1) fail(`network.connection_denied rows: ${deniedNet.length}, want exactly 1`);
  if (deniedNet[0] && deniedNet[0].reason !== "destination_not_in_policy") fail(`the denial's reason is ${deniedNet[0].reason}`);
  const deniedAttempt = deniedNet[0] ? attempted.find((a) => a.event_id === deniedNet[0].event_id) : null;
  if (!deniedAttempt) fail("the denial's attempt row is missing");
  else {
    if (deniedAttempt.port !== rf.port) fail(`the denied attempt is at port ${deniedAttempt.port}, not the undeclared ${rf.port}`);
    if (deniedAttempt.protocol !== "tcp") fail(`the denied attempt row carries protocol ${deniedAttempt.protocol}, not the scheme-default tcp`);
  }
  if (!(Number.isInteger(au.network_allowed) && au.network_allowed >= sshAttempts.length)) fail(`network_allowed ${au.network_allowed} < the ${sshAttempts.length} declared-port attempts`);
  // The mirror has no event ids in this transcript format. Check the
  // decisions and reasons it does record against the audit totals.
  const mirror = Array.isArray(au.mirror) ? au.mirror : (fail("audit.mirror missing"), []);
  const mirrorAllowed = mirror.filter((r) => r?.decision === "allowed");
  const mirrorDenied = mirror.filter((r) => r?.decision === "denied");
  if (mirrorAllowed.length !== au.network_allowed) fail("audit.mirror allowed count disagrees with network_allowed");
  if (mirrorDenied.length !== deniedNet.length) fail("audit.mirror denied count disagrees with network_denied");
  if (mirrorAllowed.length + mirrorDenied.length !== mirror.length) fail("audit.mirror has an unknown decision");
  if (mirrorAllowed.some((r) => r.reason !== null)) fail("audit.mirror allowed row carries a denial reason");
  if (mirrorDenied.some((r) => r.reason !== "destination_not_in_policy")) fail("audit.mirror denied reason disagrees with network_denied");

  // G3.proposal: p95 recomputed from the raw samples, never read from the file.
  const samples = g3.samples_us ?? {};
  const legs = {};
  for (const leg of ["brokered", "direct"]) {
    const v = Array.isArray(samples[leg]) ? samples[leg] : (fail(`G3 ${leg} samples missing`), []);
    if (v.length !== g3.n || v.length < 2) fail(`G3 ${leg}: ${v.length} samples, record n = ${g3.n}`);
    if (!v.every((x) => Number.isFinite(x) && x > 0)) fail(`G3 ${leg}: a sample is not a positive number`);
    legs[leg] = v.length ? { p50: nearestRank(v, 0.5), p95: nearestRank(v, 0.95), max: Math.max(...v), n: v.length } : null;
    if (legs[leg] && Math.abs(legs[leg].p95 - Number(g3[leg]?.p95)) > 1e-6) fail(`G3 ${leg}: the file's p95 ${g3[leg]?.p95} != nearest-rank over its samples ${legs[leg].p95}`);
  }
  if (g3.posture !== "off") fail(`G3 posture ${g3.posture}, not off`);
  if (g3.served_sshsig_rows !== g3.n) fail(`G3 served sshsig rows ${g3.served_sshsig_rows} != n ${g3.n}`);
  if (samplesKnob !== undefined && samplesKnob !== g3.n) fail(`sidecar samples knob ${samplesKnob} != G3 n ${g3.n}`);
  const delta = legs.brokered && legs.direct ? legs.brokered.p95 - legs.direct.p95 : NaN;
  if (Number.isFinite(delta) && Math.abs(delta - Number(g3.delta_p95_us)) > 1e-6) fail(`G3 delta ${g3.delta_p95_us} != recomputed ${delta}`);
  const g3Pass = Number.isFinite(delta) && delta < G3_BRACKET_US;

  // P3-19.pins: a hash alone does not preserve its proof. Bound witnesses
  // to their own commit body so another commit cannot supply a missing one.
  const pinHeaders = [...pins.matchAll(/^([0-9a-f]{40})$/gm)];
  const pinsFound = [];
  for (const p of S7_PINS) {
    const matches = pinHeaders.filter((m) => m[1].startsWith(p.sha));
    if (matches.length !== 1) {
      fail(`S7 pin ${p.sha} (${p.item}) must occur exactly once in the pins transcript`);
      continue;
    }
    const m = matches[0];
    const next = pinHeaders[pinHeaders.indexOf(m) + 1];
    const body = pins.slice(m.index + m[0].length, next?.index ?? pins.length);
    for (const proof of p.proofs ?? []) {
      if (!new RegExp(`\\b${proof}\\b`).test(body)) fail(`S7 pin ${p.sha} lacks proof run ${proof} in its own body`);
    }
    const normalizedBody = body.toLowerCase().replace(/\s+/g, " ");
    for (const observation of p.observations ?? []) {
      if (!normalizedBody.includes(observation)) fail(`S7 pin ${p.sha} lacks image observation: ${observation}`);
    }
    pinsFound.push({ sha: m[1], item: p.item });
  }

  const shortHead = head.slice(0, 7);
  const date = String(run.started ?? "").slice(0, 10);
  const record = {
    hypothesis: "M3.2",
    run_id: `M3.2-${date}-${shortHead}`,
    host: `${run.host} (${run.os}, ${run.kernel}); ${run.rustc}; ${run.cargo_nextest}; ${run.ssh}; collection ${run.started} → ${run.ended}, samples knob ${samplesKnob}`,
    pin: `The 3.2 daemon door + network path at ${head} (nextest ${nextestRunId}; the tree the sidecar records, clean). The G1/G3 unit halves are the S7 pins listed under P3-19.pins.`,
    derivation: {
      validator: "tools/gortyn-m32/validate-m32-evidence.mjs (--assemble derives this line; the default mode re-derives and compares)",
      evidence_prefix: prefix,
      evidence_files: [`${prefix}-g1.json`, `${prefix}-g3.json`, `${prefix}-nextest.txt`, `${prefix}-run.json`, "M3.2-s7-pins.txt"],
      nextest_run_id: nextestRunId,
      head,
      sandbox: { g1: g1.sandbox_id, g3: g3.sandbox_id, recipe_content_hash: { g1: g1.recipe_content_hash, g3: g3.recipe_content_hash } },
      g1: {
        ssh_version: g1.ssh_version, sshd_port: g1.sshd_port, undeclared_port: rf.port,
        pushed_commit: cp.pushed_commit, served_userauth_rows: servedUserauth.length,
        bound_by: [...new Set(servedUserauth.map((r) => r.bound_by))].sort(),
        held_connection: { before: [rv.held_identities_kind, rv.held_sign_kind_before], after: rv.held_sign_kind_after, eof: rv.held_connection_eof, upstream_unchanged: rv.upstream_kinds_seen_after === rv.upstream_kinds_seen_before },
        capability_denied_rows: { held: heldDenied.length, fresh: freshDenied.length },
        network: { ssh_attempts: sshAttempts.length, denied: deniedNet.length, denied_protocol_label: deniedAttempt?.protocol ?? null },
      },
      g3: { n: g3.n, posture: g3.posture, brokered: legs.brokered, direct: legs.direct, delta_p95_us: delta, bracket_us: G3_BRACKET_US, percentile: "nearest-rank (baselines.rs stats)" },
      s7_pins: pinsFound,
    },
    criteria: [
      { id: "G1.clone-push", expected: "an unmodified git clone and push from a DnsAllowList youki sandbox through the injected stanza, the CONNECT proxy and the brokered userauth signature; the pushed commit is the bare repo's head", actual: `clone exit ${cp.clone_exit}, push exit ${cp.push_exit}; pushed ${cp.pushed_commit} == bare head ${cp.bare_head}; ${g1.ssh_version}`, pass: true, status: "evaluated" },
      { id: "G1.plumbing", expected: "ssh -G inside shows the ProxyCommand (--egress-connect %h %p), IdentityAgent /run/proxenos/agent.sock, GlobalKnownHostsFile /run/proxenos/known_hosts, UserKnownHostsFile /dev/null, StrictHostKeyChecking yes; ssh-add -l inside lists exactly the operator's key through the broker", actual: `proxycommand "${sg.proxycommand}", identityagent ${sg.identityagent}, globalknownhostsfile ${sg.globalknownhostsfile}, userknownhostsfile ${sg.userknownhostsfile}, stricthostkeychecking ${sg.stricthostkeychecking}; ssh-add -l exit ${addBefore.exit} listing ${g1.agent_key_fingerprint}`, pass: true, status: "evaluated" },
      { id: "G1.refusal", expected: "an undeclared port at the same host is refused at the proxy (403 at CONNECT), ssh exits 255 with the helper's one line; the attempt row carries the scheme-default tcp label and the denial destination_not_in_policy", actual: `ssh -p ${rf.port} exit ${rf.exit}; "CONNECT localhost:${rf.port} refused: HTTP/1.1 403"; attempt row protocol ${deniedAttempt?.protocol}, denial ${deniedNet[0]?.reason}`, pass: true, status: "evaluated" },
      { id: "G1.revocation", expected: "revoking the presence capability refuses the next request on an ALREADY-OPEN agent connection (5 then EOF) without contacting the upstream, leaves the sandbox active, and refuses a fresh connection with its own capability_denied row; positive controls (12, 14, ssh-add -l exit 0) before the revoke", actual: `held connection: 11→${rv.held_identities_kind}, 13→${rv.held_sign_kind_before}; revoke cascade ${rv.cascade_count}; identical 13→${rv.held_sign_kind_after}, eof ${rv.held_connection_eof}, upstream kinds ${rv.upstream_kinds_seen_before}→${rv.upstream_kinds_seen_after}; sandbox active ${rv.sandbox_still_active}; ssh-add -l inside after: exit ${rv.ssh_add_l_after?.exit}; capability_denied rows held ${heldDenied.length} / fresh ${freshDenied.length}, held connection closed ${au.held_connection_closed_reason}, engine capability.denied revoked ${au.engine_capability_denied_revoked}`, pass: true, status: "evaluated" },
      { id: "G1.broker-audit", expected: "every served userauth signature is an agent.request row for this sandbox naming the operator's key, the pre-issued presence capability, the sshd host key as destination (destination_bound, bound_by non-empty), posture off; network rows label the declared port ssh and the undeclared one tcp; the network_connections mirror agrees", actual: `${servedUserauth.length} served userauth rows, key ${g1.agent_key_fingerprint}, destination ${g1.sshd_host_key_fingerprint}, bound_by ${[...new Set(servedUserauth.map((r) => r.bound_by))].sort().join("/")}; ${sshAttempts.length} ssh-labelled attempts at ${g1.sshd_port}, ${au.network_allowed} allowed, 1 denied (tcp)`, pass: true, status: "evaluated" },
      { id: "G3.proposal", expected: `PROPOSAL, not a ratified gate: the broker's added sign latency (brokered p95 − direct p95, the same raw client and SSHSIG request, both legs through the rig's relay to the real ssh-agent) is under ${G3_BRACKET_US} µs at posture off; a red is a FINDING carried here, the bracket stays UNRATIFIED until the fleet at 3.4`, actual: `brokered p95 ${us(legs.brokered?.p95)} / direct p95 ${us(legs.direct?.p95)} / delta ${us(delta)} (N = ${g3.n} per leg, nearest-rank; p50 ${us(legs.brokered?.p50)} vs ${us(legs.direct?.p50)}, max ${us(legs.brokered?.max)} vs ${us(legs.direct?.max)}); posture off — the on-posture verdict cost is unmeasured until 3.4`, pass: g3Pass, status: "evaluated" },
      { id: "P3-19.pins", expected: "the S7 network-path commits the rig leans on are on the branch with their discriminate proofs in their bodies", actual: pinsFound.map((p) => `${p.sha.slice(0, 7)} ${p.item}`).join("; "), pass: true, status: "evaluated" },
    ],
    verdict: g3Pass
      ? "MET — G1 evaluated on the container tier (the VM tiers are 3.3's rows); G3 proposed with the numbers above, bracket unratified"
      : "FINDINGS — G1 evaluated on the container tier; G3's proposal bracket is NOT met at this cut (retained as a finding, never moved)",
  };
  return { problems, record };
}

// The committed record must be what derive() says now.
export function validate(opts) {
  if (!existsSync(opts.record)) return [`record missing: ${opts.record}`];
  const lines = readFileSync(opts.record, "utf8").split("\n").filter((l) => l.trim() !== "");
  if (lines.length !== 1) return [`record must be exactly one JSON line (found ${lines.length})`];
  let rec;
  try { rec = JSON.parse(lines[0]); } catch (e) { return [`record is not JSON: ${e.message}`]; }
  const prefix = rec?.derivation?.evidence_prefix ?? PREFIX;
  const { problems, record: want } = derive(opts.transcripts, prefix);
  if (!want) return problems;
  const fail = (m) => problems.push(m);
  if (rec.hypothesis !== "M3.2") fail(`hypothesis is ${JSON.stringify(rec.hypothesis)}, not "M3.2"`);
  for (const k of ["run_id", "host", "pin", "derivation", "criteria", "verdict"]) if (!(k in rec)) fail(`record lacks ${k}`);
  if (rec.run_id !== want.run_id) fail(`run_id ${rec.run_id} != derived ${want.run_id}`);
  if (rec.host !== want.host) fail("host disagrees with the derivation");
  if (rec.pin !== want.pin) fail("pin disagrees with the derivation");
  // Criteria: the complete duty set, evaluated, each byte-equal to its derivation.
  const seen = new Set();
  const criteria = Array.isArray(rec.criteria) ? rec.criteria : [];
  for (const c of criteria) {
    if (seen.has(c.id)) fail(`duplicate criterion id ${c.id}`);
    if (!CRITERIA.includes(c.id)) fail(`unknown criterion id ${c.id}`);
    seen.add(c.id);
    const w = want.criteria.find((x) => x.id === c.id);
    if (!w) continue;
    if (c.status !== "evaluated") fail(`criterion ${c.id} status is ${c.status}, not evaluated`);
    if (c.pass !== w.pass) fail(`criterion ${c.id} pass is ${c.pass}, derived ${w.pass}`);
    for (const k of ["expected", "actual"]) if (c[k] !== w[k]) fail(`criterion ${c.id} ${k} disagrees with the derivation: ${JSON.stringify(c[k])}`);
  }
  for (const id of CRITERIA) if (!seen.has(id)) fail(`missing required criterion ${id}`);
  if (JSON.stringify(rec.derivation) !== JSON.stringify(want.derivation)) fail("derivation disagrees with the transcripts (re-run --assemble and diff)");
  if (rec.verdict !== want.verdict) fail(`verdict ${JSON.stringify(rec.verdict)} != derived ${JSON.stringify(want.verdict)}`);
  return problems;
}

// Hermetic: a synthetic transcript set that assembles and validates, then one
// mutation per check that must fail — the validator proves it discriminates
// before it is trusted.
function selfTest() {
  const root = mkdtempSync(join(tmpdir(), "m32-"));
  const T = join(root, "t");
  const w = (p, s) => { mkdirSync(dirname(join(root, p)), { recursive: true }); writeFileSync(join(root, p), typeof s === "string" ? s : JSON.stringify(s)); };
  const HEAD = "0123456789abcdef0123456789abcdef01234567";
  const NEXTEST_ID = "c58409dd-5ae4-477d-b7c6-f2da53231918";
  const fp = "SHA256:agentkey", hostfp = "SHA256:hostkey", presence = "cap-1";
  const g1 = () => ({
    ssh_version: "OpenSSH_10.0p2", sshd_port: 40001, sandbox_id: "sb-1", presence_capability: presence,
    recipe_content_hash: "h1", agent_key_fingerprint: fp, sshd_host_key_fingerprint: hostfp,
    recipe_policy: { agent_brokering: true, allow_http: false, allowed_destinations: [{ host: 'Exact("localhost")', ports: [40001], protocols: ["ssh"] }] },
    ssh_g: { proxycommand: "/usr/local/bin/proxenos-agent-entrypoint --egress-connect %h %p", identityagent: "/run/proxenos/agent.sock", globalknownhostsfile: "/run/proxenos/known_hosts", userknownhostsfile: "/dev/null", stricthostkeychecking: "true" },
    ssh_add_l_before: { exit: 0, stdout: `256 ${fp} agentkey (ED25519)` },
    clone_push: { url: "ssh://u@localhost:40001/tmp/repo.git", clone_exit: 0, pushed_commit: "abc", push_exit: 0, bare_head: "abc" },
    refusal: { port: 40002, exit: 255, helper_line_present: true, output: "proxenos-agent-entrypoint: --egress-connect: CONNECT localhost:40002 refused: HTTP/1.1 403 Forbidden" },
    revocation: { held_identities_kind: 12, held_sign_kind_before: 14, cascade_count: 1, held_sign_kind_after: 5, held_connection_eof: true, upstream_kinds_seen_before: 7, upstream_kinds_seen_after: 7, sandbox_still_active: true, ssh_add_l_after: { exit: 1, output: "agent refused operation" } },
    audit: {
      agent_rows: [
        { connection_id: "c1", message_type: 13, sign_kind: "userauth", outcome: "served", key_fingerprint: fp, presence_capability: presence, destination_fingerprint: hostfp, client_capability: "destination_bound", bound_by: "session_bind", posture: "off", reason: "" },
        { connection_id: "c2", message_type: 13, sign_kind: "userauth", outcome: "served", key_fingerprint: fp, presence_capability: presence, destination_fingerprint: hostfp, client_capability: "destination_bound", bound_by: "session_bind", posture: "off", reason: "" },
        { connection_id: "held", message_type: 13, sign_kind: "", outcome: "refused", key_fingerprint: "", presence_capability: presence, destination_fingerprint: "", client_capability: "", bound_by: "", posture: "off", reason: "capability_denied" },
        { connection_id: "fresh", message_type: 11, sign_kind: "", outcome: "refused", key_fingerprint: "", presence_capability: presence, destination_fingerprint: "", client_capability: "", bound_by: "", posture: "off", reason: "capability_denied" },
      ],
      agent_served_userauth: 2, held_connection_closed_reason: "capability_denied", engine_capability_denied_revoked: true,
      network_attempted: [{ host: "localhost", port: 40001, protocol: "ssh", event_id: "e1" }, { host: "localhost", port: 40001, protocol: "ssh", event_id: "e2" }, { host: "localhost", port: 40002, protocol: "tcp", event_id: "e3" }],
      network_allowed: 2, network_denied: [{ event_id: "e3", reason: "destination_not_in_policy" }],
      mirror: [{ decision: "allowed", reason: null, closed: true }, { decision: "allowed", reason: null, closed: true }, { decision: "denied", reason: "destination_not_in_policy", closed: false }],
    },
  });
  const brokered = Array.from({ length: 30 }, (_, i) => 600 + i * 10);
  const direct = Array.from({ length: 30 }, (_, i) => 300 + i * 5);
  const g3 = () => ({ n: 30, posture: "off", sandbox_id: "sb-2", recipe_content_hash: "h1", served_sshsig_rows: 30, samples_us: { brokered: [...brokered], direct: [...direct] }, brokered: { p95: nearestRank(brokered, 0.95) }, direct: { p95: nearestRank(direct, 0.95) }, delta_p95_us: nearestRank(brokered, 0.95) - nearestRank(direct, 0.95) });
  const nextest = () => ` Nextest run ID ${NEXTEST_ID} with nextest profile: default\n        PASS [   7.073s] (1/2) proxenos-daemon::integration ${G1_TEST}\n        PASS [   6.642s] (2/2) proxenos-daemon::integration ${G3_TEST}\n     Summary [  13.7s] 2 tests run: 2 passed\n`;
  const run = (over = {}) => ({ head: HEAD, tree_clean: true, host: "odin", os: "linux", kernel: "Linux 7.1", rustc: "rustc 1.98.0", cargo_nextest: "cargo-nextest 0.9", ssh: "OpenSSH_10.2", started: "2026-09-08T09:00:00Z", ended: "2026-09-08T09:01:00Z", knobs: { PROXENOS_BASELINE_SAMPLES: 30 }, ...over });
  // Independent witnesses, not computed from the validator's requirement map.
  const pinBodies = [
    ["48004a3", "Discriminate proofs: 3c5058b5 eff62ee0 38e8a9fd"],
    ["a2fa38d", "Discriminate proofs: e377ed56 91756fb8"],
    ["be74d84", "Verified in the rebuilt image on odin. A missing Include target is ignored: `ssh -G example.com` exits 0. With the stanza present, `ssh -G` reports the injected keywords."],
    ["32eb4e4", "Discriminate proofs: c8c377ff a46e7059 152de386"],
    ["f04cafe", "Discriminate proofs: 2c24d817 5e445092"],
    ["cc8235c", "Discriminate proofs: 2241857c 81ce2241"],
  ];
  const pins = () => pinBodies.map(([sha, body]) => `${sha}${"0".repeat(33)}\n${body}\n----\n`).join("");
  const base = () => {
    rmSync(root, { recursive: true, force: true });
    w("t/M3.2-odin-g1.json", g1()); w("t/M3.2-odin-g3.json", g3()); w("t/M3.2-odin-nextest.txt", nextest()); w("t/M3.2-odin-run.json", run()); w("t/M3.2-s7-pins.txt", pins());
    const { problems, record } = derive(T);
    if (problems.length) throw new Error(`self-test: the clean fixture does not derive: ${JSON.stringify(problems)}`);
    w("record.jsonl", `${JSON.stringify(record)}\n`);
    return record;
  };
  const opts = { record: join(root, "record.jsonl"), transcripts: T };
  const expectFail = (label, needle) => { const p = validate(opts); if (!p.some((m) => m.includes(needle))) throw new Error(`self-test: ${label} was not refused (problems: ${JSON.stringify(p)})`); };
  const editRecord = (f) => { const r = JSON.parse(readFileSync(opts.record, "utf8")); w("record.jsonl", `${JSON.stringify(f(r) ?? r)}\n`); };
  try {
    const clean = base();
    const p0 = validate(opts);
    if (p0.length) throw new Error(`self-test: the clean fixture failed: ${JSON.stringify(p0)}`);
    if (clean.criteria.find((c) => c.id === "G3.proposal").pass !== true) throw new Error("self-test: the clean fixture's G3 does not pass");
    let mutations = 0;
    for (const id of CRITERIA) {
      base(); editRecord((r) => { r.criteria = r.criteria.filter((c) => c.id !== id); });
      expectFail(`criterion ${id} deleted`, `missing required criterion ${id}`); mutations++;
    }
    base(); editRecord((r) => { r.criteria = []; }); expectFail("all criteria deleted", "missing required criterion"); mutations++;
    base(); editRecord((r) => { r.criteria[0].id = "G1.replacement"; }); expectFail("a required criterion replaced", "unknown criterion id G1.replacement"); mutations++;
    base(); { const g = g3(); g.samples_us.brokered[28] = 9999; w("t/M3.2-odin-g3.json", g); } expectFail("the p95 sample edited (index 28: nearest-rank p95 at N = 30 is the second-largest)", "the file's p95"); mutations++;
    base(); w("t/M3.2-odin-nextest.txt", `${nextest()}skip: g3_brokered_sign_latency_vs_direct_upstream: no sshd\n`); expectFail("a skip: line in the log", "carries a skip: line"); mutations++;
    base(); w("t/M3.2-odin-nextest.txt", `${nextest()}        FAIL [   1.0s] (2/2) proxenos-daemon::integration x\n`); expectFail("a FAIL line in the log", "carries a FAIL line"); mutations++;
    base(); w("t/M3.2-odin-run.json", run({ head: "fedcba9876543210fedcba9876543210fedcba98" })); expectFail("sidecar HEAD != the record's pin", "run_id"); mutations++;
    base(); w("t/M3.2-odin-run.json", run({ tree_clean: false })); expectFail("sidecar dirty", "tree_clean is false"); mutations++;
    base(); { const g = g1(); g.clone_push.bare_head = "def"; w("t/M3.2-odin-g1.json", g); } expectFail("push hash != bare head", "!= the bare repo's head"); mutations++;
    base(); { const g = g1(); g.refusal.exit = 1; w("t/M3.2-odin-g1.json", g); } expectFail("refusal exit edited", "exit 1, not 255"); mutations++;
    base(); { const g = g1(); g.revocation.held_sign_kind_after = 14; w("t/M3.2-odin-g1.json", g); } expectFail("the post-revoke held reply served", "not 5 (FAILURE)"); mutations++;
    base(); { const g = g1(); g.revocation.upstream_kinds_seen_after = 8; w("t/M3.2-odin-g1.json", g); } expectFail("the upstream contacted across the refused sign", "more message(s) across the refused sign"); mutations++;
    base(); editRecord((r) => { r.criteria.find((c) => c.id === "G3.proposal").pass = false; }); expectFail("G3 pass flipped", "pass is false, derived true"); mutations++;
    base(); w("t/M3.2-odin-nextest.txt", nextest().replace(NEXTEST_ID, "c58409dd-5ae4-477d-b7c6-f2da5323191")); expectFail("a malformed run id", "malformed nextest run id"); mutations++;
    base(); rmSync(join(T, "M3.2-odin-g3.json")); expectFail("a missing evidence file", "G3 evidence missing"); mutations++;
    base(); editRecord((r) => { const c = r.criteria.find((x) => x.id === "G3.proposal"); c.actual = c.actual.replace(/brokered p95 \d+ µs/, "brokered p95 1 µs"); }); expectFail("prose disagreeing with the derivation", "G3.proposal actual disagrees"); mutations++;
    // Every case below used to leave the unchanged derived record green.
    const g1Mutations = [
      ["missing mirror", (g) => { delete g.audit.mirror; }, "audit.mirror missing"],
      ["missing allowed mirror row", (g) => { g.audit.mirror.shift(); }, "mirror allowed count"],
      ["missing denied mirror row", (g) => { g.audit.mirror.pop(); }, "mirror denied count"],
      ["wrong mirror denial reason", (g) => { g.audit.mirror[2].reason = "protocol_not_allowed"; }, "mirror denied reason"],
      ["unknown mirror decision", (g) => { g.audit.mirror.push({ decision: "unknown", reason: null }); }, "mirror has an unknown decision"],
      ["reason on allowed mirror row", (g) => { g.audit.mirror[0].reason = "destination_not_in_policy"; }, "mirror allowed row carries"],
      ["missing recipe declaration", (g) => { delete g.recipe_policy; }, "recipe_policy.agent_brokering"],
      ["non-brokered recipe", (g) => { g.recipe_policy.agent_brokering = false; }, "recipe_policy.agent_brokering"],
      ["HTTP-enabled recipe", (g) => { g.recipe_policy.allow_http = true; }, "recipe_policy.allow_http"],
      ["wrong recipe hostname", (g) => { g.recipe_policy.allowed_destinations[0].host = 'Exact("elsewhere.invalid")'; }, "destination is not exact localhost"],
      ["wrong recipe port", (g) => { g.recipe_policy.allowed_destinations[0].ports = [22]; }, "recipe_policy ports"],
      ["wrong recipe protocol", (g) => { g.recipe_policy.allowed_destinations[0].protocols = ["https"]; }, "recipe_policy protocols"],
      ["extra recipe destination", (g) => { g.recipe_policy.allowed_destinations.push({ host: 'Exact("extra.invalid")', ports: [22], protocols: ["ssh"] }); }, "exactly one destination"],
      ["clone URL names another port", (g) => { g.clone_push.url = "ssh://u@localhost:22/tmp/repo.git"; }, "clone url port"],
      ["second listed identity", (g) => { g.ssh_add_l_before.stdout += "\n256 SHA256:other extra (ED25519)"; }, "not exactly one"],
      ["the expected fingerprint is only a comment", (g) => { g.ssh_add_l_before.stdout = `256 SHA256:other ${fp} (ED25519)`; }, "does not list the agent key"],
    ];
    for (const [label, edit, needle] of g1Mutations) {
      base(); const g = g1(); edit(g); w("t/M3.2-odin-g1.json", g); expectFail(label, needle); mutations++;
    }
    base(); editRecord((r) => { r.host = "Windows other-host, bogus time and toolchain"; }); expectFail("wrong host provenance", "host disagrees"); mutations++;
    base(); editRecord((r) => { r.pin += " The tree was dirty."; }); expectFail("pin prose contradicts the sidecar", "pin disagrees"); mutations++;
    base(); w("t/M3.2-s7-pins.txt", pins().split("\n").filter((line) => SHA.test(line)).join("\n")); expectFail("all S7 proof bodies missing", "lacks proof run"); mutations++;
    for (const proof of ["3c5058b5", "eff62ee0", "38e8a9fd", "e377ed56", "91756fb8", "c8c377ff", "a46e7059", "152de386", "2c24d817", "5e445092", "2241857c", "81ce2241"]) {
      base(); w("t/M3.2-s7-pins.txt", pins().replace(proof, "deleted")); expectFail(`S7 proof ${proof} missing`, `lacks proof run ${proof}`); mutations++;
    }
    base(); w("t/M3.2-s7-pins.txt", pins().replace("3c5058b5", "deleted") + "\n3c5058b5\n"); expectFail("S7 proof moved into another commit", "48004a3 lacks proof run 3c5058b5"); mutations++;
    base(); w("t/M3.2-s7-pins.txt", pins().replace("`ssh -G example.com` exits 0.", "`ssh -G example.com` exits 1.")); expectFail("image observation contradicted", "lacks image observation"); mutations++;
    if (mutations !== 55) throw new Error(`self-test: ${mutations} mutations, expected 55`);
    console.log(`self-test: the clean fixture assembles, validates, and ${mutations} mutations are refused`);
  } finally { rmSync(root, { recursive: true, force: true }); }
}

const isMain = process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url);
if (isMain) {
  const opts = parseArgs(process.argv.slice(2));
  if (opts.selfTest) { selfTest(); process.exit(0); }
  if (opts.assemble) {
    const { problems, record } = derive(opts.transcripts);
    if (problems.length) { for (const p of problems) console.error(`FAIL: ${p}`); process.exit(1); }
    process.stdout.write(`${JSON.stringify(record)}\n`);
    process.exit(0);
  }
  const problems = validate(opts);
  if (problems.length) { for (const p of problems) console.error(`FAIL: ${p}`); process.exit(1); }
  console.log(`M3.2 evidence: ${opts.record} re-derives from its transcripts`);
}
