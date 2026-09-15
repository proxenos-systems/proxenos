#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/3.4 S9b — the paged, ALL-KINDS audit harvest of one seat.
//
// The M3.4 legs are judged by chain order across kinds (`joins.mjs`), so
// a seat's log is read ONCE over a contiguous sequence range with no kind
// filter — the m24 tool (`tools/gortyn-m24/harvest-audit-rows.mjs`) takes
// one kind per query and never pages, which cannot produce that. Every
// page is `proxenos-test-client query-audit --kind "" --limit L --since
// <last sequence>` (`--since` is exclusive; the server caps a page at
// 10 000 rows and answers oldest first), locally or over `ssh <target>`.
// Paging stops on a SHORT page (fewer rows than `--limit`): the log was
// drained up to that query. It cannot stop on an empty page — each query
// opens its own session, and a session APPENDS rows of its own
// (`session.opened`, the seven `capability.issued`, the `capability.checked`
// of the read, `session.closed`), so the tail never empties and an
// empty-page rule loops forever, inflating the log it reads (S9b's dry run
// found this the hard way: two runaway readers wrote 10 000+ rows). The
// harvest's last page therefore carries the reader's OWN first rows — a
// documented property, filtered by no one. `--max-pages` (default 1 000 —
// ten million rows at the server cap) is the backstop. The pages must be
// strictly ascending and contiguous (a gap is a refusal — a row the daemon
// assigned and the harvest did not see), every m34 kind must decode (a
// `raw_payload_bytes` stub is a pre-S9a test-client, refused by name), and
// fewer than `--min-rows` rows is a refusal: an empty harvest is a finding
// to surface, not a file.
//
//   harvest-m34.mjs --test-client PATH --state-dir DIR --since SEQ --out FILE
//                   [--ssh TARGET] [--until SEQ] [--limit N] [--min-rows N]
//                   [--max-pages N]
//   harvest-m34.mjs --self-test
//
// `--until` keeps rows with `sequence <= SEQ` (inclusive) and stops paging
// once passed — the shape a leg's collection uses (the window around one
// sandbox), never the whole log. Every value that reaches a remote shell is
// one word (`shellWord`).

