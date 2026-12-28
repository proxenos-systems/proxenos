#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/2.4 P2-17 (G6) — the interactive RTT + byte model on the REAL pair,
// direct and through fsn1.
//
// The 2.3 local twin fixed the shape: a zero-input control session
// (`ssh <alias> cat </dev/null`) measures the FIXED bytes of an SSH session
// (KEX, auth, teardown), then tools/gortyn-m23/rtt-probe.mjs drives
// `ssh <alias> cat` at a keystroke cadence and the sampled session's bytes
// minus the control's, over the keystrokes, is the MARGINAL cost per
// keystroke — the relay cost model's input (ADR 0028's H3c rule: the
// egress budget is the provider allowance). The probe never reads audit
// rows; the two seats' `ssh.stream_closed` rows supply every byte tally.
//
// What 2.4 adds: the SERVED rows on the target are the migration proof — their
// `path_kind` must be `--expect-path` (`relay` under the pf block, `direct`
// on the LAN). A row that disagrees, a control that did not exit cleanly, a
// sampled session with fewer bytes than the control, a lost echo, or a
// row count that says another session ran, each REFUSES the run. With
// `--restart-cmd` the dialer's proxd is restarted (and settled on tag 98)
// before the control, so the control is the boot's COLD dial — under the
// block that is a cold relay dial, recorded.
//
//   g6-real-pair.mjs --alias SSH_ALIAS --peer-uuid UUID --own-uuid UUID
//                    --test-client PATH --state-dir DIR
//                    --target-peer-audit
//                    --expect-path direct|relay --relay managed|none
//                    --out-dir DIR --tag NAME [--samples N=600] [--interval-ms 100]
//                    [--ssh-config FILE] [--restart-cmd CMD] [--settle-timeout-s 90]
//   # Fallback until --target-peer-audit has run successfully on the fleet:
//                    --target-ssh TARGET --target-test-client PATH --target-state-dir DIR
//   g6-real-pair.mjs --self-test
//
// Writes `<tag>-g6.json` (the M2.3 g6 field names + the served rows),
// `<tag>-g6-rtt-samples.jsonl` + `<tag>-g6-rtt-phases.jsonl` (the probe's
// raw output) and `<tag>-g6-rows.jsonl` (the four rows).

