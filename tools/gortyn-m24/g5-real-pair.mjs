#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/2.4 P2-17 (G5) — cold and warm dials on the REAL pair.
//
// 2.3 measured the door and the dial at loopback, in-process, and left the
// real-pair number to 2.4: "cold dial ≤ 300 ms p95 direct stays bracketed
// until the 2.4 real-pair number; relay: measure". This collector drives
// the shipped client against a real seat through the local proxd and reads
// the numbers back from the two places they exist:
//
//   - `ssh.stream_closed` rows on the DIALING seat (the audit chain): the
//     `dial_kind` per row is the OBSERVABLE proof of cold vs warm — a
//     cohort whose first-after-restart row is not `cold`, or whose later
//     rows are not `warm`, FAILS the run rather than mis-recording it (the
//     2.3 instrument-validity rule);
//   - the dialing seat's tracing line `ssh_stream_closed_dialed … dial_us=N`
//     (`--log FILE` or `--log-cmd CMD`): `dial_us` is the enqueue→handshake
//     span, deliberately NOT an audit field (2.3's reversibility decision).
//     Zero matching lines is a refusal — the log path or level is wrong.
//
// Why a restart per boot: iroh keeps every cached QUIC connection alive
// (heartbeats) and the supervisor never idle-closes the cached ssh
// connection, so "wait N seconds" NEVER yields `cold`; only the dialer's
// proxd restarting drops the cache. `--restart-cmd` is the operator's
// verb for THIS seat (`launchctl kickstart -k …` / `systemctl --user
// restart …`); the settle time (tag 98: enabled, the peer `up` on the
// cohort's path) is recorded per boot, separately from the dial. The gap series (a dial
// after N idle seconds) is RECORDED, not asserted — it documents the
// always-warm cache.
//
// Per boot: restart → settle → dial #1 (cold) → `--warm` dials (warm) →
// `--client-warm` × `ssh <alias> true` (the client-observed number, warm).
// Each `dial` sample is `proxenos-ssh --state-dir D dial <uuid>.mesh`
// timed from spawn to its FIRST stdout byte — sshd's banner, what ssh
// itself waits on — then torn down (the row records `clean: false`).
// Run this with NO other session open to the peer (a ControlMaster or an
// open shell adds a row and the order join refuses the run).
//
//   g5-real-pair.mjs --client PATH --state-dir DIR --test-client PATH
//                    --peer-uuid UUID --alias SSH_ALIAS --restart-cmd CMD
//                    --expect-path direct|relay --out-dir DIR --tag NAME
//                    (--log FILE | --log-cmd CMD) [--boots N=5] [--warm N=30]
//                    [--client-warm N=5] [--gaps '5,15,30,60,120'|'']
//                    [--ssh-config FILE] [--settle-timeout-s 90]
//                    [--dial-timeout-s 30]
//   g5-real-pair.mjs --self-test
//
// Writes `<out-dir>/<tag>-g5.json` (the summary + every sample joined to
// its row and log line), `<tag>-g5-rows.jsonl` (the harvested rows) and
// `<tag>-g5-log-lines.txt` (the matched tracing lines).

import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { EventEmitter } from "node:events";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { performance } from "node:perf_hooks";
import { PassThrough } from "node:stream";
import { fileURLToPath } from "node:url";

import {
  TIMED_OUT,
  nowIso,
  parseOptions,
  parseTracingFields,
  positiveInteger,
  r3,
  readJson,
  requireOptions,
  runArgv,
  runMainAsync,
  runShell,
  settleOnTag98,
  shellWord,
  sleep,
  stats,
  stripAnsi,
  withinMs,

} from "./common.mjs";
import { fetchRows, latestSequence, selectRows } from "./harvest-audit-rows.mjs";

const NAME = "g5-real-pair";
const KIND = "ssh.stream_closed";
const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;

function parseGaps(value) {
  if (value == null || value.trim() === "") return [];
  return value.split(",").map((s) => positiveInteger(s.trim(), 1, "--gaps entry"));
}

