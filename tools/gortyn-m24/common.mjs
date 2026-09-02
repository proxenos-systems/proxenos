// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Shared helpers for the gortyn/2.4 real-fleet collectors
// (harvest-audit-rows, fleet-sidecar, g5-real-pair, g1-client-matrix,
// g6-real-pair, the M2.4 assembler + validator). Zero-dependency, node >= 18
// — the same floor as tools/gortyn-m23. Four users is what justifies a shared
// module; nothing here is exported before a second caller exists.

import { spawnSync } from "node:child_process";
import { performance } from "node:perf_hooks";
import { readFileSync, writeFileSync } from "node:fs";

/**
 * `--name value` options; `--self-test` and every name in `flags` are
 * boolean; every name in `repeatable` collects an array. A duplicate of a
 * non-repeatable option, a valueless option, or a bare word is refused —
 * an operator's typo must never silently become a default.
 */
export function parseOptions(argv, { repeatable = [], flags = [] } = {}) {
  const options = {};
  const repeat = new Set(repeatable);
  const bool = new Set(["self-test", ...flags]);
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (!arg.startsWith("--")) throw new Error(`unexpected argument: ${arg}`);
    const name = arg.slice(2);
    if (bool.has(name)) {
      options[name] = true;
      continue;
    }
    if (i + 1 >= argv.length) throw new Error(`${arg} needs a value`);
    const value = argv[++i];
    if (repeat.has(name)) {
      (options[name] ??= []).push(value);
      continue;
    }
    if (Object.hasOwn(options, name)) throw new Error(`duplicate option: ${arg}`);
    options[name] = value;
  }
  return options;
}

/** Every `required` present, nothing outside `required ∪ optional`. */
export function requireOptions(options, required, optional = []) {
  const allowed = new Set([...required, ...optional]);
  for (const name of required) {
    if (!Object.hasOwn(options, name)) throw new Error(`--${name} is required`);
  }
  for (const name of Object.keys(options)) {
    if (!allowed.has(name)) throw new Error(`unknown option: --${name}`);
  }
}

/**
 * Exactly one non-empty line — a probe that failed or wrapped is refused.
 * A captured stdout carries its final newline; only that one is stripped.
 */
export function oneLine(value, name) {
  const stripped = typeof value === "string" ? value.replace(/\r?\n$/, "") : value;
  if (typeof stripped !== "string" || stripped.trim() === "" || /[\r\n]/.test(stripped)) {
    throw new Error(`${name} must be exactly one non-empty line (got ${JSON.stringify(value)})`);
  }
  return stripped.trim();
}

export function positiveInteger(value, minimum, name) {
  if (typeof value !== "string" || !/^[0-9]+$/.test(value)) {
    throw new Error(`${name} must be a decimal integer`);
  }
  const parsed = Number(value);
  if (!Number.isSafeInteger(parsed) || parsed < minimum) {
    throw new Error(`${name} must be a safe integer >= ${minimum}`);
  }
  return parsed;
}

/** RFC 3339 with the `Z` suffix — the audit chain's own timestamp shape. */
export function assertIso(value, name) {
  const match = typeof value === "string"
    ? /^(\d{4})-(\d{2})-(\d{2})T(\d{2}):(\d{2}):(\d{2})(\.\d+)?Z$/.exec(value)
    : null;
  if (match == null) {
    throw new Error(`${name} must be an RFC 3339 UTC timestamp ending in Z (got ${JSON.stringify(value)})`);
  }
  const millis = Date.parse(value);
  if (Number.isNaN(millis)) throw new Error(`${name} is not a real timestamp: ${value}`);
  const parsed = new Date(millis);
  const parsedComponents = [
    parsed.getUTCFullYear(),
    parsed.getUTCMonth() + 1,
    parsed.getUTCDate(),
    parsed.getUTCHours(),
    parsed.getUTCMinutes(),
    parsed.getUTCSeconds(),
  ];
  // V8 normalizes some impossible calendar text (February 31 and hour 24)
  // instead of rejecting it. Compare only calendar components so valid RFC
  // 3339 fractional precision beyond JavaScript's milliseconds stays intact.
  if (parsedComponents.some((component, i) => component !== Number(match[i + 1]))) {
    throw new Error(`${name} is not a real timestamp: ${value}`);
  }
  return value;
}

export function nowIso() {
  return new Date().toISOString();
}

