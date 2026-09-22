#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/4.6 P4-57 — the counted-budget driver on R.
//
// The first counted budget spent live: N forwarded signs served with
// `counted = true`, the (N+1)-th refused `budget_exhausted` and relayed to
// R, and the mesh connection still up afterwards — proven by a control
// series through an UNCOUNTED record that never exhausts, on the same
// connection. This driver COLLECTS the two ssh series, every invocation's
// stamps on R's clock and R's windowed log; `validate-m46-evidence.mjs`
// re-derives the counted rows, the exhaustion refusal on both seats, the
// relayed reason, the still-up reads and the `future/0111` guard from the two
// seats' committed harvests.
//
// The counted ledger MUST be virgin (no `grant.allowed{…-counted}` on K
// since the seq-5 install), because exhaustion is one-shot: a leg run
// against a spent ledger refuses early and proves nothing. The precheck
// reads K's chain over ssh and refuses on any counted allow — and refuses a
// FULL page (the server caps a page at 10 000 rows oldest-first, so a full
// page cannot prove the absence it is asked for).
//
// K's upstream agent must list the counted AND the control key before the
// first sign: a dead or emptied hold agent would take the verdict (a unit
// spent) and then fail upstream, costing the virgin ledger for nothing.
//
// The budget and the counted record are the committed seq-5 facts
// (`loadFleetFacts`: the counted record's `use_count`, 20), never flags:
// `budget` served, then exactly ONE more sign, refused.
//
// ONE-SHOT: the record is written after EVERY invocation (marked in
// progress until the series ends) and BEFORE any assertion, and the counted
// series STOPS at the first unexpected exit (a failure inside the budget
// has already spent the virgin ledger; spending more only muddies what the
// harvest shows). A ^C or a dropped session kills the in-flight ssh, which
// is recorded as that invocation's outcome. Run it inside tmux. A botched
// leg is recovered only by a ceremony (the plan's `-counted-2` record folded
// into A).
//
//   budget-fleet.mjs --test-client PATH --state-dir DIR --door SOCK
//                    --counted-key PUB --control-key PUB --target-uuid UUID
//                    --peer-uuid UUID --peer-ssh TARGET --peer-test-client PATH
//                    --peer-state-dir DIR --peer-agent-sock PATH
//                    --counted-since SEQ --log FILE --out-dir DIR
//                    [--control-n 25] [--connect-timeout 20] [--ssh-bin ssh]
//   budget-fleet.mjs --self-test
//
// Writes `M4.6-budget-driver.json` and `M4.6-budget-mesh-log-mac-dev.txt`
// (R's log windowed to [started − 60 s, ended + 5 s]).

import assert from "node:assert/strict";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import {
  parseOptions, positiveInteger, requireOptions, runArgv, runMain, shellWord,
} from "../gortyn-m24/common.mjs";
import { FORWARDING_RECORDS, SEAT_UUIDS, UUID_RE, isMain, isoUs, loadFleetFacts, nowIsoUs, trapSignals, windowLines } from "./m46-common.mjs";
import { checkTag98 } from "./g5-fleet.mjs";

const NAME = "budget-fleet";
const TRANSCRIPTS = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..", "docs/prds/gortyn/results/transcripts");
const SERVER_PAGE_CAP = 10_000;
const SLICE_LEAD_US = 60_000_000;
const SLICE_TAIL_US = 5_000_000;

