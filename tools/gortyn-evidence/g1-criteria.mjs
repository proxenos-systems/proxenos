// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/3.3 S8b (P3-32b) — the G1 evidence checks shared by the M3.2 and
// M3.3 validators.
//
// The G1 rig emits one evidence JSON per tier (`g1.json` on the container
// tier — the M3.2 contract — `g1-avf.json` / `g1-firecracker.json` on the VM
// tiers) with the SAME field names, so the assertions over the clone/push,
// the `ssh -G` plumbing, the undeclared-port refusal, the held-connection
// revocation and the broker's audit rows are ONE body of code here, imported
// by `tools/gortyn-m32/validate-m32-evidence.mjs` (whose committed record
// and 55-mutation self-test are this extraction's oracle: both pass
// unchanged) and by `tools/gortyn-m33/validate-m33-evidence.mjs` (two tier
// blocks over the same body). Also shared: the nextest-transcript and
// run-sidecar checks, the pin-witness logic (a hash alone does not preserve
// its proof — witnesses are bound to their own commit body), the record
// comparison, and the synthetic fixture + mutation table the self-tests
// build on. Tier-specific wording enters through `wording` only; every
// check pushes a line to the caller's `fail` and the derived objects are
// meaningful only when nothing was pushed.
//
// Zero-dependency; node >= 18.

import { existsSync, readFileSync } from "node:fs";

export const NEXTEST_RUN_ID = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
export const SHA = /^[0-9a-f]{40}$/;
/// The rig's self-skip line (`skip: <test>: <reason>`); the VM launch
/// helpers print `skipping <test>: LaunchRecipe failed …` instead. Neither
/// is bare `skip` — proxd's own "skipping backend probe" WARN would match.
export const SKIP_LINE = /^\s*skip:/m;
export const SKIPPING_LINE = /^skipping g1_/m;

/// Nearest-rank percentile (baselines.rs `stats`: rank = ceil(p·n), 1-based).
export function nearestRank(values, p) {
  const sorted = [...values].sort((a, b) => a - b);
  return sorted[Math.max(1, Math.ceil(p * sorted.length)) - 1];
}
export const us = (v) => `${Math.round(v)} µs`;

export function readJson(path, fail, what) {
  if (!existsSync(path)) { fail(`${what} missing: ${path}`); return null; }
  try { return JSON.parse(readFileSync(path, "utf8")); } catch (e) { fail(`${what} is not JSON: ${e.message}`); return null; }
}
export function readText(path, fail, what) {
  if (!existsSync(path)) { fail(`${what} missing: ${path}`); return ""; }
  return readFileSync(path, "utf8");
}

const escapeRegExp = (s) => s.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");

