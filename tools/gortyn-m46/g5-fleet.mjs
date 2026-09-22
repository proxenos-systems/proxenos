#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/4.6 P4-55a — the G5 driver on R (the dialing seat).
//
// G5 is measured as overhead over one path round trip: `added` = R's
// forwarded sign `duration_us` − K's served sign `duration_us` for the SAME
// request (joined on the correlation id and request_index; the upstream's
// own time is in both, so it cancels). The bracket applies to
// `p95(added − path RTT)` over WARM samples only (a sign on an
// already-accepted stream). This driver COLLECTS: it refuses before sample 1
// unless the fleet is settled the way the leg requires, spends N warm signs
// through R's host door to K, keeps an independent ICMP RTT series for the
// whole window, and records the bracket boundaries. It computes NO verdict —
// `validate-m46-evidence.mjs` re-derives `added`, the labels and the p95
// from the two seats' committed harvests (this driver cannot see K's chain).
//
// One `ssh core@<target>.mesh true` = one agent connection to R's door =
// one forwarded stream to K: an identities request (request_index 0, the
// stream open) then the userauth sign (request_index 1, WARM/accepted). N
// invocations therefore yield N accepted signs — the bracket population —
// plus one `cold` and N−1 `fresh` stream opens (the index-0 rows), labelled
// by the join in the validator. The FIRST invocation must be the first
// agent dial after R's proxd restart, so the driver refuses if a
// ControlMaster is already up or the settle preconditions do not hold.
//
//   g5-fleet.mjs --test-client PATH --state-dir DIR --door SOCK --key PUB
//                --target-uuid UUID --peer-uuid UUID --peer-hex HEX
//                --ping-host IP --log FILE --out-dir DIR
//                [--n 40] [--interval-ms 1500] [--connect-timeout 20]
//                [--path-report-window-s 30] [--ssh-bin ssh] [--ping-bin ping]
//   g5-fleet.mjs --self-test
//
// Writes `<out-dir>/M4.6-g5-driver.json` (the run shape + the bracket
// window + the ssh outcomes), `M4.6-g5-ping.txt` (the raw ICMP series) and
// `M4.6-g5-mesh-log-mac-dev.txt` (the windowed `proxd.out.log` slice the
// validator reads `path_report` and the stream opens from).

import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import {
  nowIso, parseOptions, positiveInteger, requireOptions, runArgv, runMainAsync, sleep,
} from "../gortyn-m24/common.mjs";
import { pathReports, SEAT_UUIDS } from "./m46-common.mjs";

const NAME = "g5-fleet";
const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const HEX32_RE = /^[0-9a-f]{64}$/;

export function parseConfig(argv) {
  const options = parseOptions(argv, {});
  requireOptions(
    options,
    ["test-client", "state-dir", "door", "key", "target-uuid", "peer-uuid", "peer-hex", "ping-host", "log", "out-dir"],
    ["n", "interval-ms", "connect-timeout", "path-report-window-s", "ssh-bin", "ping-bin"],
  );
  if (!UUID_RE.test(options["target-uuid"])) throw new Error("--target-uuid must be a canonical uuid");
  if (!UUID_RE.test(options["peer-uuid"])) throw new Error("--peer-uuid must be a canonical uuid");
  if (!HEX32_RE.test(options["peer-hex"])) throw new Error("--peer-hex must be a 32-byte hex endpoint id");
  return {
    testClient: options["test-client"],
    stateDir: options["state-dir"],
    door: options.door,
    key: options.key,
    targetUuid: options["target-uuid"],
    peerUuid: options["peer-uuid"],
    peerHex: options["peer-hex"],
    pingHost: options["ping-host"],
    log: options.log,
    outDir: options["out-dir"],
    n: positiveInteger(options.n ?? "40", 1, "--n"),
    intervalMs: positiveInteger(options["interval-ms"] ?? "1500", 0, "--interval-ms"),
    connectTimeout: positiveInteger(options["connect-timeout"] ?? "20", 1, "--connect-timeout"),
    pathReportWindowS: positiveInteger(options["path-report-window-s"] ?? "30", 1, "--path-report-window-s"),
    sshBin: options["ssh-bin"] ?? "ssh",
    pingBin: options["ping-bin"] ?? "ping",
  };
}

