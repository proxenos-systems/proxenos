#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/4.6 P4-55 — the G5 driver on R (the dialing seat), and the
// non-requester probe on X.
//
// G5 is measured as overhead over one path round trip: `added` = R's
// forwarded sign `duration_us` − K's served sign `duration_us` for the SAME
// request (joined on the correlation id and request_index; the upstream's
// own time is in both, so it cancels). The bracket applies to
// `p95(added − path RTT)` over WARM samples only (a sign on an
// already-accepted stream). This driver COLLECTS: it refuses before sample 1
// unless the fleet is settled the way the leg requires, spends N forwarded
// signs through R's host door to K, keeps an independent ICMP RTT series for
// the whole window, and records the bracket's bounds on R's clock. It
// computes NO verdict — `validate-m46-evidence.mjs` re-derives `added`, the
// labels, the per-sample path RTT and the p95 from the two seats' committed
// harvests and this seat's log slice.
//
// One `ssh core@<target>.mesh true` = one agent connection to R's door = one
// forwarded stream to K. OpenSSH (>= 8.9) sends `session-bind` first, then
// the identities request, then the userauth sign, and the door crosses a
// verified bind, so each stream is bind (index 0, the OPEN) → identities (1)
// → sign (2, WARM/accepted). N invocations therefore yield N warm signs —
// the bracket population. The open is `cold` iff it dialed a new agent
// connection (`reused=false`, only the first dial after R's restart), else
// `fresh`; the validator labels them from the log, never from this driver.
//
//   g5-fleet.mjs --test-client PATH --state-dir DIR --door SOCK --key PUB
//                --target-uuid UUID --peer-uuid UUID --peer-hex HEX
//                --ping-host IP --log FILE --out-dir DIR
//                [--n 40] [--interval-ms 1500] [--connect-timeout 20]
//                [--path-report-window-s 30] [--ssh-bin ssh] [--ping-bin ping]
//   g5-fleet.mjs pilot --log FILE --peer-hex HEX --ping-host IP
//                [--samples 10] [--timeout-s 180] [--ping-bin ping]
//   g5-fleet.mjs nonrequester --x-uuid UUID --auth-sock SOCK --out-dir DIR
//                [--ssh-add-bin ssh-add]
//   g5-fleet.mjs --self-test
//
// The main run writes `<out-dir>/M4.6-g5-driver.json` (the run shape, the
// bracket bounds `started`/`ended` and every invocation's stamps — all on
// R's clock, µs), `M4.6-g5-ping.txt` (the raw ICMP series) and
// `M4.6-g5-mesh-log-mac-dev.txt` (R's `proxd.out.log` WINDOWED to
// [started − 60 s, ended + 5 s]: the bracket plus the lead-in the per-sample
// path_report lookup needs — never the whole log, which carries every
// earlier pilot). Refusals before sample 1: tag 98 must show THIS seat as R
// and K `up`/`direct`; no live ControlMaster at the configured ControlPath;
// a `path_report` for K in the last 30 s (proves `log_level =
// "info,mesh=debug"`). Every ssh must exit 0 (a failed sample is a failed
// run — re-run; the control key is uncounted).
//
// `pilot` is H5's go/no-go, run on R before the main run and recording
// nothing: it keeps a ping series while R's log gains `--samples`
// `path_report`s for K, then prints (stdout, JSON) the report count and
// cadence, both medians and the tolerance, and exits 0 GO / 1 NO-GO. GO needs
// every report direct, no gap between reports longer than the validator's
// 15 s per-sample lookback (proxd reports each presence connection once per
// `keepalive_interval_secs`, default 10 s — the plan's "~5 s" is H5's
// hypothesis, which the cadence line measures), and the validator's ICMP
// agreement rule. It dials nothing, so it spends no sign and leaves the
// tenant connection cold.
//
// `nonrequester` is P4-55b's probe, run ON X (odin, a member no record
// names) INSIDE the G5 bracket: `SSH_AUTH_SOCK=<X's door> ssh-add -l`, whose
// exit and stderr it records to `M4.6-g5-nonrequester.json` with X's uuid
// and the stamps on X's clock — then asserts exit 1 and `agent refused
// operation` (the record is written first, so a surprise is still evidence).