export function parseConfig(options) {
  requireOptions(
    options,
    ["client", "state-dir", "test-client", "peer-uuid", "alias", "restart-cmd", "expect-path", "out-dir", "tag"],
    ["log", "log-cmd", "boots", "warm", "client-warm", "gaps", "ssh-config", "settle-timeout-s", "dial-timeout-s"],
  );
  if ((options.log == null) === (options["log-cmd"] == null)) {
    throw new Error("exactly one of --log FILE or --log-cmd CMD is required (the dialing seat's tracing lines)");
  }
  if (!UUID_RE.test(options["peer-uuid"])) throw new Error("--peer-uuid must be a canonical lowercase uuid");
  if (!["direct", "relay"].includes(options["expect-path"])) throw new Error("--expect-path is direct|relay");
  if (!/^[A-Za-z0-9._-]+$/.test(options.tag)) throw new Error("--tag must match [A-Za-z0-9._-]+");
  return {
    client: options.client,
    stateDir: shellWord(options["state-dir"], "--state-dir"),
    testClient: shellWord(options["test-client"], "--test-client"),
    peer: options["peer-uuid"],
    alias: shellWord(options.alias, "--alias"),
    restartCmd: options["restart-cmd"],
    expectPath: options["expect-path"],
    outDir: options["out-dir"],
    tag: options.tag,
    log: options.log ?? null,
    logCmd: options["log-cmd"] ?? null,
    boots: positiveInteger(options.boots ?? "5", 1, "--boots"),
    warm: positiveInteger(options.warm ?? "30", 0, "--warm"),
    clientWarm: positiveInteger(options["client-warm"] ?? "5", 0, "--client-warm"),
    gaps: parseGaps(options.gaps ?? "5,15,30,60,120"),
    sshConfig: options["ssh-config"] ?? null,
    settleTimeoutS: positiveInteger(options["settle-timeout-s"] ?? "90", 1, "--settle-timeout-s"),
    dialTimeoutS: positiveInteger(options["dial-timeout-s"] ?? "30", 1, "--dial-timeout-s"),
  };
}

/** One `proxenos-ssh dial`, timed spawn → first stdout byte, then torn down. */
async function dialOnce(cfg, spawnChild = spawn) {
  const t0 = performance.now();
  const child = spawnChild(cfg.client, ["--state-dir", cfg.stateDir, "dial", `${cfg.peer}.mesh`], {
    stdio: ["pipe", "pipe", "pipe"],
  });
  let firstByteMs = null;
  let head = "";
  let stderr = "";
  child.stderr.on("data", (d) => {
    stderr += d;
  });
  const firstByte = new Promise((resolve) => {
    child.stdout.once("data", (d) => {
      firstByteMs = performance.now() - t0;
      head = d.toString("latin1").slice(0, 16);
      resolve("byte");
    });
  });
  const exited = new Promise((resolve, reject) => {
    child.on("error", reject);
    child.on("exit", (code, signal) => resolve({ code, signal }));
  });
  const outcome = await withinMs(Promise.race([firstByte, exited.then(() => "exit")]), cfg.dialTimeoutS * 1000);
  // Our side is done: close stdin, give the proxy a moment, then SIGTERM —
  // a ProxyCommand never exits on its own (the client README's rule).
  try {
    child.stdin.end();
  } catch {
    // already closed
  }
  // Race the grace against the child's own exit rather than always paying it:
  // an unconditional sleep here cost ~48 s of dead wall clock per run at the
  // defaults, all of it outside the measured span. The macrotask yield after
  // it is load-bearing: node can deliver a stdout `data` event AFTER `exit`,
  // and every await on an already-settled promise resolves in a microtask,
  // so without it a banner that arrives with the exit would go unrecorded on
  // exactly the near-simultaneous dials this leg characterizes.
  await withinMs(exited, 300);
  await new Promise((resolve) => setImmediate(resolve));
  if (child.exitCode == null && child.signalCode == null) child.kill("SIGTERM");
  const exit = await withinMs(exited, 5000);
  if (exit === TIMED_OUT) {
    child.kill("SIGKILL");
    await withinMs(exited, 2000);
  }
  // Drain remaining stdout so a slow banner cannot arrive after the sample.
  child.stdout.resume();
  return {
    spawn_to_first_byte_ms: r3(firstByteMs),
    banner: head.startsWith("SSH-"),
    timed_out: outcome === TIMED_OUT,
    exit_code: exit === TIMED_OUT ? null : exit.code,
    exit_signal: exit === TIMED_OUT ? "SIGKILL" : exit.signal,
    stderr: stderr.trim().split("\n")[0] ?? "",
  };
}

/** One `ssh <alias> true`, timed spawn → exit (what an operator sees). */
function sshTrue(cfg) {
  const argv = ["ssh", ...(cfg.sshConfig ? ["-F", cfg.sshConfig] : []), "-o", "BatchMode=yes", cfg.alias, "true"];
  const t0 = performance.now();
  const r = runArgv(argv, { timeoutMs: cfg.dialTimeoutS * 1000 });
  return {
    spawn_to_exit_ms: r3(performance.now() - t0),
    exit_code: r.status,
    stderr: r.stderr.trim().split("\n")[0] ?? "",
  };
}

/** After a restart: tag 98 enabled with an epoch AND the peer `up` on the cohort's path. */
const settle = (cfg) =>
  settleOnTag98({
    testClient: cfg.testClient,
    stateDir: cfg.stateDir,
    peer: cfg.peer,
    timeoutS: cfg.settleTimeoutS,
    expectPath: cfg.expectPath,
  });

const lastSequence = (cfg) =>
  latestSequence({ testClient: cfg.testClient, stateDir: cfg.stateDir, kind: KIND, limit: 10000 });