/// tag 98 must show K `up` on a DIRECT path with a snapshot installed — the
/// `settleOnTag98` readiness, read once here as a precondition rather than
/// waited on (the operator restarts and settles before the driver runs).
export function checkTag98(status, cfg) {
  assert(status && status.enabled === true, "tag 98: the mesh is not enabled");
  assert(Number.isInteger(status.installed_epoch) && status.installed_epoch > 0, "tag 98: no installed epoch");
  const peer = (status.peers ?? []).find((p) => p.device_uuid === cfg.peerUuid);
  assert(peer, `tag 98: K (${cfg.peerUuid}) is not a peer`);
  assert(peer.presence === "up", `tag 98: K is "${peer.presence}", not up`);
  assert(peer.path_kind === "direct", `tag 98: K is on "${peer.path_kind}", not direct (a relay path is an observation, not the bracket)`);
}

/// A `path_report` for K within the last `window` seconds proves
/// `log_level = "info,mesh=debug"` is on and the telemetry is flowing — the
/// bracket's RTT term is unreadable without it.
export function checkPathReportFresh(logText, cfg, nowMs) {
  const reports = pathReports(logText, cfg.peerHex);
  assert(reports.length > 0, "no path_report for K in the log slice — is log_level info,mesh=debug?");
  const last = reports.at(-1);
  assert(last.tsMs != null, "the last path_report for K has no parseable timestamp");
  const ageS = (nowMs - last.tsMs) / 1000;
  assert(ageS <= cfg.pathReportWindowS, `the newest path_report for K is ${ageS.toFixed(1)} s old (> ${cfg.pathReportWindowS} s) — telemetry is stale`);
  assert(last.path_kind === "direct", `the newest path_report for K is "${last.path_kind}", not direct`);
}

/// `ssh -O check` against the door alias must report NO control master: a
/// held master would add rows the order join cannot place.
export function assertNoControlMaster(result) {
  // `ssh -O check` exits 0 when a master IS live and non-zero otherwise;
  // "No ControlPath" / "Control socket ... No such file" is the clean state.
  assert(result.status !== 0, `ssh -O check reports a live ControlMaster (status ${result.status}) — close it before G5`);
}

/// The last sequence in this seat's audit chain (a bookmark for the harvest
/// window). Reads one page and takes the max; the harvest itself is the
/// separate `run-m46.sh harvest` step.
export function lastSequence(cfg, run = runArgv) {
  const r = run([cfg.testClient, "--state-dir", cfg.stateDir, "query-audit", "--kind", "", "--limit", "10000"]);
  assert(r.status === 0, `query-audit failed (status ${r.status}): ${String(r.stderr).trim()}`);
  const rows = JSON.parse(r.stdout);
  assert(Array.isArray(rows), "query-audit did not print an array");
  return rows.reduce((m, e) => Math.max(m, e.sequence ?? 0), 0);
}

export function sshArgv(cfg) {
  return [
    cfg.sshBin,
    "-o", `IdentityAgent=${cfg.door}`,
    "-o", "IdentitiesOnly=yes",
    "-i", cfg.key,
    "-o", "BatchMode=yes",
    "-o", `ConnectTimeout=${cfg.connectTimeout}`,
    "-o", "ControlMaster=no",
    "-o", "ControlPath=none",
    `core@${cfg.targetUuid}.mesh`,
    "true",
  ];
}