import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";

import {
  parseOptions, positiveInteger, requireOptions, runArgv, runMainAsync, sleep,
} from "../gortyn-m24/common.mjs";
import {
  HEX32_RE, PATH_LOOKBACK_US, SEAT_UUIDS, UUID_RE, fileTail, icmpCrossCheck, isMain, isoUs, nearestRank, nowIsoUs, pathReports,
  windowLines,
} from "./m46-common.mjs";

const NAME = "g5-fleet";
/// The slice's lead-in: the per-sample path term is the nearest path_report
/// at-or-before the sample within 15 s, so the slice must start earlier than
/// the first sample by more than that.
const SLICE_LEAD_US = 60_000_000;
const SLICE_TAIL_US = 5_000_000;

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

/// tag 98 must name THIS seat as R and show K `up` on a DIRECT path with a
/// snapshot installed — the `settleOnTag98` readiness, read once as a
/// precondition (the operator restarts and settles before the driver runs).
export function checkTag98(status, cfg) {
  assert(status && status.enabled === true, "tag 98: the mesh is not enabled");
  assert.equal(status.device_uuid, SEAT_UUIDS["mac-dev"], `tag 98: this seat is ${status.device_uuid}, not R (mac-dev) — wrong --state-dir?`);
  assert(Number.isInteger(status.installed_epoch) && status.installed_epoch > 0, "tag 98: no installed epoch");
  const peer = (status.peers ?? []).find((p) => p.device_uuid === cfg.peerUuid);
  assert(peer, `tag 98: K (${cfg.peerUuid}) is not a peer`);
  assert.equal(peer.presence, "up", `tag 98: K is "${peer.presence}", not up`);
  assert.equal(peer.path_kind, "direct", `tag 98: K is on "${peer.path_kind}", not direct (a relay path is an observation, not the bracket)`);
}

/// A `path_report` for K within the last `window` seconds proves
/// `log_level = "info,mesh=debug"` is on and the telemetry is flowing — the
/// bracket's RTT term is unreadable without it.
export function checkPathReportFresh(logText, cfg, nowUs) {
  const reports = pathReports(logText, cfg.peerHex);
  assert(reports.length > 0, "no path_report for K in the log — is log_level info,mesh=debug?");
  const last = reports.at(-1);
  assert(last.tsUs != null, "the last path_report for K has no parseable timestamp");
  const ageS = (nowUs - last.tsUs) / 1e6;
  assert(ageS <= cfg.pathReportWindowS, `the newest path_report for K is ${ageS.toFixed(1)} s old (> ${cfg.pathReportWindowS} s) — telemetry is stale`);
  assert.equal(last.path_kind, "direct", `the newest path_report for K is "${last.path_kind}", not direct`);
}