function harvestDialed(cfg, sinceSeq) {
  const entries = fetchRows({ testClient: cfg.testClient, stateDir: cfg.stateDir, kind: KIND, limit: 10000, sinceSeq });
  const rows = selectRows(entries, { kind: KIND, minRows: 0, testClient: cfg.testClient });
  return rows.filter((r) => r.payload.direction === "dialed" && r.payload.peer_device_uuid === cfg.peer);
}

function logText(cfg) {
  if (cfg.log != null) return readFileSync(cfg.log, "utf8");
  const r = runShell(cfg.logCmd, { timeoutMs: 60_000 });
  if (r.status !== 0) throw new Error(`--log-cmd failed (status ${r.status}): ${r.stderr.trim()}`);
  return r.stdout;
}

/**
 * The tracing lines for this peer, oldest first, parsed. Stripped of ANSI
 * BEFORE the filter and kept stripped: `log_line` lands in the committed
 * `<tag>-g5-log-lines.txt`, which must never carry escape bytes.
 */
export function dialedLogLines(text, peer) {
  return text
    .split("\n")
    .map(stripAnsi)
    .filter((line) => line.includes("ssh_stream_closed_dialed"))
    .map((line) => ({ line, fields: parseTracingFields(line) }))
    .filter(({ fields }) => fields.peer_device_uuid === peer);
}

/**
 * Return only lines appended after the pre-run snapshot. A rotation,
 * truncation, or rewritten prefix makes order attribution ambiguous, so the
 * collection refuses instead of substituting an indistinguishable old tail.
 */
export function appendedDialedLogLines(before, after) {
  if (after.length < before.length) {
    throw new Error(`the dialing-seat log shrank during collection (${before.length} matching line(s) before, ${after.length} after)`);
  }
  for (let i = 0; i < before.length; i++) {
    if (after[i].line !== before[i].line) {
      throw new Error(`the dialing-seat log prefix changed during collection at matching line ${i + 1}`);
    }
  }
  return after.slice(before.length);
}

/**
 * The join: samples in dial order ↔ rows in sequence order ↔ the lines
 * appended after the pre-run snapshot. Every disagreement is a refusal — a cohort that is not
 * cold-then-warm, a row whose bytes do not match its sample's shape, a
 * path that is not the expected one, a log line whose bytes differ.
 */
export function joinEvidence(samples, rows, lines, expectPath) {
  if (rows.length !== samples.length) {
    throw new Error(
      `${rows.length} dialed row(s) to the peer since the run started but ${samples.length} sample(s) were taken — ` +
        "another session to that seat ran during the collection (a ControlMaster, an open shell?)",
    );
  }
  if (lines.length !== rows.length) {
    throw new Error(`${lines.length} new ssh_stream_closed_dialed line(s) for the peer but ${rows.length} row(s) were harvested`);
  }
  const joined = [];
  for (let i = 0; i < samples.length; i++) {
    const s = samples[i];
    const p = rows[i].payload;
    const f = lines[i].fields;
    const where = `sample #${i + 1} (boot ${s.boot}, ${s.kind}) vs row seq ${rows[i].sequence}`;
    if (s.kind === "ssh") {
      if (!(p.bytes_up > 0)) throw new Error(`${where}: an ssh session sent nothing (bytes_up ${p.bytes_up}) — the order join is off`);
    } else if (p.bytes_up !== 0) {
      throw new Error(`${where}: a dial-only sample sent ${p.bytes_up} bytes — the order join is off`);
    }
    if (s.expected_dial_kind != null && p.dial_kind !== s.expected_dial_kind) {
      throw new Error(
        `${where}: cohort rule violated — dial_kind is ${JSON.stringify(p.dial_kind)}, expected ${JSON.stringify(s.expected_dial_kind)} ` +
          "(did the restart actually drop the cached connection?)",
      );
    }
    if (p.path_kind !== expectPath) {
      throw new Error(`${where}: path_kind is ${JSON.stringify(p.path_kind)}, expected ${JSON.stringify(expectPath)}`);
    }
    if (Number(f.bytes_up) !== p.bytes_up || Number(f.bytes_down) !== p.bytes_down || f.dial_kind !== p.dial_kind) {
      throw new Error(`${where}: the log line disagrees with the row (bytes ${f.bytes_up}/${f.bytes_down} ${f.dial_kind} vs ${p.bytes_up}/${p.bytes_down} ${p.dial_kind})`);
    }
    const dialUs = Number(f.dial_us);
    if (!Number.isFinite(dialUs)) throw new Error(`${where}: the log line carries no numeric dial_us`);
    joined.push({
      ...s,
      row_seq: rows[i].sequence,
      row_timestamp: rows[i].timestamp,
      dial_kind: p.dial_kind,
      path_kind: p.path_kind,
      bytes_up: p.bytes_up,
      bytes_down: p.bytes_down,
      duration_ms: p.duration_ms,
      clean: p.clean,
      dial_us: dialUs,
      log_line: lines[i].line,
    });
  }
  return joined;
}