/// The teed `--no-capture` transcript: a run id, a PASS line per named
/// test, no self-skip (each shape in `skipPatterns`), no FAIL. Returns the
/// run id ("" when absent).
export function checkNextestTranscript(nextest, tests, fail, skipPatterns = [SKIP_LINE]) {
  // The whole token after the label, not a hex prefix of it: a UUID with
  // trailing garbage is not a run id.
  const runIdLine = nextest.match(/Nextest run ID (\S+)/);
  const nextestRunId = runIdLine ? runIdLine[1] : (fail("nextest transcript names no run id"), "");
  if (nextestRunId && !NEXTEST_RUN_ID.test(nextestRunId)) fail(`malformed nextest run id: ${nextestRunId}`);
  for (const t of tests) {
    if (!new RegExp(`^\\s*PASS \\[[^\\]]*\\] \\(\\d+/\\d+\\) proxenos-daemon::integration ${escapeRegExp(t)}\\s*$`, "m").test(nextest)) fail(`nextest transcript has no PASS line for ${t}`);
  }
  for (const pattern of skipPatterns) {
    if (pattern === SKIP_LINE) { if (pattern.test(nextest)) fail("nextest transcript carries a skip: line (a leg self-skipped)"); }
    else if (pattern.test(nextest)) fail("nextest transcript carries a skipping line (a VM launch self-skipped)");
  }
  if (/^\s*FAIL \[/m.test(nextest)) fail("nextest transcript carries a FAIL line");
  return nextestRunId;
}

/// The collection sidecar: the tree the numbers came from.
export function checkSidecar(run, fail) {
  const head = typeof run.head === "string" ? run.head : "";
  if (!SHA.test(head)) fail(`sidecar head is not a full sha: ${JSON.stringify(run.head)}`);
  for (const key of ["host", "os", "kernel", "rustc", "cargo_nextest", "ssh", "started", "ended"]) {
    if (typeof run[key] !== "string") fail(`sidecar ${key} must be a string`);
  }
  if (run.tree_clean !== true) fail(`sidecar tree_clean is ${JSON.stringify(run.tree_clean)}, not true`);
  // The flag and the list it was derived from must agree.
  if (!Array.isArray(run.dirty)) fail(`sidecar dirty is ${JSON.stringify(run.dirty)}, not a list`);
  else if (run.dirty.length !== 0) fail(`sidecar dirty lists ${run.dirty.length} path(s) while tree_clean is ${JSON.stringify(run.tree_clean)}`);
  return { head, samplesKnob: run.knobs?.PROXENOS_BASELINE_SAMPLES };
}

/// The G1 body: the recipe declaration, clone/push, plumbing, the refusal,
/// the revocation and the broker/network audit (+ the mirror). Returns the
/// facts the derivation and the criteria are rendered from.
export function checkG1Evidence(g1, fail) {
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

  // clone-push
  const cp = g1.clone_push ?? {};
  if (cp.clone_exit !== 0) fail(`clone exit ${cp.clone_exit}, not 0`);
  if (cp.push_exit !== 0) fail(`push exit ${cp.push_exit}, not 0`);
  if (!cp.pushed_commit || cp.pushed_commit !== cp.bare_head) fail(`pushed commit ${cp.pushed_commit} != the bare repo's head ${cp.bare_head}`);
  if (typeof cp.url !== "string") fail("clone_push.url must be a string");
  const cloneTarget = String(cp.url ?? "").match(/^ssh:\/\/[^@]+@localhost:(\d+)\//);
  if (!cloneTarget) fail(`clone url is not ssh://<user>@localhost:<p>/...: ${cp.url}`);
  else if (Number(cloneTarget[1]) !== g1.sshd_port) fail("clone url port does not match the sshd port");

  // plumbing
  const sg = g1.ssh_g ?? {};
  if (typeof sg.proxycommand !== "string") fail("ssh_g.proxycommand must be a string");
  if (!/--egress-connect %h %p$/.test(String(sg.proxycommand ?? ""))) fail(`ssh -G proxycommand: ${sg.proxycommand}`);
  if (sg.identityagent !== "/run/proxenos/agent.sock") fail(`ssh -G identityagent: ${sg.identityagent}`);
  if (sg.globalknownhostsfile !== "/run/proxenos/known_hosts") fail(`ssh -G globalknownhostsfile: ${sg.globalknownhostsfile}`);
  if (sg.userknownhostsfile !== "/dev/null") fail(`ssh -G userknownhostsfile: ${sg.userknownhostsfile}`);
  if (sg.stricthostkeychecking !== "true") fail(`ssh -G stricthostkeychecking: ${sg.stricthostkeychecking}`);
  const addBefore = g1.ssh_add_l_before ?? {};
  if (addBefore.exit !== 0) fail(`ssh-add -l inside (before) exit ${addBefore.exit}, not 0`);
  if (typeof addBefore.stdout !== "string") fail("ssh_add_l_before.stdout must be a string");
  const identities = String(addBefore.stdout ?? "").trim().split(/\r?\n/);
  if (identities.length !== 1) fail(`ssh-add -l inside lists ${identities.length} identities, not exactly one`);
  if (!g1.agent_key_fingerprint || identities[0].trim().split(/\s+/)[1] !== g1.agent_key_fingerprint) fail("ssh-add -l inside does not list the agent key");

  // refusal
  const rf = g1.refusal ?? {};
  if (rf.exit !== 255) fail(`undeclared-port ssh exit ${rf.exit}, not 255`);
  if (rf.helper_line_present !== true) fail("the helper's refusal line was not present");
  if (typeof rf.output !== "string") fail("refusal.output must be a string");
  if (!new RegExp(`CONNECT localhost:${rf.port} refused: HTTP/1\\.1 403\\b`).test(String(rf.output ?? ""))) fail("refusal output lacks the 403 CONNECT line for the undeclared port");
  if ([22, 80, 443].includes(rf.port) || rf.port === g1.sshd_port) fail(`undeclared port ${rf.port} collides with a declared or scheme-default port`);

  // revocation
  const rv = g1.revocation ?? {};
  if (rv.held_identities_kind !== 12) fail(`held connection REQUEST_IDENTITIES answered ${rv.held_identities_kind}, not 12`);
  if (rv.held_sign_kind_before !== 14) fail(`held connection sign before the revoke answered ${rv.held_sign_kind_before}, not 14`);
  if (rv.held_sign_kind_after !== 5) fail(`held connection sign after the revoke answered ${rv.held_sign_kind_after}, not 5 (FAILURE)`);
  if (rv.held_connection_eof !== true) fail("the held connection was not closed after the refusal");
  if (!Number.isInteger(rv.upstream_kinds_seen_before) || !Number.isInteger(rv.upstream_kinds_seen_after)) fail(`upstream_kinds_seen_before/after ${JSON.stringify([rv.upstream_kinds_seen_before, rv.upstream_kinds_seen_after])} are not integers`);
  else if (rv.upstream_kinds_seen_after !== rv.upstream_kinds_seen_before) fail(`the upstream saw ${rv.upstream_kinds_seen_after - rv.upstream_kinds_seen_before} more message(s) across the refused sign`);
  if (rv.cascade_count !== 1) fail(`revoke cascade count ${rv.cascade_count}, not 1`);
  if (rv.sandbox_still_active !== true) fail("the sandbox did not stay active across the revoke");
  if (!(Number.isInteger(rv.ssh_add_l_after?.exit) && rv.ssh_add_l_after.exit !== 0)) fail(`ssh-add -l inside after the revoke exited ${rv.ssh_add_l_after?.exit}, not non-zero`);

  // broker-audit (+ the revocation's audit half)
  const au = g1.audit ?? {};
  const rows = Array.isArray(au.agent_rows) ? au.agent_rows : (fail("audit.agent_rows missing"), []);
  const presence = g1.presence_capability;
  if (typeof presence !== "string" || presence.length === 0) fail("presence_capability must be a nonempty string");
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
    if (typeof r.connection_id !== "string" || r.connection_id.length === 0) fail("a capability_denied row has no connection id");
    if (r.posture !== "off") fail(`a capability_denied row's posture is ${r.posture}`);
    if (r.presence_capability !== presence) fail("a capability_denied row names another presence capability");
    if (r.outcome !== "refused") fail(`a capability_denied row's outcome is ${r.outcome}`);
  }
  // Audit rows retain sequence order. Join the refusal to the positive
  // controls: a fresh connection's first sign can also earn 5 + EOF.
  if (heldDenied.length === 1) {
    const held = heldDenied[0];
    const before = rows.slice(0, rows.indexOf(held));
    const sameHeld = (r) => typeof held.connection_id === "string" && held.connection_id.length > 0
      && r.connection_id === held.connection_id && r.presence_capability === presence
      && r.posture === "off" && r.outcome === "served";
    const identitiesIndex = before.findIndex((r) => sameHeld(r) && r.message_type === 11);
    if (identitiesIndex < 0) fail("the held connection has no served identities before its refusal");
    if (!before.some((r, i) => identitiesIndex >= 0 && i > identitiesIndex && sameHeld(r)
      && r.message_type === 13 && r.sign_kind === "sshsig" && r.namespace === "git"
      && r.key_fingerprint === g1.agent_key_fingerprint)) {
      fail("the held connection has no served git SSHSIG after its identities and before its refusal");
    }
  }
  if (heldDenied[0] && freshDenied.some((r) => r.connection_id === heldDenied[0].connection_id)) fail("the fresh connection's refusal shares the held connection's id");
  if (au.held_connection_closed_reason !== "capability_denied") fail(`the held connection closed with reason ${au.held_connection_closed_reason}`);
  if (au.engine_capability_denied_revoked !== true) fail("no engine capability.denied row with reason revoked for the revoked capability");
  const attempted = Array.isArray(au.network_attempted) ? au.network_attempted : (fail("audit.network_attempted missing"), []);
  const deniedNet = Array.isArray(au.network_denied) ? au.network_denied : (fail("audit.network_denied missing"), []);
  // Counts and joins require actual event identities: duplicate attempts
  // cannot supply two CONNECTs, and absent ids must never join as undefined.
  const attemptIds = new Set();
  for (const a of attempted) {
    if (typeof a.event_id !== "string" || a.event_id.length === 0) fail("a network attempt has no event id");
    else if (attemptIds.has(a.event_id)) fail(`duplicate network attempt event id ${a.event_id}`);
    else attemptIds.add(a.event_id);
  }
  for (const d of deniedNet) {
    if (typeof d.event_id !== "string" || d.event_id.length === 0) fail("a network denial has no event id");
  }
  const sshAttempts = attempted.filter((a) => a.host === "localhost" && a.port === g1.sshd_port);
  if (sshAttempts.length < 2) fail(`network attempts at the declared port: ${sshAttempts.length}, want >= 2`);
  for (const a of sshAttempts) if (a.protocol !== "ssh") fail(`a declared-port attempt row carries protocol ${a.protocol}, not ssh`);
  if (deniedNet.length !== 1) fail(`network.connection_denied rows: ${deniedNet.length}, want exactly 1`);
  if (deniedNet[0] && deniedNet[0].reason !== "destination_not_in_policy") fail(`the denial's reason is ${deniedNet[0].reason}`);
  const deniedAttempt = deniedNet[0] ? attempted.find((a) => a.event_id === deniedNet[0].event_id) : null;
  if (!deniedAttempt) fail("the denial's attempt row is missing");
  else {
    if (deniedAttempt.host !== "localhost") fail(`the denied attempt is at host ${deniedAttempt.host}, not localhost`);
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

  const boundBy = [...new Set(servedUserauth.map((r) => r.bound_by))].sort();
  return { cp, sg, addBefore, rf, rv, au, servedUserauth, heldDenied, freshDenied, sshAttempts, deniedNet, deniedAttempt, boundBy };
}

/// The record's `derivation.g1` block (the M3.2 shape, key order fixed).
export function g1Derivation(g1, f) {
  return {
    ssh_version: g1.ssh_version, sshd_port: g1.sshd_port, undeclared_port: f.rf.port,
    pushed_commit: f.cp.pushed_commit, served_userauth_rows: f.servedUserauth.length,
    bound_by: f.boundBy,
    held_connection: { before: [f.rv.held_identities_kind, f.rv.held_sign_kind_before], after: f.rv.held_sign_kind_after, eof: f.rv.held_connection_eof, upstream_unchanged: f.rv.upstream_kinds_seen_after === f.rv.upstream_kinds_seen_before },
    capability_denied_rows: { held: f.heldDenied.length, fresh: f.freshDenied.length },
    network: { ssh_attempts: f.sshAttempts.length, denied: f.deniedNet.length, denied_protocol_label: f.deniedAttempt?.protocol ?? null },
  };
}

/// The five G1 criteria. `wording.idPrefix` names the tier block
/// (`G1.` on M3.2, `G1.avf.` / `G1.firecracker.` on M3.3), `wording.sandbox`
/// the sandbox the clone ran from, `wording.plumbingNote` an optional
/// clause on how the plumbing reached the guest (the VM tiers).
export function g1Criteria(g1, f, wording) {
  const { cp, sg, addBefore, rf, rv, au, servedUserauth, heldDenied, freshDenied, sshAttempts, deniedNet, deniedAttempt, boundBy } = f;
  const id = (s) => `${wording.idPrefix}${s}`;
  const plumbingNote = wording.plumbingNote ? `; ${wording.plumbingNote}` : "";
  return [
    { id: id("clone-push"), expected: `an unmodified git clone and push from ${wording.sandbox} through the injected stanza, the CONNECT proxy and the brokered userauth signature; the pushed commit is the bare repo's head`, actual: `clone exit ${cp.clone_exit}, push exit ${cp.push_exit}; pushed ${cp.pushed_commit} == bare head ${cp.bare_head}; ${g1.ssh_version}`, pass: true, status: "evaluated" },
    { id: id("plumbing"), expected: `ssh -G inside shows the ProxyCommand (--egress-connect %h %p), IdentityAgent /run/proxenos/agent.sock, GlobalKnownHostsFile /run/proxenos/known_hosts, UserKnownHostsFile /dev/null, StrictHostKeyChecking yes; ssh-add -l inside lists exactly the operator's key through the broker${plumbingNote}`, actual: `proxycommand "${sg.proxycommand}", identityagent ${sg.identityagent}, globalknownhostsfile ${sg.globalknownhostsfile}, userknownhostsfile ${sg.userknownhostsfile}, stricthostkeychecking ${sg.stricthostkeychecking}; ssh-add -l exit ${addBefore.exit} listing ${g1.agent_key_fingerprint}`, pass: true, status: "evaluated" },
    { id: id("refusal"), expected: "an undeclared port at the same host is refused at the proxy (403 at CONNECT), ssh exits 255 with the helper's one line; the attempt row carries the scheme-default tcp label and the denial destination_not_in_policy", actual: `ssh -p ${rf.port} exit ${rf.exit}; "CONNECT localhost:${rf.port} refused: HTTP/1.1 403"; attempt row protocol ${deniedAttempt?.protocol}, denial ${deniedNet[0]?.reason}`, pass: true, status: "evaluated" },
    { id: id("revocation"), expected: "revoking the presence capability refuses the next request on an ALREADY-OPEN agent connection (5 then EOF) without contacting the upstream, leaves the sandbox active, and refuses a fresh connection with its own capability_denied row; positive controls (12, 14, ssh-add -l exit 0) before the revoke", actual: `held connection: 11→${rv.held_identities_kind}, 13→${rv.held_sign_kind_before}; revoke cascade ${rv.cascade_count}; identical 13→${rv.held_sign_kind_after}, eof ${rv.held_connection_eof}, upstream kinds ${rv.upstream_kinds_seen_before}→${rv.upstream_kinds_seen_after}; sandbox active ${rv.sandbox_still_active}; ssh-add -l inside after: exit ${rv.ssh_add_l_after?.exit}; capability_denied rows held ${heldDenied.length} / fresh ${freshDenied.length}, held connection closed ${au.held_connection_closed_reason}, engine capability.denied revoked ${au.engine_capability_denied_revoked}`, pass: true, status: "evaluated" },
    { id: id("broker-audit"), expected: "every served userauth signature is an agent.request row for this sandbox naming the operator's key, the pre-issued presence capability, the sshd host key as destination (destination_bound, bound_by non-empty), posture off; network rows label the declared port ssh and the undeclared one tcp; the network_connections mirror agrees", actual: `${servedUserauth.length} served userauth rows, key ${g1.agent_key_fingerprint}, destination ${g1.sshd_host_key_fingerprint}, bound_by ${boundBy.join("/")}; ${sshAttempts.length} ssh-labelled attempts at ${g1.sshd_port}, ${au.network_allowed} allowed, 1 denied (tcp)`, pass: true, status: "evaluated" },
  ];
}

/// Pin witnesses: each named commit occurs exactly once in the `git log`
/// transcript (`%H` headers) and its OWN body carries every listed proof
/// run id and every listed observation phrase (compared lowercase,
/// whitespace-collapsed) — another commit cannot supply a missing one.
export function checkPins(pins, expected, fail, label) {
  const pinHeaders = [...pins.matchAll(/^([0-9a-f]{40})$/gm)];
  const pinsFound = [];
  for (const p of expected) {
    const matches = pinHeaders.filter((m) => m[1].startsWith(p.sha));
    if (matches.length !== 1) {
      fail(`${label} ${p.sha} (${p.item}) must occur exactly once in the pins transcript`);
      continue;
    }
    const m = matches[0];
    const next = pinHeaders[pinHeaders.indexOf(m) + 1];
    const body = pins.slice(m.index + m[0].length, next?.index ?? pins.length);
    // Older bodies record abbreviated IDs; newer bodies use full UUIDs.
    // Match the whole identifier so a malformed or unrelated token cannot
    // supply a witness merely by containing its eight-character prefix.
    // Unicode letters, marks and numbers belong to the same identifier;
    // Markdown punctuation still delimits a standalone witness.
    const proofTokens = body.match(/[\p{L}\p{M}\p{N}_-]+/gu) ?? [];
    for (const proof of p.proofs ?? []) {
      if (!proofTokens.some((token) => token === proof
        || (NEXTEST_RUN_ID.test(token) && token.startsWith(`${proof}-`)))) {
        fail(`${label} ${p.sha} lacks proof run ${proof} in its own body`);
      }
    }
    const normalizedBody = body.toLowerCase().replace(/\s+/g, " ");
    for (const observation of p.observations ?? []) {
      if (!normalizedBody.includes(observation)) fail(`${label} ${p.sha} lacks image observation: ${observation}`);
    }
    pinsFound.push({ sha: m[1], item: p.item });
  }
  return pinsFound;
}

/// The committed record against the derived one: the hypothesis, the
/// top-level keys, run_id/host/pin, the complete duty set of criteria (each
/// evaluated, byte-equal to its derivation), the derivation, the verdict.
export function compareRecord(rec, want, hypothesis, criteriaIds, fail) {
  if (rec.hypothesis !== hypothesis) fail(`hypothesis is ${JSON.stringify(rec.hypothesis)}, not ${JSON.stringify(hypothesis)}`);
  for (const k of ["run_id", "host", "pin", "derivation", "criteria", "verdict"]) if (!(k in rec)) fail(`record lacks ${k}`);
  if (rec.run_id !== want.run_id) fail(`run_id ${rec.run_id} != derived ${want.run_id}`);
  if (rec.host !== want.host) fail("host disagrees with the derivation");
  if (rec.pin !== want.pin) fail("pin disagrees with the derivation");
  const seen = new Set();
  const criteria = Array.isArray(rec.criteria) ? rec.criteria : [];
  for (const c of criteria) {
    if (seen.has(c.id)) fail(`duplicate criterion id ${c.id}`);
    if (!criteriaIds.includes(c.id)) fail(`unknown criterion id ${c.id}`);
    seen.add(c.id);
    const w = want.criteria.find((x) => x.id === c.id);
    if (!w) continue;
    if (c.status !== "evaluated") fail(`criterion ${c.id} status is ${c.status}, not evaluated`);
    if (c.pass !== w.pass) fail(`criterion ${c.id} pass is ${c.pass}, derived ${w.pass}`);
    for (const k of ["expected", "actual"]) if (c[k] !== w[k]) fail(`criterion ${c.id} ${k} disagrees with the derivation: ${JSON.stringify(c[k])}`);
  }
  for (const id of criteriaIds) if (!seen.has(id)) fail(`missing required criterion ${id}`);
  if (JSON.stringify(rec.derivation) !== JSON.stringify(want.derivation)) fail("derivation disagrees with the transcripts (re-run --assemble and diff)");
  if (rec.verdict !== want.verdict) fail(`verdict ${JSON.stringify(rec.verdict)} != derived ${JSON.stringify(want.verdict)}`);
}

// --- the self-tests' shared fixture --------------------------------------

/// A complete synthetic G1 evidence document (the M3.2 self-test's fixture,
/// verbatim). `over` is spread on top for the tier-specific fields the VM
/// tiers add (`tier`, `launch_kind`, the holder block).
export function syntheticG1Evidence(over = {}) {
  const fp = "SHA256:agentkey", hostfp = "SHA256:hostkey", presence = "cap-1";
  return {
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
        { connection_id: "held", message_type: 11, sign_kind: "", outcome: "served", key_fingerprint: "", presence_capability: presence, destination_fingerprint: "", client_capability: "", bound_by: "", posture: "off", reason: "" },
        { connection_id: "held", message_type: 13, sign_kind: "sshsig", namespace: "git", outcome: "served", key_fingerprint: fp, presence_capability: presence, destination_fingerprint: "", client_capability: "", bound_by: "none", posture: "off", reason: "" },
        { connection_id: "held", message_type: 13, sign_kind: "", outcome: "refused", key_fingerprint: "", presence_capability: presence, destination_fingerprint: "", client_capability: "", bound_by: "", posture: "off", reason: "capability_denied" },
        { connection_id: "fresh", message_type: 11, sign_kind: "", outcome: "refused", key_fingerprint: "", presence_capability: presence, destination_fingerprint: "", client_capability: "", bound_by: "", posture: "off", reason: "capability_denied" },
      ],
      agent_served_userauth: 2, held_connection_closed_reason: "capability_denied", engine_capability_denied_revoked: true,
      network_attempted: [{ host: "localhost", port: 40001, protocol: "ssh", event_id: "e1" }, { host: "localhost", port: 40001, protocol: "ssh", event_id: "e2" }, { host: "localhost", port: 40002, protocol: "tcp", event_id: "e3" }],
      network_allowed: 2, network_denied: [{ event_id: "e3", reason: "destination_not_in_policy" }],
      mirror: [{ decision: "allowed", reason: null, closed: true }, { decision: "allowed", reason: null, closed: true }, { decision: "denied", reason: "destination_not_in_policy", closed: false }],
    },
    ...over,
  };
}
export const SYNTHETIC_AGENT_KEY = "SHA256:agentkey";