/// `ssh -O check` against the target, at the CONFIGURED ControlPath: exit 0
/// means a master is live there. The samples themselves pass
/// `ControlPath=none`, so a master could never carry them — the precheck is
/// the operator's reminder that one exists, and it must read the real path
/// (overriding it with `none` would make the check unable to see anything).
export function assertNoControlMaster(result) {
  assert(result.status !== 0, `ssh -O check reports a live ControlMaster (status ${result.status}) — close it before G5`);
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
  const now = deps.now ?? nowIsoUs;
  mkdirSync(cfg.outDir, { recursive: true });

  // Prechecks — every one a refusal before sample 1.
  const tag98 = runFn([cfg.testClient, "--state-dir", cfg.stateDir, "fleet", "status"]);
  assert.equal(tag98.status, 0, `fleet status failed (status ${tag98.status}): ${String(tag98.stderr).trim()}`);
  checkTag98(JSON.parse(tag98.stdout), cfg);
  assertNoControlMaster(runFn([cfg.sshBin, "-O", "check", `core@${cfg.targetUuid}.mesh`]));
  checkPathReportFresh(readLog(), cfg, isoUs(now()));

  // The independent ICMP series for the whole window (the RTT cross-check).
  const pingChild = (deps.spawn ?? spawn)(cfg.pingBin, ["-i", "0.2", cfg.pingHost], { stdio: ["ignore", "pipe", "pipe"] });
  let pingOut = "";
  let pingError = null;
  pingChild.on?.("error", (e) => { pingError = e; });
  pingChild.stdout.on("data", (d) => { pingOut += d; });
  pingChild.stderr.on("data", (d) => { pingOut += d; });

  const started = now();
  const invocations = [];
  try {
    for (let i = 0; i < cfg.n; i++) {
      assert(pingError == null, `the ping series died: ${pingError?.message}`);
      const t_start = now();
      const r = runFn(sshArgv(cfg), { env, timeoutMs: (cfg.connectTimeout + 10) * 1000 });
      const t_end = now();
      const stderr = String(r.stderr).trim();
      invocations.push({ i, t_start, t_end, exit: r.status, stderr: stderr.slice(0, 2000) });
      assert.equal(r.status, 0, `ssh #${i} exited ${r.status}: ${stderr.split("\n")[0] ?? ""} — the series must be clean (re-run; the control key is uncounted)`);
      if (i < cfg.n - 1 && cfg.intervalMs > 0) await sleep(cfg.intervalMs);
    }
  } finally {
    try { pingChild.kill("SIGINT"); } catch { /* already gone */ }
  }
  const ended = now();
  // Give ping its summary line and the door its detached close-row writes.
  await sleep(deps.settleMs ?? 1000);

  const slice = windowLines(readLog(), isoUs(started) - SLICE_LEAD_US, isoUs(ended) + SLICE_TAIL_US);
  assert(slice !== "", "the windowed log slice is empty — is --log R's proxd.out.log?");
  writeFileSync(join(cfg.outDir, "M4.6-g5-ping.txt"), pingOut);
  writeFileSync(join(cfg.outDir, "M4.6-g5-mesh-log-mac-dev.txt"), slice);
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
    invocations,
  };
  writeFileSync(join(cfg.outDir, "M4.6-g5-driver.json"), `${JSON.stringify(driver, null, 2)}\n`);
  process.stderr.write(`${NAME}: ${cfg.n} forwarded signs over [${started}, ${ended}] → ${cfg.outDir}/M4.6-g5-driver.json\n`);
  return driver;
}

/// H5 from what the pilot collected: the go/no-go and the numbers behind
/// it. Pure, so the self-test drives every NO-GO arm.
export function judgePilot(reports, pingText, samples) {
  const timed = reports.filter((p) => p.tsUs != null);
  const gapsUs = timed.slice(1).map((p, i) => p.tsUs - timed[i].tsUs);
  const icmp = icmpCrossCheck(reports.filter((p) => p.rtt_ms != null).map((p) => p.rtt_ms), pingText);
  const nonDirect = reports.filter((p) => p.path_kind !== "direct");
  const maxGapUs = gapsUs.length ? Math.max(...gapsUs) : null;
  const problems = [];
  if (reports.length < samples) problems.push(`${reports.length} path_report(s) for K (< ${samples}) — is log_level "info,mesh=debug", and is K up?`);
  if (timed.length !== reports.length) problems.push(`${reports.length - timed.length} path_report(s) carry no parseable timestamp`);
  if (nonDirect.length) problems.push(`${nonDirect.length} path_report(s) not direct (${[...new Set(nonDirect.map((p) => p.path_kind))].join(",")})`);
  if (maxGapUs != null && maxGapUs > PATH_LOOKBACK_US) problems.push(`a ${(maxGapUs / 1e6).toFixed(1)} s gap between path_reports exceeds the validator's ${PATH_LOOKBACK_US / 1e6} s lookback — a warm sample could find no path term (keepalive_interval_secs?)`);
  if (icmp.ping_n === 0) problems.push("the ping series carries no time= samples");
  else if (icmp.path_n === 0) problems.push("no path_report carries an RTT");
  else if (!icmp.agrees) problems.push(`path_report RTT median ${icmp.path_median_us} µs disagrees with ping median ${icmp.ping_median_us} µs beyond ${icmp.tolerance_us} µs`);
  return {
    go: problems.length === 0,
    problems,
    path_reports: reports.length,
    directions: Object.fromEntries([...new Set(reports.map((p) => p.direction))].map((d) => [d, reports.filter((p) => p.direction === d).length])),
    gap_s: gapsUs.length ? { median: Number((nearestRank(gapsUs, 0.5) / 1e6).toFixed(1)), max: Number((maxGapUs / 1e6).toFixed(1)) } : null,
    lookback_s: PATH_LOOKBACK_US / 1e6,
    ...icmp,
  };
}