export function summarize(cfg, joined, settleMs, started, ended) {
  const cold = joined.filter((s) => s.kind === "dial" && s.expected_dial_kind === "cold");
  const warm = joined.filter((s) => s.kind === "dial" && s.expected_dial_kind === "warm");
  const client = joined.filter((s) => s.kind === "ssh");
  const gaps = joined.filter((s) => s.kind === "gap");
  const ms = (xs, key) => stats(xs.map((s) => s[key]).filter((v) => v != null));
  return {
    leg: "g5-real-pair",
    tag: cfg.tag,
    peer_device_uuid: cfg.peer,
    alias: cfg.alias,
    expect_path: cfg.expectPath,
    started,
    ended,
    boots: cfg.boots,
    warm_per_boot: cfg.warm,
    client_warm_per_boot: cfg.clientWarm,
    settle_ms: settleMs,
    cold: { spawn_to_first_byte_ms: ms(cold, "spawn_to_first_byte_ms"), dial_us: ms(cold, "dial_us") },
    warm: { spawn_to_first_byte_ms: ms(warm, "spawn_to_first_byte_ms"), dial_us: ms(warm, "dial_us") },
    client_warm: { spawn_to_exit_ms: ms(client, "spawn_to_exit_ms"), dial_us: ms(client, "dial_us") },
    gaps: gaps.map((g) => ({ gap_s: g.gap_s, dial_kind: g.dial_kind, dial_us: g.dial_us, spawn_to_first_byte_ms: g.spawn_to_first_byte_ms })),
    samples: joined,
    notes: [
      "cold = the first dial after the dialer's proxd restarted (the only way the cached ssh connection drops); warm = the rest of the boot",
      "spawn_to_first_byte_ms is proxenos-ssh dial spawn -> sshd's banner byte; spawn_to_exit_ms is `ssh <alias> true` spawn -> exit",
      "dial_us rides the dialing seat's tracing line, never the audit row (2.3's reversibility decision); joined by order + bytes",
      "the gap series is recorded, not asserted: iroh keep-alives keep the cache warm",
      "every dial-only sample is torn down by SIGTERM after the banner, so its row records clean: false",
    ],
  };
}

export async function collect(cfg) {
  mkdirSync(cfg.outDir, { recursive: true });
  const started = nowIso();
  const seq0 = lastSequence(cfg);
  const logBefore = dialedLogLines(logText(cfg), cfg.peer);
  const samples = [];
  const settleMs = [];
  for (let boot = 1; boot <= cfg.boots; boot++) {
    const restart = runShell(cfg.restartCmd, { timeoutMs: 60_000 });
    if (restart.status !== 0) throw new Error(`--restart-cmd failed on boot ${boot} (status ${restart.status}): ${restart.stderr.trim()}`);
    settleMs.push(await settle(cfg));
    for (let i = 0; i <= cfg.warm; i++) {
      const d = await dialOnce(cfg);
      if (d.timed_out || !d.banner) {
        throw new Error(`boot ${boot} dial #${i + 1}: no sshd banner before the deadline (${d.timed_out ? "timed out" : `exit ${d.exit_code ?? d.exit_signal}`}: ${d.stderr})`);
      }
      samples.push({ boot, i: i + 1, kind: "dial", expected_dial_kind: i === 0 ? "cold" : "warm", ...d });
    }
    for (let i = 0; i < cfg.clientWarm; i++) {
      const s = sshTrue(cfg);
      if (s.exit_code !== 0) throw new Error(`boot ${boot} ssh #${i + 1}: \`ssh ${cfg.alias} true\` exited ${s.exit_code}: ${s.stderr}`);
      samples.push({ boot, i: i + 1, kind: "ssh", expected_dial_kind: "warm", ...s });
    }
    if (boot === cfg.boots) {
      for (const gap of cfg.gaps) {
        await sleep(gap * 1000);
        const d = await dialOnce(cfg);
        if (d.timed_out || !d.banner) {
          throw new Error(`gap ${gap} s dial: no sshd banner before the deadline (${d.timed_out ? "timed out" : d.stderr})`);
        }
        samples.push({ boot, i: null, kind: "gap", gap_s: gap, expected_dial_kind: null, ...d });
      }
    }
  }
  const ended = nowIso();
  // The rows land at close; the last teardown is a SIGTERM'd proxy, so
  // give the daemon a moment before reading the chain.
  await sleep(1000);
  const rows = harvestDialed(cfg, seq0);
  const logAfter = dialedLogLines(logText(cfg), cfg.peer);
  const lines = appendedDialedLogLines(logBefore, logAfter);
  if (lines.length === 0) {
    throw new Error(`no ssh_stream_closed_dialed lines for the peer in ${cfg.log ?? "the --log-cmd output"}: is the daemon logging at info and is this the dialing seat's log?`);
  }
  const joined = joinEvidence(samples, rows, lines, cfg.expectPath);
  const summary = summarize(cfg, joined, settleMs, started, ended);
  const base = join(cfg.outDir, `${cfg.tag}-g5`);
  writeFileSync(`${base}.json`, `${JSON.stringify(summary, null, 2)}\n`);
  writeFileSync(`${base}-rows.jsonl`, rows.map((r) => JSON.stringify(r)).join("\n") + "\n");
  writeFileSync(`${base}-log-lines.txt`, joined.map((s) => s.log_line).join("\n") + "\n");
  return summary;
}

