#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/4.6 P4-56 — the G6 leg orchestrator (revocation on the real fleet,
// both orderings, omission and device detach). Three roles:
//
//   hold  (on K): watch the held upstream's `entered.stamp` (the in-flight
//         sign reached the agent), then INSTALL the pre-staged revocation by
//         `mv`-ing the grant-set (omission) or snapshot (detach) into place —
//         the drop wakes K's sweep — wait a gap, and RELEASE the fifo so the
//         agent signs into a cancelled task. Records the stamp chain.
//   dial  (on R for omission, X for detach): spawn the `ssh`, tail the
//         dialer's proxd log for the ATTRIBUTED close of K's connection
//         (`conn_closed … reason=peer_closed(code=2, reason="<r>")`), stamp
//         when it is observed and when ssh exits 255. The close row's bytes
//         are the gate.
//   twin  (revoke-then-request, after the release): omission — `ssh -i
//         <key>.pub` exits 255; detach — X's `ssh-add -l` exits 1. Records
//         the exit and stderr shape.
//
// This driver COLLECTS stamps and exits; `validate-m46-evidence.mjs`
// re-derives the row-level assertions (K's chain order, the dialer's rows,
// F3's "no agent.request for a cancelled forward") from the committed
// harvests. Cross-host stamps are RECORDED, never differenced (two clocks).
//
//   g6-fleet.mjs hold  --leg omission|detach --hold-dir DIR --staged FILE
//                      --target FILE [--gap-s 10] [--enter-timeout-s 90]
//   g6-fleet.mjs dial  --leg omission|detach --log FILE --peer-hex HEX
//                      --expect-reason STR --door SOCK --key PUB
//                      --target-uuid UUID --out-dir DIR
//                      [--abort-s 90] [--ssh-bin ssh]
//   g6-fleet.mjs twin  --leg omission|detach --out-dir DIR [omission: --door
//                      SOCK --key PUB --target-uuid UUID --ssh-bin ssh]
//                      [detach: --auth-sock SOCK --ssh-add-bin ssh-add]
//   g6-fleet.mjs --self-test
//
// Every write is `M4.6-g6-<leg>-<role>.json`.

import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { nowIso, parseOptions, positiveInteger, requireOptions, runArgv, runMainAsync, sleep } from "../gortyn-m24/common.mjs";
import { attributedCloses } from "./m46-common.mjs";

const NAME = "g6-fleet";
const LEGS = { omission: { reason: "grant-revoked" }, detach: { reason: "revoked" } };
const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const HEX32_RE = /^[0-9a-f]{64}$/;

function legOf(options) {
  const leg = options.leg;
  assert(leg === "omission" || leg === "detach", "--leg must be omission or detach");
  return leg;
}

// --- hold (on K) -------------------------------------------------------------

export async function hold(options, { deps = {} } = {}) {
  requireOptions(options, ["leg", "hold-dir", "staged", "target"], ["gap-s", "enter-timeout-s"]);
  const leg = legOf(options);
  const holdDir = options["hold-dir"];
  const staged = options.staged;
  const target = options.target;
  const gapS = positiveInteger(options["gap-s"] ?? "10", 0, "--gap-s");
  const enterTimeoutS = positiveInteger(options["enter-timeout-s"] ?? "90", 1, "--enter-timeout-s");
  const now = deps.now ?? Date.now;
  const readStamp = deps.readStamp ?? ((p) => (existsSync(p) ? readFileSync(p, "utf8").trim() : null));
  const doRename = deps.rename ?? renameSync;
  const writeFifo = deps.writeFifo ?? ((p) => writeFileSync(p, "go\n"));
  const sleeper = deps.sleep ?? sleep;

  assert(existsSync(staged), `the staged revocation ${staged} is not present — stage it before the hold`);
  const t_hold_armed = nowIso();
  // Wait for the in-flight sign to reach the held upstream.
  const enteredPath = join(holdDir, "entered.stamp");
  const t0 = now();
  let entered = null;
  for (;;) {
    entered = readStamp(enteredPath);
    if (entered) break;
    assert((now() - t0) / 1000 <= enterTimeoutS, `no entered.stamp within ${enterTimeoutS} s — the sign never reached the held upstream`);
    await sleeper(100);
  }
  const t_entered = nowIso();
  // Install the revocation: the mv wakes K's sweep (install-iff-greater on
  // file drop). The staged file was verified above.
  doRename(staged, target);
  const t_install = nowIso();
  // The gap: hold the signature past the close so "before OR after release"
  // is a real window.
  await sleeper(gapS * 1000);
  const t_release = nowIso();
  writeFifo(join(holdDir, "release.fifo"));
  const record = { leg, role: "hold", reason: LEGS[leg].reason, staged, target, gap_s: gapS, t_hold_armed, entered_stamp: entered, t_entered, t_install, t_release };
  return record;
}

