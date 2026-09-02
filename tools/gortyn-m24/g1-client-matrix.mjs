#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/2.4 P2-17 (G1) — the stock-client matrix through the bridge.
//
// G1's claim is that unmodified ssh, scp, sftp and rsync reach a seat
// through `ProxyCommand proxenos-ssh dial` (the operator's real include —
// no `-F` unless asked). The four transfer legs move real bytes and check
// them by sha256 on both ends: `ssh <alias> true`, `ssh <alias> cat` round-trip,
// `scp` up + down, `sftp -b -` put + get, `rsync -a --checksum` up + down.
// A client that is not installed makes its leg `skipped` — named, never
// `pass` — and a leg whose bytes do not match, or whose client exits
// nonzero, FAILS (exit 1). VS Code Remote-SSH is the fifth client; it is a
// manual step whose Remote-SSH output-channel excerpt lands beside this
// file (tools/gortyn-m24/README.md), not a leg here.
//
//   g1-client-matrix.mjs --alias SSH_ALIAS --out-dir DIR --tag NAME
//                        [--ssh-config FILE] [--size-bytes N=1048576]
//                        [--remote-dir DIR=/tmp]
//                        --test-client PATH --state-dir DIR --peer-uuid UUID
//   g1-client-matrix.mjs --self-test
//
// The three audit flags are required: the dialed `ssh.stream_closed` rows
// the run produced are harvested and summarised (count, path kinds, byte
// totals) — the audit chain's own account of the same sessions.

import assert from "node:assert/strict";
import { randomBytes, createHash } from "node:crypto";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { performance } from "node:perf_hooks";
import { fileURLToPath } from "node:url";

import { nowIso, parseOptions, positiveInteger, r3, requireOptions, runArgv, runMain, shellWord, writeJson } from "./common.mjs";
import { fetchRows, latestSequence, selectRows } from "./harvest-audit-rows.mjs";

const NAME = "g1-client-matrix";
const KIND = "ssh.stream_closed";
const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const REQUIRED_LEGS = [
  "ssh-true",
  "ssh-cat-roundtrip",
  "scp-up-down",
  "sftp-put-get",
  "rsync-up-down",
  "cleanup",
];

export function parseConfig(options) {
  requireOptions(
    options,
    ["alias", "out-dir", "tag", "test-client", "state-dir", "peer-uuid"],
    ["ssh-config", "size-bytes", "remote-dir"],
  );
  if (!/^[A-Za-z0-9._-]+$/.test(options.tag)) throw new Error("--tag must match [A-Za-z0-9._-]+");
  if (!UUID_RE.test(options["peer-uuid"])) throw new Error("--peer-uuid must be a canonical lowercase uuid");
  return {
    alias: shellWord(options.alias, "--alias"),
    outDir: options["out-dir"],
    tag: options.tag,
    sshConfig: options["ssh-config"] ?? null,
    sizeBytes: positiveInteger(options["size-bytes"] ?? "1048576", 1, "--size-bytes"),
    remoteDir: shellWord(options["remote-dir"] ?? "/tmp", "--remote-dir"),
    audit: {
      testClient: shellWord(options["test-client"], "--test-client"),
      stateDir: shellWord(options["state-dir"], "--state-dir"),
      peer: options["peer-uuid"],
    },
  };
}

const sha256 = (buf) => createHash("sha256").update(buf).digest("hex");

/**
 * One word for rsync's `-e`, which rsync ITSELF re-splits — deliberately NOT
 * g6-real-pair's shell-quoting idiom, and not common.mjs's `shellWord`
 * (which refuses rather than escapes). Different consumer, different rule:
 * g6's string reaches `/bin/sh -c`, where `'\''` is correct; this one never
 * sees a shell. Hoisting them into one helper would guarantee that a fix for
 * one breaks the other. Its tokenizer
 * toggles on either quote character and does no backslash processing, so the
 * shell's `'\''` idiom would corrupt a path containing an apostrophe — and
 * apostrophes are admitted input (enable.rs's quoted_arg takes them for the
 * macOS app-bundle path). Double quotes survive both; a value carrying one
 * is refused rather than mangled, and no shell sees this string, so `$` and
 * backticks are literal.
 */