// ---- self-test: a bash simulator of the client, ssh, the test-client and the log ----
function writeSim(dir, peer) {
  const bin = join(dir, "bin");
  const state = join(dir, "state");
  mkdirSync(bin);
  mkdirSync(state);
  writeFileSync(join(state, "seq"), "100\n");
  writeFileSync(join(state, "client-calls"), "0\n");
  writeFileSync(join(state, "rows.jsonl"), "");
  writeFileSync(join(state, "log.txt"), "");
  const lib = `
STATE="${state}"
PEER="${peer}"
kv() { # key value — one log-field template, painted or plain
  if [ "\${SIM_LOG_ANSI:-}" = 1 ]; then printf '\\033[3m%s\\033[0m\\033[2m=\\033[0m%s' "$1" "$2"; else printf '%s=%s' "$1" "$2"; fi
}
kv_ts() { if [ "\${SIM_LOG_ANSI:-}" = 1 ]; then printf '\\033[2m%s\\033[0m' "$1"; else printf '%s' "$1"; fi; }
kv_lvl() { if [ "\${SIM_LOG_ANSI:-}" = 1 ]; then printf '\\033[32m INFO\\033[0m \\033[2mgrants\\033[0m\\033[2m:\\033[0m'; else printf ' INFO grants:'; fi; }
append_row() { # bytes_up bytes_down
  local seq kind path
  seq=$(( $(cat "$STATE/seq") + 1 )); printf '%s\\n' "$seq" >"$STATE/seq"
  if [ -e "$STATE/marker" ]; then kind=cold; rm -f "$STATE/marker"; else kind=warm; fi
  path="\${SIM_PATH_KIND:-direct}"
  printf '{"id":"r%s","sequence":%s,"timestamp":"%s","event_kind":"ssh.stream_closed","actor_user":null,"payload":{"peer_device_uuid":"%s","direction":"dialed","target_service":"ssh","bytes_up":%s,"bytes_down":%s,"duration_ms":5,"path_kind":"%s","clean":false,"dial_kind":"%s"}}\\n' \\
    "$seq" "$seq" "$(date -u +%FT%TZ)" "$PEER" "$1" "$2" "$path" "$kind" >>"$STATE/rows.jsonl"
  logdown="$2"; if [ "\${SIM_LOG_LIE:-}" = 1 ]; then logdown=$(( $2 + 1 )); fi
  if [ "\${SIM_REWRITE_LOG:-}" = 1 ] && [ ! -e "$STATE/log-rewritten" ]; then
    sed '1s/bytes_down=[0-9][0-9]*/bytes_down=999/' "$STATE/log.txt" >"$STATE/log.tmp"
    mv "$STATE/log.tmp" "$STATE/log.txt"
    : >"$STATE/log-rewritten"
  fi
  # SIM_LOG_ANSI=1 paints the line the way tracing_subscriber's fmt does:
  # italic key, dimmed equals sign, coloured level: a real proxd log's shape.
  printf '%s %s ssh_stream_closed_dialed %s %s %s %s %s %s %s %s\\n' \\
    "$(kv_ts "$(date -u +%FT%TZ)")" "$(kv_lvl)" "$(kv peer_device_uuid "$PEER")" "$(kv target_service ssh)" "$(kv bytes_up "$1")" "$(kv bytes_down "$logdown")" \\
    "$(kv duration_ms 5)" "$(kv path_kind "$path")" "$(kv dial_kind "\\"$kind\\"")" "$(kv dial_us "$(( 1000 + seq ))")" >>"$STATE/log.txt"
  # A served row for a DIFFERENT peer, interleaved, must be ignored by the harvest filter.
  seq=$(( seq + 1 )); printf '%s\\n' "$seq" >"$STATE/seq"
  printf '{"id":"s%s","sequence":%s,"timestamp":"%s","event_kind":"ssh.stream_closed","actor_user":null,"payload":{"peer_device_uuid":"ffffffff-ffff-4fff-8fff-ffffffffffff","direction":"served","target_service":"ssh","bytes_up":1,"bytes_down":1,"duration_ms":1,"path_kind":"direct","clean":true,"dial_kind":""}}\\n' \\
    "$seq" "$seq" "$(date -u +%FT%TZ)" >>"$STATE/rows.jsonl"
}
`;
  writeFileSync(join(bin, "lib.sh"), lib);
  const shim = (name, body) => {
    writeFileSync(join(bin, name), `#!/usr/bin/env bash\nset -eu\n. "${join(bin, "lib.sh")}"\n${body}`);
    chmodSync(join(bin, name), 0o755);
  };
  // The client normally prints its banner before blocking. A selected call
  // blocks first so EOF at the timeout releases a deterministic late banner.
  shim("fake-proxenos-ssh", `calls=0\n[ ! -e "$STATE/client-calls" ] || calls=$(cat "$STATE/client-calls")\ncalls=$((calls + 1)); printf '%s\\n' "$calls" >"$STATE/client-calls"\nlate=0; [ "\${SIM_LATE_BANNER_CALL:-0}" = "$calls" ] && late=1\n[ "$late" = 0 ] || cat >/dev/null\nprintf 'SSH-2.0-sim\\r\\n'\nappend_row 0 14\nif [ "\${SIM_EXTRA_ROW:-}" = 1 ]; then append_row 0 14; fi\n[ "$late" = 1 ] || cat >/dev/null\nexit 0\n`);
  // ssh <alias> true: a whole session's worth of bytes.
  shim("ssh", `append_row 1200 1500\nexit 0\n`);
  // The test-client: tag 98, and query-audit over the rows file.
  shim(
    "fake-test-client",
    `case "$*" in
  *"fleet status"*) printf '{"enabled":true,"device_uuid":"11111111-1111-4111-8111-111111111111","installed_epoch":20,"members":[],"peers":[{"device_uuid":"%s","presence":"%s","path_kind":"%s"}],"coordinator":null}\\n' "$PEER" "\${SIM_PRESENCE:-up}" "\${SIM_PEER_PATH:-direct}" ;;
  *query-audit*)
    since=""; while [ $# -gt 0 ]; do case "$1" in --since) since="$2"; shift 2 ;; *) shift ;; esac; done
    node -e '
const fs = require("node:fs");
const rows = fs.readFileSync(process.argv[1], "utf8").split("\\n").filter(Boolean).map((l) => JSON.parse(l));
const since = process.argv[2] === "" ? -1 : Number(process.argv[2]);
process.stdout.write(JSON.stringify(rows.filter((r) => r.sequence > since)));
' "$STATE/rows.jsonl" "$since" ;;
  *) echo "unexpected: $*" >&2; exit 9 ;;
esac
`,
  );
  return { bin, state };
}

