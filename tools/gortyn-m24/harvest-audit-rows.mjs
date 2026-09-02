#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/2.4 — harvest one audit kind's rows from a seat into JSONL.
//
// The real-fleet evidence (the ceremony read-backs, the ssh flow rows whose
// `dial_kind` / `path_kind` are the observable proofs) is read THROUGH
// `proxenos-test-client query-audit`, locally or over `ssh <target>` for a
// remote seat. The rows come back decoded field by field (gortyn/2.4 C1);
// a test-client that still answers `{"raw_payload_bytes": N}` for the kind
// is REFUSED by name rather than harvested — the row would be unreadable
// and the run would look complete.
//
//   harvest-audit-rows.mjs --test-client PATH --state-dir DIR --kind KIND
//                          --out FILE [--ssh TARGET] [--since-iso ISO]
//                          [--since-seq N] [--limit N] [--min-rows N]
//   harvest-audit-rows.mjs --self-test
//
// `query-audit` prints OLDEST rows first and `--since-seq` is `sequence >
// N`; `--limit` defaults to the server's own cap (10000). `--since-iso`
// keeps rows whose `timestamp` >= ISO. Fewer than `--min-rows` (default 1)
// rows is a refusal: an empty harvest is a finding to surface, not a file.
// Every value that reaches a remote shell is one word (`shellWord`).