function rsyncWord(w) {
  if (/^[A-Za-z0-9._@:=/-]+$/.test(w)) return w;
  if (w.includes('"')) throw new Error(`--ssh-config ${JSON.stringify(w)} contains a double quote, which rsync's -e tokenizer cannot carry`);
  return `"${w}"`;
}

function version(argv) {
  try {
    const r = runArgv(argv, { timeoutMs: 10_000 });
    const text = `${r.stdout}${r.stderr}`.trim().split("\n")[0] ?? "";
    return text === "" ? null : text;
  } catch {
    return null;
  }
}

function have(tool) {
  try {
    return runArgv(["/bin/sh", "-c", `command -v ${tool}`], { timeoutMs: 5000 }).status === 0;
  } catch {
    return false;
  }
}

/** The common ssh-family flags: the operator's config unless `-F` was asked for. */
function flags(cfg) {
  return [...(cfg.sshConfig ? ["-F", cfg.sshConfig] : []), "-o", "BatchMode=yes"];
}

function timed(fn) {
  const t0 = performance.now();
  const result = fn();
  return { ms: r3(performance.now() - t0), ...result };
}

function leg(name, outcome) {
  return { leg: name, ...outcome };
}

export function runLegs(cfg, work) {
  const legs = [];
  const remoteBase = `${cfg.remoteDir}/g1-${cfg.tag}-${randomBytes(4).toString("hex")}`;
  const payload = randomBytes(cfg.sizeBytes);
  const digest = sha256(payload);
  const local = join(work, "payload.bin");
  writeFileSync(local, payload);

  // 1. ssh true
  legs.push(
    leg(
      "ssh-true",
      timed(() => {
        const r = runArgv(["ssh", ...flags(cfg), cfg.alias, "true"]);
        return { status: r.status === 0 ? "pass" : "fail", exit_code: r.status, detail: r.stderr.trim().split("\n")[0] ?? "" };
      }),
    ),
  );

  // 2. ssh cat round trip: the bytes go up on stdin and come back on stdout.
  legs.push(
    leg(
      "ssh-cat-roundtrip",
      timed(() => {
        // Raw bytes both ways: the round trip is compared as buffers, never
        // through a text decoding.
        const r = runArgv(["ssh", ...flags(cfg), cfg.alias, "cat"], { input: payload, encoding: "buffer" });
        const back = r.stdout;
        const same = r.status === 0 && back.length === payload.length && sha256(back) === digest;
        return {
          status: same ? "pass" : "fail",
          exit_code: r.status,
          bytes: payload.length,
          // The FULL stderr, one line: OpenSSH's refusal comes after its
          // known-hosts chatter, and the first line alone hid it.
          detail: same ? "" : `got ${back.length} bytes back (sha ${sha256(back) === digest ? "equal" : "differs"}): ${r.stderr.toString().trim().split("\n").join(" | ")}`,
        };
      }),
    ),
  );

  // 3. scp up then down.
  const down = join(work, "scp-down.bin");
  legs.push(
    leg(
      "scp-up-down",
      timed(() => {
        const up = runArgv(["scp", ...flags(cfg), local, `${cfg.alias}:${remoteBase}.scp`]);
        if (up.status !== 0) return { status: "fail", exit_code: up.status, detail: `scp up: ${up.stderr.trim().split("\n")[0] ?? ""}` };
        const dn = runArgv(["scp", ...flags(cfg), `${cfg.alias}:${remoteBase}.scp`, down]);
        if (dn.status !== 0) return { status: "fail", exit_code: dn.status, detail: `scp down: ${dn.stderr.trim().split("\n")[0] ?? ""}` };
        const ok = sha256(readFileSync(down)) === digest;
        return { status: ok ? "pass" : "fail", exit_code: 0, bytes: payload.length, detail: ok ? "" : "sha mismatch after the round trip" };
      }),
    ),
  );

  // 4. sftp put then get, batch mode on stdin.
  const got = join(work, "sftp-get.bin");
  legs.push(
    leg(
      "sftp-put-get",
      timed(() => {
        const batch = `put ${local} ${remoteBase}.sftp\nget ${remoteBase}.sftp ${got}\n`;
        const r = runArgv(["sftp", ...flags(cfg), "-b", "-", cfg.alias], { input: batch });
        if (r.status !== 0) return { status: "fail", exit_code: r.status, detail: r.stderr.trim().split("\n").join(" | ") };
        let ok = false;
        try {
          ok = sha256(readFileSync(got)) === digest;
        } catch {
          ok = false;
        }
        return { status: ok ? "pass" : "fail", exit_code: 0, bytes: payload.length, detail: ok ? "" : "sha mismatch after the round trip" };
      }),
    ),
  );

  // 5. rsync up then down (skipped, named, when rsync is absent).
  if (!have("rsync")) {
    legs.push(leg("rsync-up-down", { status: "skipped", exit_code: null, detail: "rsync not installed on this client" }));
  } else {
    const src = join(work, "rsync-src");
    const dst = join(work, "rsync-dst");
    mkdirSync(src);
    mkdirSync(dst);
    writeFileSync(join(src, "payload.bin"), payload);
    legs.push(
      leg(
        "rsync-up-down",
        timed(() => {
          // `-e` is one string that rsync word-splits, unlike every other
          // leg where `-F <path>` is its own argv element: an --ssh-config
          // with a space (the macOS app-bundle path enable.rs supports)
          // would exec `ssh -F /Users/Jane` and fail the whole matrix.
          const rsh = ["-e", `ssh ${flags(cfg).map(rsyncWord).join(" ")}`];
          const up = runArgv(["rsync", "-a", "--checksum", ...rsh, `${src}/`, `${cfg.alias}:${remoteBase}.rsync/`]);
          if (up.status !== 0) return { status: "fail", exit_code: up.status, detail: `rsync up: ${up.stderr.trim().split("\n")[0] ?? ""}` };
          const dn = runArgv(["rsync", "-a", "--checksum", ...rsh, `${cfg.alias}:${remoteBase}.rsync/`, `${dst}/`]);
          if (dn.status !== 0) return { status: "fail", exit_code: dn.status, detail: `rsync down: ${dn.stderr.trim().split("\n")[0] ?? ""}` };
          let ok = false;
          try {
            ok = sha256(readFileSync(join(dst, "payload.bin"))) === digest;
          } catch {
            ok = false;
          }
          return { status: ok ? "pass" : "fail", exit_code: 0, bytes: payload.length, detail: ok ? "" : "sha mismatch after the round trip" };
        }),
      ),
    );
  }

  // Cleanup on the target, best effort, its outcome recorded.
  const rm = runArgv(["ssh", ...flags(cfg), cfg.alias, `rm -rf ${remoteBase}.scp ${remoteBase}.sftp ${remoteBase}.rsync`]);
  legs.push(leg("cleanup", { status: rm.status === 0 ? "pass" : "fail", exit_code: rm.status, detail: rm.stderr.trim().split("\n")[0] ?? "" }));
  return { legs, digest };
}