/// H5's pilot: collect until the log gains `samples` path_reports for K (or
/// the timeout), then judge. Writes nothing; prints the judgement.
export async function pilot(options, { deps = {} } = {}) {
  requireOptions(options, ["log", "peer-hex", "ping-host"], ["samples", "timeout-s", "ping-bin"]);
  assert(HEX32_RE.test(options["peer-hex"]), "--peer-hex must be a 32-byte hex endpoint id");
  const samples = positiveInteger(options.samples ?? "10", 2, "--samples");
  const timeoutS = positiveInteger(options["timeout-s"] ?? "180", 1, "--timeout-s");
  const tail = deps.tail ?? fileTail(options.log);
  const now = deps.now ?? nowIsoUs;
  const pause = deps.sleep ?? sleep;
  const pingChild = (deps.spawn ?? spawn)(options["ping-bin"] ?? "ping", ["-i", "0.2", options["ping-host"]], { stdio: ["ignore", "pipe", "pipe"] });
  let pingOut = "";
  let pingError = null;
  pingChild.on?.("error", (e) => { pingError = e; });
  pingChild.stdout.on("data", (d) => { pingOut += d; });
  pingChild.stderr.on("data", (d) => { pingOut += d; });
  const started = now();
  const deadline = isoUs(started) + timeoutS * 1e6;
  let reports = [];
  try {
    for (;;) {
      assert(pingError == null, `the ping series died: ${pingError?.message}`);
      reports = pathReports(tail.since(tail.start), options["peer-hex"]);
      if (reports.length >= samples || isoUs(now()) >= deadline) break;
      await pause(1000);
    }
  } finally {
    try { pingChild.kill("SIGINT"); } catch { /* already gone */ }
  }
  await pause(deps.settleMs ?? 500);
  const verdict = { started, ended: now(), samples, timeout_s: timeoutS, ...judgePilot(reports, pingOut, samples) };
  process.stdout.write(`${JSON.stringify(verdict, null, 2)}\n`);
  process.stderr.write(`${NAME} pilot: ${verdict.go ? "GO" : `NO-GO — ${verdict.problems.join("; ")}`}\n`);
  return verdict;
}

/// P4-55b on X: the refused `ssh-add -l`. Written BEFORE the asserts, so an
/// unexpected answer is recorded rather than lost.
export function nonrequester(options, { deps = {} } = {}) {
  requireOptions(options, ["x-uuid", "auth-sock", "out-dir"], ["ssh-add-bin"]);
  assert(UUID_RE.test(options["x-uuid"]), "--x-uuid must be a canonical uuid");
  assert(!Object.values(SEAT_UUIDS).includes(options["x-uuid"]), "--x-uuid names one of R/K/T/fulla — X is the unnamed member `odin`");
  const runFn = deps.run ?? runArgv;
  const now = deps.now ?? nowIsoUs;
  mkdirSync(options["out-dir"], { recursive: true });
  const t_start = now();
  const r = runFn([options["ssh-add-bin"] ?? "ssh-add", "-l"], { env: { ...process.env, SSH_AUTH_SOCK: options["auth-sock"] } });
  const t_end = now();
  const record = {
    leg: "g5_non_requester", x_uuid: options["x-uuid"], auth_sock: options["auth-sock"],
    t_start, t_end, exit: r.status, stdout: String(r.stdout).trim().slice(0, 2000), stderr: String(r.stderr).trim().slice(0, 2000),
  };
  writeFileSync(join(options["out-dir"], "M4.6-g5-nonrequester.json"), `${JSON.stringify(record, null, 2)}\n`);
  assert.equal(r.status, 1, `ssh-add -l on X exited ${r.status}, expected 1`);
  assert(/agent refused operation/.test(record.stderr), `ssh-add -l on X said ${JSON.stringify(record.stderr)} — expected "agent refused operation" (an EMPTY list also exits 1 and is NOT a refusal)`);
  return record;
}