// --- dial (on R / X) ---------------------------------------------------------

export function dialArgv(cfg) {
  return [
    cfg.sshBin, "-o", `IdentityAgent=${cfg.door}`, "-o", "IdentitiesOnly=yes", "-i", cfg.key,
    "-o", "BatchMode=yes", "-o", "ControlMaster=no", "-o", "ControlPath=none",
    `core@${cfg.targetUuid}.mesh`, "true",
  ];
}

export async function dial(options, { deps = {} } = {}) {
  requireOptions(options, ["leg", "log", "peer-hex", "expect-reason", "door", "key", "target-uuid", "out-dir"], ["abort-s", "ssh-bin"]);
  const leg = legOf(options);
  assert(HEX32_RE.test(options["peer-hex"]), "--peer-hex must be 32-byte hex");
  assert(UUID_RE.test(options["target-uuid"]), "--target-uuid must be a canonical uuid");
  assert(options["expect-reason"] === LEGS[leg].reason, `--expect-reason for ${leg} must be "${LEGS[leg].reason}"`);
  const cfg = {
    sshBin: options["ssh-bin"] ?? "ssh", door: options.door, key: options.key, targetUuid: options["target-uuid"],
    log: options.log, peerHex: options["peer-hex"], abortS: positiveInteger(options["abort-s"] ?? "90", 1, "--abort-s"),
  };
  const outDir = options["out-dir"];
  mkdirSync(outDir, { recursive: true });
  const now = deps.now ?? Date.now;
  const readLog = deps.readLog ?? (() => readFileSync(cfg.log, "utf8"));
  const spawner = deps.spawn ?? spawn;
  const sleeper = deps.sleep ?? sleep;

  const t_ssh_start = nowIso();
  const argv = dialArgv(cfg);
  const child = spawner(argv[0], argv.slice(1), { stdio: ["ignore", "pipe", "pipe"] });
  let stderr = "";
  child.stderr.on("data", (d) => { stderr += d; });
  let exit = null;
  const exited = new Promise((resolve) => child.on("exit", (code, signal) => { exit = { code, signal }; resolve(); }));

  // Tail the dialer's log for the attributed close.
  const t0 = now();
  let closeLine = null;
  let t_close_observed = null;
  while (t_close_observed == null) {
    const closes = attributedCloses(readLog(), cfg.peerHex).filter((c) => c.reason === LEGS[leg].reason && c.code === 2 && c.direction === "we_dialed");
    if (closes.length > 0) { closeLine = closes.at(-1).line; t_close_observed = nowIso(); break; }
    if ((now() - t0) / 1000 > cfg.abortS) { try { child.kill("SIGTERM"); } catch { /* gone */ } break; }
    await sleeper(200);
  }
  await Promise.race([exited, sleeper(cfg.abortS * 1000)]);
  const t_ssh_exit = nowIso();
  const firstStderr = stderr.trim().split("\n")[0] ?? "";
  // The ssh must exit 255 with an agent-refusal stderr, NOT a timeout/banner.
  const badStderr = /Timeout|banner|Connection closed by/i.test(firstStderr);
  const record = {
    leg, role: "dial", reason: LEGS[leg].reason, peer_hex: cfg.peerHex,
    t_ssh_start, t_close_observed, t_ssh_exit,
    close_line: closeLine, ssh_exit: exit?.code ?? null, ssh_signal: exit?.signal ?? null, ssh_stderr: firstStderr,
    close_observed: t_close_observed != null, exit_255: exit?.code === 255, stderr_is_agent_refusal: !badStderr,
  };
  assert(t_close_observed != null, `the attributed close for K (reason "${LEGS[leg].reason}") never appeared within ${cfg.abortS} s`);
  writeFileSync(join(outDir, `M4.6-g6-${leg}-dial.json`), `${JSON.stringify(record, null, 2)}\n`);
  return record;
}

