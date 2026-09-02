#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/2.3 P2-13 — the G3/G6 keystroke-RTT probe.
//
// Drives a stdin→stdout echo path (a stock `ssh <host> cat` through the
// Proxenos ProxyCommand, or any command that echoes lines) at a fixed
// keystroke cadence, measures every echo's round trip on BOTH clocks, and
// prints ONE summary line of JSON. It is the instrument for two gates:
//
//   G6 (relay-path RTT + bytes per keystroke, the relay cost model's input):
//     run it over a live pair; the pair's audit rows supply the byte tallies.
//   G3 (a network flip under a live session): `--flip-cmd` EXECUTES the flip
//     at `--flip-at` seconds and STAMPS the moment (the byzantion/1 M1.4
//     `stamp()` shape plus the run-relative monotonic clock) — no human keypress sits
//     inside a ≤ 5 s gate. `--restore-cmd`/`--restore-at` undo it.
//
// Zero dependencies; runs under `node` (≥ 18) or `bun` — the fleet's Linux
// seats have node but not bun.
//
//   rtt-probe.mjs --cmd 'ssh -F <cfg> <host> cat' [--interval 100]
//                 (--samples N | --duration S) [--out samples.jsonl]
//                 [--phases phases.jsonl --flip-cmd '<cmd>' --flip-at S
//                  [--restore-cmd '<cmd>' --restore-at S]]
//                 [--relay managed|none] [--grace-ms 2000]
//                 [--restore-grace-ms 30000] [--max-rows 100000]
//   rtt-probe.mjs [opts] -- <argv...>       # spawn argv directly, no shell
//   rtt-probe.mjs --self-test               # local `cat`, an injected stall
//
// Every keystroke is one line `<i>\n`; the echo of line i closes sample i.
// `{pid}` in a flip/restore command is replaced by the child's pid. The `end`
// mark is stamped once the child's stdout can deliver no more echoes, so every
// recorded row precedes it; an echo arriving later is a lost sample. A restore
// settles on its own `--restore-grace-ms` (a Wi-Fi radio takes seconds to come
// back), never on the flip's `--grace-ms`.
//
// Summary (stdout, one line):
//   {probe:"rtt", cmd, interval_ms, keystrokes, echoed, echoes_lost,
//    rtt_ms:{p50,p95,max,n}, max_inter_echo_gap_ms, max_sample_rtt_ms,
//    first_echo_after_flip_ms, survived, interrupted_signal,
//    rows_recorded, rows_truncated,
//    marks:[…], actions:[…], relay, host, platform,
//    runtime, started_iso, ended_iso, exit}
// `relay` is operator-declared ("managed" | "none") and is never a URL.
// `survived` = the run was not interrupted, every keystroke echoed, the child
// was alive at the end, and (when configured) the flip completed successfully
// with an echo after it.
// Exit status: 0 when survived, 1 otherwise.
//
// Nothing here asserts a latency: the probe measures and records; the
// gates' targets are proposed from the recorded numbers (house rule).

import { spawn } from "node:child_process";
import { appendFileSync, existsSync, readFileSync, unlinkSync, writeFileSync } from "node:fs";
import { hostname, platform } from "node:os";
import { performance } from "node:perf_hooks";
import { fileURLToPath } from "node:url";

function usage(msg) {
  if (msg) process.stderr.write(`rtt-probe: ${msg}\n`);
  process.stderr.write(
    "usage: rtt-probe.mjs (--cmd '<shell cmd>' | -- <argv...>) [--interval MS] " +
      "(--samples N | --duration S) [--out FILE] [--phases FILE --flip-cmd CMD " +
      "--flip-at S [--restore-cmd CMD --restore-at S]] [--relay managed|none] " +
      "[--grace-ms MS] [--restore-grace-ms MS] [--max-rows N] | --self-test\n",
  );
  process.exit(2);
}

