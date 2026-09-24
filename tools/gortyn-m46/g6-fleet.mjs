#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/4.6 P4-56 — the G6 leg orchestrator (revocation on the real fleet,
// both orderings, omission and device detach). Three roles:
//
//   hold  (on K): ARM the held upstream (fresh fifo, stamps cleared — a stamp
//         left by a validation sign or an aborted attempt must never read as
//         this leg's), wait for the in-flight sign to reach it, check the
//         held request names THE LEG KEY (the askpass prompt carries the
//         fingerprint) — else stop WITHOUT installing — then INSTALL the
//         pre-staged revocation by an atomic same-filesystem rename onto
//         `grant-set.bin` (omission) / `snapshot.bin` (detach) — the drop
//         wakes K's sweep — hold a gap, and RELEASE the fifo so the agent
//         signs into a cancelled task. Records WHICH instrument held it
//         (`askpass` or `proxy`, from the holder pid's command line), its
//         liveness around the install, and whether a reader was still
//         blocked at the release (a non-blocking open: ENXIO = the hold had
//         already ended).
//   dial  (on R for omission, X for detach): spawn the `ssh`, tail the
//         dialer's proxd log FROM ITS LENGTH AT START for the ATTRIBUTED
//         close of K's connection (`conn_closed … reason=peer_closed(code=2,
//         reason="<r>")` — a line already in the log can never satisfy it),
//         stamp when it is observed and when ssh exits, and commit the log
//         WINDOWED to the dial as the validator's witness.
//   twin  (revoke-then-request, after the release): omission — `ssh -i
//         <key>.pub` exits 255 with a publickey denial (K
//         withholds the omitted key from the identities reply, so ssh never
//         asks for a signature; a transport failure also exits 255 and is
//         refused), optionally a control sign on a new connection right
//         after; detach — X's `ssh-add -l` exits 1 with `agent refused
//         operation`. A runner throw (a timeout) is the recorded outcome.
//
// Every role writes its record BEFORE asserting (both legs are one-shot:
// omission spends ceremony A's in-flight window, detach tombstones X), and
// `hold` and `dial` flush it at every phase and on SIGINT/SIGTERM/SIGHUP.
// Run both inside tmux anyway: a hangup still ends the leg. Everything that
// can fail on the operator's side (K's state dir — `--state-dir` must be K's
// by tag 98 and hold `--target` in its `mesh/`, since X's state dir on the
// same box has the same file names; the dial's log and out-dir) fails
// BEFORE anything is armed or spawned.
// This driver COLLECTS stamps and exits; `validate-m46-evidence.mjs`
// re-derives the row-level assertions (K's chain order, the dialer's rows,
// F3's "no agent.request for a cancelled forward") from the committed
// harvests. Cross-host stamps are RECORDED, never differenced (two clocks);
// K's hold stamps are compared only with K's own rows.
//
//   g6-fleet.mjs hold  --leg omission|detach --hold-dir DIR --staged FILE
//                      --target FILE --key-fp SHA256:… --out-dir DIR
//                      --test-client PATH --state-dir K's-STATE-DIR
//                      [--gap-s 10] [--enter-timeout-s 90]
//   g6-fleet.mjs dial  --leg omission|detach --dialer-seat mac-dev|x
//                      --log FILE --peer-hex HEX --door SOCK --key PUB
//                      --target-uuid UUID --out-dir DIR
//                      [--ssh-config FILE] [--abort-s 90] [--ssh-bin ssh]
//   g6-fleet.mjs twin  --leg omission --dialer-seat mac-dev --out-dir DIR
//                      --door SOCK --key PUB --target-uuid UUID
//                      [--control-key PUB] [--ssh-config FILE] [--ssh-bin ssh]
//   g6-fleet.mjs twin  --leg detach --dialer-seat x --out-dir DIR
//                      --auth-sock SOCK [--ssh-add-bin ssh-add]
//   g6-fleet.mjs --self-test
//
// Writes `M4.6-g6-<leg>-{hold,dial,twin}.json` and the dialer's witness
// `M4.6-g6-<leg>-mesh-log-<dialer-seat>.txt`.