// Bookmarked by `latestSequence` (which PAGES) and harvested with that
// bookmark: `query-audit` orders `sequence ASC` and the daemon caps a page,
// so a single unbounded fetch on a seat past the cap returns the 10,000
// OLDEST rows — every one of them older than this run, leaving the summary
// silently empty for a run that demonstrably dialed. The run's start ISO is
// kept as a second bound, so a row from another process between the
// bookmark and the first leg does not enter the summary either.
export function auditSummary(audit, sinceSeq, sinceIso) {
  const entries = fetchRows({ testClient: audit.testClient, stateDir: audit.stateDir, kind: KIND, limit: 10000, sinceSeq });
  const rows = selectRows(entries, { kind: KIND, minRows: 0, sinceIso, testClient: audit.testClient }).filter(
    (r) => r.payload.direction === "dialed" && r.payload.peer_device_uuid === audit.peer,
  );
  if (rows.length === 0) {
    throw new Error(`no dialed ${KIND} rows for peer ${audit.peer} after the matrix bookmark`);
  }
  const kinds = {};
  for (const r of rows) kinds[r.payload.path_kind] = (kinds[r.payload.path_kind] ?? 0) + 1;
  return {
    dialed_rows: rows.length,
    path_kinds: kinds,
    dial_kinds: rows.map((r) => r.payload.dial_kind),
    bytes_up_total: rows.reduce((a, r) => a + r.payload.bytes_up, 0),
    bytes_down_total: rows.reduce((a, r) => a + r.payload.bytes_down, 0),
    rows,
  };
}