async function run(cfg, { env, deps = {} } = {}) {
  const runFn = deps.run ?? runArgv;
  const readLog = deps.readLog ?? (() => readFileSync(cfg.log, "utf8"));
  const now = deps.now ?? Date.now;
  mkdirSync(cfg.outDir, { recursive: true });

  // Prechecks — every one a refusal before sample 1.
  const tag98 = runFn([cfg.testClient, "--state-dir", cfg.stateDir, "fleet", "status"]);
  assert(tag98.status === 0, `fleet status failed (status ${tag98.status}): ${String(tag98.stderr).trim()}`);
  checkTag98(JSON.parse(tag98.stdout), cfg);
  assertNoControlMaster(runFn([cfg.sshBin, "-O", "check", "-o", `ControlPath=none`, `core@${cfg.targetUuid}.mesh`]));
  checkPathReportFresh(readLog(), cfg, now());

  const started = nowIso();
  const sinceSeq = lastSequence(cfg, runFn);

  // The independent ICMP series for the whole window (the RTT cross-check).
  const pingArgs = [cfg.pingBin, "-i", "0.2", cfg.pingHost];
  const pingChild = (deps.spawn ?? spawn)(pingArgs[0], pingArgs.slice(1), { stdio: ["ignore", "pipe", "pipe"] });
  let pingOut = "";
  pingChild.stdout.on("data", (d) => { pingOut += d; });
  pingChild.stderr.on("data", (d) => { pingOut += d; });

  const invocations = [];
  try {
    for (let i = 0; i < cfg.n; i++) {
      const argv = sshArgv(cfg);
      const t0 = now();
      const r = runFn(argv, { env, timeoutMs: (cfg.connectTimeout + 10) * 1000 });
      invocations.push({ i, exit: r.status, stderr: String(r.stderr).trim().split("\n")[0] ?? "", ms: now() - t0 });
      assert(r.status === 0, `ssh #${i} exited ${r.status}: ${String(r.stderr).trim().split("\n")[0] ?? ""} — the warm series must be clean`);
      if (i < cfg.n - 1 && cfg.intervalMs > 0) await sleep(cfg.intervalMs);
    }
  } finally {
    try { pingChild.kill("SIGINT"); } catch { /* already gone */ }
    await sleep(50);
  }

  const untilSeq = lastSequence(cfg, runFn);
  const ended = nowIso();
  const logSlice = readLog();

  writeFileSync(join(cfg.outDir, "M4.6-g5-ping.txt"), pingOut);
  writeFileSync(join(cfg.outDir, "M4.6-g5-mesh-log-mac-dev.txt"), logSlice);
  const driver = {
    leg: "g5",
    dialer_seat: "mac-dev",
    key_holder_seat: "odin-dev",
    target_uuid: cfg.targetUuid,
    peer_uuid: cfg.peerUuid,
    peer_hex: cfg.peerHex,
    n: cfg.n,
    interval_ms: cfg.intervalMs,
    ping_host: cfg.pingHost,
    started,
    ended,
    dialer_sequence_window: [sinceSeq, untilSeq],
    invocations,
    expected: {
      warm_signs: cfg.n,
      stream_opens: cfg.n,
      cold: 1,
      fresh: cfg.n - 1,
    },
  };
  writeFileSync(join(cfg.outDir, "M4.6-g5-driver.json"), `${JSON.stringify(driver, null, 2)}\n`);
  process.stderr.write(`${NAME}: ${cfg.n} warm signs over ${sinceSeq}..${untilSeq} → ${cfg.outDir}/M4.6-g5-driver.json\n`);
  return driver;
}

// --- self-test ---------------------------------------------------------------