async function runSelfTest() {
  const dir = mkdtempSync(join(tmpdir(), "g5-real-pair-self-test."));
  let checks = 0;
  try {
    const peer = "c41d6486-5f89-4b3e-9e51-357baef8e1da";
    const { bin, state } = writeSim(dir, peer);
    const env = { ...process.env, PATH: `${bin}:${process.env.PATH}` };
    const previousPath = process.env.PATH;
    process.env.PATH = env.PATH;
    const out = join(dir, "out");
    const base = {
      client: join(bin, "fake-proxenos-ssh"),
      "state-dir": "/tmp/sim-state",
      "test-client": join(bin, "fake-test-client"),
      "peer-uuid": peer,
      alias: "odin-dev",
      "restart-cmd": `touch ${state}/marker`,
      "expect-path": "direct",
      "out-dir": out,
      tag: "sim",
      log: join(state, "log.txt"),
      boots: "2",
      warm: "3",
      "client-warm": "2",
      gaps: "1",
      "settle-timeout-s": "5",
      "dial-timeout-s": "5",
    };
    try {
      const summary = await collect(parseConfig(base));
      assert.equal(summary.cold.spawn_to_first_byte_ms.n, 2);
      assert.equal(summary.cold.dial_us.n, 2);
      assert.equal(summary.warm.spawn_to_first_byte_ms.n, 6);
      assert.equal(summary.client_warm.spawn_to_exit_ms.n, 4);
      assert.equal(summary.gaps.length, 1);
      assert.equal(summary.gaps[0].gap_s, 1);
      assert.equal(summary.gaps[0].dial_kind, "warm");
      assert.equal(summary.samples.length, 2 * (1 + 3 + 2) + 1);
      assert.ok(summary.samples.every((s) => s.path_kind === "direct" && Number.isFinite(s.dial_us)));
      assert.equal(summary.settle_ms.length, 2);
      assert.ok(existsSync(join(out, "sim-g5.json")) && existsSync(join(out, "sim-g5-rows.jsonl")) && existsSync(join(out, "sim-g5-log-lines.txt")));
      const rows = readFileSync(join(out, "sim-g5-rows.jsonl"), "utf8").trim().split("\n").map((l) => JSON.parse(l));
      assert.equal(rows.length, 13, "only the peer's dialed rows are harvested");
      assert.equal(readJson(join(out, "sim-g5.json")).leg, "g5-real-pair");
      checks++;

      // Pin the post-exit macrotask drain directly. Some child-process
      // schedules deliver `exit` first and the already-read banner in the
      // next event-loop turn; a shell fixture cannot order those two Node
      // events deterministically.
      {
        const spawnExitBeforeBanner = () => {
          const child = new EventEmitter();
          child.stdin = new PassThrough();
          child.stdout = new PassThrough();
          child.stderr = new PassThrough();
          child.exitCode = null;
          child.signalCode = null;
          child.kill = () => {
            throw new Error("the exited fixture child must not be killed");
          };
          setImmediate(() => {
            child.exitCode = 0;
            child.emit("exit", 0, null);
            setImmediate(() => child.stdout.write("SSH-2.0-late-event\r\n"));
          });
          return child;
        };
        const lateEvent = await dialOnce(
          {
            client: "unused-fixture-client",
            stateDir: "/tmp/unused-fixture-state",
            peer,
            dialTimeoutS: 1,
          },
          spawnExitBeforeBanner,
        );
        assert.equal(lateEvent.banner, true, "the banner delivered after exit is retained");
        assert.ok(Number.isFinite(lateEvent.spawn_to_first_byte_ms), "the late first-byte time is retained");
        checks++;
      }

      // The deadline, not the later teardown grace, decides whether a boot
      // dial produced a banner. EOF releases this one during the grace.
      writeFileSync(join(state, "client-calls"), "0\n");
      process.env.SIM_LATE_BANNER_CALL = "1";
      await assert.rejects(
        collect(parseConfig({
          ...base,
          tag: "sim-late-boot",
          boots: "1",
          warm: "0",
          "client-warm": "0",
          gaps: "",
          "dial-timeout-s": "1",
        })),
        /boot 1 dial #1:.*timed out/,
      );
      delete process.env.SIM_LATE_BANNER_CALL;
      checks++;

      // Pin the separate post-idle-gap acceptance branch with the same seam:
      // call one is the valid cold boot and call two is late after the gap.
      writeFileSync(join(state, "client-calls"), "0\n");
      process.env.SIM_LATE_BANNER_CALL = "2";
      await assert.rejects(
        collect(parseConfig({
          ...base,
          tag: "sim-late-gap",
          boots: "1",
          warm: "0",
          "client-warm": "0",
          gaps: "1",
          "dial-timeout-s": "1",
        })),
        /gap 1 s dial:.*timed out/,
      );
      delete process.env.SIM_LATE_BANNER_CALL;
      checks++;

      // The cohort rule: a restart that does not drop the cache leaves the
      // first dial `warm`, and the run is REFUSED rather than mis-recorded.
      await assert.rejects(collect(parseConfig({ ...base, "restart-cmd": "true", tag: "sim2" })), /cohort rule violated .*expected "cold"/);
      checks++;

      // The path expectation: rows that say direct under --expect-path relay
      // refuse. Tag 98 (advisory, last-sampled) says relay so the settle
      // passes; the door's own row says direct — the disagreement the row
      // check exists for.
      process.env.SIM_PATH_KIND = "direct";
      process.env.SIM_PEER_PATH = "relay";
      await assert.rejects(collect(parseConfig({ ...base, "expect-path": "relay", tag: "sim3" })), /path_kind is "direct", expected "relay"/);
      delete process.env.SIM_PATH_KIND;
      delete process.env.SIM_PEER_PATH;
      checks++;

      // proxd paints its log sinks (finding 7): a coloured log parses to the
      // same fields, a coloured run joins, and the stored lines are clean.
      {
        const plain = `2026-09-01T00:00:00Z  INFO grants: ssh_stream_closed_dialed peer_device_uuid=${peer} target_service=ssh bytes_up=1200 bytes_down=1500 duration_ms=5 path_kind=direct dial_kind="cold" dial_us=17129 clean=false`;
        const paint = (k, v) => `\x1b[3m${k}\x1b[0m\x1b[2m=\x1b[0m${v}`;
        const coloured = `\x1b[2m2026-09-01T00:00:00Z\x1b[0m \x1b[32m INFO\x1b[0m \x1b[2mgrants\x1b[0m\x1b[2m:\x1b[0m ssh_stream_closed_dialed ${paint("peer_device_uuid", peer)} ${paint("target_service", "ssh")} ${paint("bytes_up", 1200)} ${paint("bytes_down", 1500)} ${paint("duration_ms", 5)} ${paint("path_kind", "direct")} ${paint("dial_kind", '"cold"')} ${paint("dial_us", 17129)} ${paint("clean", "false")}`;
        assert.deepEqual(parseTracingFields(coloured), parseTracingFields(plain));
        assert.equal(parseTracingFields(coloured).peer_device_uuid, peer);
        assert.equal(parseTracingFields(coloured).dial_kind, "cold");
        process.env.SIM_LOG_ANSI = "1";
        const ansi = await collect(parseConfig({ ...base, tag: "sim-ansi" }));
        delete process.env.SIM_LOG_ANSI;
        assert.equal(ansi.samples.length, 13);
        assert.ok(ansi.samples.every((s) => Number.isFinite(s.dial_us)), "every joined sample carries dial_us");
        assert.ok(readFileSync(join(state, "log.txt"), "utf8").includes("\x1b[3m"), "the fixture log actually carried ANSI");
        assert.ok(!readFileSync(join(out, "sim-ansi-g5-log-lines.txt"), "utf8").includes("\x1b"), "the stored log lines are clean");
        checks++;
      }

      // Rewriting an old matching line during the run must refuse. The old
      // tail join ignored the changed prefix and consumed only the new tail,
      // allowing an indistinguishable stale line to remain attributable.
      process.env.SIM_REWRITE_LOG = "1";
      await assert.rejects(collect(parseConfig({ ...base, tag: "sim-prefix-changed" })), /log prefix changed during collection/);
      delete process.env.SIM_REWRITE_LOG;
      rmSync(join(state, "log-rewritten"), { force: true });
      checks++;

      // A log with no lines for the peer is a refusal (wrong path or level).
      writeFileSync(join(state, "empty.txt"), "nothing here\n");
      await assert.rejects(collect(parseConfig({ ...base, log: join(state, "empty.txt"), tag: "sim4" })), /no ssh_stream_closed_dialed lines/);
      checks++;

      // An unrelated session during the run breaks the order join, loudly.
      process.env.SIM_EXTRA_ROW = "1";
      await assert.rejects(collect(parseConfig({ ...base, tag: "sim5" })), /dialed row\(s\) .* sample\(s\) were taken/);
      delete process.env.SIM_EXTRA_ROW;
      checks++;

      // A log line that disagrees with its row (the join is by order AND bytes) refuses.
      process.env.SIM_LOG_LIE = "1";
      await assert.rejects(collect(parseConfig({ ...base, tag: "sim6" })), /log line disagrees with the row/);
      delete process.env.SIM_LOG_LIE;
      checks++;

      // tag 98 renders `up | degraded | gone`. A peer stuck on any other word
      // — the pre-2.4 `connected` these shims used to fake, or a real
      // `degraded` — must never settle, and the timeout names what it saw.
      for (const word of ["connected", "degraded"]) {
        process.env.SIM_PRESENCE = word;
        await assert.rejects(
          collect(parseConfig({ ...base, tag: `sim-${word}`, "settle-timeout-s": "1" })),
          new RegExp(`did not settle within 1 s .*last seen "${word}" on tag 98`),
        );
        delete process.env.SIM_PRESENCE;
        rmSync(join(state, "marker"), { force: true }); // the refused run never consumed its restart
        checks++;
      }

      // Presence alone is not ready (the S3 race): the peer is `up` but tag 98
      // still reads `relay` for a direct cohort, and the settle must keep
      // waiting — the timeout names both the presence and the path it saw.
      process.env.SIM_PEER_PATH = "relay";
      await assert.rejects(
        collect(parseConfig({ ...base, tag: "sim-relay-path", "settle-timeout-s": "1" })),
        /did not settle within 1 s .*last seen "up" on tag 98 with path "relay"; ready means "up" on "direct"/,
      );
      delete process.env.SIM_PEER_PATH;
      rmSync(join(state, "marker"), { force: true }); // the refused run never consumed its restart
      checks++;

      // The settle takes only the two path words a cohort can expect — no
      // presence-only fallback for a caller that forgets the argument.
      for (const bad of ["mixed", undefined]) {
        await assert.rejects(
          settleOnTag98({ testClient: base["test-client"], stateDir: base["state-dir"], peer, timeoutS: 1, expectPath: bad }),
          /expectPath must be direct\|relay/,
        );
      }
      checks++;

      // Option validation.
      assert.throws(() => parseConfig({ ...base, "expect-path": "mixed" }), /direct\|relay/);
      assert.throws(() => parseConfig({ ...base, "peer-uuid": "odin" }), /canonical lowercase uuid/);
      assert.throws(() => parseConfig({ ...base, "log-cmd": "journalctl" }), /exactly one of --log/);
      assert.throws(() => parseConfig({ ...base, gaps: "5,x" }), /--gaps entry/);
      checks++;
    } finally {
      process.env.PATH = previousPath;
    }
    process.stdout.write(`${NAME} self-test: ${checks} checks, OK\n`);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

async function main() {
  const options = parseOptions(process.argv.slice(2));
  if (options["self-test"]) {
    requireOptions(options, ["self-test"]);
    await runSelfTest();
    return;
  }
  const summary = await collect(parseConfig(options));
  process.stdout.write(
    `${NAME}: ${summary.tag}: cold p50/p95 ${summary.cold.spawn_to_first_byte_ms.p50}/${summary.cold.spawn_to_first_byte_ms.p95} ms (n=${summary.cold.spawn_to_first_byte_ms.n}), ` +
      `warm p50/p95 ${summary.warm.spawn_to_first_byte_ms.p50}/${summary.warm.spawn_to_first_byte_ms.p95} ms (n=${summary.warm.spawn_to_first_byte_ms.n}), ` +
      `dial_us cold p95 ${summary.cold.dial_us.p95} warm p95 ${summary.warm.dial_us.p95} -> ${join(options["out-dir"], summary.tag)}-g5.json\n`,
  );
}

if (process.argv[1] != null && fileURLToPath(import.meta.url) === process.argv[1]) {
  runMainAsync(NAME, main);
}