export function collect(cfg) {
  mkdirSync(cfg.outDir, { recursive: true });
  const work = mkdtempSync(join(tmpdir(), `g1-${cfg.tag}.`));
  try {
    const sinceSeq = latestSequence({
      testClient: cfg.audit.testClient, stateDir: cfg.audit.stateDir, kind: KIND, limit: 10000,
    });
    const started = nowIso();
    const { legs, digest } = runLegs(cfg, work);
    const ended = nowIso();
    const summary = {
      leg: "g1-client-matrix",
      tag: cfg.tag,
      alias: cfg.alias,
      ssh_config: cfg.sshConfig == null ? "the operator's own ~/.ssh/config" : "explicit -F",
      size_bytes: cfg.sizeBytes,
      payload_sha256: digest,
      clients: { ssh: version(["ssh", "-V"]), rsync: have("rsync") ? version(["rsync", "--version"]) : null },
      started,
      ended,
      legs,
      // G1 requires every stock client. A missing rsync is retained as a
      // named observation, but it is not evidence that the matrix passed.
      all_passed: legs.every((l) => l.status === "pass"),
      skipped: legs.filter((l) => l.status === "skipped").map((l) => l.leg),
      audit: auditSummary(cfg.audit, sinceSeq, started),
      notes: [
        "VS Code Remote-SSH is the fifth client: a manual step, its authenticated-via-proxy output-channel excerpt lands beside this file",
        "a skipped leg is a client absent on this box, named — never a pass",
      ],
    };
    writeJson(join(cfg.outDir, `${cfg.tag}-g1.json`), summary);
    return summary;
  } finally {
    rmSync(work, { recursive: true, force: true });
  }
}

// ---- self-test: the ssh family shimmed onto a local "remote" ----
function writeShims(dir) {
  const bin = join(dir, "bin");
  mkdirSync(bin);
  // The shims see the real coreutils whatever PATH the caller set: the
  // missing-client check runs with the shim dir as the ONLY PATH.
  const shim = (name, body) => {
    writeFileSync(join(bin, name), `#!/bin/bash\nset -eu\nexport PATH="/usr/bin:/bin:$PATH"\n${body}`);
    chmodSync(join(bin, name), 0o755);
  };
  // ssh: strip the flags and the alias, run the command locally (the
  // "remote" filesystem IS the local one); `cat` may be told to corrupt.
  shim(
    "ssh",
    `while [ $# -gt 0 ]; do case "$1" in -F|-o) shift 2 ;; -*) shift ;; *) break ;; esac; done
alias="$1"; shift
[ "$alias" = "sim-target" ] || { echo "unknown alias $alias" >&2; exit 255; }
# A key refusal, in OpenSSH's two-line shape, BEFORE stdin is read: against a
# 1 MiB payload the parent's stdin write outlives the child (a real EPIPE).
if [ "\${SIM_DENY:-}" = 1 ]; then printf "Warning: Permanently added '%s.mesh' (ED25519) to the list of known hosts.\\ndustin@sim-target: Permission denied (publickey).\\n" "$alias" >&2; exit 255; fi
# Corruption keeps the LENGTH: one byte flipped in place, so only the sha can tell.
if [ "$*" = cat ] && [ "\${SIM_CORRUPT:-}" = 1 ]; then python3 -c 'import sys; b = bytearray(sys.stdin.buffer.read()); b[10] ^= 0xff; sys.stdout.buffer.write(bytes(b))'; exit 0; fi
exec /bin/sh -c "$*"
`,
  );
  const strip = `strip() { printf '%s' "\${1#sim-target:}"; }`;
  shim("scp", `${strip}\nwhile [ $# -gt 2 ]; do shift; done\ncp "$(strip "$1")" "$(strip "$2")"\n`);
  shim(
    "sftp",
    `while [ $# -gt 0 ]; do case "$1" in -b) shift 2 ;; -F|-o) shift 2 ;; *) shift ;; esac; done
while read -r verb a b; do case "$verb" in put|get) cp "$a" "$b" ;; *) echo "bad batch line: $verb" >&2; exit 1 ;; esac; done
`,
  );
  shim("rsync", `${strip}\nwhile [ $# -gt 2 ]; do shift; done\nmkdir -p "$(strip "$2")"\ncp -R "$(strip "$1")"/. "$(strip "$2")"/\n`);
  return bin;
}