/// One mutation per G1 check that must be refused — `[label, edit(g1),
/// needle]`; each self-test applies them to its own fixture. Every case in
/// the second group once left an unchanged derived record green.
export const G1_EVIDENCE_MUTATIONS = [
  ["push hash != bare head", (g) => { g.clone_push.bare_head = "def"; }, "!= the bare repo's head"],
  ["refusal exit edited", (g) => { g.refusal.exit = 1; }, "exit 1, not 255"],
  ["the post-revoke held reply served", (g) => { g.revocation.held_sign_kind_after = 14; }, "not 5 (FAILURE)"],
  ["the upstream contacted across the refused sign", (g) => { g.revocation.upstream_kinds_seen_after = 8; }, "more message(s) across the refused sign"],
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
  ["held refusal moved to a new connection", (g) => { g.audit.agent_rows.find((r) => r.message_type === 13 && r.reason === "capability_denied").connection_id = "reconnected"; }, "no served identities before its refusal"],
  ["held positive identities missing", (g) => { g.audit.agent_rows = g.audit.agent_rows.filter((r) => !(r.connection_id === "held" && r.message_type === 11)); }, "no served identities before its refusal"],
  ["held positive sign missing", (g) => { g.audit.agent_rows = g.audit.agent_rows.filter((r) => !(r.connection_id === "held" && r.sign_kind === "sshsig")); }, "no served git SSHSIG after its identities and before its refusal"],
  ["held positive sign names another key", (g) => { g.audit.agent_rows.find((r) => r.connection_id === "held" && r.sign_kind === "sshsig").key_fingerprint = "SHA256:other"; }, "no served git SSHSIG after its identities and before its refusal"],
  ["held positive sign precedes identities", (g) => { const rows = g.audit.agent_rows; const i = rows.findIndex((r) => r.connection_id === "held" && r.message_type === 11); [rows[i], rows[i + 1]] = [rows[i + 1], rows[i]]; }, "no served git SSHSIG after its identities and before its refusal"],
  ["held positive controls moved after refusal", (g) => { const rows = g.audit.agent_rows; const i = rows.findIndex((r) => r.connection_id === "held" && r.message_type === 11); rows.push(...rows.splice(i, 2)); }, "no served identities before its refusal"],
  ["second listed identity", (g) => { g.ssh_add_l_before.stdout += "\n256 SHA256:other extra (ED25519)"; }, "not exactly one"],
  ["the expected fingerprint is only a comment", (g) => { g.ssh_add_l_before.stdout = `256 SHA256:other ${SYNTHETIC_AGENT_KEY} (ED25519)`; }, "does not list the agent key"],
  // The 3.3 re-review's five: fields the validator read but never compared.
  ["the denied attempt names another host", (g) => { g.audit.network_attempted.find((a) => a.event_id === "e3").host = "elsewhere.invalid"; }, "the denied attempt is at host"],
  ["the fresh refusal has no connection id", (g) => { delete g.audit.agent_rows.find((r) => r.connection_id === "fresh").connection_id; }, "has no connection id"],
  ["the fresh refusal's connection id is empty", (g) => { g.audit.agent_rows.find((r) => r.connection_id === "fresh").connection_id = ""; }, "has no connection id"],
  ["a status-prefixed refusal line", (g) => { g.refusal.output = g.refusal.output.replace("403 Forbidden", "4030 Forbidden"); }, "lacks the 403 CONNECT line"],
  ["the upstream kind counts as numeric strings", (g) => { g.revocation.upstream_kinds_seen_before = "7"; g.revocation.upstream_kinds_seen_after = "7"; }, "are not integers"],
  ["the presence capability as an array", (g) => { g.presence_capability = [g.presence_capability]; }, "presence_capability must be a nonempty string"],
  ["duplicate network attempt event ids", (g) => { g.audit.network_attempted[1].event_id = g.audit.network_attempted[0].event_id; }, "duplicate network attempt event id"],
  ["an allowed network attempt has no event id", (g) => { delete g.audit.network_attempted[0].event_id; }, "a network attempt has no event id"],
  ["both sides of the denied event join have no id", (g) => {
    const denied = g.audit.network_denied[0];
    const attempt = g.audit.network_attempted.find((a) => a.event_id === denied.event_id);
    delete attempt.event_id;
    delete denied.event_id;
  }, "a network denial has no event id"],
  ["the clone URL as an array", (g) => { g.clone_push.url = [g.clone_push.url]; }, "clone_push.url must be a string"],
  ["the ProxyCommand as an array", (g) => { g.ssh_g.proxycommand = [g.ssh_g.proxycommand]; }, "ssh_g.proxycommand must be a string"],
  ["the identities output as an array", (g) => { g.ssh_add_l_before.stdout = [g.ssh_add_l_before.stdout]; }, "ssh_add_l_before.stdout must be a string"],
  ["the refusal output as an array", (g) => { g.refusal.output = [g.refusal.output]; }, "refusal.output must be a string"],
];