function parseArgs(argv) {
  const o = {
    cmd: null,
    argv: null,
    interval: 100,
    samples: null,
    duration: null,
    out: null,
    phases: null,
    flipCmd: null,
    flipAt: null,
    restoreCmd: null,
    restoreAt: null,
    relay: "none",
    graceMs: 2000,
    restoreGraceMs: 30000,
    maxRows: 100000,
    selfTest: false,
  };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    const next = () => {
      if (i + 1 >= argv.length) throw new Error(`${a} needs a value`);
      return argv[++i];
    };
    switch (a) {
      case "--cmd":
        o.cmd = next();
        break;
      case "--interval":
        o.interval = Number(next());
        break;
      case "--samples":
        o.samples = Number(next());
        break;
      case "--duration":
        o.duration = Number(next());
        break;
      case "--out":
        o.out = next();
        break;
      case "--phases":
        o.phases = next();
        break;
      case "--flip-cmd":
        o.flipCmd = next();
        break;
      case "--flip-at":
        o.flipAt = Number(next());
        break;
      case "--restore-cmd":
        o.restoreCmd = next();
        break;
      case "--restore-at":
        o.restoreAt = Number(next());
        break;
      case "--relay":
        o.relay = next();
        break;
      case "--grace-ms":
        o.graceMs = Number(next());
        break;
      case "--restore-grace-ms":
        o.restoreGraceMs = Number(next());
        break;
      case "--max-rows":
        o.maxRows = Number(next());
        break;
      case "--self-test":
        o.selfTest = true;
        break;
      case "--":
        o.argv = argv.slice(i + 1);
        i = argv.length;
        break;
      case "-h":
      case "--help":
        usage();
        break;
      default:
        throw new Error(`unknown argument ${a}`);
    }
  }
  const error = validateOptions(o);
  if (error != null) throw new Error(error);
  return o;
}

function validateOptions(o) {
  if (!o.selfTest) {
    if (o.cmd == null && o.argv == null) return "one of --cmd or -- <argv> is required";
    if (o.cmd != null && o.argv != null) return "--cmd and -- <argv> are exclusive";
    if (o.cmd != null && o.cmd.length === 0) return "--cmd must not be empty";
    if (o.argv != null && o.argv.length === 0) return "-- needs at least one argv value";
    if ((o.samples == null) === (o.duration == null)) return "exactly one of --samples or --duration is required";
  }
  if (!Number.isFinite(o.interval) || o.interval <= 0) return "--interval must be a finite positive number of ms";
  if (o.samples != null && (!Number.isInteger(o.samples) || o.samples <= 0)) {
    return "--samples must be a positive integer";
  }
  if (o.duration != null && (!Number.isFinite(o.duration) || o.duration <= 0)) {
    return "--duration must be a finite positive number of seconds";
  }
  if (!Number.isInteger(o.graceMs) || o.graceMs <= 0) return "--grace-ms must be a positive integer";
  if (!Number.isInteger(o.restoreGraceMs) || o.restoreGraceMs <= 0) {
    return "--restore-grace-ms must be a positive integer";
  }
  if (!Number.isInteger(o.maxRows) || o.maxRows <= 0) return "--max-rows must be a positive integer";
  if (o.relay !== "managed" && o.relay !== "none") return "--relay is managed|none";
  if ((o.flipCmd == null) !== (o.flipAt == null)) return "--flip-cmd and --flip-at go together";
  if ((o.restoreCmd == null) !== (o.restoreAt == null)) return "--restore-cmd and --restore-at go together";
  if (o.restoreCmd != null && o.flipCmd == null) return "--restore-cmd requires a paired --flip-cmd";
  if (o.flipAt != null && (!Number.isFinite(o.flipAt) || o.flipAt < 0)) {
    return "--flip-at must be a finite nonnegative number of seconds";
  }
  if (o.restoreAt != null && (!Number.isFinite(o.restoreAt) || o.restoreAt <= o.flipAt)) {
    return "--restore-at must be finite and later than --flip-at";
  }
  const sampleWindow = o.duration ?? (o.samples == null ? null : (o.samples * o.interval) / 1000);
  if (o.flipAt != null && sampleWindow != null && o.flipAt >= sampleWindow) {
    return "--flip-at must fall inside the sampling window";
  }
  if (o.flipCmd != null && o.phases == null) return "--flip-cmd needs --phases (the marks must land somewhere)";
  if (o.out != null && o.out === o.phases) return "--out and --phases must name different files";
  return null;
}

/** Nearest-rank percentiles (p95 at N = 30 is the second-largest sample). */
function stats(values) {
  if (values.length === 0) return { p50: null, p95: null, max: null, n: 0 };
  const s = [...values].sort((a, b) => a - b);
  const rank = (p) => s[Math.max(1, Math.ceil(p * s.length)) - 1];
  return { p50: rank(0.5), p95: rank(0.95), max: s[s.length - 1], n: s.length };
}

const r3 = (x) => (x == null ? null : Math.round(x * 1000) / 1000);

/**
 * Await `promise` for at most `ms`, resolving to `TIMED_OUT` instead. The
 * timer is cleared either way: a bare `Promise.race([p, sleep(ms)])` leaves
 * its timer pending, and with a 30 s restore allowance that kept the process
 * alive for 30 s after every run.
 */