// --- self-test ---------------------------------------------------------------

async function selfTest() {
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
  const nowUs = isoUs("2026-09-21T19:00:00.000000Z");
  const pr = (t, kind = "direct") => `${t} DEBUG mesh: path_report peer=${K_HEX} direction=we_dialed path_kind=${kind} rtt_ms=1.4 relay_url=-`;

  // checkTag98: the refusals + the happy path.
  const okStatus = { enabled: true, device_uuid: SEAT_UUIDS["mac-dev"], installed_epoch: 23, peers: [{ device_uuid: K_UUID, presence: "up", path_kind: "direct" }] };
  checkTag98(okStatus, cfg); checks++;
  assert.throws(() => checkTag98({ enabled: false }, cfg), /not enabled/); checks++;
  assert.throws(() => checkTag98({ ...okStatus, device_uuid: K_UUID }, cfg), /not R/); checks++;
  assert.throws(() => checkTag98({ ...okStatus, installed_epoch: 0 }, cfg), /no installed epoch/); checks++;
  assert.throws(() => checkTag98({ ...okStatus, peers: [{ device_uuid: K_UUID, presence: "degraded", path_kind: "direct" }] }, cfg), /not up/); checks++;
  assert.throws(() => checkTag98({ ...okStatus, peers: [{ device_uuid: K_UUID, presence: "up", path_kind: "relay" }] }, cfg), /not direct/); checks++;

  // checkPathReportFresh: fresh passes, stale/absent/relay refuse.
  checkPathReportFresh(pr("2026-09-21T18:59:55.000000Z"), cfg, nowUs); checks++;
  assert.throws(() => checkPathReportFresh("", cfg, nowUs), /no path_report/); checks++;
  assert.throws(() => checkPathReportFresh(pr("2026-09-21T18:58:00.000000Z"), cfg, nowUs), /stale/); checks++;
  assert.throws(() => checkPathReportFresh(pr("2026-09-21T18:59:59.000000Z", "relay"), cfg, nowUs), /not direct/); checks++;

  // assertNoControlMaster: a live master (exit 0) refuses.
  assertNoControlMaster({ status: 255 }); checks++;
  assert.throws(() => assertNoControlMaster({ status: 0 }), /live ControlMaster/); checks++;

  // sshArgv: the exact option set the leg specifies.
  const argv = sshArgv(cfg);
  assert(argv.includes("IdentityAgent=door.sock") && argv.includes("IdentitiesOnly=yes") && argv.includes("ControlPath=none")); checks++;
  assert.deepEqual(argv.slice(-2), [`core@${T_UUID}.mesh`, "true"]); checks++;

  // parseConfig refusals.
  const base = ["--test-client", "tc", "--state-dir", "sd", "--door", "d", "--key", "k",
    "--target-uuid", T_UUID, "--peer-uuid", K_UUID, "--peer-hex", K_HEX, "--ping-host", "192.168.1.9", "--log", "l", "--out-dir", "o"];
  assert.doesNotThrow(() => parseConfig(base)); checks++;
  assert.throws(() => parseConfig(base.slice(2)), /--test-client is required/); checks++;
  const badHex = [...base]; badHex[badHex.indexOf(K_HEX)] = "notlonghex";
  assert.throws(() => parseConfig(badHex), /32-byte hex/); checks++;

  // A full hermetic run: the -O check reads the CONFIGURED path (no
  // ControlPath override), the slice is WINDOWED, the stamps bracket.
  {
    const root = mkdtempSync(join(tmpdir(), "g5-fleet-"));
    const calls = [];
    const runShim = (a) => {
      calls.push(a);
      const s = a.join(" ");
      if (s.includes("fleet status")) return { status: 0, stdout: JSON.stringify(okStatus), stderr: "" };
      if (s.includes("-O check")) return { status: 255, stdout: "", stderr: "Control socket connect: No such file" };
      if (a[0] === "ssh") return { status: 0, stdout: "", stderr: "" };
      throw new Error(`unexpected argv ${s}`);
    };
    let t = nowUs;
    const clock = () => { t += 100_000; return `${new Date(Math.floor(t / 1000)).toISOString().slice(0, 19)}.${String(t % 1e6).padStart(6, "0")}Z`; };
    const log = `${pr("2026-09-21T17:00:00.000000Z")}\n${pr("2026-09-21T18:59:58.000000Z")}\n${pr("2026-09-21T19:00:00.500000Z")}\n`;
    const fakePing = { on: () => {}, stdout: { on: (_e, cb) => cb("64 bytes: time=1.5 ms\n") }, stderr: { on: () => {} }, kill: () => {} };
    const driver = await run({ ...cfg, outDir: root, n: 2 }, { deps: { run: runShim, readLog: () => log, now: clock, spawn: () => fakePing, settleMs: 0 } });
    const check = calls.find((a) => a.includes("-O"));
    assert(!check.join(" ").includes("ControlPath"), "the -O check must read the configured ControlPath"); checks++;
    assert.equal(driver.invocations.length, 2); checks++;
    assert(isoUs(driver.started) <= isoUs(driver.invocations[0].t_start) && isoUs(driver.invocations[1].t_end) <= isoUs(driver.ended), "the bracket encloses every invocation"); checks++;
    const slice = readFileSync(join(root, "M4.6-g5-mesh-log-mac-dev.txt"), "utf8");
    assert(!slice.includes("17:00:00"), "a line from long before the bracket is outside the slice"); checks++;
    assert(slice.includes("18:59:58"), "the lead-in keeps the path_report before the first sample"); checks++;
    assert(existsSync(join(root, "M4.6-g5-ping.txt")) && existsSync(join(root, "M4.6-g5-driver.json"))); checks++;
    // A failed sample refuses (and writes no driver record).
    const root2 = mkdtempSync(join(tmpdir(), "g5-fleet-"));
    const failing = (a) => (a[0] === "ssh" && !a.includes("-O") ? { status: 255, stdout: "", stderr: "Permission denied" } : runShim(a));
    await assert.rejects(run({ ...cfg, outDir: root2, n: 2 }, { deps: { run: failing, readLog: () => log, now: clock, spawn: () => fakePing, settleMs: 0 } }), /exited 255/); checks++;
    assert(!existsSync(join(root2, "M4.6-g5-driver.json"))); checks++;
    rmSync(root, { recursive: true, force: true });
    rmSync(root2, { recursive: true, force: true });
  }

  // judgePilot: GO on a steady direct series that agrees with ICMP; each
  // NO-GO arm names its reason.
  {
    const at = (s, kind = "direct", rtt = 1.4, dir = "we_dialed") => ({ tsUs: nowUs + s * 1e6, path_kind: kind, rtt_ms: rtt, relay_url: null, direction: dir });
    const steady = Array.from({ length: 10 }, (_, i) => at(i * 10));
    const ping = "64 bytes: time=1.5 ms\n".repeat(20);
    const go = judgePilot(steady, ping, 10);
    assert.equal(go.go, true, go.problems.join("; ")); checks++;
    assert.deepEqual([go.gap_s.median, go.gap_s.max, go.ping_median_us, go.tolerance_us], [10, 10, 1500, 1000]); checks++;
    assert.match(judgePilot(steady.slice(0, 4), ping, 10).problems.join(), /4 path_report\(s\) for K \(< 10\)/); checks++;
    assert.match(judgePilot([...steady.slice(0, 9), at(90, "relay")], ping, 10).problems.join(), /not direct \(relay\)/); checks++;
    assert.match(judgePilot([...steady.slice(0, 9), at(96)], ping, 10).problems.join(), /16\.0 s gap .* 15 s lookback/); checks++;
    assert.match(judgePilot(steady, "time=9.0 ms\n".repeat(20), 10).problems.join(), /disagrees with ping median 9000/); checks++;
    assert.match(judgePilot(steady, "", 10).problems.join(), /no time= samples/); checks++;
  }

  // pilot: polls the log TAIL until enough reports land, kills ping, and
  // writes nothing (the out-dir it is never given stays absent).
  {
    let polls = 0;
    const lines = Array.from({ length: 10 }, (_, i) => pr(`2026-09-21T19:00:${String(i * 5).padStart(2, "0")}.000000Z`)).join("\n");
    const tail = { start: 0, since: () => (++polls >= 3 ? lines : "") };
    let killed = false;
    const fakePing = { on: () => {}, stdout: { on: (_e, cb) => cb("64 bytes: time=1.5 ms\n".repeat(10)) }, stderr: { on: () => {} }, kill: () => { killed = true; } };
    let t = nowUs;
    const clock = () => { t += 1_000_000; return `${new Date(Math.floor(t / 1000)).toISOString().slice(0, 19)}.${String(t % 1e6).padStart(6, "0")}Z`; };
    const out = process.stdout.write;
    process.stdout.write = () => true;
    let verdict;
    try {
      verdict = await pilot({ log: "unused", "peer-hex": K_HEX, "ping-host": "192.168.1.9" }, { deps: { tail, now: clock, sleep: async () => {}, spawn: () => fakePing, settleMs: 0 } });
    } finally { process.stdout.write = out; }
    assert.equal(verdict.go, true, verdict.problems.join("; ")); checks++;
    assert.equal(polls, 3, "the pilot polls until the reports land"); checks++;
    assert(killed, "the ping series is stopped"); checks++;
  }

  // nonrequester: records then asserts; an EMPTY identity list (also exit 1)
  // is refused by the stderr check; R/K/T uuids are refused as X.
  {
    const root = mkdtempSync(join(tmpdir(), "g5-nonreq-"));
    const X = "cf1ebff8-bbb2-4092-9e15-757a3ee240bf";
    const rec = nonrequester({ "x-uuid": X, "auth-sock": "/x.sock", "out-dir": root }, { deps: { run: () => ({ status: 1, stdout: "", stderr: "error fetching identities: agent refused operation" }) } });
    assert.equal(rec.exit, 1); checks++;
    assert.throws(() => nonrequester({ "x-uuid": X, "auth-sock": "/x.sock", "out-dir": root }, { deps: { run: () => ({ status: 1, stdout: "The agent has no identities.", stderr: "" }) } }), /EMPTY list/); checks++;
    assert(existsSync(join(root, "M4.6-g5-nonrequester.json")), "the record is written even when the assert fails"); checks++;
    assert.throws(() => nonrequester({ "x-uuid": K_UUID, "auth-sock": "/x.sock", "out-dir": root }), /unnamed member/); checks++;
    rmSync(root, { recursive: true, force: true });
  }

  console.log(`${NAME} self-test: ${checks} checks, OK`);
}

if (isMain(import.meta.url)) {
  if (process.argv.includes("--self-test")) {
    selfTest().catch((e) => { console.error(`${NAME} self-test FAILED: ${e.stack || e.message}`); process.exit(1); });
  } else {
    // `run` is async and its "refuse before sample 1" guards reject the
    // promise — `runMainAsync` awaits it so a refusal is the `g5-fleet:
    // <reason>` message + exit 2, not an unhandled rejection (the m24
    // `g5-real-pair.mjs` sibling pattern; PR #358 review).
    runMainAsync(NAME, async () => {
      if (process.argv[2] === "nonrequester") { nonrequester(parseOptions(process.argv.slice(3), {})); return 0; }
      if (process.argv[2] === "pilot") return (await pilot(parseOptions(process.argv.slice(3), {}))).go ? 0 : 1;
      await run(parseConfig(process.argv.slice(2)));
      return 0;
    });
  }
}