function selfTest() {
  let checks = 0;
  const K_UUID = SEAT_UUIDS["odin-dev"];
  const K_HEX = "718e2d6d8671741f4e756a1cdc0fba938e9643832ca7871b790939a9c8f597b8";
  const T_UUID = SEAT_UUIDS.frigg;
  const cfg = {
    testClient: "tc", stateDir: "sd", door: "door.sock", key: "k.pub",
    targetUuid: T_UUID, peerUuid: K_UUID, peerHex: K_HEX, pingHost: "192.168.1.9",
    log: "log", outDir: "o", n: 3, intervalMs: 0, connectTimeout: 20,
    pathReportWindowS: 30, sshBin: "ssh", pingBin: "ping",
  };
  const nowMs = Date.parse("2026-09-21T19:00:00.000000Z");
  const freshLog = `2026-09-21T18:59:55.000000Z DEBUG mesh: path_report peer=${K_HEX} direction=we_dialed path_kind=direct rtt_ms=1.4 relay_url=-\n`;

  // checkTag98: the four refusals + the happy path.
  const okStatus = { enabled: true, installed_epoch: 23, peers: [{ device_uuid: K_UUID, presence: "up", path_kind: "direct" }] };
  checkTag98(okStatus, cfg); checks++;
  assert.throws(() => checkTag98({ enabled: false }, cfg), /not enabled/); checks++;
  assert.throws(() => checkTag98({ enabled: true, installed_epoch: 0, peers: [] }, cfg), /no installed epoch/); checks++;
  assert.throws(() => checkTag98({ ...okStatus, peers: [{ device_uuid: K_UUID, presence: "degraded", path_kind: "direct" }] }, cfg), /not up/); checks++;
  assert.throws(() => checkTag98({ ...okStatus, peers: [{ device_uuid: K_UUID, presence: "up", path_kind: "relay" }] }, cfg), /not direct/); checks++;

  // checkPathReportFresh: fresh passes, stale/absent/relay refuse.
  checkPathReportFresh(freshLog, cfg, nowMs); checks++;
  assert.throws(() => checkPathReportFresh("", cfg, nowMs), /no path_report/); checks++;
  const staleLog = `2026-09-21T18:58:00.000000Z DEBUG mesh: path_report peer=${K_HEX} direction=we_dialed path_kind=direct rtt_ms=1.4 relay_url=-\n`;
  assert.throws(() => checkPathReportFresh(staleLog, cfg, nowMs), /stale/); checks++;
  const relayLog = `2026-09-21T18:59:59.000000Z DEBUG mesh: path_report peer=${K_HEX} direction=we_dialed path_kind=relay rtt_ms=20.0 relay_url=https://fsn1\n`;
  assert.throws(() => checkPathReportFresh(relayLog, cfg, nowMs), /not direct/); checks++;

  // assertNoControlMaster: a live master (exit 0) refuses.
  assertNoControlMaster({ status: 1 }); checks++;
  assert.throws(() => assertNoControlMaster({ status: 0 }), /live ControlMaster/); checks++;

  // sshArgv: the exact option set the leg specifies.
  const argv = sshArgv(cfg);
  assert(argv.includes("IdentityAgent=door.sock")); checks++;
  assert(argv.includes("IdentitiesOnly=yes") && argv.includes("ControlMaster=no")); checks++;
  assert.equal(argv.at(-1), "true"); checks++;
  assert.equal(argv.at(-2), `core@${T_UUID}.mesh`); checks++;

  // parseConfig refusals.
  const base = ["--test-client", "tc", "--state-dir", "sd", "--door", "d", "--key", "k",
    "--target-uuid", T_UUID, "--peer-uuid", K_UUID, "--peer-hex", K_HEX, "--ping-host", "192.168.1.9", "--log", "l", "--out-dir", "o"];
  assert.doesNotThrow(() => parseConfig(base)); checks++;
  assert.throws(() => parseConfig(base.slice(2)), /--test-client is required/); checks++;
  const badHex = [...base]; badHex[badHex.indexOf(K_HEX)] = "notlonghex";
  assert.throws(() => parseConfig(badHex), /32-byte hex/); checks++;

  // A full hermetic run through shimmed ssh/ping/query-audit.
  {
    const root = mkdtempSync(join(tmpdir(), "g5-fleet-"));
    let seq = 100;
    const runShim = (a) => {
      const s = a.join(" ");
      if (s.includes("fleet status")) return { status: 0, stdout: JSON.stringify(okStatus), stderr: "" };
      if (s.includes("-O check")) return { status: 1, stdout: "", stderr: "No ControlMaster" };
      if (s.includes("query-audit")) return { status: 0, stdout: JSON.stringify([{ sequence: seq++ }]), stderr: "" };
      if (a[0] === "ssh") return { status: 0, stdout: "", stderr: "" };
      return { status: 0, stdout: "[]", stderr: "" };
    };
    const fakePing = { stdout: { on: () => {} }, stderr: { on: () => {} }, kill: () => {} };
    const rcfg = { ...cfg, outDir: root, n: 2 };
    return runG5(rcfg, runShim, () => freshLog, () => nowMs, () => fakePing).then((driver) => {
      assert.equal(driver.invocations.length, 2); checks++;
      assert.equal(driver.expected.warm_signs, 2); checks++;
      assert(existsSync(join(root, "M4.6-g5-driver.json"))); checks++;
      assert(existsSync(join(root, "M4.6-g5-ping.txt"))); checks++;
      rmSync(root, { recursive: true, force: true });
      console.log(`${NAME} self-test: ${checks} checks, OK`);
    });
  }
}

/// A synchronous-shim wrapper for the self-test (the real `run` awaits a
/// real ping child; the shim supplies all three seams).
async function runG5(cfg, runShim, readLog, now, spawnShim) {
  return run(cfg, { deps: { run: runShim, readLog, now, spawn: () => spawnShim() } });
}

const isMain = process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1];
if (isMain) {
  if (process.argv.includes("--self-test")) {
    Promise.resolve(selfTest()).catch((e) => { console.error(`${NAME} self-test FAILED: ${e.message}`); process.exit(1); });
  } else {
    // `run` is async and its "refuse before sample 1" guards reject the
    // promise — `runMainAsync` awaits it so a refusal is the `g5-fleet:
    // <reason>` message + exit 2, not an unhandled rejection (the m24
    // `g5-real-pair.mjs` sibling pattern; PR #358 review).
    runMainAsync(NAME, () => run(parseConfig(process.argv.slice(2))));
  }
}