// --- twin (revoke-then-request) ----------------------------------------------

export function twin(options, { deps = {} } = {}) {
  const leg = legOf(options);
  const outDir = options["out-dir"];
  mkdirSync(outDir, { recursive: true });
  const runFn = deps.run ?? runArgv;
  let record;
  if (leg === "omission") {
    requireOptions(options, ["leg", "out-dir", "door", "key", "target-uuid"], ["ssh-bin"]);
    const cfg = { sshBin: options["ssh-bin"] ?? "ssh", door: options.door, key: options.key, targetUuid: options["target-uuid"] };
    const r = runFn(dialArgv(cfg));
    record = { leg, role: "twin", kind: "ssh", exit: r.status, stderr: String(r.stderr).trim().split("\n")[0] ?? "", exit_255: r.status === 255 };
    assert(r.status === 255, `the omission twin ssh exited ${r.status}, expected 255 (the omitted key must be refused)`);
  } else {
    requireOptions(options, ["leg", "out-dir", "auth-sock"], ["ssh-add-bin"]);
    const r = runFn([options["ssh-add-bin"] ?? "ssh-add", "-l"], { env: { ...process.env, SSH_AUTH_SOCK: options["auth-sock"] } });
    record = { leg, role: "twin", kind: "ssh-add", exit: r.status, stderr: String(r.stderr).trim().split("\n")[0] ?? "", exit_1: r.status === 1 };
    assert(r.status === 1, `the detach twin ssh-add -l exited ${r.status}, expected 1 (a detached seat's door refuses)`);
  }
  writeFileSync(join(outDir, `M4.6-g6-${leg}-twin.json`), `${JSON.stringify(record, null, 2)}\n`);
  return record;
}

// --- self-test ---------------------------------------------------------------