import assert from "node:assert/strict";
import { chmodSync, mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import {
  assertIso,
  parseOptions,
  positiveInteger,
  readJsonl,
  requireOptions,
  runArgv,
  runMain,
  shellWord,
  writeJsonl,
} from "./common.mjs";

const NAME = "harvest-audit-rows";

/** The argv the test-client is invoked with (local) or joined for a remote shell. */
export function queryArgv({ testClient, stateDir, kind, limit, sinceSeq }) {
  const argv = [testClient, "--state-dir", stateDir, "query-audit", "--kind", kind, "--limit", String(limit)];
  if (sinceSeq != null) argv.push("--since", String(sinceSeq));
  return argv;
}

/** Runs the query, locally or over ssh, and returns the decoded entries. */
export function fetchRows(spec, { ssh = null, env } = {}) {
  const argv = queryArgv(spec);
  let result;
  if (ssh == null) {
    result = runArgv(argv, { env });
  } else {
    // Every word is `shellWord`-checked at parse time, so the remote login
    // shell re-parses exactly this command.
    result = runArgv(["ssh", "-o", "BatchMode=yes", ssh, argv.join(" ")], { env });
  }
  if (result.status !== 0) {
    throw new Error(
      `query-audit failed (${ssh == null ? "local" : `over ssh ${ssh}`}, status ${result.status}): ${result.stderr.trim()}`,
    );
  }
  let entries;
  try {
    entries = JSON.parse(result.stdout);
  } catch (error) {
    throw new Error(`query-audit did not print a JSON array: ${error.message}`);
  }
  if (!Array.isArray(entries)) throw new Error("query-audit did not print a JSON array");
  return entries;
}

/**
 * The NEWEST sequence of `kind` on the seat — the bookmark a collector takes
 * before its run so the post-run harvest sees only its own rows.
 *
 * `query-audit` orders `sequence ASC` and the daemon caps a page at its own
 * limit (10 000), so the last row of ONE query is the 10 000th-OLDEST once
 * the kind has more rows than that. A bookmark from the distant past makes
 * the post-run harvest return thousands of historical rows, and the strict
 * count joins then refuse every run with a message that indicts the dial
 * rather than the bookmark. Page forward until a short page proves the end.
 */
export function latestSequence(spec, { ssh = null, env } = {}) {
  let since = spec.sinceSeq ?? null;
  let last = since ?? 0;
  for (;;) {
    const page = selectRows(
      fetchRows({ ...spec, sinceSeq: since }, { ssh, env }),
      { kind: spec.kind, minRows: 0, testClient: spec.testClient },
    );
    assert(
      page.length <= spec.limit,
      `query-audit returned ${page.length} rows, more than its requested --limit ${spec.limit}`,
    );
    if (page.length === 0) return last;
    if (since != null && page[0].sequence <= since) {
      throw new Error(
        `query-audit pagination did not advance past --since ${since} (first sequence ${page[0].sequence})`,
      );
    }
    const newest = page[page.length - 1].sequence;
    last = newest;
    if (page.length < spec.limit) return last;
    since = last;
  }
}

/** The rows in sequence order, decoded, refused when the client cannot decode the kind. */
export function selectRows(entries, { kind, sinceIso = null, minRows = 1, testClient }) {
  const sinceMs = sinceIso == null ? null : Date.parse(assertIso(sinceIso, "--since-iso"));
  const rows = [];
  for (const e of entries) {
    if (e == null || typeof e !== "object" || !Number.isSafeInteger(e.sequence) || e.sequence < 0) {
      throw new Error(`malformed audit entry: ${JSON.stringify(e)}`);
    }
    const timestampMs = Date.parse(assertIso(e.timestamp, `entry ${e.sequence} timestamp`));
    if (e.event_kind !== kind) throw new Error(`entry ${e.sequence} is ${e.event_kind}, not ${kind}`);
    if (e.payload == null || typeof e.payload !== "object") {
      throw new Error(`entry ${e.sequence} has no decoded payload`);
    }
    if (Object.hasOwn(e.payload, "raw_payload_bytes")) {
      throw new Error(
        `the test-client at ${testClient} does not decode ${kind} (entry ${e.sequence} is a raw_payload_bytes stub): ` +
          "a gortyn/2.4 C1 build is required on this seat",
      );
    }
    if (sinceMs != null && timestampMs < sinceMs) continue;
    rows.push(e);
  }
  for (let i = 1; i < rows.length; i++) {
    if (rows[i].sequence <= rows[i - 1].sequence) {
      throw new Error(`rows are not in ascending sequence order at ${rows[i - 1].sequence} -> ${rows[i].sequence}`);
    }
  }
  if (rows.length < minRows) {
    throw new Error(`harvested ${rows.length} ${kind} row(s), fewer than --min-rows ${minRows}`);
  }
  return rows;
}

function parseSpec(options) {
  requireOptions(
    options,
    ["test-client", "state-dir", "kind", "out"],
    ["ssh", "since-iso", "since-seq", "limit", "min-rows"],
  );
  const spec = {
    testClient: shellWord(options["test-client"], "--test-client"),
    stateDir: shellWord(options["state-dir"], "--state-dir"),
    kind: shellWord(options.kind, "--kind"),
    limit: Object.hasOwn(options, "limit") ? positiveInteger(options.limit, 1, "--limit") : 10000,
    sinceSeq: Object.hasOwn(options, "since-seq") ? positiveInteger(options["since-seq"], 0, "--since-seq") : null,
  };
  const ssh = Object.hasOwn(options, "ssh") ? shellWord(options.ssh, "--ssh") : null;
  const sinceIso = Object.hasOwn(options, "since-iso") ? assertIso(options["since-iso"], "--since-iso") : null;
  const minRows = Object.hasOwn(options, "min-rows") ? positiveInteger(options["min-rows"], 0, "--min-rows") : 1;
  return { spec, ssh, sinceIso, minRows, out: options.out };
}

export function harvest(options, { env } = {}) {
  const { spec, ssh, sinceIso, minRows, out } = parseSpec(options);
  const entries = fetchRows(spec, { ssh, env });
  const rows = selectRows(entries, { kind: spec.kind, sinceIso, minRows, testClient: spec.testClient });
  writeJsonl(out, rows);
  const span = rows.length ? `seq ${rows[0].sequence}..${rows[rows.length - 1].sequence}` : "no rows";
  return `${NAME}: ${rows.length} ${spec.kind} row(s) (${span}) -> ${out}`;
}

// ---- self-test: a fake test-client (and a fake ssh) on a temp PATH ----
function runSelfTest() {
  const dir = mkdtempSync(join(tmpdir(), "harvest-self-test."));
  let checks = 0;
  try {
    const bin = join(dir, "bin");
    mkdirSync(bin);
    const canned = [
      { id: "a", sequence: 10, timestamp: "2026-08-27T10:00:00.000Z", event_kind: "ssh.stream_closed",
        actor_user: null, payload: { direction: "dialed", dial_kind: "cold", path_kind: "direct", bytes_up: 0, bytes_down: 32 } },
      { id: "b", sequence: 11, timestamp: "2026-08-27T10:00:05.000Z", event_kind: "ssh.stream_closed",
        actor_user: null, payload: { direction: "dialed", dial_kind: "warm", path_kind: "direct", bytes_up: 0, bytes_down: 32 } },
    ];
    const fake = join(bin, "fake-test-client");
    // Records its argv, then prints the canned array; `--since N` filters it.
    writeFileSync(
      fake,
      `#!/usr/bin/env bash
printf '%s\\n' "$*" >> "${dir}/argv.log"
since=""
while [[ $# -gt 0 ]]; do case "$1" in --since) since="$2"; shift 2 ;; *) shift ;; esac; done
node -e '
const rows = ${JSON.stringify(canned)};
const since = process.argv[1] === "" ? -1 : Number(process.argv[1]);
process.stdout.write(JSON.stringify(rows.filter(r => r.sequence > since)));
' "$since"
`,
    );
    chmodSync(fake, 0o755);
    const out = join(dir, "rows.jsonl");
    const base = { "test-client": fake, "state-dir": "/tmp/state", kind: "ssh.stream_closed", out };

    const line = harvest(base);
    assert.match(line, /2 ssh\.stream_closed row\(s\) \(seq 10\.\.11\)/);
    assert.deepEqual(readJsonl(out).map((r) => r.payload.dial_kind), ["cold", "warm"]);
    checks++;

    // `--since-seq` reaches the client; `--since-iso` filters here.
    harvest({ ...base, "since-seq": "10" });
    assert.deepEqual(readJsonl(out).map((r) => r.sequence), [11]);
    assert.match(readFileSync(join(dir, "argv.log"), "utf8"), /--since 10/);
    harvest({ ...base, "since-iso": "2026-08-27T10:00:01Z" });
    assert.deepEqual(readJsonl(out).map((r) => r.sequence), [11]);
    checks++;

    // Fewer rows than --min-rows is a refusal, and an empty harvest is one by default.
    assert.throws(() => harvest({ ...base, "since-seq": "99" }), /fewer than --min-rows 1/);
    assert.throws(() => harvest({ ...base, "since-seq": "11", "min-rows": "2" }), /fewer than --min-rows 2/);
    checks++;

    // A pre-C1 client (a raw_payload_bytes stub) is refused by name.
    const stub = join(bin, "stub-test-client");
    writeFileSync(
      stub,
      `#!/usr/bin/env bash
printf '%s\\n' '[{"id":"c","sequence":12,"timestamp":"2026-08-27T10:00:09.000Z","event_kind":"ssh.stream_closed","payload":{"raw_payload_bytes":41}}]'
`,
    );
    chmodSync(stub, 0o755);
    assert.throws(() => harvest({ ...base, "test-client": stub }), /does not decode ssh\.stream_closed .*C1 build/);
    checks++;

    // `latestSequence` pages. The client below holds MORE rows than the
    // limit and, like the daemon, answers `sequence ASC` truncated to it —
    // so a single query's last row is an OLD sequence, not the newest. The
    // limits below straddle the row count: reading one page answers 2 (or
    // 4), paging answers 6.
    const many = Array.from({ length: 6 }, (_, i) => ({
      ...canned[0], id: `p${i}`, sequence: i + 1, timestamp: `2026-08-27T10:0${i}:00.000Z`,
    }));
    const paging = join(bin, "paging-test-client");
    writeFileSync(
      paging,
      `#!/usr/bin/env bash
since=""; limit=""
while [[ $# -gt 0 ]]; do case "$1" in --since) since="$2"; shift 2 ;; --limit) limit="$2"; shift 2 ;; *) shift ;; esac; done
node -e '
const rows = ${JSON.stringify(many)};
const since = process.argv[1] === "" ? -1 : Number(process.argv[1]);
const limit = Number(process.argv[2]);
process.stdout.write(JSON.stringify(rows.filter(r => r.sequence > since).slice(0, limit)));
' "$since" "$limit"
`,
    );
    chmodSync(paging, 0o755);
    const spec = { testClient: paging, stateDir: "/tmp/state", kind: "ssh.stream_closed" };
    assert.equal(latestSequence({ ...spec, limit: 2 }), 6, "a limit below the row count must page to the newest");
    assert.equal(latestSequence({ ...spec, limit: 4 }), 6, "a limit that straddles the row count must page");
    assert.equal(latestSequence({ ...spec, limit: 10 }), 6, "a single short page ends it");
    // A client that ignores --since answers a full page forever. Returning
    // the previous bookmark would silently accept an incomplete traversal.
    const stuck = join(bin, "stuck-test-client");
    writeFileSync(stuck, `#!/usr/bin/env bash\nprintf '%s\\n' '${JSON.stringify(canned)}'\n`);
    chmodSync(stuck, 0o755);
    assert.throws(
      () => latestSequence({ testClient: stuck, stateDir: "/tmp/state", kind: "ssh.stream_closed", limit: 2 }),
      /pagination did not advance past --since 11/,
    );
    checks++;

    // Timestamp filtering is a bound only after every row carries the audit
    // chain's strict RFC 3339 UTC shape. An invalid timestamp used to parse
    // as NaN and survive both sides of the comparison.
    assert.throws(
      () => selectRows([{ ...canned[0], timestamp: "not-a-timestamp" }], {
        kind: "ssh.stream_closed", sinceIso: "2026-08-27T10:00:00Z", testClient: fake,
      }),
      /entry 10 timestamp must be an RFC 3339 UTC timestamp ending in Z/,
    );
    assert.throws(
      () => selectRows(canned, { kind: "ssh.stream_closed", sinceIso: "yesterday", testClient: fake }),
      /--since-iso must be an RFC 3339 UTC timestamp ending in Z/,
    );
    assert.throws(
      () => selectRows([{ ...canned[0], timestamp: "2026-02-31T10:00:00Z" }], {
        kind: "ssh.stream_closed", testClient: fake,
      }),
      /entry 10 timestamp is not a real timestamp/,
    );
    const highPrecision = "2024-02-29T10:00:00.123456789Z";
    assert.equal(
      selectRows([{ ...canned[0], timestamp: highPrecision }], {
        kind: "ssh.stream_closed", testClient: fake,
      })[0].timestamp,
      highPrecision,
      "valid leap days and sub-millisecond precision remain intact",
    );
    checks++;

    // The remote path: a fake `ssh` on PATH records the target + the one-word command.
    const fakeSsh = join(bin, "ssh");
    writeFileSync(
      fakeSsh,
      `#!/usr/bin/env bash
printf '%s\\n' "$*" >> "${dir}/ssh.log"
exec "${fake}" $4
`,
    );
    chmodSync(fakeSsh, 0o755);
    const env = { ...process.env, PATH: `${bin}:${process.env.PATH}` };
    harvest({ ...base, ssh: "odin-dev", "test-client": "~/.proxenos/selfhost/bin/test-client", "state-dir": "~/.proxenos/selfhost/state" }, { env });
    const sshLog = readFileSync(join(dir, "ssh.log"), "utf8");
    assert.match(sshLog, /^-o BatchMode=yes odin-dev ~\/\.proxenos\/selfhost\/bin\/test-client --state-dir ~\/\.proxenos\/selfhost\/state query-audit --kind ssh\.stream_closed --limit 10000$/m);
    checks++;

    // Anything a remote shell would re-parse is refused before any spawn.
    assert.throws(() => harvest({ ...base, ssh: "odin;true" }), /--ssh must match/);
    assert.throws(() => harvest({ ...base, "state-dir": "/tmp/has space" }), /--state-dir must match/);
    assert.throws(() => harvest({ ...base, "since-iso": "yesterday" }), /RFC 3339/);
    checks++;

    // A failing client or a non-array answer is a refusal, never an empty file.
    const failing = join(bin, "failing-test-client");
    writeFileSync(failing, "#!/usr/bin/env bash\necho 'no daemon' >&2; exit 1\n");
    chmodSync(failing, 0o755);
    assert.throws(() => harvest({ ...base, "test-client": failing }), /query-audit failed .*status 1.*no daemon/);
    const junk = join(bin, "junk-test-client");
    writeFileSync(junk, "#!/usr/bin/env bash\necho '{\"not\":\"an array\"}'\n");
    chmodSync(junk, 0o755);
    assert.throws(() => harvest({ ...base, "test-client": junk }), /did not print a JSON array/);
    checks++;

    process.stdout.write(`${NAME} self-test: ${checks} checks, OK\n`);
  } finally {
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
  process.stdout.write(`${harvest(options)}\n`);
}

if (process.argv[1] != null && fileURLToPath(import.meta.url) === process.argv[1]) {
  runMain(NAME, main);
}