export function parseConfig(argv, facts = loadFleetFacts(TRANSCRIPTS)) {
  const options = parseOptions(argv, {});
  requireOptions(
    options,
    ["test-client", "state-dir", "door", "counted-key", "control-key", "target-uuid", "peer-uuid",
      "peer-ssh", "peer-test-client", "peer-state-dir", "peer-agent-sock", "counted-since", "log", "out-dir"],
    ["control-n", "connect-timeout", "ssh-bin"],
  );
  if (!UUID_RE.test(options["target-uuid"])) throw new Error("--target-uuid must be a canonical uuid");
  if (!UUID_RE.test(options["peer-uuid"])) throw new Error("--peer-uuid must be a canonical uuid");
  const budget = facts.keys.counted.use_count;
  assert(Number.isSafeInteger(budget) && budget > 0, `the counted record's use_count is ${budget} in the committed facts`);
  return {
    testClient: options["test-client"],
    stateDir: options["state-dir"],
    door: options.door,
    countedKey: options["counted-key"],
    controlKey: options["control-key"],
    targetUuid: options["target-uuid"],
    peerUuid: options["peer-uuid"],
    // These three reach K's login shell: one word each.
    peerSsh: shellWord(options["peer-ssh"], "--peer-ssh"),
    peerTestClient: shellWord(options["peer-test-client"], "--peer-test-client"),
    peerStateDir: shellWord(options["peer-state-dir"], "--peer-state-dir"),
    peerAgentSock: shellWord(options["peer-agent-sock"], "--peer-agent-sock"),
    countedGrantId: FORWARDING_RECORDS.counted.grant_id,
    countedFp: facts.keys.counted.fingerprint,
    controlFp: facts.keys.control.fingerprint,
    countedSince: positiveInteger(options["counted-since"], 0, "--counted-since"),
    log: options.log,
    outDir: options["out-dir"],
    countedN: budget + 1,
    controlN: positiveInteger(options["control-n"] ?? "25", 1, "--control-n"),
    budget,
    connectTimeout: positiveInteger(options["connect-timeout"] ?? "20", 1, "--connect-timeout"),
    sshBin: options["ssh-bin"] ?? "ssh",
  };
}

/// The counted ledger is virgin iff K's chain since `countedSince` carries
/// NO `grant.allowed` naming the counted grant — read from a page that is
/// not full (a full page is the server's cap, not the chain's end).
export function assertVirginLedger(rows, cfg) {
  assert(rows.length < SERVER_PAGE_CAP, `K returned a FULL page (${rows.length} grant.allowed rows since ${cfg.countedSince}) — the read cannot prove the ledger virgin; pass a later --counted-since`);
  const spent = rows.filter((r) => r.event_kind === "grant.allowed" && r.payload?.grant_id === cfg.countedGrantId);
  assert.equal(spent.length, 0, `the counted ledger is NOT virgin: ${spent.length} grant.allowed{${cfg.countedGrantId}} on K since seq ${cfg.countedSince} — exhaustion is one-shot, STOP`);
}

export function sshArgv(cfg, key) {
  return [
    cfg.sshBin,
    "-o", `IdentityAgent=${cfg.door}`,
    "-o", "IdentitiesOnly=yes",
    "-i", key,
    "-o", "BatchMode=yes",
    "-o", `ConnectTimeout=${cfg.connectTimeout}`,
    "-o", "ControlMaster=no",
    "-o", "ControlPath=none",
    `core@${cfg.targetUuid}.mesh`,
    "true",
  ];
}

/// K's upstream (the agent K's `ssh_agent_socket` names) must list the
/// counted and the control key: the verdict spends a unit BEFORE upstream
/// contact, so an upstream that cannot sign would burn the virgin ledger.
export function assertPeerAgentHolds(listing, cfg) {
  for (const [what, fp] of [["counted", cfg.countedFp], ["control", cfg.controlFp]]) {
    assert(String(listing).includes(fp), `K's upstream agent (${cfg.peerAgentSock}) does not list the ${what} key ${fp} — is the hold agent up with the keys added?`);
  }
}

function peerAgentListing(cfg, runFn) {
  const r = runFn([cfg.sshBin, "-o", "BatchMode=yes", cfg.peerSsh, `SSH_AUTH_SOCK=${cfg.peerAgentSock} ssh-add -l`]);
  assert.equal(r.status, 0, `ssh-add -l on K's upstream agent failed (status ${r.status}): ${String(r.stderr).trim() || String(r.stdout).trim()}`);
  return String(r.stdout);
}

function peerCountedRows(cfg, runFn) {
  const remote = [cfg.peerTestClient, "--state-dir", cfg.peerStateDir, "query-audit", "--kind", "grant.allowed", "--limit", String(SERVER_PAGE_CAP), "--since", String(cfg.countedSince)].join(" ");
  const r = runFn([cfg.sshBin, "-o", "BatchMode=yes", cfg.peerSsh, remote]);
  assert.equal(r.status, 0, `reading K's counted rows over ssh failed (status ${r.status}): ${String(r.stderr).trim()}`);
  const rows = JSON.parse(r.stdout);
  assert(Array.isArray(rows), "K's query-audit did not print an array");
  return rows;
}