import assert from "node:assert/strict";
import { chmodSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import {
  parseOptions, positiveInteger, readJsonl, requireOptions, runArgv, runMain, shellWord, writeJsonl,
} from "../gortyn-m24/common.mjs";
import { M34_KINDS, orderedRows } from "./joins.mjs";

const NAME = "harvest-m34";
const SERVER_PAGE_CAP = 10_000;

/** The argv of one page (local) or joined for a remote login shell. */
export function pageArgv({ testClient, stateDir, limit, since }) {
  return [testClient, "--state-dir", stateDir, "query-audit", "--kind", "", "--limit", String(limit), "--since", String(since)];
}

function fetchPage(spec, since, { ssh = null, env } = {}) {
  const argv = pageArgv({ ...spec, since });
  let result;
  if (ssh == null) {
    result = runArgv(argv, { env });
  } else {
    // `--kind ""` must survive the remote shell's re-parse: it is the ONE
    // empty word, quoted; everything else passed `shellWord`.
    const remote = argv.map((w) => (w === "" ? "''" : w)).join(" ");
    result = runArgv(["ssh", "-o", "BatchMode=yes", ssh, remote], { env });
  }
  if (result.status !== 0) {
    throw new Error(`query-audit failed (${ssh == null ? "local" : `over ssh ${ssh}`}, since ${since}, status ${result.status}): ${result.stderr.trim()}`);
  }
  let entries;
  try { entries = JSON.parse(result.stdout); } catch (e) { throw new Error(`query-audit did not print a JSON array: ${e.message}`); }
  if (!Array.isArray(entries)) throw new Error("query-audit did not print a JSON array");
  return entries;
}

/** Every row of `(since, until]` in one array, paged until a SHORT page. */
export function harvestRows(spec, { ssh = null, env, until = null, maxPages = 1000 } = {}) {
  const rows = [];
  let since = spec.since;
  let pages = 0;
  for (;;) {
    assert(pages < maxPages, `${pages} pages and the log is still not drained — --max-pages ${maxPages} reached (a reader that never sees a short page inflates the log it reads)`);
    const page = fetchPage(spec, since, { ssh, env });
    pages++;
    assert(page.length <= spec.limit, `page ${pages} carries ${page.length} rows, more than --limit ${spec.limit}`);
    for (const e of page) {
      assert(Number.isSafeInteger(e.sequence), `a row without a sequence: ${JSON.stringify(e).slice(0, 120)}`);
      assert(e.sequence > since, `pagination did not advance past --since ${since} (row ${e.sequence})`);
      assert(e.sequence === since + 1, `sequence gap: expected ${since + 1} after ${since}, got ${e.sequence}`);
      since = e.sequence;
      if (until != null && e.sequence > until) return { rows, pages };
      rows.push(e);
    }
    if (page.length < spec.limit) break;
    if (until != null && since >= until) break;
  }
  return { rows, pages };
}

/** The rows the validator can read: every m34 kind decoded field by field. */
export function checkDecoded(rows) {
  for (const r of rows) {
    if (!M34_KINDS.includes(r.event_kind)) continue;
    assert(!(r.payload && Object.hasOwn(r.payload, "raw_payload_bytes")), `row ${r.sequence} (${r.event_kind}) is a length-only stub: the test-client predates the m34 decoders (S9a 0094302e)`);
  }
  orderedRows(rows.map((r) => ({ sequence: r.sequence, event_kind: r.event_kind, payload: r.payload ?? {} })));
}

function parseSpec(options) {
  requireOptions(options, ["test-client", "state-dir", "since", "out"], ["ssh", "until", "limit", "min-rows", "max-pages"]);
  const limit = options.limit == null ? SERVER_PAGE_CAP : positiveInteger(options.limit, 1, "--limit");
  assert(limit <= SERVER_PAGE_CAP, `--limit must be <= the server cap ${SERVER_PAGE_CAP}`);
  return {
    spec: {
      testClient: shellWord(options["test-client"], "--test-client"),
      stateDir: shellWord(options["state-dir"], "--state-dir"),
      since: positiveInteger(options.since, 0, "--since"),
      limit,
    },
    out: options.out,
    ssh: options.ssh == null ? null : shellWord(options.ssh, "--ssh"),
    until: options.until == null ? null : positiveInteger(options.until, 1, "--until"),
    minRows: options["min-rows"] == null ? 1 : positiveInteger(options["min-rows"], 0, "--min-rows"),
    maxPages: options["max-pages"] == null ? 1000 : positiveInteger(options["max-pages"], 1, "--max-pages"),
  };
}

export function harvest(options, { env } = {}) {
  const { spec, out, ssh, until, minRows, maxPages } = parseSpec(options);
  const { rows, pages } = harvestRows(spec, { ssh, env, until, maxPages });
  checkDecoded(rows);
  assert(rows.length >= minRows, `harvested ${rows.length} rows, fewer than --min-rows ${minRows}: an empty harvest is a finding, not a file`);
  writeJsonl(out, rows);
  const first = rows[0]?.sequence ?? null;
  const last = rows.at(-1)?.sequence ?? null;
  process.stderr.write(`${NAME}: ${rows.length} rows (${first}..${last}) over ${pages} page(s) → ${out}\n`);
  return { rows: rows.length, first, last, pages };
}

// --- self-test --------------------------------------------------------------

function selfTest() {
  let checks = 0;
  const root = mkdtempSync(join(tmpdir(), "m34-harvest-"));
  const bin = join(root, "bin");
  const stateDir = join(root, "state");
  const shim = (name, body) => {
    const p = join(bin, name);
    writeFileSync(p, `#!/bin/sh\n${body}\n`);
    chmodSync(p, 0o755);
    return p;
  };
  mkdirSync(bin);
  mkdirSync(stateDir);

  // A canned 7-row log served in pages of 3 by `--since`: rows 1..7, then
  // the empty page. The shim asserts the argv shape the real client takes.
  const canned = shim("client", `
set -e
[ "$1" = "--state-dir" ] || { echo "bad argv: $*" >&2; exit 9; }
[ "$3" = "query-audit" ] && [ "$4" = "--kind" ] && [ "$5" = "" ] && [ "$6" = "--limit" ] && [ "$8" = "--since" ] || { echo "bad argv: $*" >&2; exit 9; }
since="$9"; limit="$7"
printf '['
n=0; s=$((since+1))
while [ $s -le 7 ] && [ $n -lt $limit ]; do
  [ $n -gt 0 ] && printf ','
  kind=agent.request; [ $s -eq 4 ] && kind=grant.allowed
  printf '{"sequence":%d,"event_kind":"%s","payload":{"sandbox_id":"sb"}}' "$s" "$kind"
  n=$((n+1)); s=$((s+1))
done
printf ']'
`);
  const out = join(root, "out.jsonl");
  const r = harvest({ "test-client": canned, "state-dir": stateDir, since: "0", out, limit: "3" });
  assert.deepEqual(r, { rows: 7, first: 1, last: 7, pages: 3 }); checks++;
  assert.equal(readJsonl(out).length, 7); checks++;
  const r2 = harvest({ "test-client": canned, "state-dir": stateDir, since: "2", out, limit: "3", until: "5" });
  assert.deepEqual([r2.first, r2.last, r2.rows], [3, 5, 3]); checks++;
  assert.throws(() => harvest({ "test-client": canned, "state-dir": stateDir, since: "7", out }), /fewer than --min-rows 1/); checks++;
  assert.equal(harvest({ "test-client": canned, "state-dir": stateDir, since: "7", out, "min-rows": "0" }).rows, 0); checks++;

  // A stub payload for an m34 kind is refused by name.
  const stub = shim("stub", `[ "$9" = "0" ] && printf '[{"sequence":1,"event_kind":"grant.allowed","payload":{"raw_payload_bytes":12}}]' || printf '[]'`);
  assert.throws(() => harvest({ "test-client": stub, "state-dir": stateDir, since: "0", out }), /length-only stub/); checks++;

  // A client that ignores --since (the same page forever) is refused, not looped.
  const stuck = shim("stuck", `printf '[{"sequence":1,"event_kind":"x","payload":{}}]'`);
  assert.throws(() => harvest({ "test-client": stuck, "state-dir": stateDir, since: "1", out }), /did not advance/); checks++;
  // The reader's-own-rows shape: every query appends rows, so a full page is
  // ALWAYS followed by more — the short-page rule ends it, an empty-page rule
  // never would. This client answers exactly --limit rows after any --since
  // for 5 queries, then a short one; the harvest must stop there.
  const calls = join(root, "calls");
  const endless = shim("endless", `since="$9"; limit="$7"; n=$((since+1)); c=$(cat "${calls}" 2>/dev/null || echo 0); echo $((c+1)) > "${calls}"; printf '['; i=0; want=$limit; [ "$c" -ge 5 ] && want=1; while [ $i -lt $want ]; do [ $i -gt 0 ] && printf ','; printf '{"sequence":%d,"event_kind":"session.opened","payload":{}}' $((n+i)); i=$((i+1)); done; printf ']'`);
  const r3 = harvest({ "test-client": endless, "state-dir": stateDir, since: "0", out, limit: "4" });
  assert.deepEqual([r3.pages, r3.rows, r3.last], [6, 21, 21]); checks++;
  writeFileSync(calls, "0");
  assert.throws(() => harvest({ "test-client": endless, "state-dir": stateDir, since: "0", out, limit: "4", "max-pages": "3" }), /--max-pages 3 reached/); checks++;
  // A gap in the sequence is a refusal.
  const gap = shim("gap", `[ "$9" = "0" ] && printf '[{"sequence":1,"event_kind":"x","payload":{}},{"sequence":3,"event_kind":"x","payload":{}}]' || printf '[]'`);
  assert.throws(() => harvest({ "test-client": gap, "state-dir": stateDir, since: "0", out }), /sequence gap/); checks++;
  // A failing client's stderr is surfaced.
  const failing = shim("failing", `echo "connect: refused" >&2; exit 3`);
  assert.throws(() => harvest({ "test-client": failing, "state-dir": stateDir, since: "0", out }), /status 3.*connect: refused/s); checks++;
  // Junk is not a JSON array.
  const junk = shim("junk", `printf 'nope'`);
  assert.throws(() => harvest({ "test-client": junk, "state-dir": stateDir, since: "0", out }), /JSON array/); checks++;

  // The remote form: a fake ssh on PATH records the one command line it
  // was handed; the empty kind travels as ''.
  const fakeSsh = shim("ssh", `printf '%s\\n' "$*" > "${join(root, "ssh.argv")}"; printf '[]'`);
  void fakeSsh;
  const env = { ...process.env, PATH: `${bin}:${process.env.PATH}` };
  assert.equal(harvest({ "test-client": "~/x/test-client", "state-dir": "~/x/state", since: "41", out, "min-rows": "0", ssh: "odin-dev" }, { env }).rows, 0); checks++;
  assert.equal(readFileSync(join(root, "ssh.argv"), "utf8").trim(), `-o BatchMode=yes odin-dev ~/x/test-client --state-dir ~/x/state query-audit --kind '' --limit 10000 --since 41`); checks++;
  assert.throws(() => harvest({ "test-client": "a b", "state-dir": stateDir, since: "0", out }), /--test-client must match/); checks++;
  assert.throws(() => harvest({ "test-client": canned, "state-dir": stateDir, since: "0", out, limit: "20000" }), /server cap/); checks++;
  assert.throws(() => harvest({ "test-client": canned, "state-dir": stateDir, since: "0", out, bogus: "1" }), /unknown option/); checks++;

  rmSync(root, { recursive: true, force: true });
  console.log(`${NAME} self-test: ${checks} checks, OK`);
}

const isMain = process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1];
if (isMain) {
  runMain(NAME, () => {
    const options = parseOptions(process.argv.slice(2));
    if (options["self-test"]) { selfTest(); return 0; }
    harvest(options);
    return 0;
  });
}