const TIMED_OUT = Symbol("timed out");
async function withinMs(promise, ms) {
  let timer;
  const timeout = new Promise((resolve) => {
    timer = setTimeout(() => resolve(TIMED_OUT), ms);
  });
  try {
    return await Promise.race([promise, timeout]);
  } finally {
    clearTimeout(timer);
  }
}

/** The M1.4 stamp: one JSONL line per mark, both clocks and one origin. */
function makeStamper(phasesPath, marks, originMono) {
  return (mark, note, atMono = performance.now()) => {
    const unix = Date.now() / 1000;
    const rec = { mark, unix, iso: new Date(unix * 1000).toISOString(), mono_ms: r3(atMono - originMono) };
    if (note != null) rec.note = note;
    marks.push(rec);
    if (phasesPath) appendFileSync(phasesPath, JSON.stringify(rec) + "\n");
    return rec;
  };
}

/**
 * Run the probe. Resolves to the summary object; never rejects on the
 * child's behaviour (a dead child is `survived: false`, recorded).
 */
async function probe(o) {
  const interruption = { signal: null };
  const signals = ["SIGINT", "SIGTERM", "SIGHUP"];
  const handlers = signals.map((signal) => {
    const handler = () => {
      interruption.signal ??= signal;
    };
    process.on(signal, handler);
    return [signal, handler];
  });
  try {
    return await runProbe(o, interruption);
  } finally {
    for (const [signal, handler] of handlers) process.removeListener(signal, handler);
  }
}