import assert from "node:assert/strict";
import { execFileSync, spawn } from "node:child_process";
import {
  closeSync, constants as fsConstants, existsSync, mkdirSync, mkdtempSync, openSync, readFileSync,
  realpathSync, renameSync, rmSync, statSync, unlinkSync, writeFileSync, writeSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { basename, dirname, join } from "node:path";

import { parseOptions, positiveInteger, requireOptions, runArgv, runMainAsync } from "../gortyn-m24/common.mjs";
import {
  ENDPOINT_HEX, FP_RE, HEX32_RE, PUBLICKEY_DENIED_RE, SEAT_UUIDS, UUID_RE, attributedCloses, fileTail, isMain, isoUs, nowIsoUs, trapSignals, windowLines,
} from "./m46-common.mjs";

const NAME = "g6-fleet";
export const LEGS = {
  omission: { reason: "grant-revoked", target: "grant-set.bin", dialer: "mac-dev" },
  detach: { reason: "revoked", target: "snapshot.bin", dialer: "x" },
};
const SLICE_LEAD_US = 60_000_000;
const SLICE_TAIL_US = 5_000_000;

/// Short sleeps only (≤ the 2 s settle): each keeps the event loop alive
/// for its own span and no longer, so nothing lingers after a leg ends. (An
/// un-ref'd timer would let node exit mid-await once the ssh child is gone —
/// before the record is written.)
const nap = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

function legOf(options) {
  const leg = options.leg;
  assert(Object.hasOwn(LEGS, leg), "--leg must be omission or detach");
  return leg;
}

function writeRecord(outDir, name, record) {
  mkdirSync(outDir, { recursive: true });
  writeFileSync(join(outDir, name), `${JSON.stringify(record, null, 2)}\n`);
}

export function pidAlive(pid) {
  if (!Number.isInteger(pid) || pid <= 0) return false;
  try { process.kill(pid, 0); return true; } catch (e) { return e.code === "EPERM"; }
}

/// Which instrument is holding the sign, from the holder pid's command line:
/// `askpass` (hold-askpass.sh under a `-c` key) or `proxy` (hold-proxy.mjs
/// in front of the agent) — the disclosure of HOW the leg was held.
export function holderOf(pid) {
  let args = "";
  try { args = execFileSync("ps", ["-o", "args=", "-p", String(pid)], { encoding: "utf8" }).trim(); } catch { /* gone */ }
  const mechanism = /hold-askpass\.sh/.test(args) ? "askpass" : /hold-proxy\.mjs/.test(args) ? "proxy" : "unknown";
  return { mechanism, args: args.slice(0, 500) };
}

/// One write to the fifo WITHOUT blocking: a reader still blocked in it (the
/// held askpass / proxy) takes the byte; none there is ENXIO — recorded, never
/// waited on.
export function releaseFifo(path) {
  let fd;
  try { fd = openSync(path, fsConstants.O_WRONLY | fsConstants.O_NONBLOCK); } catch (e) {
    if (e.code === "ENXIO") return false;
    throw e;
  }
  try { writeSync(fd, "go\n"); } finally { closeSync(fd); }
  return true;
}

/// Fresh fifo, stamps cleared — the `hold-agent.sh arm` step, done by the
/// hold itself so a stale stamp can never be read as this leg's.
export function armHoldDir(holdDir) {
  mkdirSync(holdDir, { recursive: true });
  for (const f of ["release.fifo", "entered.stamp", "entered.stamp.tmp", "released.stamp", "release.requested.stamp", "prompt.txt", "askpass.pid"]) {
    try { unlinkSync(join(holdDir, f)); } catch { /* absent */ }
  }
  execFileSync("mkfifo", [join(holdDir, "release.fifo")]);
}

// --- hold (on K) -------------------------------------------------------------

export async function hold(options, { deps = {} } = {}) {
  requireOptions(options, ["leg", "hold-dir", "staged", "target", "key-fp", "out-dir", "test-client", "state-dir"], ["gap-s", "enter-timeout-s"]);
  const leg = legOf(options);
  const holdDir = options["hold-dir"];
  const { staged, target } = options;
  const keyFp = options["key-fp"];
  const gapS = positiveInteger(options["gap-s"] ?? "10", 0, "--gap-s");
  const enterTimeoutS = positiveInteger(options["enter-timeout-s"] ?? "90", 1, "--enter-timeout-s");
  const now = deps.now ?? nowIsoUs;
  const sleeper = deps.sleep ?? nap;
  const arm = deps.arm ?? armHoldDir;
  const release = deps.release ?? releaseFifo;
  const alive = deps.alive ?? pidAlive;
  const holder = deps.holder ?? holderOf;
  const doRename = deps.rename ?? renameSync;
  const status = deps.status ?? (() => {
    const r = runArgv([options["test-client"], "--state-dir", options["state-dir"], "fleet", "status"]);
    assert.equal(r.status, 0, `fleet status failed (status ${r.status}): ${String(r.stderr).trim()}`);
    return JSON.parse(r.stdout);
  });
  const read = (f) => { const p = join(holdDir, f); return existsSync(p) ? readFileSync(p, "utf8").trim() : null; };

  // Prechecks — each a refusal BEFORE the hold is armed.
  assert(FP_RE.test(keyFp), "--key-fp must be a SHA256:… fingerprint");
  assert.equal(basename(target), LEGS[leg].target, `the ${leg} leg installs by replacing ${LEGS[leg].target}, not ${basename(target)}`);
  assert(existsSync(staged), `the staged revocation ${staged} is not present — stage it before the hold`);
  assert(existsSync(target), `the target ${target} does not exist — is it the seat's installed file?`);
  assert.equal(statSync(staged).dev, statSync(target).dev, "the staged file is on a different filesystem from the target — copy it beside the target first (the install must be an atomic rename)");
  // The target must be K's OWN installed file: X's state dir on the same box
  // carries a snapshot.bin too, and installing epoch 25 THERE makes X tear
  // itself down — the leg lost with X tombstoned.
  const self = status();
  assert.equal(self.device_uuid, SEAT_UUIDS["odin-dev"], `--state-dir ${options["state-dir"]} is seat ${self.device_uuid}, not K (odin-dev)`);
  assert.equal(realpathSync(dirname(target)), realpathSync(join(options["state-dir"], "mesh")), `the target ${target} is not in K's state dir (${options["state-dir"]}/mesh)`);
  const stalePid = Number(read("askpass.pid"));
  assert(!alive(stalePid), `a previous hold is still blocking the agent (askpass pid ${stalePid}) — release it before arming a new one`);

  const out = options["out-dir"];
  const name = `M4.6-g6-${leg}-hold.json`;
  mkdirSync(out, { recursive: true });
  const record = {
    leg, role: "hold", reason: LEGS[leg].reason, key_fp: keyFp, staged, target, k_state_dir: options["state-dir"], gap_s: gapS,
    t_hold_armed: null, entered_stamp: null, t_entered: null, askpass_pid: null, mechanism: null, holder_args: null, prompt: null,
    prompt_names_key: null, t_install: null, askpass_alive_before_install: null, askpass_alive_after_install: null,
    t_release: null, reader_present_at_release: null, aborted: "in progress — the hold did not finish",
  };
  // Flushed at EVERY phase, so a ^C, a dropped session or a crash leaves the
  // stamps taken so far; a signal adds where it struck and exits.
  let phase = "arming";
  const flush = () => writeRecord(out, name, record);
  const trap = deps.trap ?? trapSignals((sig) => {
    record.aborted = `${sig} while ${phase}${record.t_install ? " (the revocation IS installed)" : " (nothing installed)"}`;
    flush();
    process.stderr.write(`${NAME}: ${record.aborted} — record ${join(out, name)}; a still-parked sign is released by \`hold-agent.sh release --hold-dir ${holdDir}\`\n`);
    process.exit(130);
  });
  try {
    arm(holdDir);
    record.t_hold_armed = now();
    phase = "waiting for the in-flight sign";
    flush();
    process.stderr.write(`${NAME}: armed ${holdDir}; waiting up to ${enterTimeoutS} s for the ${leg} sign to reach the held upstream\n`);
    const t0 = isoUs(record.t_hold_armed);
    for (;;) {
      if (read("entered.stamp") != null) break;
      if ((isoUs(now()) - t0) / 1e6 > enterTimeoutS) {
        record.aborted = `no entered.stamp within ${enterTimeoutS} s — the sign never reached the held upstream (nothing installed)`;
        flush();
        throw new Error(record.aborted);
      }
      await sleeper(100);
    }
    record.t_entered = now();
    record.entered_stamp = read("entered.stamp");
    record.askpass_pid = Number(read("askpass.pid"));
    record.prompt = read("prompt.txt") ?? "";
    const h = holder(record.askpass_pid);
    record.mechanism = h.mechanism;
    record.holder_args = h.args;
    record.prompt_names_key = record.prompt.includes(keyFp);
    phase = "holding (entered, not installed)";
    flush();
    if (!record.prompt_names_key) {
      record.aborted = `the held request is not the leg key's (prompt: ${JSON.stringify(record.prompt)}) — NOTHING was installed; release it by hand`;
      flush();
      throw new Error(record.aborted);
    }
    process.stderr.write(`${NAME}: the ${keyFp} sign is held (${record.mechanism}); installing ${basename(target)}\n`);
    // Install the revocation: the rename wakes K's sweep.
    record.askpass_alive_before_install = alive(record.askpass_pid);
    phase = "installing";
    doRename(staged, target);
    record.t_install = now();
    record.askpass_alive_after_install = alive(record.askpass_pid);
    phase = "holding past the install";
    flush();
    // The gap: hold the signature past the close so "before OR after release"
    // is a real window.
    await sleeper(gapS * 1000);
    record.t_release = now();
    phase = "releasing";
    record.reader_present_at_release = release(join(holdDir, "release.fifo"));
    record.aborted = null;
    flush();
    process.stderr.write(`${NAME}: released after ${gapS} s → ${join(out, name)}\n`);
  } catch (e) {
    // Anything thrown after the arm (a failed rename, a fifo fault) is
    // recorded before it is reported.
    if (record.aborted == null || /in progress/.test(record.aborted)) { record.aborted = `${String(e.message)} (while ${phase})`; flush(); }
    throw e;
  } finally {
    trap.dispose?.();
  }
  assert(record.mechanism === "askpass" || record.mechanism === "proxy", `the holder (pid ${record.askpass_pid}: ${JSON.stringify(record.holder_args)}) is neither hold-askpass.sh nor hold-proxy.mjs`);
  assert(record.askpass_alive_before_install && record.askpass_alive_after_install, "the askpass was not alive across the install — the request was not held when the revocation landed");
  assert(record.reader_present_at_release, "no reader was blocked on the fifo at the release — the hold ended before it was released");
  return record;
}

// --- dial (on R / X) ---------------------------------------------------------

export function dialArgv(cfg) {
  return [
    cfg.sshBin, ...(cfg.sshConfig ? ["-F", cfg.sshConfig] : []),
    "-o", `IdentityAgent=${cfg.door}`, "-o", "IdentitiesOnly=yes", "-i", cfg.key,
    "-o", "BatchMode=yes", "-o", "ControlMaster=no", "-o", "ControlPath=none",
    `core@${cfg.targetUuid}.mesh`, "true",
  ];
}

export async function dial(options, { deps = {} } = {}) {
  requireOptions(options, ["leg", "dialer-seat", "log", "peer-hex", "door", "key", "target-uuid", "out-dir"], ["ssh-config", "abort-s", "ssh-bin"]);
  const leg = legOf(options);
  assert.equal(options["dialer-seat"], LEGS[leg].dialer, `the ${leg} leg dials from ${LEGS[leg].dialer}`);
  assert(HEX32_RE.test(options["peer-hex"]), "--peer-hex must be 32-byte hex");
  assert.equal(options["peer-hex"], ENDPOINT_HEX["odin-dev"], "--peer-hex must be K's (odin-dev's) endpoint");
  assert(UUID_RE.test(options["target-uuid"]), "--target-uuid must be a canonical uuid");
  const cfg = {
    sshBin: options["ssh-bin"] ?? "ssh", sshConfig: options["ssh-config"] ?? null, door: options.door, key: options.key,
    targetUuid: options["target-uuid"], peerHex: options["peer-hex"], abortS: positiveInteger(options["abort-s"] ?? "90", 1, "--abort-s"),
  };
  const now = deps.now ?? nowIsoUs;
  const spawner = deps.spawn ?? spawn;
  const sleeper = deps.sleep ?? nap;
  const reason = LEGS[leg].reason;
  const out = options["out-dir"];
  const name = `M4.6-g6-${leg}-dial.json`;
  const sliceName = `M4.6-g6-${leg}-mesh-log-${options["dialer-seat"]}.txt`;

  // Everything that can fail on the dialer's side fails HERE, before the ssh
  // is spawned and the leg is spent: the out-dir is writable and the log is
  // there and readable from its current end.
  mkdirSync(out, { recursive: true });
  assert(deps.tail || existsSync(options.log), `--log ${options.log} does not exist — the dial would spend the leg without seeing its close`);
  const tail = deps.tail ?? fileTail(options.log);
  tail.since(tail.start);

  const record = {
    leg, role: "dial", reason, dialer_seat: options["dialer-seat"], peer_hex: cfg.peerHex,
    t_ssh_start: null, t_close_observed: null, t_ssh_exit: null, close_line: null,
    ssh_exit: null, ssh_signal: null, ssh_stderr: "", aborted: "in progress — the dial did not finish",
  };
  let stderr = "";
  let child = null;
  const flush = () => { record.ssh_stderr = stderr.trim().slice(0, 4000); writeRecord(out, name, record); };
  // The slice AFTER the record: a log that vanished or grew past a string's
  // limit loses the slice (recorded), never the record.
  const cutSlice = () => {
    try {
      writeFileSync(join(out, sliceName), windowLines(tail.all(), isoUs(record.t_ssh_start) - SLICE_LEAD_US, isoUs(record.t_ssh_exit ?? now()) + SLICE_TAIL_US));
    } catch (e) { record.slice_error = String(e.message); flush(); }
  };
  const trap = deps.trap ?? trapSignals((sig) => {
    record.aborted = `${sig} during the dial (close ${record.t_close_observed ? "observed" : "NOT observed"})`;
    try { child?.kill("SIGTERM"); } catch { /* gone */ }
    record.t_ssh_exit ??= now();
    flush();
    cutSlice();
    process.stderr.write(`${NAME}: ${record.aborted} → ${join(out, name)}\n`);
    process.exit(130);
  });

  let exit = null;
  let spawnError = null;
  let readError = null;
  try {
    record.t_ssh_start = now();
    const argv = dialArgv(cfg);
    child = spawner(argv[0], argv.slice(1), { stdio: ["ignore", "pipe", "pipe"] });
    child.stderr.on("data", (d) => { stderr += d; });
    child.on("exit", (code, signal) => { exit = { code, signal }; });
    // A missing binary is an `error` event, not a throw — without a listener
    // it would take node down before the record is written.
    child.on?.("error", (e) => { spawnError = String(e.message); exit ??= { code: null, signal: null }; });
    flush();

    // Tail ONLY what the log gains after the start for the attributed close.
    const deadline = isoUs(record.t_ssh_start) + cfg.abortS * 1e6;
    while (exit == null || record.t_close_observed == null) {
      if (spawnError != null) break;
      if (record.t_close_observed == null && readError == null) {
        try {
          const hit = attributedCloses(tail.since(tail.start), cfg.peerHex).find((c) => c.reason === reason && c.code === 2 && c.direction === "we_dialed");
          if (hit) { record.close_line = hit.line; record.t_close_observed = now(); flush(); }
        } catch (e) { readError = String(e.message); }
      }
      if (isoUs(now()) > deadline) {
        record.aborted = `the leg did not finish within ${cfg.abortS} s (close ${record.t_close_observed ? "observed" : "NOT observed"}, ssh ${exit ? "exited" : "still running — killed"})`;
        try { child.kill("SIGTERM"); } catch { /* gone */ }
        break;
      }
      if (readError != null && exit != null) break;
      await sleeper(200);
    }
    for (let i = 0; i < 25 && exit == null; i++) await sleeper(200);
    record.t_ssh_exit = now();
    record.ssh_exit = exit?.code ?? null;
    record.ssh_signal = exit?.signal ?? null;
    if (spawnError != null) record.aborted = `ssh did not start: ${spawnError}`;
    else if (readError != null) record.aborted = `the log became unreadable mid-dial (${readError}) — re-cut the slice from ${options.log}`;
    else if (/in progress/.test(record.aborted)) record.aborted = null;
    // Let the door's detached close-row writes and WARN lines land, then
    // commit the dial's window of the dialer's log.
    await sleeper(deps.settleMs ?? 2000);
    flush();
    cutSlice();
  } finally {
    trap.dispose?.();
  }
  const fullStderr = record.ssh_stderr;
  assert.equal(record.aborted, null, `${record.aborted} — the record is written (${join(out, name)})`);
  assert(record.t_close_observed != null, `the attributed close for K (reason "${reason}") never appeared after the dial started`);
  assert.equal(record.ssh_exit, 255, `ssh exited ${record.ssh_exit}, expected 255`);
  assert(/agent refused operation|signing failed/.test(fullStderr), `ssh's stderr is not an agent refusal: ${JSON.stringify(fullStderr.slice(0, 200))}`);
  assert(!/Timeout|banner|Connection closed by/i.test(fullStderr), `ssh's stderr names a transport failure: ${JSON.stringify(fullStderr.slice(0, 200))}`);
  assert.equal(record.slice_error, undefined, `the log slice could not be written (${record.slice_error}) — the record is written; re-cut it from ${options.log}`);
  return record;
}

// --- twin (revoke-then-request) ----------------------------------------------

export function twin(options, { deps = {} } = {}) {
  const leg = legOf(options);
  const runFn = deps.run ?? runArgv;
  const now = deps.now ?? nowIsoUs;
  // A spawn failure or a timeout (runArgv THROWS on both) is the recorded
  // outcome, never thrown past the record — the refusal it may have caused
  // is already on K's chain.
  const call = (argv, env) => {
    const t_start = now();
    try {
      const r = runFn(argv, env ? { env } : {});
      return { t_start, t_end: now(), exit: r.status, stdout: String(r.stdout ?? "").trim().slice(0, 2000), stderr: String(r.stderr ?? "").trim().slice(0, 2000) };
    } catch (e) {
      return { t_start, t_end: now(), exit: null, stdout: "", stderr: "", error: String(e.message).slice(0, 2000) };
    }
  };
  let record;
  if (leg === "omission") {
    requireOptions(options, ["leg", "dialer-seat", "out-dir", "door", "key", "target-uuid"], ["control-key", "ssh-config", "ssh-bin"]);
    assert.equal(options["dialer-seat"], "mac-dev", "the omission twin dials from mac-dev");
    const cfg = { sshBin: options["ssh-bin"] ?? "ssh", sshConfig: options["ssh-config"] ?? null, door: options.door, targetUuid: options["target-uuid"] };
    record = { leg, role: "twin", dialer_seat: "mac-dev", kind: "ssh", ...call(dialArgv({ ...cfg, key: options.key })) };
    // The positive control: a DIFFERENT key still signs on a new connection
    // right after the omission — the ceremony omitted one record, not K.
    if (options["control-key"]) record.control = call(dialArgv({ ...cfg, key: options["control-key"] }));
    writeRecord(options["out-dir"], `M4.6-g6-${leg}-twin.json`, record);
    assert.equal(record.exit, 255, `the omission twin ssh exited ${record.exit}${record.error ? ` (${record.error})` : ""}, expected 255 (the omitted key must be refused)`);
    // K withholds the omitted key from the identities reply, so ssh has no
    // key to offer: `Permission denied (…publickey…)`, never a sign refusal —
    // and never a transport failure, which also exits 255.
    assert(PUBLICKEY_DENIED_RE.test(record.stderr), `the omission twin's stderr is not a publickey denial: ${JSON.stringify(record.stderr.slice(0, 200))}`);
    assert(!/Timeout|banner|Connection closed by/i.test(record.stderr), `the omission twin's stderr names a transport failure: ${JSON.stringify(record.stderr.slice(0, 200))}`);
    if (record.control) assert.equal(record.control.exit, 0, `the control sign after the omission exited ${record.control.exit}${record.control.error ? ` (${record.control.error})` : ""}, expected 0`);
  } else {
    requireOptions(options, ["leg", "dialer-seat", "out-dir", "auth-sock"], ["ssh-add-bin"]);
    assert.equal(options["dialer-seat"], "x", "the detach twin runs on X");
    record = { leg, role: "twin", dialer_seat: "x", kind: "ssh-add", ...call([options["ssh-add-bin"] ?? "ssh-add", "-l"], { ...process.env, SSH_AUTH_SOCK: options["auth-sock"] }) };
    writeRecord(options["out-dir"], `M4.6-g6-${leg}-twin.json`, record);
    assert.equal(record.exit, 1, `the detach twin ssh-add -l exited ${record.exit}${record.error ? ` (${record.error})` : ""}, expected 1`);
    assert(/agent refused operation/.test(record.stderr), `the detach twin said ${JSON.stringify(record.stderr)} — an EMPTY list also exits 1 and is not a refusal`);
  }
  return record;
}

// --- self-test ---------------------------------------------------------------

async function selfTest() {
  let checks = 0;
  const K_HEX = ENDPOINT_HEX["odin-dev"];
  const T_UUID = "6060a0f4-f377-446e-bf5f-0258acbb48f4";
  const FP = "SHA256:yJtSN3eJeF6t3F1r6lKWXba6y1JcK4G098mugvmwBdU";
  const closeLine = (reason) => `2026-09-21T19:00:03.000000Z  INFO mesh: conn_closed peer=${K_HEX} direction=we_dialed reason=peer_closed(code=2, reason="${reason}")`;
  let clock = isoUs("2026-09-21T19:00:00.000000Z");
  const now = () => { clock += 1000; return `${new Date(Math.floor(clock / 1000)).toISOString().slice(0, 19)}.${String(clock % 1e6).padStart(6, "0")}Z`; };

  // releaseFifo: ENXIO with no reader (never blocks); true with one.
  {
    const root = mkdtempSync(join(tmpdir(), "g6-fifo-"));
    const fifo = join(root, "f");
    execFileSync("mkfifo", [fifo]);
    assert.equal(releaseFifo(fifo), false, "no reader → false, not a hang"); checks++;
    const reader = spawn("cat", [fifo], { stdio: ["ignore", "pipe", "ignore"] });
    let got = "";
    reader.stdout.on("data", (d) => { got += d; });
    let ok = false;
    for (let i = 0; i < 50 && !ok; i++) { await nap(20); ok = releaseFifo(fifo); }
    assert(ok, "a blocked reader takes the release"); checks++;
    await new Promise((r) => reader.on("exit", r));
    assert.equal(got, "go\n"); checks++;
    rmSync(root, { recursive: true, force: true });
  }

  // fileTail: only what the file gains after the start.
  {
    const root = mkdtempSync(join(tmpdir(), "g6-tail-"));
    const f = join(root, "log");
    writeFileSync(f, "old line\n");
    const t = fileTail(f);
    assert.equal(t.since(t.start), "", "nothing gained yet"); checks++;
    writeFileSync(f, "old line\nnew line\n");
    assert.equal(t.since(t.start), "new line\n"); checks++;
    rmSync(root, { recursive: true, force: true });
  }

  // hold: arms (a stale stamp is cleared, never read), checks the prompt,
  // installs by rename, releases; the record is written before the asserts.
  {
    const root = mkdtempSync(join(tmpdir(), "g6-hold-"));
    const holdDir = join(root, "hd"); mkdirSync(holdDir);
    const kState = join(root, "kstate"); mkdirSync(join(kState, "mesh"), { recursive: true });
    const staged = join(kState, "mesh", "grant-set.new"); writeFileSync(staged, "SET6");
    const target = join(kState, "mesh", "grant-set.bin"); writeFileSync(target, "SET5");
    const isK = () => ({ device_uuid: SEAT_UUIDS["odin-dev"] });
    const trap = { signal: null };
    writeFileSync(join(holdDir, "entered.stamp"), "2026-09-20T00:00:00Z\n");   // stale, from yesterday
    let armed = false;
    const arm = (dir) => { armed = true; armHoldDir(dir); setTimeout(() => {
      writeFileSync(join(dir, "askpass.pid"), `${process.pid}\n`);
      writeFileSync(join(dir, "prompt.txt"), `Allow use of key leg?\nKey fingerprint ${FP}.\n`);
      writeFileSync(join(dir, "entered.stamp"), "2026-09-21T19:00:01.000000000Z\n");
    }, 30); };
    const base = { leg: "omission", "hold-dir": holdDir, staged, target, "key-fp": FP, "out-dir": root, "gap-s": "0", "test-client": "tc", "state-dir": kState };
    const asAskpass = () => ({ mechanism: "askpass", args: "/bin/bash hold-askpass.sh Allow use of key leg?" });
    const std = (extra = {}) => ({ deps: { now, arm, sleep: (ms) => nap(Math.min(ms, 10)), release: () => true, holder: asAskpass, status: isK, trap, ...extra } });
    let onDiskAtInstall = null;
    const peekRename = (from, to) => { onDiskAtInstall = JSON.parse(readFileSync(join(root, "M4.6-g6-omission-hold.json"), "utf8")); renameSync(from, to); };
    const rec = await hold(base, std({ rename: peekRename }));
    assert(armed, "the hold armed itself"); checks++;
    assert(onDiskAtInstall.t_entered != null && /in progress/.test(onDiskAtInstall.aborted), "the record is on disk, marked unfinished, before the install"); checks++;
    assert.equal(rec.aborted, null); checks++;
    assert.equal(rec.mechanism, "askpass", "the record names the mechanism that held"); checks++;
    // holderOf reads the command line: this node process is neither.
    assert.equal(holderOf(process.pid).mechanism, "unknown"); checks++;
    assert.equal(rec.entered_stamp, "2026-09-21T19:00:01.000000000Z", "the stale stamp was cleared, not read"); checks++;
    assert.equal(readFileSync(target, "utf8"), "SET6", "the staged set replaced the target"); checks++;
    assert(rec.askpass_alive_before_install && rec.askpass_alive_after_install && rec.reader_present_at_release); checks++;
    assert(existsSync(join(root, "M4.6-g6-omission-hold.json"))); checks++;
    // The wrong key held: nothing installed, the record says why.
    writeFileSync(staged, "SET6b");
    const wrongArm = (dir) => { armHoldDir(dir); setTimeout(() => {
      writeFileSync(join(dir, "askpass.pid"), `${process.pid}\n`);
      writeFileSync(join(dir, "prompt.txt"), "Allow use of key other?\nKey fingerprint SHA256:AAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAAA.\n");
      writeFileSync(join(dir, "entered.stamp"), "2026-09-21T19:00:02Z\n");
    }, 30); };
    // (the pid file from the first run names this live process — clear it)
    unlinkSync(join(holdDir, "askpass.pid"));
    await assert.rejects(hold(base, std({ arm: wrongArm })), /NOTHING was installed/); checks++;
    assert.equal(readFileSync(staged, "utf8"), "SET6b", "the staged file is untouched"); checks++;
    unlinkSync(join(holdDir, "askpass.pid"));
    // The release found no reader: recorded, then refused.
    writeFileSync(staged, "SET6c");
    await assert.rejects(hold(base, std({ release: () => false })), /hold ended before/); checks++;
    assert.equal(JSON.parse(readFileSync(join(root, "M4.6-g6-omission-hold.json"), "utf8")).reader_present_at_release, false); checks++;
    unlinkSync(join(holdDir, "askpass.pid"));
    // An unknown holder: recorded, then refused.
    writeFileSync(staged, "SET6e");
    await assert.rejects(hold(base, std({ holder: holderOf })), /neither hold-askpass\.sh nor hold-proxy\.mjs/); checks++;
    assert.equal(JSON.parse(readFileSync(join(root, "M4.6-g6-omission-hold.json"), "utf8")).mechanism, "unknown"); checks++;
    unlinkSync(join(holdDir, "askpass.pid"));
    // A rename that fails AFTER the hold entered: recorded, then reported.
    writeFileSync(staged, "SET6f");
    await assert.rejects(hold(base, std({ rename: () => { throw new Error("EXDEV: cross-device"); } })), /EXDEV/); checks++;
    assert.match(JSON.parse(readFileSync(join(root, "M4.6-g6-omission-hold.json"), "utf8")).aborted, /EXDEV.*while installing/); checks++;
    unlinkSync(join(holdDir, "askpass.pid"));
    // Prechecks, each before the arm: the wrong target file for the leg; a
    // state dir that is not K's (X's shares the box); a target outside K's
    // mesh dir; a live previous hold.
    await assert.rejects(hold({ ...base, leg: "detach" }), /replacing snapshot\.bin/); checks++;
    armed = false;
    await assert.rejects(hold(base, std({ status: () => ({ device_uuid: "cf1ebff8-bbb2-4092-9e15-757a3ee240bf" }) })), /not K \(odin-dev\)/); checks++;
    const elsewhere = join(root, "grant-set.bin"); writeFileSync(elsewhere, "X");
    const stagedElsewhere = join(root, "grant-set.new"); writeFileSync(stagedElsewhere, "Y");
    await assert.rejects(hold({ ...base, target: elsewhere, staged: stagedElsewhere }, std()), /not in K's state dir/); checks++;
    assert(!armed, "no precheck refusal arms the hold"); checks++;
    writeFileSync(staged, "SET6d");
    writeFileSync(join(holdDir, "askpass.pid"), `${process.pid}\n`);
    await assert.rejects(hold(base, std()), /still blocking the agent/); checks++;
    rmSync(root, { recursive: true, force: true });
  }

  // dial: a close line ALREADY in the log never satisfies it; the one
  // appended after the start does; ssh 255 + an agent-refusal stderr.
  {
    const root = mkdtempSync(join(tmpdir(), "g6-dial-"));
    const staleClose = closeLine("grant-revoked").replace("19:00:03", "18:00:00");
    let logText = `${staleClose}\n`;
    const tail = { start: logText.length, since: (o) => logText.slice(o), all: () => logText };
    setTimeout(() => { logText += `${closeLine("grant-revoked")}\n`; }, 60);
    let spawned = 0;
    const fakeChild = () => {
      spawned++;
      return {
        stderr: { on: (_e, cb) => cb(Buffer.from("sign_and_send_pubkey: signing failed for ED25519 \"demo.pub\" from agent: agent refused operation\ncore@x.mesh: Permission denied (publickey).")) },
        on: (ev, cb) => { if (ev === "exit") setTimeout(() => cb(255, null), 90); }, kill: () => {},
      };
    };
    const trap = { signal: null };
    const outDir = join(root, "not-yet-created");
    const opts = { leg: "omission", "dialer-seat": "mac-dev", log: "x", "peer-hex": K_HEX, door: "d", key: "k.pub", "target-uuid": T_UUID, "out-dir": outDir, "abort-s": "5" };
    const rec = await dial(opts, { deps: { now: nowIsoUs, tail, spawn: fakeChild, sleep: (ms) => nap(Math.min(ms, 20)), settleMs: 0, trap } });
    assert(existsSync(join(outDir, "M4.6-g6-omission-dial.json")), "a not-yet-created out-dir is made before the spawn"); checks++;
    assert.equal(rec.aborted, null); checks++;
    assert(rec.t_close_observed != null && rec.close_line.includes("19:00:03"), "the appended close, not the stale one"); checks++;
    assert.equal(rec.ssh_exit, 255); checks++;
    assert(existsSync(join(outDir, "M4.6-g6-omission-mesh-log-mac-dev.txt")), "the dialer's witness is written"); checks++;
    const d = (o, deps) => dial(o, { deps: { now: nowIsoUs, spawn: fakeChild, sleep: (ms) => nap(Math.min(ms, 20)), settleMs: 0, trap, ...deps } });
    // Only the stale line: never observed → refused, record still written.
    logText = `${staleClose}\n`;
    const staleTail = { start: logText.length, since: (o) => logText.slice(o), all: () => logText };
    await assert.rejects(d({ ...opts, "abort-s": "1" }, { tail: staleTail }), /did not finish within 1 s \(close NOT observed/); checks++;
    assert.match(JSON.parse(readFileSync(join(outDir, "M4.6-g6-omission-dial.json"), "utf8")).aborted, /close NOT observed/); checks++;
    // detach expects "revoked" from X — a "grant-revoked" close must not satisfy it.
    logText = "";
    const dTail = { start: 0, since: (o) => logText.slice(o), all: () => logText };
    setTimeout(() => { logText += `${closeLine("grant-revoked")}\n`; }, 30);
    await assert.rejects(d({ ...opts, leg: "detach", "dialer-seat": "x", "abort-s": "1" }, { tail: dTail }), /close NOT observed/); checks++;
    await assert.rejects(dial({ ...opts, "dialer-seat": "x" }), /dials from mac-dev/); checks++;
    // A missing --log refuses BEFORE the ssh is spawned (nothing spent).
    const before = spawned;
    await assert.rejects(dial({ ...opts, log: join(root, "no-such.log") }, { deps: { spawn: fakeChild, trap } }), /does not exist — the dial would spend the leg/); checks++;
    assert.equal(spawned, before, "no ssh was spawned"); checks++;
    // A missing ssh binary is an `error` event: recorded, not a crash.
    const noBinary = () => ({ stderr: { on: () => {} }, on: (ev, cb) => { if (ev === "error") setTimeout(() => cb(new Error("spawn nossh ENOENT")), 10); }, kill: () => {} });
    await assert.rejects(d(opts, { tail: staleTail, spawn: noBinary }), /ssh did not start: spawn nossh ENOENT/); checks++;
    // A slice that cannot be cut loses the slice, never the record.
    logText = `${staleClose}\n`;
    const vanishing = { start: logText.length, since: (o) => logText.slice(o), all: () => { throw new Error("ENOENT: log rotated"); } };
    setTimeout(() => { logText += `${closeLine("grant-revoked")}\n`; }, 30);
    await assert.rejects(d(opts, { tail: vanishing }), /log slice could not be written \(ENOENT: log rotated\)/); checks++;
    const kept = JSON.parse(readFileSync(join(outDir, "M4.6-g6-omission-dial.json"), "utf8"));
    assert.deepEqual([kept.aborted, kept.ssh_exit, kept.slice_error], [null, 255, "ENOENT: log rotated"]); checks++;
    rmSync(root, { recursive: true, force: true });
  }

  // twin: omission wants 255 with the publickey denial (+ an optional
  // control 0); detach wants 1 with `agent refused operation` — an EMPTY
  // list (also exit 1) is refused; a runner throw is recorded, not lost.
  {
    const root = mkdtempSync(join(tmpdir(), "g6-twin-"));
    const om = { leg: "omission", "dialer-seat": "mac-dev", "out-dir": root, door: "d", key: "demo.pub", "target-uuid": T_UUID, "control-key": "control.pub" };
    const denied = "core@x.mesh: Permission denied (publickey).";
    const r = twin(om, { deps: { run: (a) => (a.includes("control.pub") ? { status: 0, stderr: "" } : { status: 255, stderr: denied }) } });
    assert.equal(r.exit, 255); checks++;
    assert.equal(r.control.exit, 0); checks++;
    assert.throws(() => twin(om, { deps: { run: () => ({ status: 255, stderr: denied }) } }), /control sign after the omission/); checks++;
    assert.throws(() => twin(om, { deps: { run: () => ({ status: 255, stderr: "ssh: connect to host x.mesh port 22: Connection refused" }) } }), /not a publickey denial/); checks++;
    // The server's method list is the server's: frigg answers with four.
    const fleetDenied = "core@x.mesh: Permission denied (publickey,gssapi-keyex,gssapi-with-mic,password).";
    assert.equal(twin(om, { deps: { run: (a) => (a.includes("control.pub") ? { status: 0, stderr: "" } : { status: 255, stderr: fleetDenied }) } }).exit, 255); checks++;
    assert.throws(() => twin(om, { deps: { run: () => ({ status: 255, stderr: "core@x.mesh: Permission denied (gssapi-with-mic,password)." }) } }), /not a publickey denial/); checks++;
    assert.throws(() => twin(om, { deps: { run: () => ({ status: 255, stderr: `Connection closed by 127.0.0.1 port 22\n${denied}` }) } }), /transport failure/); checks++;
    assert.throws(() => twin(om, { deps: { run: () => { throw new Error("ssh: spawnSync ssh ETIMEDOUT"); } } }), /exited null \(ssh: spawnSync ssh ETIMEDOUT\)/); checks++;
    assert.equal(JSON.parse(readFileSync(join(root, "M4.6-g6-omission-twin.json"), "utf8")).error, "ssh: spawnSync ssh ETIMEDOUT", "the throw is the recorded outcome"); checks++;
    const de = { leg: "detach", "dialer-seat": "x", "out-dir": root, "auth-sock": "s" };
    assert.equal(twin(de, { deps: { run: () => ({ status: 1, stderr: "error fetching identities: agent refused operation" }) } }).exit, 1); checks++;
    assert.throws(() => twin(de, { deps: { run: () => ({ status: 1, stdout: "The agent has no identities.", stderr: "" }) } }), /EMPTY list/); checks++;
    rmSync(root, { recursive: true, force: true });
  }

  console.log(`${NAME} self-test: ${checks} checks, OK`);
}

if (isMain(import.meta.url)) {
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
      const options = parseOptions(process.argv.slice(3), {});
      if (sub === "hold") await hold(options);
      else if (sub === "dial") await dial(options);
      else if (sub === "twin") twin(options);
      else { process.stderr.write("usage: g6-fleet.mjs hold|dial|twin ... | --self-test\n"); return 2; }
      return 0;
    });
  }
}