function runSelfTest() {
  const dir = mkdtempSync(join(tmpdir(), "g1-self-test."));
  let checks = 0;
  const previousPath = process.env.PATH;
  try {
    const bin = writeShims(dir);
    process.env.PATH = `${bin}:${previousPath}`;
    const peer = "c41d6486-5f89-4b3e-9e51-357baef8e1da";
    const liveAuditClient = join(bin, "live-audit-test-client");
    // A bookmark query sees no history; the post-run `--since 0` query sees
    // eight matrix-scoped rows. The collector contract now requires this
    // read-back for every new G1 run, including negative client outcomes.
    writeFileSync(
      liveAuditClient,
      `#!/bin/bash
set -eu
since=""
while [[ $# -gt 0 ]]; do case "$1" in --since) since="$2"; shift 2 ;; *) shift ;; esac; done
if [ -z "$since" ]; then printf '%s\\n' '[]'; exit 0; fi
"${process.execPath}" -e '
const peer = "${peer}";
const timestamp = new Date().toISOString();
const rows = Array.from({ length: Number(process.env.SIM_AUDIT_ROWS ?? 8) }, (_, i) => ({
  id: "a" + (i + 1), sequence: i + 1, timestamp, event_kind: "ssh.stream_closed", actor_user: null,
  payload: { peer_device_uuid: peer, direction: "dialed", target_service: "ssh", bytes_up: 10 + i, bytes_down: 20 + i, duration_ms: 1, path_kind: "direct", clean: false, dial_kind: i === 0 ? "cold" : "warm" },
}));
process.stdout.write(JSON.stringify(rows));
'
`,
    );
    chmodSync(liveAuditClient, 0o755);
    const base = {
      alias: "sim-target", "out-dir": join(dir, "out"), tag: "sim", "size-bytes": "4096",
      "remote-dir": join(dir, "remote"), "test-client": liveAuditClient, "state-dir": "/tmp/state",
      "peer-uuid": peer,
    };
    mkdirSync(join(dir, "remote"));
    const s = collect(parseConfig(base));
    assert.equal(s.all_passed, true, JSON.stringify(s.legs));
    assert.deepEqual(s.legs.map((l) => l.leg), REQUIRED_LEGS);
    assert.ok(s.legs.every((l) => l.status === "pass"));
    assert.ok(s.legs.slice(1, 5).every((l) => l.bytes === 4096));
    assert.equal(s.skipped.length, 0);
    assert.equal(s.audit.dialed_rows, 8);
    checks++;

    // Corrupted bytes fail the round trip — the sha compare is the check.
    process.env.SIM_CORRUPT = "1";
    const bad = collect(parseConfig({ ...base, tag: "sim-corrupt" }));
    delete process.env.SIM_CORRUPT;
    assert.equal(bad.all_passed, false);
    assert.equal(bad.legs.find((l) => l.leg === "ssh-cat-roundtrip").status, "fail");
    checks++;

    // A missing client is `skipped`, named, and never a pass: the shim dir
    // alone on PATH, its rsync shim removed, hides the real rsync too.
    rmSync(join(bin, "rsync"));
    process.env.PATH = bin;
    process.env.SIM_AUDIT_ROWS = "6";
    const norsync = collect(parseConfig({ ...base, tag: "sim-norsync" }));
    delete process.env.SIM_AUDIT_ROWS;
    process.env.PATH = `${bin}:${previousPath}`;
    assert.equal(norsync.legs.find((l) => l.leg === "rsync-up-down").status, "skipped");
    assert.deepEqual(norsync.skipped, ["rsync-up-down"]);
    assert.equal(norsync.all_passed, false);
    assert.equal(norsync.clients.rsync, null);
    assert.equal(norsync.audit.dialed_rows, 6);
    checks++;

    // A client exiting nonzero fails its leg with the exit code.
    const fail = collect(parseConfig({ ...base, alias: "no-such-alias", tag: "sim-fail" }));
    assert.equal(fail.legs[0].status, "fail");
    assert.equal(fail.legs[0].exit_code, 255);
    assert.equal(fail.all_passed, false);
    checks++;

    // A key refusal against the real payload size (finding 6): the child
    // exits before reading stdin, the 1 MiB write hits EPIPE, and the leg
    // must render `fail` carrying OpenSSH's full stderr — not throw
    // `spawnSync ssh EPIPE` and lose the matrix.
    process.env.SIM_DENY = "1";
    const denied = collect(parseConfig({ ...base, tag: "sim-denied", "size-bytes": "1048576" }));
    delete process.env.SIM_DENY;
    assert.equal(denied.all_passed, false);
    assert.deepEqual(denied.legs.slice(0, 2).map((l) => [l.leg, l.status, l.exit_code]), [["ssh-true", "fail", 255], ["ssh-cat-roundtrip", "fail", 255]]);
    assert.match(denied.legs[1].detail, /Permission denied \(publickey\)/, JSON.stringify(denied.legs[1]));
    checks++;

    // An --ssh-config path with a SPACE (the macOS app-bundle shape) must
    // not break the one leg whose ssh flags go through a re-split string.
    const spaced = join(dir, "ssh config with spaces");
    writeFileSync(spaced, "# fixture\n");
    const withSpace = collect(parseConfig({ ...base, tag: "sim-space", "ssh-config": spaced }));
    assert.equal(withSpace.legs.find((l) => l.leg === "rsync-up-down").status, "pass", JSON.stringify(withSpace.legs));
    assert.equal(withSpace.all_passed, true);
    checks++;

    // An apostrophe in the config path: rsync's own tokenizer honours quotes
    // but does NO backslash processing, so the shell's `'\''` idiom would
    // corrupt it — and apostrophes are admitted input (enable.rs takes them
    // for the macOS app-bundle path).
    const quoted = join(dir, "Jane's ssh config");
    writeFileSync(quoted, "# fixture\n");
    const withQuote = collect(parseConfig({ ...base, tag: "sim-quote", "ssh-config": quoted }));
    assert.equal(withQuote.legs.find((l) => l.leg === "rsync-up-down").status, "pass", JSON.stringify(withQuote.legs));
    assert.equal(rsyncWord("/plain/path"), "/plain/path");
    assert.equal(rsyncWord("/a b/c"), '"/a b/c"');
    assert.equal(rsyncWord("/Jane's/c"), '"/Jane\'s/c"');
    assert.throws(() => rsyncWord('/a"b'), /cannot carry/);
    checks++;

    // The audit read-back bookmarks with `latestSequence`, which PAGES, and
    // harvests FROM that bookmark. The seat below holds 12 rows of history
    // and 3 from the run — more history than one page (capped at 5 here, at
    // 10 000 on a real seat), which is where an unbounded fetch returns only
    // the OLDEST rows and the summary comes back silently empty for a run
    // that demonstrably dialed. Driven at `auditSummary` directly so the two
    // bookmark shapes are the only difference.
    const rowsFile = join(dir, "audit-rows.jsonl");
    const auditRow = (seq, ts, bytes) => ({
      id: `a${seq}`, sequence: seq, timestamp: ts, event_kind: "ssh.stream_closed", actor_user: null,
      payload: { peer_device_uuid: peer, direction: "dialed", target_service: "ssh", bytes_up: bytes, bytes_down: bytes, duration_ms: 1, path_kind: "direct", clean: false, dial_kind: "warm" },
    });
    const started = "2026-08-27T12:00:00.000Z";
    const seeded = [
      ...Array.from({ length: 12 }, (_, i) => auditRow(i + 1, "2026-01-01T00:00:00.000Z", 1)),
      ...Array.from({ length: 3 }, (_, i) => auditRow(13 + i, "2026-08-27T12:00:0${i}.000Z".replace("${i}", String(i + 1)), 9)),
    ];
    writeFileSync(rowsFile, seeded.map((r) => JSON.stringify(r)).join("\n") + "\n");
    const auditClient = join(bin, "audit-test-client");
    writeFileSync(
      auditClient,
      `#!/bin/bash
set -eu
export PATH="/usr/bin:/bin:$PATH"
since=""
while [[ $# -gt 0 ]]; do case "$1" in --since) since="$2"; shift 2 ;; *) shift ;; esac; done
node -e '
const fs = require("node:fs");
const rows = fs.readFileSync("${rowsFile}", "utf8").split("\\n").filter(Boolean).map(JSON.parse);
const since = process.argv[1] === "" ? -1 : Number(process.argv[1]);
process.stdout.write(JSON.stringify(rows.filter(r => r.sequence > since).slice(0, 5)));
' "$since"
`,
    );
    chmodSync(auditClient, 0o755);
    const auditCfg = { testClient: auditClient, stateDir: "/tmp/state", peer };
    const bookmark = latestSequence({ testClient: auditClient, stateDir: "/tmp/state", kind: KIND, limit: 5 });
    assert.equal(bookmark, 12 + 3, "the bookmark pages past the cap to the newest row");
    // The run's own rows, harvested from a bookmark taken before them.
    const fromBookmark = auditSummary(auditCfg, 12, started);
    assert.equal(fromBookmark.dialed_rows, 3, JSON.stringify(fromBookmark));
    assert.equal(fromBookmark.bytes_up_total, 27, JSON.stringify(fromBookmark));
    // The shape this replaced: one capped fetch from the beginning of the
    // chain answers 5 rows of ANCIENT history, every one filtered out by the
    // start-ISO bound. An empty summary for a run that dialed is a refusal.
    assert.throws(() => auditSummary(auditCfg, null, started), /no dialed ssh\.stream_closed rows/);
    checks++;

    const noAudit = {
      alias: "sim-target", "out-dir": join(dir, "out"), tag: "sim", "size-bytes": "4096",
      "remote-dir": join(dir, "remote"),
    };
    assert.throws(() => parseConfig(noAudit), /--test-client is required/);
    assert.throws(() => parseConfig({ ...noAudit, "test-client": "/x" }), /--state-dir is required/);
    assert.throws(() => parseConfig({ ...noAudit, "test-client": "/x", "state-dir": "/state" }), /--peer-uuid is required/);
    assert.throws(() => parseConfig({ ...base, alias: "a b" }), /--alias must match/);
    checks++;

    process.stdout.write(`${NAME} self-test: ${checks} checks, OK\n`);
  } finally {
    delete process.env.SIM_AUDIT_ROWS;
    process.env.PATH = previousPath;
    rmSync(dir, { recursive: true, force: true });
  }
}

function main() {
  const options = parseOptions(process.argv.slice(2));
  if (options["self-test"]) {
    requireOptions(options, ["self-test"]);
    runSelfTest();
    return;
  }
  const summary = collect(parseConfig(options));
  for (const l of summary.legs) {
    process.stdout.write(`${NAME}: ${l.leg.padEnd(18)} ${l.status}${l.ms != null ? ` ${l.ms} ms` : ""}${l.detail ? ` — ${l.detail}` : ""}\n`);
  }
  process.stdout.write(`${NAME}: ${summary.all_passed ? "all legs passed" : "A LEG FAILED"} (${summary.skipped.length} skipped) -> ${join(options["out-dir"], summary.tag)}-g1.json\n`);
  return summary.all_passed ? 0 : 1;
}

if (process.argv[1] != null && fileURLToPath(import.meta.url) === process.argv[1]) {
  runMain(NAME, main);
}