async function selfTest() {
  let checks = 0;
  const K_HEX = "718e2d6d8671741f4e756a1cdc0fba938e9643832ca7871b790939a9c8f597b8";
  const T_UUID = "6060a0f4-f377-446e-bf5f-0258acbb48f4";
  const closeLine = (reason) => `2026-09-21T19:00:00.000000Z INFO mesh: conn_closed peer=${K_HEX} direction=we_dialed reason=peer_closed(code=2, reason="${reason}")`;

  // hold: waits for entered.stamp, mv's the staged file, releases the fifo.
  {
    const root = mkdtempSync(join(tmpdir(), "g6-hold-"));
    const holdDir = join(root, "hd"); mkdirSync(holdDir);
    const staged = join(root, "grant-set.new"); writeFileSync(staged, "SET6");
    const target = join(root, "grant-set.bin"); writeFileSync(target, "SET5");
    writeFileSync(join(holdDir, "entered.stamp"), "2026-09-21T19:00:00Z");
    let fifoWritten = false;
    const rec = await hold(
      { leg: "omission", "hold-dir": holdDir, staged, target, "gap-s": "0" },
      { deps: { now: () => 0, sleep: async () => {}, writeFifo: () => { fifoWritten = true; } } },
    );
    assert.equal(rec.reason, "grant-revoked"); checks++;
    assert.equal(readFileSync(target, "utf8"), "SET6", "the staged set replaced the target"); checks++;
    assert(!existsSync(staged), "the staged file was mv'd away"); checks++;
    assert(fifoWritten); checks++;
    // A missing entered.stamp within the timeout refuses.
    writeFileSync(staged, "SET6b");
    await assert.rejects(
      hold({ leg: "omission", "hold-dir": join(root, "empty"), staged, target, "gap-s": "0", "enter-timeout-s": "1" },
        { deps: { now: (() => { let t = 0; return () => (t += 2000); })(), sleep: async () => {}, readStamp: () => null } }),
      /no entered.stamp/,
    ); checks++;
    rmSync(root, { recursive: true, force: true });
  }

  // dial: the attributed close appears, ssh exits 255 with an agent refusal.
  {
    const root = mkdtempSync(join(tmpdir(), "g6-dial-"));
    let logText = "boot\n";
    setTimeout(() => { logText += closeLine("grant-revoked") + "\n"; }, 10);
    const fakeChild = { stderr: { on: (_e, cb) => cb(Buffer.from("sign_and_send_pubkey: signing failed\nPermission denied")) }, on: (_e, cb) => setTimeout(() => cb(255, null), 20), kill: () => {} };
    const rec = await dial(
      { leg: "omission", log: "x", "peer-hex": K_HEX, "expect-reason": "grant-revoked", door: "d", key: "k.pub", "target-uuid": T_UUID, "out-dir": root, "abort-s": "5" },
      { deps: { readLog: () => logText, spawn: () => fakeChild, sleep: (ms) => new Promise((r) => setTimeout(r, Math.min(ms, 20))) } },
    );
    assert(rec.close_observed); checks++;
    assert(rec.close_line.includes("grant-revoked")); checks++;
    assert.equal(rec.exit_255, true); checks++;
    assert.equal(rec.stderr_is_agent_refusal, true); checks++;
    assert(existsSync(join(root, "M4.6-g6-omission-dial.json"))); checks++;
    // detach expects "revoked" — a "grant-revoked" close must not satisfy it.
    let dlog = "boot\n" + closeLine("grant-revoked") + "\n";
    await assert.rejects(
      dial({ leg: "detach", log: "x", "peer-hex": K_HEX, "expect-reason": "revoked", door: "d", key: "k.pub", "target-uuid": T_UUID, "out-dir": root, "abort-s": "1" },
        { deps: { readLog: () => dlog, spawn: () => ({ stderr: { on: () => {} }, on: (_e, cb) => setTimeout(() => cb(255), 5), kill: () => {} }), sleep: (ms) => new Promise((r) => setTimeout(r, Math.min(ms, 10))) } }),
      /never appeared/,
    ); checks++;
    rmSync(root, { recursive: true, force: true });
  }

  // twin: omission wants ssh exit 255; detach wants ssh-add -l exit 1.
  {
    const root = mkdtempSync(join(tmpdir(), "g6-twin-"));
    const rOk = twin({ leg: "omission", "out-dir": root, door: "d", key: "k.pub", "target-uuid": T_UUID },
      { deps: { run: () => ({ status: 255, stderr: "Permission denied" }) } });
    assert.equal(rOk.exit_255, true); checks++;
    assert.throws(() => twin({ leg: "omission", "out-dir": root, door: "d", key: "k.pub", "target-uuid": T_UUID },
      { deps: { run: () => ({ status: 0, stderr: "" }) } }), /expected 255/); checks++;
    const dOk = twin({ leg: "detach", "out-dir": root, "auth-sock": "s" }, { deps: { run: () => ({ status: 1, stderr: "agent refused operation" }) } });
    assert.equal(dOk.exit_1, true); checks++;
    assert.throws(() => twin({ leg: "detach", "out-dir": root, "auth-sock": "s" }, { deps: { run: () => ({ status: 0, stderr: "" }) } }), /expected 1/); checks++;
    rmSync(root, { recursive: true, force: true });
  }

  console.log(`${NAME} self-test: ${checks} checks, OK`);
}

const isMain = process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1];
if (isMain) {
  if (process.argv.includes("--self-test")) {
    selfTest().catch((e) => { console.error(`${NAME} self-test FAILED: ${e.stack || e.message}`); process.exit(1); });
  } else {
    // `hold`/`dial` are async and their refusals reject the promise — and
    // `parseOptions` throws on a bad flag — so both run INSIDE `runMainAsync`,
    // which awaits and turns a refusal into the `g6-fleet: <reason>` message +
    // exit 2 rather than an unhandled rejection (the m24 `g6-real-pair.mjs`
    // sibling pattern; PR #358 review).
    runMainAsync(NAME, async () => {
      const sub = process.argv[2];
      const options = parseOptions(process.argv.slice(3), { flags: [] });
      if (sub === "hold") console.log(JSON.stringify(await hold(options), null, 2));
      else if (sub === "dial") await dial(options);
      else if (sub === "twin") twin(options);
      else { console.error("usage: g6-fleet.mjs hold|dial|twin ... | --self-test"); return 2; }
      return 0;
    });
  }
}