async function runProbe(o, interruption) {
  const marks = [];
  if (o.phases) writeFileSync(o.phases, "");
  const t0 = performance.now();
  const stamp = makeStamper(o.phases, marks, t0);
  const startedIso = new Date().toISOString();
  const cmdText = o.argv ? o.argv.join(" ") : o.cmd;
  const child = o.argv
    ? spawn(o.argv[0], o.argv.slice(1), { stdio: ["pipe", "pipe", "inherit"] })
    : spawn("/bin/sh", ["-c", o.cmd], { stdio: ["pipe", "pipe", "inherit"] });
  stamp("start", cmdText);

  const sentAt = new Map(); // i → mono ms
  const rows = []; // {i, unix_ms, mono_ms, rtt_ms}
  const rtts = [];
  let keystrokes = 0;
  let echoed = 0;
  let lastEchoMono = null;
  let maxGap = 0;
  let flipMono = null;
  let firstEchoAfterFlip = null;
  let childExit = null;
  let stdinClosed = false;
  let childExitedBeforeStdinClosed = false;
  const actionRuns = [];

  const closeStdin = () => {
    if (!stdinClosed) {
      // Node can publish the process status before it dispatches our `exit`
      // listener. Snapshot both status fields before declaring EOF so that
      // an already-dead child cannot win that event-loop race and look like
      // it exited in response to our close.
      childExitedBeforeStdinClosed ||=
        child.exitCode != null || child.signalCode != null;
      stdinClosed = true;
      child.stdin.end();
    }
  };
  const exited = new Promise((resolve) => {
    child.on("exit", (code, signal) => {
      childExitedBeforeStdinClosed ||= !stdinClosed;
      childExit = { code, signal };
      resolve();
    });
    child.on("error", (e) => {
      childExitedBeforeStdinClosed ||= !stdinClosed;
      childExit = { code: null, signal: null, error: String(e) };
      resolve();
    });
  });
  // `close` follows `exit` once every stdio pipe has drained: after it no
  // echo can be delivered, which is what lets the `end` mark bound the rows.
  const closed = new Promise((resolve) => child.on("close", resolve));
  let observationEnded = false;
  child.stdin.on("error", () => {
    /* EPIPE after the child died: the exit handler records it */
  });

  let buf = "";
  child.stdout.on("data", (chunk) => {
    buf += chunk.toString("utf8");
    let nl;
    while ((nl = buf.indexOf("\n")) >= 0) {
      const line = buf.slice(0, nl);
      buf = buf.slice(nl + 1);
      const i = Number(line);
      if (!Number.isInteger(i) || !sentAt.has(i)) continue; // not ours (a banner, a prompt)
      if (observationEnded) continue; // after the end mark: a lost sample, not an observation
      const now = performance.now();
      const rtt = now - sentAt.get(i);
      sentAt.delete(i);
      echoed++;
      rtts.push(rtt);
      if (lastEchoMono != null) maxGap = Math.max(maxGap, now - lastEchoMono);
      lastEchoMono = now;
      if (flipMono != null && firstEchoAfterFlip == null && now >= flipMono) {
        firstEchoAfterFlip = now - flipMono;
      }
      if (rows.length < o.maxRows) {
        rows.push({ i, unix_ms: Date.now(), mono_ms: r3(now - t0), rtt_ms: r3(rtt) });
      }
    }
  });

  const runShell = (cmd, mark) => {
    const text = cmd.replaceAll("{pid}", String(child.pid));
    const startedMono = performance.now();
    stamp(`${mark}-start`, text, startedMono);
    // Fire-and-forget: the sampler keeps sending through the flip.
    const p = spawn("/bin/sh", ["-c", text], { stdio: ["ignore", "inherit", "inherit"] });
    const result = { mark, code: null, signal: null, started_mono_ms: r3(startedMono - t0) };
    const run = { process: p, result, settled: false, done: null };
    run.done = new Promise((resolve) => {
      const finish = (code, signal, error) => {
        if (run.settled) return;
        run.settled = true;
        result.code = code;
        result.signal = signal;
        if (error != null) result.error = String(error);
        const finishedMono = performance.now();
        if (code === 0 && error == null) {
          result.effect_mono_ms = r3(finishedMono - t0);
          if (mark === "flip") flipMono = finishedMono;
          stamp(mark, text, finishedMono);
        }
        stamp(`${mark}-done`, error == null ? `exit ${code}` : String(error), finishedMono);
        resolve();
      };
      p.on("exit", (code, signal) => finish(code, signal, null));
      p.on("error", (error) => finish(null, null, error));
    });
    actionRuns.push(run);
    return run;
  };
  const timers = [];
  if (o.flipCmd != null) timers.push(setTimeout(() => runShell(o.flipCmd, "flip"), o.flipAt * 1000));
  if (o.restoreCmd != null) timers.push(setTimeout(() => runShell(o.restoreCmd, "restore"), o.restoreAt * 1000));

  const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
  const settleActions = async () => {
    const pending = actionRuns.filter((run) => !run.settled);
    if (pending.length === 0) return;
    // A restore gets its own, longer allowance: killed at the flip's grace it
    // would leave the host in the measurement state under a printed summary.
    const allowance = (run) => (run.result.mark === "restore" ? o.restoreGraceMs : o.graceMs);
    await Promise.all(pending.map((run) => withinMs(run.done, allowance(run))));
    for (const run of pending) {
      if (!run.settled) run.process.kill("SIGTERM");
    }
    await withinMs(Promise.all(pending.map((run) => run.done)), 500);
  };
  const deadlineMono = o.duration != null ? t0 + o.duration * 1000 : Infinity;
  let i = 0;
  while (childExit == null && interruption.signal == null) {
    if (o.samples != null && i >= o.samples) break;
    if (performance.now() >= deadlineMono) break;
    sentAt.set(i, performance.now());
    keystrokes++;
    child.stdin.write(`${i}\n`);
    i++;
    await sleep(o.interval);
  }
  // Grace: let the in-flight echoes land, then close the path.
  const graceEnd = performance.now() + o.graceMs;
  while (
    interruption.signal == null &&
    childExit == null &&
    sentAt.size > 0 &&
    performance.now() < graceEnd
  ) {
    await sleep(10);
  }
  closeStdin();
  await withinMs(exited, o.graceMs);
  if (childExit == null) {
    child.kill("SIGTERM");
    await withinMs(exited, 500);
  }
  // The end mark lands only once the child's stdout can deliver no more
  // echoes (its pipes closed, or 500 ms after a grandchild kept them open):
  // every recorded row precedes `end` by construction, and an echo arriving
  // later is counted lost rather than observed outside the window.
  await withinMs(closed, 500);
  observationEnded = true;
  stamp("end", `keystrokes ${keystrokes} echoed ${echoed}`);
  for (const t of timers) clearTimeout(t);
  await settleActions();
  // Once a flip command has started, always run its paired restoration before
  // returning. A short or interrupted sample window must not strand the host
  // in the measurement state merely because restore-at had not fired yet.
  if (
    o.restoreCmd != null &&
    actionRuns.some((run) => run.result.mark === "flip") &&
    !actionRuns.some((run) => run.result.mark === "restore")
  ) {
    runShell(o.restoreCmd, "restore");
    await settleActions();
  }

  // Lost samples get a row with a null rtt, so the file is complete.
  for (const [lost] of sentAt) {
    if (rows.length < o.maxRows) rows.push({ i: lost, unix_ms: null, mono_ms: null, rtt_ms: null });
  }
  rows.sort((a, b) => a.i - b.i);
  if (o.out) writeFileSync(o.out, rows.map((r) => JSON.stringify(r)).join("\n") + (rows.length ? "\n" : ""));

  const aliveAtEnd =
    !childExitedBeforeStdinClosed &&
    (childExit == null || childExit.code === 0 || childExit.signal === "SIGTERM");
  const flipResult = actionRuns.find((run) => run.result.mark === "flip")?.result;
  const restoreResult = actionRuns.find((run) => run.result.mark === "restore")?.result;
  const flipSucceeded = o.flipCmd == null || flipResult?.code === 0;
  const restoreSucceeded = o.restoreCmd == null || flipResult == null || restoreResult?.code === 0;
  const survived =
    interruption.signal == null &&
    aliveAtEnd &&
    echoed > 0 &&
    echoed === keystrokes &&
    flipSucceeded &&
    restoreSucceeded &&
    (flipMono == null || firstEchoAfterFlip != null);
  const s = stats(rtts);
  return {
    probe: "rtt",
    cmd: cmdText,
    interval_ms: o.interval,
    keystrokes,
    echoed,
    echoes_lost: keystrokes - echoed,
    rtt_ms: { p50: r3(s.p50), p95: r3(s.p95), max: r3(s.max), n: s.n },
    max_inter_echo_gap_ms: r3(maxGap),
    max_sample_rtt_ms: r3(s.max),
    first_echo_after_flip_ms: r3(firstEchoAfterFlip),
    survived,
    interrupted_signal: interruption.signal,
    rows_recorded: rows.length,
    rows_truncated: keystrokes - rows.length,
    marks,
    actions: actionRuns.map((run) => run.result),
    relay: o.relay,
    host: hostname().split(".")[0],
    platform: platform(),
    runtime: typeof Bun !== "undefined" ? `bun ${Bun.version}` : `node ${process.versions.node}`,
    started_iso: startedIso,
    ended_iso: new Date().toISOString(),
    exit: childExit,
  };
}