/** Nearest-rank percentiles (p95 at N = 30 is the second-largest sample). */
export function stats(values) {
  if (values.length === 0) return { p50: null, p95: null, max: null, n: 0 };
  const s = [...values].sort((a, b) => a - b);
  const rank = (p) => s[Math.max(1, Math.ceil(p * s.length)) - 1];
  return { p50: rank(0.5), p95: rank(0.95), max: s[s.length - 1], n: s.length };
}

export const r3 = (x) => (x == null ? null : Math.round(x * 1000) / 1000);

/**
 * A finished `argv[0] argv[1..]` run: `{status, stdout, stderr}`; a spawn
 * failure (binary missing, a timeout) throws. Callers decide what a nonzero
 * status means — for a probe it is a refusal, for `ssh … true` it is the
 * sample.
 *
 * A child that exits while its stdin is still being written surfaces as
 * EPIPE with the exit status and both output pipes intact: that is the
 * child's own outcome, not a spawn failure, and it is returned. An OpenSSH
 * refusal against a 1 MiB `input` is exactly this shape, and throwing it
 * away as `spawnSync ssh EPIPE` lost the refusal's stderr and the whole
 * client matrix with it (M2.4 finding 6).
 */
export function runArgv(argv, { timeoutMs = 120_000, env, cwd, input, encoding = "utf8" } = {}) {
  const r = spawnSync(argv[0], argv.slice(1), {
    encoding,
    timeout: timeoutMs,
    env: env ?? process.env,
    cwd,
    input,
    maxBuffer: 64 * 1024 * 1024,
  });
  const diedMidWrite = r.error?.code === "EPIPE" && (r.status != null || r.signal != null);
  if (r.error != null && !diedMidWrite) throw new Error(`${argv[0]}: ${r.error.message}`);
  const empty = encoding === "buffer" ? Buffer.alloc(0) : "";
  return { status: r.status, signal: r.signal, stdout: r.stdout ?? empty, stderr: r.stderr ?? empty };
}

/** A `/bin/sh -c` run — the rtt-probe idiom for operator-supplied commands. */
export function runShell(cmd, options = {}) {
  return runArgv(["/bin/sh", "-c", cmd], options);
}

/**
 * One word that a REMOTE login shell must re-parse as itself: a path, an
 * alias, a uuid, a kind. Anything a shell or JSON could re-interpret is
 * refused rather than quoted around — the scanner's `--port` rule.
 */
export function shellWord(value, name) {
  if (typeof value !== "string" || !/^[A-Za-z0-9._~/@:=+-]+$/.test(value)) {
    throw new Error(`${name} must match [A-Za-z0-9._~/@:=+-]+ (it reaches a remote shell), got ${JSON.stringify(value)}`);
  }
  return value;
}

/**
 * Strip CSI escape sequences (`ESC [ … <letter>`). proxd's
 * `tracing_subscriber::fmt()` sinks are coloured whether or not the sink
 * is a tty: a field renders as `ESC[3m<key>ESC[0mESC[2m=ESC[0m<value>`,
 * so an unstripped line has no `key=` for the field regex to find. The S3
 * and S4 sessions stripped through `--log-cmd` wrappers; the parser now
 * strips itself (M2.4 finding 7 — the daemon-side fix is a follow-up).
 */
export function stripAnsi(s) {
  return s.replace(/\x1b\[[0-9;]*[A-Za-z]/g, "");
}

/**
 * The `key=value` fields of a tracing line. `%`-formatted fields print
 * bare (`path_kind=direct`), str fields print Debug-quoted
 * (`dial_kind="cold"`); both forms are accepted and the quotes stripped.
 * ANSI paint is stripped first (see `stripAnsi`).
 */
export function parseTracingFields(line) {
  line = stripAnsi(line);
  const fields = {};
  const re = /([A-Za-z_][A-Za-z0-9_]*)=("(?:[^"\\]|\\.)*"|\S+)/g;
  let m;
  while ((m = re.exec(line)) !== null) {
    let value = m[2];
    if (value.startsWith('"')) value = JSON.parse(value);
    fields[m[1]] = value;
  }
  return fields;
}

export function serialize(value) {
  return `${JSON.stringify(value, null, 2)}\n`;
}

export function writeJson(path, value) {
  writeFileSync(path, serialize(value));
}

export function readJson(path) {
  return JSON.parse(readFileSync(path, "utf8"));
}