import assert from "node:assert/strict";
import { chmodSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { performance } from "node:perf_hooks";
import { fileURLToPath } from "node:url";

import { nowIso, parseOptions, positiveInteger, r3, requireOptions, runArgv, runMainAsync, runShell, settleOnTag98, shellWord, sleep, writeJson } from "./common.mjs";
import { fetchRows, latestSequence, selectRows } from "./harvest-audit-rows.mjs";

const NAME = "g6-real-pair";
const KIND = "ssh.stream_closed";
const AUDIT_LIMIT = 10000;
const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;
const PROBE = fileURLToPath(new URL("../gortyn-m23/rtt-probe.mjs", import.meta.url));

const parseCliOptions = (argv) => parseOptions(argv, { flags: ["target-peer-audit"] });

export function parseConfig(options) {
  requireOptions(
    options,
    ["alias", "peer-uuid", "own-uuid", "test-client", "state-dir", "expect-path", "relay", "out-dir", "tag"],
    ["target-peer-audit", "target-ssh", "target-test-client", "target-state-dir", "samples", "interval-ms", "ssh-config", "restart-cmd", "settle-timeout-s"],
  );
  for (const k of ["peer-uuid", "own-uuid"]) {
    if (!UUID_RE.test(options[k])) throw new Error(`--${k} must be a canonical lowercase uuid`);
  }
  if (!["direct", "relay"].includes(options["expect-path"])) throw new Error("--expect-path is direct|relay");
  if (!["managed", "none"].includes(options.relay)) throw new Error("--relay is managed|none (never a URL)");
  if (!/^[A-Za-z0-9._-]+$/.test(options.tag)) throw new Error("--tag must match [A-Za-z0-9._-]+");
  const targetPeerAudit = options["target-peer-audit"] === true;
  const targetSshOptions = ["target-ssh", "target-test-client", "target-state-dir"];
  const suppliedTargetSshOptions = targetSshOptions.filter((name) => Object.hasOwn(options, name));
  if (targetPeerAudit && suppliedTargetSshOptions.length > 0) {
    throw new Error("--target-peer-audit is exclusive with --target-ssh, --target-test-client and --target-state-dir");
  }
  if (!targetPeerAudit && suppliedTargetSshOptions.length !== targetSshOptions.length) {
    throw new Error("without --target-peer-audit, --target-ssh, --target-test-client and --target-state-dir are all required");
  }
  return {
    alias: shellWord(options.alias, "--alias"),
    peer: options["peer-uuid"],
    own: options["own-uuid"],
    testClient: shellWord(options["test-client"], "--test-client"),
    stateDir: shellWord(options["state-dir"], "--state-dir"),
    targetAuditTransport: targetPeerAudit ? "peer-audit" : "ssh",
    targetSsh: targetPeerAudit ? null : shellWord(options["target-ssh"], "--target-ssh"),
    targetTestClient: targetPeerAudit ? null : shellWord(options["target-test-client"], "--target-test-client"),
    targetStateDir: targetPeerAudit ? null : shellWord(options["target-state-dir"], "--target-state-dir"),
    expectPath: options["expect-path"],
    relay: options.relay,
    outDir: options["out-dir"],
    tag: options.tag,
    samples: positiveInteger(options.samples ?? "600", 10, "--samples"),
    intervalMs: positiveInteger(options["interval-ms"] ?? "100", 1, "--interval-ms"),
    sshConfig: options["ssh-config"] ?? null,
    restartCmd: options["restart-cmd"] ?? null,
    settleTimeoutS: positiveInteger(options["settle-timeout-s"] ?? "90", 1, "--settle-timeout-s"),
  };
}

function sshArgv(cfg, remote) {
  return ["ssh", ...(cfg.sshConfig ? ["-F", cfg.sshConfig] : []), "-o", "BatchMode=yes", cfg.alias, remote];
}

/**
 * Read the target's audit through the a2a peer-audit lane. Unlike an SSH
 * harvest this cannot create another `ssh.stream_closed` row in the window.
 */
function fetchPeerAudit(spec, sinceSeq) {
  const argv = [
    spec.testClient,
    "--state-dir", spec.stateDir,
    "peer", "audit",
    "--device", spec.peerDeviceUuid,
    "--kind", KIND,
    "--limit", String(spec.limit),
  ];
  if (sinceSeq != null) argv.push("--since", String(sinceSeq));
  const result = runArgv(argv);
  if (result.status !== 0) {
    throw new Error(
      `peer audit of ${spec.peerDeviceUuid} failed (status ${result.status}): ${result.stderr.trim()}`,
    );
  }
  let response;
  try {
    response = JSON.parse(result.stdout);
  } catch (error) {
    throw new Error(`peer audit of ${spec.peerDeviceUuid} did not print JSON: ${error.message}`);
  }
  if (response == null || typeof response !== "object" || Array.isArray(response)) {
    throw new Error(`peer audit of ${spec.peerDeviceUuid} did not print an origin-tagged object`);
  }
  if (response.origin_device_uuid !== spec.peerDeviceUuid) {
    throw new Error(
      `peer audit origin ${JSON.stringify(response.origin_device_uuid)}, expected target ${JSON.stringify(spec.peerDeviceUuid)}`,
    );
  }
  if (!Array.isArray(response.entries)) {
    throw new Error(`peer audit of ${spec.peerDeviceUuid} did not print an entries array`);
  }
  for (const [i, entry] of response.entries.entries()) {
    if (entry?.origin_device_uuid !== spec.peerDeviceUuid) {
      throw new Error(
        `peer audit entry ${i + 1} origin ${JSON.stringify(entry?.origin_device_uuid)}, expected target ${JSON.stringify(spec.peerDeviceUuid)}`,
      );
    }
  }
  return response;
}

function lastSequence(spec) {
  if (spec.peerDeviceUuid == null) {
    return latestSequence(
      { ...spec, kind: KIND, limit: spec.limit ?? AUDIT_LIMIT },
      { ssh: spec.ssh ?? null },
    );
  }
  let since = null;
  let last = 0;
  for (;;) {
    const response = fetchPeerAudit(spec, since);
    const entries = selectRows(response.entries, {
      kind: KIND,
      minRows: 0,
      testClient: spec.testClient,
    });
    assert(entries.length <= spec.limit, `peer audit returned more than its requested --limit ${spec.limit}`);
    if (entries.length === 0) return last;
    if (since != null && entries[0].sequence <= since) {
      throw new Error(`peer audit pagination did not advance past --since ${since}`);
    }
    last = entries.at(-1).sequence;
    // `more` ends the read. A seat that does not send it is asked until an
    // answer is empty.
    if (response.more === false) return last;
    since = last;
  }
}

function rowsSince(spec, sinceSeq, direction, peer) {
  const limit = spec.limit ?? AUDIT_LIMIT;
  const response = spec.peerDeviceUuid != null
    ? fetchPeerAudit(spec, sinceSeq)
    : { entries: fetchRows({ ...spec, kind: KIND, limit, sinceSeq }, { ssh: spec.ssh ?? null }) };
  const { entries } = response;
  // The seat says that rows follow, for whatever reason it ended the answer.
  if (response.more === true) {
    throw new Error("post-run audit is not complete: the target says that more rows follow");
  }
  // A full page does not prove that the run produced no later row. Unlike
  // the pre-run bookmark, the SSH fallback cannot safely page here: opening
  // another harvest connection can itself add a stream-close row. Refuse
  // the ambiguous collection; peer audit normally returns exactly two rows
  // and is subject to the same conservative bound.
  if (entries.length >= limit) {
    throw new Error(
      `post-run audit returned the full ${limit}-row page; completeness is unknown`,
    );
  }
  return selectRows(entries, { kind: KIND, minRows: 0, testClient: spec.testClient }).filter(
    (r) => r.payload.direction === direction && r.payload.peer_device_uuid === peer,
  );
}

async function restartAndSettle(cfg) {
  const restart = runShell(cfg.restartCmd, { timeoutMs: 60_000 });
  if (restart.status !== 0) throw new Error(`--restart-cmd failed (status ${restart.status}): ${restart.stderr.trim()}`);
  // The SAME readiness predicate g5 uses: two collectors writing into one
  // record must not disagree about what a ready fleet is.
  return settleOnTag98({
    testClient: cfg.testClient,
    stateDir: cfg.stateDir,
    peer: cfg.peer,
    timeoutS: cfg.settleTimeoutS,
    expectPath: cfg.expectPath,
  });
}

/** The zero-input control: `ssh <alias> cat` with stdin at EOF exits 0 and prints nothing. */
function control(cfg) {
  const r = runArgv(sshArgv(cfg, "cat"), { input: "", timeoutMs: 120_000 });
  if (r.status !== 0 || r.stdout !== "") {
    throw new Error(`the zero-input control did not exit cleanly without output: code ${r.status} stdout ${JSON.stringify(r.stdout)} stderr ${r.stderr.trim().split("\n")[0] ?? ""}`);
  }
}

/** rtt-probe over `ssh <alias> cat`; its one summary line is the return value. */
function probe(cfg, samplesPath, phasesPath) {
  const cmd = sshArgv(cfg, "cat")
    .map((w) => (/^[A-Za-z0-9._@:=/-]+$/.test(w) ? w : `'${w.replace(/'/g, "'\\''")}'`))
    .join(" ");
  const r = runArgv(
    [process.execPath, PROBE, "--cmd", cmd, "--interval", String(cfg.intervalMs), "--samples", String(cfg.samples), "--out", samplesPath, "--phases", phasesPath, "--relay", cfg.relay],
    { timeoutMs: (cfg.samples * cfg.intervalMs) / 1000 * 1000 + 120_000 },
  );
  const lines = r.stdout.trim().split("\n").filter(Boolean);
  let summary = null;
  for (const line of lines.reverse()) {
    try {
      const v = JSON.parse(line);
      if (v != null && v.probe === "rtt") {
        summary = v;
        break;
      }
    } catch {
      // not the summary line
    }
  }
  if (summary == null) throw new Error(`rtt-probe printed no summary line (status ${r.status}): ${r.stderr.trim().split("\n").slice(-2).join(" | ")}`);
  if (r.status !== 0 || summary.survived !== true) {
    throw new Error(`rtt-probe did not survive (status ${r.status}, echoed ${summary.echoed}/${summary.keystrokes}, lost ${summary.echoes_lost}, interrupted ${summary.interrupted_signal})`);
  }
  if (summary.echoes_lost !== 0) throw new Error(`the probe lost ${summary.echoes_lost} echo(es) — the sampled session is not clean`);
  return summary;
}

export function marginal(controlBytes, sampledBytes, keystrokes) {
  if (sampledBytes < controlBytes) {
    throw new Error(`sampled session bytes ${sampledBytes} are below the zero-input control ${controlBytes}`);
  }
  return r3((sampledBytes - controlBytes) / keystrokes);
}

/** The four rows joined: control and sampled, dialed on this seat and served on the target. */
export function joinRows(dialed, served, expectPath) {
  if (dialed.length !== 2) {
    throw new Error(`${dialed.length} dialed row(s) to the peer since the run started, need exactly 2 (control, sampled) — another session ran?`);
  }
  if (served.length !== 2) {
    throw new Error(`${served.length} served row(s) from this seat on the target since the run started, need exactly 2 — another session ran, or the target's harvest is off?`);
  }
  const [dc, ds] = dialed.map((r) => r.payload);
  const [sc, ss] = served.map((r) => r.payload);
  for (const [name, p] of [["dialed control", dc], ["dialed sampled", ds], ["served control", sc], ["served sampled", ss]]) {
    if (p.path_kind !== expectPath) throw new Error(`${name} row: path_kind ${JSON.stringify(p.path_kind)}, expected ${JSON.stringify(expectPath)}`);
  }
  if (dc.bytes_up !== sc.bytes_up || dc.bytes_down !== sc.bytes_down || ds.bytes_up !== ss.bytes_up || ds.bytes_down !== ss.bytes_down) {
    throw new Error(`the two ends disagree on the byte tallies: dialed ${dc.bytes_up}/${dc.bytes_down} + ${ds.bytes_up}/${ds.bytes_down} vs served ${sc.bytes_up}/${sc.bytes_down} + ${ss.bytes_up}/${ss.bytes_down}`);
  }
  return { dc, ds, sc, ss };
}

export async function collect(cfg) {
  mkdirSync(cfg.outDir, { recursive: true });
  const local = { testClient: cfg.testClient, stateDir: cfg.stateDir };
  const remote = cfg.targetAuditTransport === "peer-audit"
    ? { testClient: cfg.testClient, stateDir: cfg.stateDir, peerDeviceUuid: cfg.peer, limit: AUDIT_LIMIT }
    : { testClient: cfg.targetTestClient, stateDir: cfg.targetStateDir, ssh: cfg.targetSsh };
  const started = nowIso();
  const seqLocal = lastSequence(local);
  const seqRemote = lastSequence(remote);
  const settleMs = cfg.restartCmd == null ? null : await restartAndSettle(cfg);
  control(cfg);
  const base = join(cfg.outDir, `${cfg.tag}-g6`);
  const summary = probe(cfg, `${base}-rtt-samples.jsonl`, `${base}-rtt-phases.jsonl`);
  const ended = nowIso();
  await sleep(1500); // both ends' rows land at close
  const dialed = rowsSince(local, seqLocal, "dialed", cfg.peer);
  const served = rowsSince(remote, seqRemote, "served", cfg.own);
  const { dc, ds, sc, ss } = joinRows(dialed, served, cfg.expectPath);
  const keystrokes = summary.keystrokes;
  const record = {
    leg: `g6-real-pair-${cfg.expectPath}`,
    tag: cfg.tag,
    gate: "G6, the real pair: RTT + the fixed/marginal byte model, both ends' rows",
    alias: cfg.alias,
    peer_device_uuid: cfg.peer,
    own_device_uuid: cfg.own,
    target_audit_transport: cfg.targetAuditTransport,
    expect_path: cfg.expectPath,
    path_kind: ds.path_kind,
    served_path_kinds: [sc.path_kind, ss.path_kind],
    relay: cfg.relay,
    started,
    ended,
    restart_settle_ms: settleMs,
    interval_ms: cfg.intervalMs,
    keystrokes,
    echoed: summary.echoed,
    echoes_lost: summary.echoes_lost,
    rtt: { median_ms: summary.rtt_ms.p50, p95_ms: summary.rtt_ms.p95, max_ms: summary.rtt_ms.max, n: summary.rtt_ms.n },
    max_inter_echo_gap_ms: summary.max_inter_echo_gap_ms,
    control_dial_kind: dc.dial_kind,
    dial_kind: ds.dial_kind,
    control_clean: dc.clean,
    clean: ds.clean,
    served_clean: [sc.clean, ss.clean],
    zero_input_control_bytes_up: dc.bytes_up,
    zero_input_control_bytes_down: dc.bytes_down,
    sampled_session_bytes_up: ds.bytes_up,
    sampled_session_bytes_down: ds.bytes_down,
    marginal_bytes_per_keystroke_up: marginal(dc.bytes_up, ds.bytes_up, keystrokes),
    marginal_bytes_per_keystroke_down: marginal(dc.bytes_down, ds.bytes_down, keystrokes),
    stream_duration_ms: ds.duration_ms,
    control_row_seq: dialed[0].sequence,
    sampled_row_seq: dialed[1].sequence,
    served_row_seqs: served.map((r) => r.sequence),
    probe_runtime: summary.runtime,
    raw_samples_file: `${cfg.tag}-g6-rtt-samples.jsonl`,
    raw_phases_file: `${cfg.tag}-g6-rtt-phases.jsonl`,
    raw_rows_file: `${cfg.tag}-g6-rows.jsonl`,
    cost_model: {
      formula:
        "relay-carried SSH bytes per session ≈ zero-input control bytes up+down + keystrokes × (marginal_bytes_per_keystroke_up + marginal_bytes_per_keystroke_down); the per-seat monthly figure = sessions/month × fixed + keystrokes/month × marginal under a DECLARED usage profile, against the provider allowance (ADR 0028, H3c) — computed by assemble-m24-record.mjs, an extrapolation: no metering exists",
    },
    notes: [
      "the SERVED rows on the target are the path proof (their path_kind is read at the target's open and close); the dialed rows record the dialer's view",
      "with --restart-cmd the control is the boot's cold dial (under the pf block: a cold RELAY dial, recorded here, not gated)",
      "bytes are the door's own tallies at both ends (they must agree); the probe counts keystrokes only",
      "no RTT is asserted — the asserts are survived, nothing lost, exactly two paired rows per end, the expected path on every row, sampled bytes not below control",
    ],
  };
  writeJson(`${base}.json`, record);
  writeFileSync(`${base}-rows.jsonl`, [...dialed, ...served].map((r) => JSON.stringify(r)).join("\n") + "\n");
  return record;
}

// ---- self-test: shimmed ssh + test-clients, the REAL rtt-probe over a local echo ----
function writeSim(dir, peer, own) {
  const bin = join(dir, "bin");
  const state = join(dir, "state");
  mkdirSync(bin);
  mkdirSync(state);
  writeFileSync(join(state, "seq"), "500\n");
  writeFileSync(join(state, "rows.jsonl"), "");
  const lib = `
STATE="${state}"; PEER="${peer}"; OWN="${own}"
row() { # direction peer bytes_up bytes_down
  local seq; seq=$(( $(cat "$STATE/seq") + 1 )); printf '%s\\n' "$seq" >"$STATE/seq"
  printf '{"id":"r%s","sequence":%s,"timestamp":"%s","event_kind":"ssh.stream_closed","actor_user":null,"payload":{"peer_device_uuid":"%s","direction":"%s","target_service":"ssh","bytes_up":%s,"bytes_down":%s,"duration_ms":7,"path_kind":"%s","clean":true,"dial_kind":"%s"}}\\n' \\
    "$seq" "$seq" "$(date -u +%FT%TZ)" "$2" "$1" "$3" "$4" "\${SIM_PATH_KIND:-direct}" "$5" >>"$STATE/rows.jsonl"
}
`;
  writeFileSync(join(bin, "lib.sh"), lib);
  const shim = (name, body) => {
    writeFileSync(join(bin, name), `#!/bin/bash\nset -eu\nexport PATH="/usr/bin:/bin:$PATH"\n. "${join(bin, "lib.sh")}"\n${body}`);
    chmodSync(join(bin, name), 0o755);
  };
  // ssh: `cat` echoes line by line and counts; the session's bytes are
  // fixed + 44 per line each way; a harvest command runs as itself.
  shim(
    "ssh",
    `while [ $# -gt 0 ]; do case "$1" in -F|-o) shift 2 ;; -*) shift ;; *) break ;; esac; done
alias="$1"; shift
case "$*" in
  cat)
    n=0; while IFS= read -r line; do printf '%s\\n' "$line"; n=$((n+1)); done
    kind=warm; [ -e "$STATE/marker" ] && { kind=cold; rm -f "$STATE/marker"; }
    up=$(( 3770 + n * 44 + \${SIM_UP_SKEW:-0} )); down=$(( 3866 + n * 44 ))
    row dialed "$PEER" "$up" "$down" "$kind"
    row served "$OWN" "$(( 3770 + n * 44 ))" "$down" ""
    exit 0 ;;
  *) exec /bin/sh -c "$*" ;;
esac
`,
  );
  shim(
    "fake-test-client",
    `case "$*" in
  *"fleet status"*) printf '{"enabled":true,"installed_epoch":20,"peers":[{"device_uuid":"%s","presence":"%s","path_kind":"%s"}]}\\n' "$PEER" "\${SIM_PRESENCE:-up}" "\${SIM_PEER_PATH:-direct}" ;;
  *"peer audit"*)
    if [ "\${SIM_PEER_FAIL:-0}" = 1 ]; then echo "no capability key at simulated/key" >&2; exit 1; fi
    since=""; device=""
    while [ $# -gt 0 ]; do case "$1" in --since) since="$2"; shift 2 ;; --device) device="$2"; shift 2 ;; *) shift ;; esac; done
    node -e '
const fs = require("node:fs");
const rows = fs.readFileSync(process.argv[1], "utf8").split("\\n").filter(Boolean).map((l) => JSON.parse(l));
const since = process.argv[2] === "" ? -1 : Number(process.argv[2]);
const origin = process.env.SIM_PEER_ORIGIN || process.argv[3];
const entryOrigin = process.env.SIM_ENTRY_ORIGIN || origin;
const left = rows.filter((r) => r.sequence > since).map((r) => ({ ...r, origin_device_uuid: entryOrigin }));
const one = process.env.SIM_ONE_ROW_ANSWERS === "1";
process.stdout.write(JSON.stringify({
  origin_device_uuid: origin,
  entries: one ? left.slice(0, 1) : left,
  ...(one ? { more: left.length > 1 } : {}),
}));
' "$STATE/rows.jsonl" "$since" "$device" ;;
  *query-audit*)
    since=""; limit=10000
    while [ $# -gt 0 ]; do case "$1" in --since) since="$2"; shift 2 ;; --limit) limit="$2"; shift 2 ;; *) shift ;; esac; done
    node -e '
const fs = require("node:fs");
const rows = fs.readFileSync(process.argv[1], "utf8").split("\\n").filter(Boolean).map((l) => JSON.parse(l));
const since = process.argv[2] === "" ? -1 : Number(process.argv[2]);
if (process.env.SIM_FULL_PAGE === "1") {
  const row = rows.at(-1);
  process.stdout.write(JSON.stringify(Array.from({ length: Number(process.argv[3]) }, (_, i) => ({
    ...row,
    id: "full-page-" + i,
    sequence: since + i + 1,
  }))));
  process.exit(0);
}
process.stdout.write(JSON.stringify(rows.filter((r) => r.sequence > since)));
' "$STATE/rows.jsonl" "$since" "$limit" ;;
  *) echo "unexpected: $*" >&2; exit 9 ;;
esac
`,
  );
  return { bin, state };
}

async function runSelfTest() {
  const dir = mkdtempSync(join(tmpdir(), "g6-real-pair-self-test."));
  let checks = 0;
  const previousPath = process.env.PATH;
  try {
    const peer = "c41d6486-5f89-4b3e-9e51-357baef8e1da";
    const own = "47a22b92-ecae-4dfc-8e0b-028ea98c47c9";
    const { bin, state } = writeSim(dir, peer, own);
    process.env.PATH = `${bin}:${previousPath}`;
    const base = {
      alias: "sim-target",
      "peer-uuid": peer,
      "own-uuid": own,
      "test-client": join(bin, "fake-test-client"),
      "state-dir": "/tmp/sim-state",
      "target-ssh": "sim-target",
      "target-test-client": join(bin, "fake-test-client"),
      "target-state-dir": "/tmp/sim-target-state",
      "expect-path": "direct",
      relay: "none",
      "out-dir": join(dir, "out"),
      tag: "sim",
      samples: "20",
      "interval-ms": "20",
      "restart-cmd": `touch ${state}/marker`,
      "settle-timeout-s": "5",
    };
    const rec = await collect(parseConfig(base));
    assert.equal(rec.target_audit_transport, "ssh", "the old target SSH arguments remain the fallback");
    assert.equal(rec.keystrokes, 20);
    assert.equal(rec.echoes_lost, 0);
    assert.equal(rec.control_dial_kind, "cold", "the restart makes the control the cold dial");
    assert.equal(rec.dial_kind, "warm");
    assert.equal(rec.zero_input_control_bytes_up, 3770);
    assert.equal(rec.sampled_session_bytes_up, 3770 + 20 * 44);
    assert.equal(rec.marginal_bytes_per_keystroke_up, 44);
    assert.equal(rec.marginal_bytes_per_keystroke_down, 44);
    assert.deepEqual(rec.served_path_kinds, ["direct", "direct"]);
    assert.equal(rec.rtt.n, 20);
    assert.ok(rec.restart_settle_ms != null);
    for (const f of ["sim-g6.json", "sim-g6-rtt-samples.jsonl", "sim-g6-rtt-phases.jsonl", "sim-g6-rows.jsonl"]) {
      assert.ok(existsSync(join(dir, "out", f)), f);
    }
    assert.equal(readFileSync(join(dir, "out", "sim-g6-rows.jsonl"), "utf8").trim().split("\n").length, 4);
    checks++;

    // Peer audit is the preferred target read: it uses the dialer's local
    // client, binds both origin surfaces, and records the transport used.
    const { "target-ssh": _targetSsh, "target-test-client": _targetClient, "target-state-dir": _targetState, ...peerBase } = base;
    const peerRec = await collect(parseConfig({ ...peerBase, "target-peer-audit": true, tag: "sim-peer" }));
    assert.equal(peerRec.target_audit_transport, "peer-audit");
    const peerRows = readFileSync(join(dir, "out", "sim-peer-g6-rows.jsonl"), "utf8").trim().split("\n").map(JSON.parse);
    assert(peerRows.slice(2).every((row) => row.origin_device_uuid === peer));
    checks++;

    // A2a is fail-closed: a missing capability key/nonzero response, the
    // wrong top-level origin, or one wrongly attributed row refuses before
    // any result can masquerade as target evidence.
    process.env.SIM_PEER_FAIL = "1";
    await assert.rejects(
      collect(parseConfig({ ...peerBase, "target-peer-audit": true, tag: "sim-peer-keyless" })),
      /peer audit .* failed .*no capability key/,
    );
    delete process.env.SIM_PEER_FAIL;
    process.env.SIM_PEER_ORIGIN = own;
    await assert.rejects(
      collect(parseConfig({ ...peerBase, "target-peer-audit": true, tag: "sim-peer-origin" })),
      /peer audit origin .* expected target/,
    );
    delete process.env.SIM_PEER_ORIGIN;
    process.env.SIM_ENTRY_ORIGIN = own;
    await assert.rejects(
      collect(parseConfig({ ...peerBase, "target-peer-audit": true, tag: "sim-peer-entry-origin" })),
      /peer audit entry 1 origin .* expected target/,
    );
    delete process.env.SIM_ENTRY_ORIGIN;
    checks++;

    assert.throws(
      () => parseConfig({ ...base, "target-peer-audit": true }),
      /--target-peer-audit is exclusive/,
    );
    assert.throws(
      () => parseConfig(peerBase),
      /without --target-peer-audit.*all required/,
    );
    const parsedPeerFlag = parseCliOptions([
      "--alias", peerBase.alias,
      "--peer-uuid", peerBase["peer-uuid"],
      "--own-uuid", peerBase["own-uuid"],
      "--test-client", peerBase["test-client"],
      "--state-dir", peerBase["state-dir"],
      "--target-peer-audit",
      "--expect-path", peerBase["expect-path"],
      "--relay", peerBase.relay,
      "--out-dir", peerBase["out-dir"],
      "--tag", peerBase.tag,
    ]);
    assert.equal(parseConfig(parsedPeerFlag).targetAuditTransport, "peer-audit");
    checks++;

    // A capped post-run page cannot establish that the expected pair is the
    // whole run. It must refuse instead of filtering a convenient pair out
    // of an incomplete prefix.
    process.env.SIM_FULL_PAGE = "1";
    assert.throws(
      () => rowsSince(
        { testClient: join(bin, "fake-test-client"), stateDir: "/tmp/sim-state", limit: 2 },
        500,
        "dialed",
        peer,
      ),
      /full 2-row page; completeness is unknown/,
    );
    delete process.env.SIM_FULL_PAGE;
    checks++;

    // A target can end an answer before the limit. `more` says so: the
    // bookmark reads on to the last row, and the post-run read refuses.
    const peerSpec = {
      testClient: join(bin, "fake-test-client"),
      stateDir: "/tmp/sim-state",
      peerDeviceUuid: peer,
      limit: 100,
    };
    const newest = lastSequence(peerSpec);
    process.env.SIM_ONE_ROW_ANSWERS = "1";
    assert.equal(lastSequence(peerSpec), newest);
    assert.throws(() => rowsSince(peerSpec, null, "dialed", peer), /more rows follow/);
    delete process.env.SIM_ONE_ROW_ANSWERS;
    checks++;

    // The served rows are the path proof: rows that say direct refuse a relay
    // expectation. Tag 98 says relay so the settle passes; the rows disagree.
    process.env.SIM_PEER_PATH = "relay";
    await assert.rejects(collect(parseConfig({ ...base, "expect-path": "relay", tag: "sim2" })), /dialed control row: path_kind "direct", expected "relay"/);
    delete process.env.SIM_PEER_PATH;
    checks++;

    // The two ends must agree on the tallies (the join is by bytes, not by faith).
    process.env.SIM_UP_SKEW = "1";
    await assert.rejects(collect(parseConfig({ ...base, tag: "sim3" })), /two ends disagree on the byte tallies/);
    delete process.env.SIM_UP_SKEW;
    checks++;

    // tag 98 renders `up | degraded | gone`; the pre-2.4 `connected` this shim
    // used to fake must never settle, and the timeout names what it saw.
    process.env.SIM_PRESENCE = "connected";
    await assert.rejects(
      collect(parseConfig({ ...base, tag: "sim-connected", "settle-timeout-s": "1" })),
      /did not settle within 1 s .*last seen "connected" on tag 98/,
    );
    delete process.env.SIM_PRESENCE;
    rmSync(join(state, "marker"), { force: true }); // the refused run never consumed its restart
    checks++;

    // Presence alone is not ready: `up` on a relay path never settles a direct
    // cohort (the S3 race), and the timeout names the path it saw.
    process.env.SIM_PEER_PATH = "relay";
    await assert.rejects(
      collect(parseConfig({ ...base, tag: "sim-relay-path", "settle-timeout-s": "1" })),
      /did not settle within 1 s .*last seen "up" on tag 98 with path "relay"; ready means "up" on "direct"/,
    );
    delete process.env.SIM_PEER_PATH;
    rmSync(join(state, "marker"), { force: true }); // the refused run never consumed its restart
    checks++;

    // Without a restart the control is whatever the cache gives — recorded, not asserted.
    const warm = await collect(parseConfig({ ...base, tag: "sim4", "restart-cmd": undefined }));
    assert.equal(warm.control_dial_kind, "warm");
    assert.equal(warm.restart_settle_ms, null);
    checks++;

    assert.throws(() => marginal(1501, 1500, 10), /below the zero-input control/);
    assert.equal(marginal(1000, 1500, 10), 50);
    assert.throws(() => parseConfig({ ...base, relay: "https://x" }), /never a URL/);
    assert.throws(() => parseConfig({ ...base, samples: "5" }), /--samples/);
    checks++;

    process.stdout.write(`${NAME} self-test: ${checks} checks, OK\n`);
  } finally {
    process.env.PATH = previousPath;
    rmSync(dir, { recursive: true, force: true });
  }
}

async function main() {
  const options = parseCliOptions(process.argv.slice(2));
  if (options["self-test"]) {
    requireOptions(options, ["self-test"]);
    await runSelfTest();
    return;
  }
  const rec = await collect(parseConfig(options));
  process.stdout.write(
    `${NAME}: ${rec.tag} (${rec.expect_path}): RTT median ${rec.rtt.median_ms} ms p95 ${rec.rtt.p95_ms} ms over ${rec.keystrokes} keystrokes; ` +
      `fixed ${rec.zero_input_control_bytes_up}/${rec.zero_input_control_bytes_down} B, marginal ${rec.marginal_bytes_per_keystroke_up}/${rec.marginal_bytes_per_keystroke_down} B per keystroke; ` +
      `served path ${rec.served_path_kinds.join(",")} -> ${join(options["out-dir"], rec.tag)}-g6.json\n`,
  );
}

if (process.argv[1] != null && fileURLToPath(import.meta.url) === process.argv[1]) {
  runMainAsync(NAME, main);
}