/**
 * A child probe (this script, spawned) with a blocking flip, sent a REAL
 * signal once the flip has started. The in-process `process.emit` check
 * exercises the teardown plumbing; only a delivered signal proves the
 * runtime's default termination is suppressed for as long as the paired
 * restoration needs. The child's stdout is captured — the runner's transcript
 * keeps ONE summary line, this script's own.
 */
async function signalledChildProbe({ flippedPath, restoredPath, phases, signal }) {
  const child = spawn(
    process.execPath,
    [
      fileURLToPath(import.meta.url),
      "--interval", "10", "--samples", "1000", "--phases", phases,
      "--flip-cmd", `printf flipped > '${flippedPath}'; exec sleep 30`, "--flip-at", "0.02",
      "--restore-cmd", `printf restored > '${restoredPath}'`, "--restore-at", "30",
      "--grace-ms", "200", "--", "cat",
    ],
    { stdio: ["ignore", "pipe", "inherit"] },
  );
  let stdout = "";
  child.stdout.on("data", (chunk) => {
    stdout += chunk.toString("utf8");
  });
  const exited = new Promise((resolve) => child.on("exit", (code, sig) => resolve({ code, signal: sig })));
  const wait = (ms) => new Promise((r) => setTimeout(r, ms));
  const deadline = performance.now() + 5000;
  while (!existsSync(flippedPath) && performance.now() < deadline) await wait(10);
  child.kill(signal);
  const raced = await withinMs(exited, 10000);
  const exit = raced === TIMED_OUT ? null : raced;
  if (exit == null) child.kill("SIGKILL");
  const lines = stdout.split("\n").filter((line) => line.startsWith("{"));
  let summary = null;
  try {
    summary = lines.length ? JSON.parse(lines[lines.length - 1]) : null;
  } catch {
    summary = null;
  }
  return { exit, summary };
}

/**
 * The self-test: a local `cat`, 60 keystrokes at 20 ms, and a 300 ms stall
 * injected from OUTSIDE the sampler (`kill -STOP {pid}; sleep 0.3;
 * kill -CONT {pid}` at 0.4 s). It asserts the two properties the flip rig
 * relies on — the gap detector sees the stall (`max_inter_echo_gap_ms ≥
 * 300`) and the session survives it (`survived`, an echo after the flip).
 */
