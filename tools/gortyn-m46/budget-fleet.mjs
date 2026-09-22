#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/4.6 P4-57 — the counted-budget driver on R.
//
// The first counted budget spent live: N forwarded signs served with
// `counted = true`, the (N+1)-th refused `budget_exhausted` and relayed to
// R, and the mesh connection still up afterwards — proven by a control
// series through an UNCOUNTED record that never exhausts, on the same
// connection. This driver COLLECTS the two ssh series and their exits and
// records the bracket window; `validate-m46-evidence.mjs` re-derives the
// counted rows, the exhaustion refusal, the relayed reason and the
// still-up read from the two seats' committed harvests.
//
// The counted ledger MUST be virgin (no `grant.allowed{…-counted}` on K
// since the seq-5 install), because exhaustion is one-shot: a leg run
// against a spent ledger would refuse from request 1 and prove nothing. The
// precheck reads K's chain over ssh and refuses on any counted allow.
//
//   budget-fleet.mjs --test-client PATH --state-dir DIR --door SOCK
//                    --counted-key PUB --control-key PUB --target-uuid UUID
//                    --peer-uuid UUID --peer-ssh TARGET --peer-test-client PATH
//                    --peer-state-dir DIR --counted-grant-id ID
//                    --counted-since SEQ --log FILE --out-dir DIR
//                    [--counted-n 21] [--control-n 25] [--budget 20]
//                    [--connect-timeout 20] [--ssh-bin ssh]
//   budget-fleet.mjs --self-test
//
// Writes `M4.6-budget-driver.json` and `M4.6-budget-mesh-log-mac-dev.txt`.

import assert from "node:assert/strict";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import {
  nowIso, parseOptions, positiveInteger, requireOptions, runArgv, runMain,
} from "../gortyn-m24/common.mjs";
import { SEAT_UUIDS } from "./m46-common.mjs";

const NAME = "budget-fleet";
const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;

export function parseConfig(argv) {
  const options = parseOptions(argv, {});
  requireOptions(
    options,
    ["test-client", "state-dir", "door", "counted-key", "control-key", "target-uuid", "peer-uuid",
      "peer-ssh", "peer-test-client", "peer-state-dir", "counted-grant-id", "counted-since", "log", "out-dir"],
    ["counted-n", "control-n", "budget", "connect-timeout", "ssh-bin"],
  );
  if (!UUID_RE.test(options["target-uuid"])) throw new Error("--target-uuid must be a canonical uuid");
  if (!UUID_RE.test(options["peer-uuid"])) throw new Error("--peer-uuid must be a canonical uuid");
  const budget = positiveInteger(options.budget ?? "20", 1, "--budget");
  const countedN = positiveInteger(options["counted-n"] ?? "21", budget + 1, "--counted-n");
  return {
    testClient: options["test-client"],
    stateDir: options["state-dir"],
    door: options.door,
    countedKey: options["counted-key"],
    controlKey: options["control-key"],
    targetUuid: options["target-uuid"],
    peerUuid: options["peer-uuid"],
    peerSsh: options["peer-ssh"],
    peerTestClient: options["peer-test-client"],
    peerStateDir: options["peer-state-dir"],
    countedGrantId: options["counted-grant-id"],
    countedSince: positiveInteger(options["counted-since"], 0, "--counted-since"),
    log: options.log,
    outDir: options["out-dir"],
    countedN,
    controlN: positiveInteger(options["control-n"] ?? "25", 1, "--control-n"),
    budget,
    connectTimeout: positiveInteger(options["connect-timeout"] ?? "20", 1, "--connect-timeout"),
    sshBin: options["ssh-bin"] ?? "ssh",
  };
}