function run(cfg, { env, deps = {} } = {}) {
  const runFn = deps.run ?? runArgv;
  const readLog = deps.readLog ?? (() => readFileSync(cfg.log, "utf8"));
  const now = deps.now ?? nowIsoUs;
  mkdirSync(cfg.outDir, { recursive: true });

  const tag98 = runFn([cfg.testClient, "--state-dir", cfg.stateDir, "fleet", "status"]);
  assert.equal(tag98.status, 0, `fleet status failed (status ${tag98.status}): ${String(tag98.stderr).trim()}`);
  checkTag98(JSON.parse(tag98.stdout), cfg);
  assertPeerAgentHolds(peerAgentListing(cfg, runFn), cfg);
  const virgin = peerCountedRows(cfg, runFn);
  assertVirginLedger(virgin, cfg);

  // Keeps node alive through a ^C / hangup: the in-flight ssh (same process
  // group) dies with it and returns, and THAT is recorded as the departure
  // that stops the series (a synchronous loop never yields to a JS handler).
  const trap = deps.trap ?? trapSignals();
  const started = now();
  const counted = [];
  const control = [];
  let aborted = null;
  const record = (extra = {}) => ({
    leg: "budget",
    dialer_seat: "mac-dev",
    key_holder_seat: "odin-dev",
    target_uuid: cfg.targetUuid,
    peer_uuid: cfg.peerUuid,
    counted_grant_id: cfg.countedGrantId,
    counted_since: cfg.countedSince,
    virgin_read: { rows: virgin.length, counted_allows: 0 },
    budget: cfg.budget,
    counted_n: cfg.countedN,
    control_n: cfg.controlN,
    started,
    counted,
    control,
    ...extra,
  });
  const recordPath = join(cfg.outDir, "M4.6-budget-driver.json");
  const flush = (r) => writeFileSync(recordPath, `${JSON.stringify(r, null, 2)}\n`);
  // A spawn failure or a timeout (runArgv THROWS on both) is recorded as the
  // invocation's outcome, never thrown past the record: a counted sign that
  // timed out may still have been served and spent a unit. The record is
  // flushed after every invocation, marked in progress.
  const invoke = (key, i, series) => {
    const t_start = now();
    let c;
    try {
      const r = runFn(sshArgv(cfg, key), { env, timeoutMs: (cfg.connectTimeout + 10) * 1000 });
      c = { i, t_start, t_end: now(), exit: r.status, signal: r.signal ?? null, stderr: String(r.stderr).trim().slice(0, 2000) };
    } catch (e) {
      c = { i, t_start, t_end: now(), exit: null, signal: null, stderr: "", error: String(e.message).slice(0, 2000) };
    }
    series.push(c);
    flush(record({ aborted: "in progress — the driver did not finish the series" }));
    return c;
  };
  const outcome = (c) => (c.error != null ? `failed to run (${c.error})` : c.signal != null ? `was killed by ${c.signal}` : `exited ${c.exit} (${c.stderr.split("\n")[0] ?? ""})`);
  // The expected shape: `budget` served (exit 0), then the refusal (255 with
  // the agent's refusal on stderr). The series stops at the first departure.
  const expectCounted = (c) => (c.i < cfg.budget ? c.exit === 0 : c.exit === 255 && /agent refused operation/.test(c.stderr));
  for (let i = 0; i < cfg.countedN; i++) {
    const c = invoke(cfg.countedKey, i, counted);
    if (!expectCounted(c)) { aborted = `counted #${i} ${outcome(c)}, expected ${i < cfg.budget ? "exit 0 (within the budget)" : "exit 255 with `agent refused operation`"}`; break; }
  }
  if (aborted == null) {
    for (let i = 0; i < cfg.controlN; i++) {
      const c = invoke(cfg.controlKey, i, control);
      if (c.exit !== 0) { aborted = `control #${i} ${outcome(c)} — the connection did not survive exhaustion, or the uncounted record refused`; break; }
    }
  }
  const ended = now();

  // The record goes down before anything else can throw (a missing log
  // must not lose which signs ran).
  let sliceError = null;
  try {
    writeFileSync(join(cfg.outDir, "M4.6-budget-mesh-log-mac-dev.txt"),
      windowLines(readLog(), isoUs(started) - SLICE_LEAD_US, isoUs(ended) + SLICE_TAIL_US));
  } catch (e) { sliceError = e.message; }
  const driver = record({ ended, aborted, ...(sliceError != null ? { slice_error: sliceError } : {}) });
  flush(driver);
  trap.dispose?.();
  assert.equal(aborted, null, `${aborted} — the record is written (${cfg.outDir}/M4.6-budget-driver.json); the leg is NOT evidence of a clean budget`);
  assert.equal(sliceError, null, `R's log slice could not be written (${sliceError}) — the record is written; re-cut the slice from ${cfg.log} over [${started} − 60 s, ${ended} + 5 s]`);
  process.stderr.write(`${NAME}: ${cfg.budget} counted served, refused at #${cfg.budget}, ${cfg.controlN} control served → ${cfg.outDir}/M4.6-budget-driver.json\n`);
  return driver;
}