async function selfTest() {
  const phases = `${process.env.TMPDIR || "/tmp"}/rtt-probe-selftest-${process.pid}.jsonl`;
  writeFileSync(phases, "");
  const summary = await probe({
    ...parseArgs(["--self-test"]),
    argv: ["cat"],
    interval: 20,
    samples: 60,
    phases,
    flipCmd: "kill -STOP {pid}; sleep 0.3; kill -CONT {pid}",
    flipAt: 0.4,
    graceMs: 2000,
  });
  // The stall run's phase file, read NOW — every later probe truncates it.
  // The richest sequence the probe can write (start, flip-start, flip,
  // flip-done, end) is what the on-disk record must carry, in order, on
  // the run-relative monotonic clock, with the flip's effect stamped no
  // earlier than the 300 ms stall it injected.
  const stallPhaseRows = readFileSync(phases, "utf8")
    .trim()
    .split("\n")
    .map((line) => JSON.parse(line));
  const failedFlip = await probe({
    ...parseArgs(["--self-test"]),
    argv: ["cat"],
    interval: 10,
    samples: 8,
    phases,
    flipCmd: "false",
    flipAt: 0.02,
    graceMs: 200,
  });
  const droppedEchoes = await probe({
    ...parseArgs(["--self-test"]),
    cmd: "n=0; while IFS= read -r line; do n=$((n + 1)); if [ $((n % 2)) -eq 0 ]; then printf '%s\\n' \"$line\"; fi; done",
    interval: 10,
    samples: 8,
    graceMs: 200,
  });
  // A command that cleanly exits after echoing one line did not survive an
  // eight-sample session. Its clean status used to be mistaken for the
  // expected EOF-driven exit because both were observed after stdin closed.
  const earlyChildExit = await probe({
    ...parseArgs(["--self-test"]),
    cmd: "IFS= read -r line; printf '%s\\n' \"$line\"",
    // 200 ms, not 50: the fixture needs the child to exit inside one
    // interval, and a loaded box misses 50 ms (fail-closed, never open).
    interval: 200,
    samples: 8,
    graceMs: 200,
  });
  const flippedPath = `${process.env.TMPDIR || "/tmp"}/rtt-probe-flipped-${process.pid}`;
  const restoredPath = `${process.env.TMPDIR || "/tmp"}/rtt-probe-restored-${process.pid}`;
  const interruptedFlippedPath = `${process.env.TMPDIR || "/tmp"}/rtt-probe-interrupted-flipped-${process.pid}`;
  const interruptedRestoredPath = `${process.env.TMPDIR || "/tmp"}/rtt-probe-interrupted-restored-${process.pid}`;
  for (const path of [flippedPath, restoredPath, interruptedFlippedPath, interruptedRestoredPath]) {
    if (existsSync(path)) unlinkSync(path);
  }
  const earlyFinish = await probe({
    ...parseArgs(["--self-test"]),
    argv: ["cat"],
    interval: 10,
    samples: 8,
    phases,
    flipCmd: `printf flipped > '${flippedPath}'`,
    flipAt: 0.02,
    restoreCmd: `printf restored > '${restoredPath}'`,
    restoreAt: 30,
    graceMs: 200,
  });
  const failedRestore = await probe({
    ...parseArgs(["--self-test"]),
    argv: ["cat"],
    interval: 10,
    samples: 8,
    phases,
    flipCmd: "true",
    flipAt: 0.02,
    restoreCmd: "false",
    restoreAt: 30,
    graceMs: 200,
  });
  const interruptTimer = setTimeout(() => process.emit("SIGINT"), 60);
  const interrupted = await probe({
    ...parseArgs(["--self-test"]),
    argv: ["cat"],
    interval: 10,
    samples: 100,
    phases,
    flipCmd: `printf flipped > '${interruptedFlippedPath}'; exec sleep 30`,
    flipAt: 0.02,
    restoreCmd: `printf restored > '${interruptedRestoredPath}'`,
    restoreAt: 30,
    graceMs: 200,
  });
  clearTimeout(interruptTimer);
  const tmp = process.env.TMPDIR || "/tmp";
  const childFlippedPath = `${tmp}/rtt-probe-child-flipped-${process.pid}`;
  const childRestoredPath = `${tmp}/rtt-probe-child-restored-${process.pid}`;
  const childPhases = `${tmp}/rtt-probe-child-phases-${process.pid}.jsonl`;
  const slowRestoredPath = `${tmp}/rtt-probe-slow-restored-${process.pid}`;
  const delayedRows = `${tmp}/rtt-probe-delayed-${process.pid}.jsonl`;
  for (const path of [childFlippedPath, childRestoredPath, childPhases, slowRestoredPath, delayedRows]) {
    if (existsSync(path)) unlinkSync(path);
  }
  const signalled = await signalledChildProbe({
    flippedPath: childFlippedPath,
    restoredPath: childRestoredPath,
    phases: childPhases,
    signal: "SIGTERM",
  });
  // A restore slower than the flip's grace: it must still run to completion.
  const slowRestore = await probe({
    ...parseArgs(["--self-test"]),
    argv: ["cat"],
    interval: 10,
    samples: 8,
    phases,
    flipCmd: "true",
    flipAt: 0.02,
    restoreCmd: `sleep 0.5; printf restored > '${slowRestoredPath}'`,
    restoreAt: 30,
    graceMs: 200,
    restoreGraceMs: 2000,
  });
  // The LAST echo held back past the grace window: still observed (the child
  // gets EOF and flushes it before exiting), and the end mark must follow it.
  const delayed = await probe({
    ...parseArgs(["--self-test"]),
    cmd: "n=0; while IFS= read -r line; do n=$((n + 1)); if [ \"$n\" -eq 4 ]; then sleep 0.45; fi; printf '%s\\n' \"$line\"; done",
    interval: 10,
    samples: 4,
    out: delayedRows,
    graceMs: 300,
  });
  const phaseReset = `${process.env.TMPDIR || "/tmp"}/rtt-probe-phase-reset-${process.pid}.jsonl`;
  const cappedRows = `${process.env.TMPDIR || "/tmp"}/rtt-probe-capped-${process.pid}.jsonl`;
  writeFileSync(phaseReset, "stale-phase-row\n");
  const capped = await probe({
    ...parseArgs(["--self-test"]),
    argv: ["cat"],
    interval: 10,
    samples: 5,
    phases: phaseReset,
    out: cappedRows,
    maxRows: 2,
    graceMs: 200,
  });
  process.stdout.write(JSON.stringify(summary) + "\n");
  const failures = [];
  if (!(summary.max_inter_echo_gap_ms >= 300)) {
    failures.push(`max_inter_echo_gap_ms ${summary.max_inter_echo_gap_ms} < 300: the injected stall was not seen`);
  }
  if (!summary.survived) failures.push("survived is false: no echo after the flip, or the child died");
  if (summary.echoes_lost !== 0) failures.push(`echoes_lost ${summary.echoes_lost}: a stalled cat drops nothing`);
  if (!summary.marks.some((m) => m.mark === "flip")) failures.push("no flip mark was stamped");
  const flipStart = summary.marks.find((m) => m.mark === "flip-start");
  const flipEffect = summary.marks.find((m) => m.mark === "flip");
  if (flipStart == null || flipEffect == null || flipEffect.mono_ms - flipStart.mono_ms < 250) {
    failures.push("the flip effect mark did not follow the injected action's 300 ms stall");
  }
  if (failedFlip.survived) failures.push("a failed flip action was reported as survived");
  if (failedFlip.actions.find((a) => a.mark === "flip")?.code !== 1) {
    failures.push("the failed flip action's exit status was not recorded");
  }
  if (droppedEchoes.echoes_lost === 0 || droppedEchoes.survived) {
    failures.push("a path that dropped echoes was reported as survived");
  }
  if (
    earlyChildExit.exit?.code !== 0 ||
    earlyChildExit.keystrokes >= 8 ||
    earlyChildExit.echoed !== earlyChildExit.keystrokes ||
    earlyChildExit.survived
  ) {
    failures.push("a child that exited cleanly before stdin closed was reported as surviving the requested session");
  }
  if (!existsSync(flippedPath) || !existsSync(restoredPath)) {
    failures.push("a probe that ended before restore-at did not run the paired restoration");
  }
  if (earlyFinish.actions.find((a) => a.mark === "restore")?.code !== 0 || !earlyFinish.survived) {
    failures.push("the early paired restoration was not recorded as successful");
  }
  if (failedRestore.actions.find((a) => a.mark === "restore")?.code !== 1 || failedRestore.survived) {
    failures.push("a failed paired restoration was reported as survived");
  }
  if (
    !existsSync(interruptedFlippedPath) ||
    !existsSync(interruptedRestoredPath) ||
    interrupted.actions.find((a) => a.mark === "restore")?.code !== 0
  ) {
    failures.push("SIGINT after a blocking flip did not run the paired restoration");
  }
  if (interrupted.interrupted_signal !== "SIGINT" || interrupted.survived) {
    failures.push("an interrupted probe was not recorded as a failed SIGINT run");
  }
  if (!existsSync(childFlippedPath)) failures.push("the child probe's blocking flip never started");
  if (signalled.exit?.code !== 1 || signalled.summary == null) {
    failures.push(`a child probe sent a real SIGTERM did not exit 1 with a summary (${JSON.stringify(signalled.exit)})`);
  }
  if (signalled.summary?.interrupted_signal !== "SIGTERM" || signalled.summary?.survived) {
    failures.push("the child probe did not record the delivered SIGTERM as a failed run");
  }
  if (!existsSync(childRestoredPath) || signalled.summary?.actions?.find((a) => a.mark === "restore")?.code !== 0) {
    failures.push("a delivered SIGTERM after a blocking flip did not run the paired restoration to completion");
  }
  if (!existsSync(slowRestoredPath) || slowRestore.actions.find((a) => a.mark === "restore")?.code !== 0 || !slowRestore.survived) {
    failures.push("a restore slower than the flip's grace was cut short by it");
  }
  const delayedEnd = delayed.marks.find((m) => m.mark === "end");
  const delayedLast = readFileSync(delayedRows, "utf8")
    .trim()
    .split("\n")
    .map((line) => JSON.parse(line))
    .reduce((acc, row) => Math.max(acc, row.mono_ms ?? -Infinity), -Infinity);
  if (delayed.echoes_lost !== 0 || !delayed.survived || delayed.rows_recorded !== 4) {
    failures.push("an echo held past the grace window was not observed before the child exited");
  }
  if (delayedEnd == null || !(delayedLast <= delayedEnd.mono_ms)) {
    failures.push(`the end mark (${delayedEnd?.mono_ms}) preceded a recorded echo (${delayedLast}): the phase file cannot bound the rows`);
  }
  const invalidArgs = [
    ["--cmd", "cat", "--samples", "NaN"],
    ["--cmd", "cat", "--samples", "0"],
    ["--cmd", "cat", "--duration", "Infinity"],
    ["--cmd", "cat", "--samples", "1", "--duration", "1"],
    ["--cmd", "cat", "--samples", "1", "--max-rows", "0"],
    ["--samples", "1", "--"],
  ];
  for (const args of invalidArgs) {
    try {
      parseArgs(args);
      failures.push(`invalid arguments were accepted: ${args.join(" ")}`);
    } catch {
      // Expected: CLI validation must reject the case before spawning.
    }
  }
  if (readFileSync(phaseReset, "utf8").includes("stale-phase-row")) {
    failures.push("the phases output appended to a prior run");
  }
  const cappedLineCount = readFileSync(cappedRows, "utf8").trim().split("\n").length;
  if (capped.rows_recorded !== 2 || capped.rows_truncated !== 3 || cappedLineCount !== 2) {
    failures.push("max-rows truncation was not reported exactly");
  }
  for (const path of [
    flippedPath,
    restoredPath,
    interruptedFlippedPath,
    interruptedRestoredPath,
    childFlippedPath,
    childRestoredPath,
    childPhases,
    slowRestoredPath,
    delayedRows,
    phaseReset,
    cappedRows,
  ]) {
    if (existsSync(path)) unlinkSync(path);
  }
  const stallMarks = stallPhaseRows.map((row) => row.mark);
  const expectedMarks = ["start", "flip-start", "flip", "flip-done", "end"];
  if (JSON.stringify(stallMarks) !== JSON.stringify(expectedMarks)) {
    failures.push(`the stall run's phase file carries ${JSON.stringify(stallMarks)}, not ${JSON.stringify(expectedMarks)}`);
  }
  const stallMono = stallPhaseRows.map((row) => row.mono_ms);
  if (stallMono.some((ms) => !Number.isFinite(ms) || ms < 0)) {
    failures.push("a stall-run phase row omitted the probe-relative monotonic clock");
  }
  if (stallMono.some((ms, i) => i > 0 && ms < stallMono[i - 1])) {
    failures.push("the stall run's phase rows are not in monotonic order");
  }
  const onDiskFlipStart = stallPhaseRows.find((row) => row.mark === "flip-start");
  const onDiskFlip = stallPhaseRows.find((row) => row.mark === "flip");
  if (onDiskFlipStart == null || onDiskFlip == null || onDiskFlip.mono_ms - onDiskFlipStart.mono_ms < 250) {
    failures.push("the on-disk flip effect mark did not follow the injected 300 ms stall");
  }
  if (existsSync(phases)) unlinkSync(phases);
  if (failures.length) {
    process.stderr.write(`rtt-probe self-test FAILED:\n  ${failures.join("\n  ")}\n`);
    process.exit(1);
  }
  process.stderr.write("rtt-probe self-test OK\n");
}

let opts;
try {
  opts = parseArgs(process.argv.slice(2));
} catch (error) {
  usage(error.message);
}
if (opts.selfTest) {
  await selfTest();
} else {
  const summary = await probe(opts);
  process.stdout.write(JSON.stringify(summary) + "\n");
  process.exit(summary.survived ? 0 : 1);
}