/// The counted ledger is virgin iff K's chain since `countedSince` carries
/// NO `grant.allowed` naming the counted grant. Reads K over ssh (the
/// harvest path), the one place the counted spend is observable.
export function assertVirginLedger(rows, cfg) {
  const spent = rows.filter(
    (r) => r.event_kind === "grant.allowed" && (r.payload?.grant_id === cfg.countedGrantId),
  );
  assert(spent.length === 0, `the counted ledger is NOT virgin: ${spent.length} grant.allowed{${cfg.countedGrantId}} on K since seq ${cfg.countedSince} — exhaustion is one-shot, STOP`);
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

function lastSequence(cfg, runFn) {
  const r = runFn([cfg.testClient, "--state-dir", cfg.stateDir, "query-audit", "--kind", "", "--limit", "10000"]);
  assert(r.status === 0, `query-audit failed (status ${r.status}): ${String(r.stderr).trim()}`);
  return JSON.parse(r.stdout).reduce((m, e) => Math.max(m, e.sequence ?? 0), 0);
}

function peerCountedRows(cfg, runFn) {
  const remote = [cfg.peerTestClient, "--state-dir", cfg.peerStateDir, "query-audit", "--kind", "grant.allowed", "--limit", "10000", "--since", String(cfg.countedSince)]
    .map((w) => (w === "" ? "''" : w)).join(" ");
  const r = runFn([cfg.sshBin, "-o", "BatchMode=yes", cfg.peerSsh, remote]);
  assert(r.status === 0, `reading K's counted rows over ssh failed (status ${r.status}): ${String(r.stderr).trim()}`);
  const rows = JSON.parse(r.stdout);
  assert(Array.isArray(rows), "K's query-audit did not print an array");
  return rows;
}

function run(cfg, { env, deps = {} } = {}) {
  const runFn = deps.run ?? runArgv;
  const readLog = deps.readLog ?? (() => readFileSync(cfg.log, "utf8"));
  mkdirSync(cfg.outDir, { recursive: true });

  assertVirginLedger(peerCountedRows(cfg, runFn), cfg);
  const started = nowIso();
  const sinceSeq = lastSequence(cfg, runFn);

  const counted = [];
  for (let i = 0; i < cfg.countedN; i++) {
    const r = runFn(sshArgv(cfg, cfg.countedKey), { env, timeoutMs: (cfg.connectTimeout + 10) * 1000 });
    counted.push({ i, exit: r.status, stderr: String(r.stderr).trim().split("\n").slice(0, 2).join(" ") });
  }
  // The first `budget` signs served (exit 0), then exhaustion (nonzero).
  for (let i = 0; i < cfg.budget; i++) {
    assert(counted[i].exit === 0, `counted sign #${i} exited ${counted[i].exit}, expected 0 (within budget ${cfg.budget})`);
  }
  assert(counted[cfg.budget].exit !== 0, `counted sign #${cfg.budget} (past the budget) exited 0 — the ledger did not exhaust`);

  const control = [];
  for (let i = 0; i < cfg.controlN; i++) {
    const r = runFn(sshArgv(cfg, cfg.controlKey), { env, timeoutMs: (cfg.connectTimeout + 10) * 1000 });
    control.push({ i, exit: r.status, stderr: String(r.stderr).trim().split("\n")[0] ?? "" });
    assert(r.status === 0, `control sign #${i} exited ${r.status} — the connection did not survive exhaustion, or the uncounted record refused`);
  }

  const untilSeq = lastSequence(cfg, runFn);
  const ended = nowIso();
  writeFileSync(join(cfg.outDir, "M4.6-budget-mesh-log-mac-dev.txt"), readLog());
  const driver = {
    leg: "budget",
    dialer_seat: "mac-dev",
    key_holder_seat: "odin-dev",
    target_uuid: cfg.targetUuid,
    peer_uuid: cfg.peerUuid,
    counted_grant_id: cfg.countedGrantId,
    budget: cfg.budget,
    counted_n: cfg.countedN,
    control_n: cfg.controlN,
    started,
    ended,
    dialer_sequence_window: [sinceSeq, untilSeq],
    counted,
    control,
    expected: {
      counted_served: cfg.budget,
      exhausted_at: cfg.budget,
      control_served: cfg.controlN,
    },
  };
  writeFileSync(join(cfg.outDir, "M4.6-budget-driver.json"), `${JSON.stringify(driver, null, 2)}\n`);
  process.stderr.write(`${NAME}: ${cfg.budget} counted served, exhausted at ${cfg.budget}, ${cfg.controlN} control served → ${cfg.outDir}/M4.6-budget-driver.json\n`);
  return driver;
}

// --- self-test ---------------------------------------------------------------

function selfTest() {
  let checks = 0;
  const K_UUID = SEAT_UUIDS["odin-dev"];
  const T_UUID = SEAT_UUIDS.frigg;
  const cfg = {
    countedGrantId: "agent-fwd-odin-dev-from-mac-dev-counted", countedSince: 24104,
  };

  // assertVirginLedger: empty passes, any counted allow refuses.
  assertVirginLedger([{ event_kind: "grant.allowed", payload: { grant_id: "other" } }], cfg); checks++;
  assert.throws(
    () => assertVirginLedger([{ event_kind: "grant.allowed", payload: { grant_id: cfg.countedGrantId } }], cfg),
    /NOT virgin/,
  ); checks++;

  const base = ["--test-client", "tc", "--state-dir", "sd", "--door", "d", "--counted-key", "c.pub",
    "--control-key", "k.pub", "--target-uuid", T_UUID, "--peer-uuid", K_UUID, "--peer-ssh", "odin-dev",
    "--peer-test-client", "ptc", "--peer-state-dir", "psd", "--counted-grant-id", cfg.countedGrantId,
    "--counted-since", "24104", "--log", "l", "--out-dir", "o"];
  assert.doesNotThrow(() => parseConfig(base)); checks++;
  // counted-n must exceed the budget.
  assert.throws(() => parseConfig([...base, "--budget", "20", "--counted-n", "20"]), /--counted-n/); checks++;

  // sshArgv: the two keys ride the same option set.
  assert(sshArgv({ sshBin: "ssh", door: "d", connectTimeout: 20, targetUuid: T_UUID }, "c.pub").includes("-i")); checks++;

  // A hermetic run: 20 counted ok, the 21st refused, 25 control ok.
  {
    const root = mkdtempSync(join(tmpdir(), "budget-fleet-"));
    let seq = 200;
    let countedCalls = 0;
    const runShim = (a) => {
      const s = a.join(" ");
      if (s.includes("query-audit") && s.includes("grant.allowed") && a[0] === "ssh") return { status: 0, stdout: "[]", stderr: "" };
      if (s.includes("query-audit")) return { status: 0, stdout: JSON.stringify([{ sequence: seq++ }]), stderr: "" };
      if (a[0] === "ssh" && a.includes("c.pub")) { countedCalls++; return countedCalls <= 20 ? { status: 0, stdout: "", stderr: "" } : { status: 255, stdout: "", stderr: "sign_and_send_pubkey: signing failed\nPermission denied" }; }
      if (a[0] === "ssh" && a.includes("k.pub")) return { status: 0, stdout: "", stderr: "" };
      return { status: 0, stdout: "", stderr: "" };
    };
    const rcfg = { ...parseConfig(base), outDir: root };
    const driver = run(rcfg, { deps: { run: runShim, readLog: () => "log slice\n" } });
    assert.equal(driver.counted.length, 21); checks++;
    assert.equal(driver.counted[19].exit, 0); checks++;
    assert.equal(driver.counted[20].exit, 255); checks++;
    assert.equal(driver.control.length, 25); checks++;
    assert(existsSync(join(root, "M4.6-budget-driver.json"))); checks++;
    // A ledger that exhausts early is caught.
    countedCalls = 0;
    const earlyShim = (a) => { const r = runShim(a); if (a[0] === "ssh" && a.includes("c.pub")) return { status: 255, stdout: "", stderr: "early" }; return r; };
    assert.throws(() => run({ ...rcfg }, { deps: { run: earlyShim, readLog: () => "" } }), /exited 255, expected 0/); checks++;
    rmSync(root, { recursive: true, force: true });
  }

  console.log(`${NAME} self-test: ${checks} checks, OK`);
}

const isMain = process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1];
if (isMain) {
  if (process.argv.includes("--self-test")) {
    try { selfTest(); } catch (e) { console.error(`${NAME} self-test FAILED: ${e.message}`); process.exit(1); }
  } else {
    runMain(NAME, () => { run(parseConfig(process.argv.slice(2))); return 0; });
  }
}