export function readJsonl(path) {
  return readFileSync(path, "utf8")
    .split("\n")
    .filter((line) => line.trim() !== "")
    .map((line, i) => {
      try {
        return JSON.parse(line);
      } catch (error) {
        throw new Error(`${path}:${i + 1}: not JSON: ${error.message}`);
      }
    });
}

export function writeJsonl(path, rows) {
  writeFileSync(path, rows.map((row) => JSON.stringify(row)).join("\n") + (rows.length ? "\n" : ""));
}

/** `main` wrapper: the tool's name on stderr, exit 2 on any refusal. */
export function runMain(name, main) {
  try {
    const code = main();
    if (typeof code === "number") process.exitCode = code;
  } catch (error) {
    process.stderr.write(`${name}: ${error.message}\n`);
    process.exitCode = 2;
  }
}

export async function runMainAsync(name, main) {
  try {
    const code = await main();
    if (typeof code === "number") process.exitCode = code;
  } catch (error) {
    process.stderr.write(`${name}: ${error.message}\n`);
    process.exitCode = 2;
  }
}

export const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));

/**
 * Wait until this seat's tag-98 read says the mesh is up, a snapshot is
 * installed, and `peer` is `up` on `expectPath`; returns the settle time in
 * ms.
 *
 * `presence` on tag 98 is `up | degraded | gone` (proto/ipc.proto, an
 * append-only vocabulary) — never `connected`, which is a field of
 * `coordinator.connections[]`. Only `up` is ready: `degraded` means no Up
 * connection is left, so a cold/warm cohort collected under it would measure
 * a path in trouble; the wait keeps going and the timeout names the word it
 * last saw, so a stuck fleet reads as itself and not as a slow settle.
 *
 * Presence alone is not ready. After a restart the mesh re-establishes
 * through the relay and upgrades to direct some 11–15 s later (the S3
 * fleet sessions), so a direct cohort that dialed on `up` alone measured a
 * relay path and refused the join at the row check. `expectPath` is the
 * cohort's `--expect-path` and is REQUIRED — a caller that forgets it goes
 * red on its own happy path rather than silently settling on presence.
 * Tag 98's `path_kind` is `direct | relay | mixed | unknown` or null when
 * never sampled; only an exact match is ready.
 *
 * Both real-pair collectors restart the dialer's proxd and must agree on what
 * "ready" means — g5 required an installed epoch and g6 did not, so the same
 * fleet could settle under one and not the other and the committed evidence
 * would carry two definitions of a ready fleet.
 */
export async function settleOnTag98({ testClient, stateDir, peer, timeoutS, expectPath }) {
  if (!["direct", "relay"].includes(expectPath)) {
    throw new Error(`settleOnTag98: expectPath must be direct|relay (got ${JSON.stringify(expectPath)})`);
  }
  const t0 = performance.now();
  let seen = "absent";
  let seenPath = "absent";
  for (;;) {
    let status = null;
    const r = runArgv([testClient, "--state-dir", stateDir, "fleet", "status"], { timeoutMs: 15_000 });
    if (r.status === 0) {
      try {
        status = JSON.parse(r.stdout);
      } catch {
        status = null;
      }
    }
    const match = (status?.peers ?? []).find((p) => p.device_uuid === peer);
    seen = match == null ? "absent" : String(match.presence);
    seenPath = match == null ? "absent" : String(match.path_kind ?? "unsampled");
    const ready =
      status != null &&
      status.enabled === true &&
      Number.isInteger(status.installed_epoch) &&
      status.installed_epoch > 0 &&
      seen === "up" &&
      match.path_kind === expectPath;
    if (ready) return r3(performance.now() - t0);
    if (performance.now() - t0 > timeoutS * 1000) {
      throw new Error(
        `the dialer did not settle within ${timeoutS} s of the restart (peer ${peer} last seen "${seen}" on tag 98 with path "${seenPath}"; ready means "up" on "${expectPath}")`,
      );
    }
    await sleep(500);
  }
}

/**
 * Await `promise` for at most `ms`, resolving to `TIMED_OUT` instead. The
 * timer is cleared either way — a bare `Promise.race([p, sleep(ms)])`
 * leaves its timer pending and keeps the process alive for the whole
 * allowance after every run (the rtt-probe lesson).
 */
export const TIMED_OUT = Symbol("timed out");
export async function withinMs(promise, ms) {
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