// --- self-test ---------------------------------------------------------------

function selfTest() {
  let checks = 0;
  const K_UUID = SEAT_UUIDS["odin-dev"];
  const T_UUID = SEAT_UUIDS.frigg;
  const countedGrantId = "agent-fwd-odin-dev-from-mac-dev-counted";

  // assertVirginLedger: empty passes, any counted allow refuses, a full page refuses.
  assertVirginLedger([{ event_kind: "grant.allowed", payload: { grant_id: "other" } }], { countedGrantId, countedSince: 24104 }); checks++;
  assert.throws(() => assertVirginLedger([{ event_kind: "grant.allowed", payload: { grant_id: countedGrantId } }], { countedGrantId, countedSince: 24104 }), /NOT virgin/); checks++;
  assert.throws(() => assertVirginLedger(Array.from({ length: SERVER_PAGE_CAP }, () => ({ event_kind: "grant.allowed", payload: {} })), { countedGrantId, countedSince: 24104 }), /FULL page/); checks++;

  const base = ["--test-client", "tc", "--state-dir", "sd", "--door", "d", "--counted-key", "c.pub",
    "--control-key", "k.pub", "--target-uuid", T_UUID, "--peer-uuid", K_UUID, "--peer-ssh", "odin-dev",
    "--peer-test-client", "ptc", "--peer-state-dir", "psd", "--peer-agent-sock", "/run/user/1000/proxenos-m46-agent.sock",
    "--counted-since", "24104", "--log", "l", "--out-dir", "o"];
  const facts = loadFleetFacts(TRANSCRIPTS);
  const pcfg = parseConfig(base);
  // The budget is the committed record's use_count, and exactly one sign past it.
  assert.deepEqual([pcfg.budget, pcfg.countedN, pcfg.countedGrantId], [facts.keys.counted.use_count, facts.keys.counted.use_count + 1, countedGrantId]); checks++;
  assert.equal(facts.keys.counted.use_count, 20, "the seq-5 counted record allows 20"); checks++;
  assert.throws(() => parseConfig([...base, "--budget", "19"]), /unknown option|--budget/); checks++;
  const badSsh = [...base]; badSsh[badSsh.indexOf("odin-dev")] = "odin; rm -rf ~";
  assert.throws(() => parseConfig(badSsh), /reaches a remote shell/); checks++;

  // assertPeerAgentHolds: both keys listed, or refuse before any spend.
  const listing = `256 ${facts.keys.counted.fingerprint} counted (ED25519)\n256 ${facts.keys.control.fingerprint} control (ED25519)\n`;
  assertPeerAgentHolds(listing, pcfg); checks++;
  assert.throws(() => assertPeerAgentHolds(listing.split("\n")[1], pcfg), /does not list the counted key/); checks++;
  assert.throws(() => assertPeerAgentHolds("The agent has no identities.", pcfg), /does not list the counted key/); checks++;

  // Hermetic runs.
  const okStatus = { enabled: true, device_uuid: SEAT_UUIDS["mac-dev"], installed_epoch: 23, peers: [{ device_uuid: K_UUID, presence: "up", path_kind: "direct" }] };
  const refusal = "sign_and_send_pubkey: signing failed for ED25519 \"c.pub\" from agent: agent refused operation\ncore@x.mesh: Permission denied (publickey).";
  const shim = ({ countedOk = 20, refusalText = refusal } = {}) => {
    let countedCalls = 0;
    return (a) => {
      const s = a.join(" ");
      if (s.includes("fleet status")) return { status: 0, stdout: JSON.stringify(okStatus), stderr: "" };
      if (s.includes("ssh-add -l")) return { status: 0, stdout: listing, stderr: "" };
      if (s.includes("query-audit")) return { status: 0, stdout: "[]", stderr: "" };
      if (a.includes("c.pub")) { countedCalls++; return countedCalls <= countedOk ? { status: 0, stdout: "", stderr: "" } : { status: 255, stdout: "", stderr: refusalText }; }
      if (a.includes("k.pub")) return { status: 0, stdout: "", stderr: "" };
      throw new Error(`unexpected argv ${s}`);
    };
  };
  const log = "2026-09-21T19:00:00.000000Z INFO mesh: path_report x\n";
  {
    const root = mkdtempSync(join(tmpdir(), "budget-fleet-"));
    const rcfg = { ...pcfg, outDir: root };
    const trap = { signal: null };
    const driver = run(rcfg, { deps: { run: shim(), readLog: () => log, trap } });
    assert.equal(driver.counted.length, 21); checks++;
    assert.equal(driver.counted[20].exit, 255); checks++;
    assert.equal(driver.control.length, 25); checks++;
    assert(driver.counted.every((c) => isoUs(c.t_start) != null && isoUs(c.t_end) >= isoUs(c.t_start)), "every invocation is stamped"); checks++;
    // An early exhaustion: the record is WRITTEN, the series STOPS, the run refuses.
    rmSync(join(root, "M4.6-budget-driver.json"));
    assert.throws(() => run(rcfg, { deps: { run: shim({ countedOk: 5 }), readLog: () => log, trap } }), /counted #5 exited 255/); checks++;
    const partial = JSON.parse(readFileSync(join(root, "M4.6-budget-driver.json"), "utf8"));
    assert.equal(partial.counted.length, 6, "the counted series stopped at the first departure"); checks++;
    assert.equal(partial.control.length, 0, "no control after an aborted counted series"); checks++;
    assert.match(partial.aborted, /counted #5/); checks++;
    // The in-flight ssh killed by a ^C: recorded as the departure; and the
    // record on disk mid-series says the driver did not finish.
    rmSync(join(root, "M4.6-budget-driver.json"));
    let seenMidSeries = null;
    let countedCalls = 0;
    const base3 = shim();
    const interrupted = (a) => {
      if (!a.includes("c.pub")) return base3(a);
      if (++countedCalls === 4) {
        seenMidSeries = JSON.parse(readFileSync(join(root, "M4.6-budget-driver.json"), "utf8"));
        return { status: null, signal: "SIGINT", stdout: "", stderr: "" };
      }
      return base3(a);
    };
    assert.throws(() => run(rcfg, { deps: { run: interrupted, readLog: () => log, trap } }), /counted #3 was killed by SIGINT/); checks++;
    assert.match(seenMidSeries.aborted, /in progress/, "a record flushed mid-series is marked unfinished"); checks++;
    // The 21st exits 255 for a reason that is NOT the agent's refusal.
    assert.throws(() => run(rcfg, { deps: { run: shim({ refusalText: "Connection closed by 127.0.0.1" }), readLog: () => log, trap } }), /counted #20/); checks++;
    // A timeout (runArgv throws) is recorded as the invocation's outcome and
    // aborts the series; the record survives.
    rmSync(join(root, "M4.6-budget-driver.json"));
    const timingOut = (a) => { if (a.includes("c.pub")) throw new Error("ssh: spawnSync ssh ETIMEDOUT"); return shim()(a); };
    assert.throws(() => run(rcfg, { deps: { run: timingOut, readLog: () => log, trap } }), /counted #0 failed to run \(ssh: spawnSync ssh ETIMEDOUT\)/); checks++;
    const timedOut = JSON.parse(readFileSync(join(root, "M4.6-budget-driver.json"), "utf8"));
    assert.deepEqual([timedOut.counted.length, timedOut.counted[0].exit, timedOut.counted[0].error], [1, null, "ssh: spawnSync ssh ETIMEDOUT"]); checks++;
    // A missing log loses the slice, never the record.
    rmSync(join(root, "M4.6-budget-driver.json"));
    assert.throws(() => run(rcfg, { deps: { run: shim(), readLog: () => { throw new Error("ENOENT: log"); }, trap } }), /log slice could not be written/); checks++;
    assert.equal(JSON.parse(readFileSync(join(root, "M4.6-budget-driver.json"), "utf8")).slice_error, "ENOENT: log"); checks++;
    rmSync(root, { recursive: true, force: true });
  }

  console.log(`${NAME} self-test: ${checks} checks, OK`);
}

if (isMain(import.meta.url)) {
  if (process.argv.includes("--self-test")) {
    try { selfTest(); } catch (e) { console.error(`${NAME} self-test FAILED: ${e.stack || e.message}`); process.exit(1); }
  } else {
    runMain(NAME, () => { run(parseConfig(process.argv.slice(2))); return 0; });
  }
}
