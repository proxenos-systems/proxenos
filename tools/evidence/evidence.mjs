#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// tools/evidence — referenced evidence records: build them, check them, read
// them. The record grammar and the registry format are normative in README.md.
//
// A referenced record does not COPY its PRD's close texts, it INDEXES them:
// each criterion is `{id, expected, close_text_line, pass, status}` and
// `criteria_source` pins the `{file, rev}` the line numbers are true in. The
// copied form was 80% verbatim PRD prose about things the gate already checks;
// the part that earns the file — the tree pin, the CI run, the measured
// numbers — was the other fifth. The cost paid deliberately: a line number is
// only stable because the record pins a rev, so everything here reads the PRD
// with `git show <rev>:<file>` and NEVER from the working tree.
//
//   node tools/evidence/evidence.mjs build --record M4.4 --rev <sha> --base stub.json
//        [--scrape-splices] [--note "<sentence>"] > docs/prds/gortyn/results/M4.4.jsonl
//   node tools/evidence/evidence.mjs validate              # CI: docs-tracker; the pre-push `evidence` lane
//   node tools/evidence/evidence.mjs resolve M4.2 SR-1     # print the close text a criterion points at
//   node tools/evidence/evidence.mjs touched <base> [<head>] # CI: docs-tracker on PRs; a cited pin edited needs `Re-verified:`
//   node tools/evidence/evidence.mjs verdicts --record T9v [--root <abs worktree>] [--from <dir>]... [--home <dir>]... [--out <file>]
//        # each cited run's verdict beside its record; `validate` checks it is there
//   node tools/evidence/evidence.mjs census [<head>]       # once: t9/75's census of pins cited in closed docs
//   node tools/evidence/evidence.mjs archive-hash DIR [--manifest]   # a raw capture's digest, for derivation.raw_archive
//   node tools/evidence/evidence.mjs archive-verify DIR --record NAME --label LABEL
//   node tools/evidence/evidence.mjs --self-test           # hermetic
//
// `build` derives what is MECHANICAL (the criteria, their lines, the splice
// ids) and refuses to invent what is a judgement: every other field comes
// verbatim, in order, from `--base` — the existing record when re-emitting
// one, an author-written stub for a new one.
//
// Exit 0 on success, 1 on a failed check (a missing or incomplete registry
// included), 2 on a usage error or an instrument gap (a shallow clone cannot
// resolve a rev — that is never a pass).
// Zero-dependency; node >= 18 and git.

import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { closeSync, existsSync, lstatSync, mkdirSync, mkdtempSync, openSync, readFileSync, readSync, readdirSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { basename, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { SCOPES } from "./scopes.mjs";

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..");
// The one switch, tools/evidence/scopes.mjs: a results directory joins by
// carrying an `evidence-registry.json` and being listed there.
const REGISTRY = "evidence-registry.json";
const NOTE =
  "`criteria[].close_text_line` is 1-based in `file` AS OF `rev` — resolve with `git show <rev>:<file>`, not against the working tree, which moves every milestone. The close text is the authority; this record indexes it and pins the tree it was true on.";
const CRITERION_KEYS = ["id", "expected", "close_text_line", "pass", "status"];
const BASE_KEYS = ["hypothesis", "run_id", "ci_run", "host", "pin", "derivation", "verdict", "notes"];
const BUILT_KEYS = ["criteria_source", "criteria", "criteria_count"];

// A cited run id resolves only in the panoptest store it ran in, and that
// store loses it two ways: a removed worktree takes it along, and `[retention]`
// prunes it (owed/release-readiness/t9/04). So a record carries each cited
// run's verdict object beside it, one line per id, at this path.
const verdictsFile = (scope, name) => join(scope, "transcripts", name, "evidence", "verdicts.jsonl");
const VERDICT_KINDS = ["met", "violated", "instrument_error"];
// A home directory on any host the fleet runs panoptest on: macOS, Linux,
// Fedora Atomic's /var/home, Windows.
// Anywhere in a string, so a home under a mount prefix (`/mnt/c/Users/x`,
// `/System/Volumes/Data/Users/x`, `/run/host/var/home/x`) is caught too; a
// non-path string holding `/home/<x>` (a branch `fix/home/page`) is refused
// with it, which fails closed (none in any committed verdict, 2026-11-04).
const HOME_SHAPED = /\/(?:Users|home)\/[^/\\\s"]+|[A-Za-z]:\\Users\\[^\\\s"]+/i;
// A raw capture kept outside the repository (README "Evidence tiers") is named
// in `derivation.raw_archive` by the digest of its manifest (`archiveManifest`),
// so the pointer reads the same whether the bytes went to a public bundle or a
// private archive.
const ARCHIVE_KEYS = ["label", "sha256", "visibility"];
const ARCHIVE_OPTIONAL = ["uri", "note"];
const VISIBILITIES = ["public", "private"];
// A pointer that only resolves on the author's machine points nowhere for the
// next reader: an absolute (a drive letter too), home-relative, file: or UNC spelling.
const LOCAL_SHAPED = /^(?:\/|~|file:|\\\\|[a-z]:[\\/])/i;
// A private archive is named, never linked: `<store>:<path>`, no `//`.
const PRIVATE_URI = /^[a-z][a-z0-9-]+:(?!\/)\S+$/;
const ARCHIVE_CHUNK = 1 << 20;
// The records registered before the verdicts file existed. They stay as they
// were merged (a closed record takes dated notes only), so the check skips
// them. Frozen: a record registered later is checked, and joining this set
// is an edit to this tool that review sees, never a registry field a new
// record could ship without. Keyed by `<scope>/<name>`: names repeat across
// tracks (byzantion and gortyn each have an M8.5), so a later scope's record
// must not inherit an earlier one's exemption.
const PRE_VERDICTS = new Set([
  ...["M4.1", "M4.2", "M4.3", "M4.4", "M4.5", "M4.6", "M5.1", "M5.2", "M5.3", "M5.4", "M6.0", "M6.1", "M6.2",
    "M6.4a", "M6.4b", "M6.4c", "M6.3", "M6.5", "M7.0", "M7.1", "M7.2a", "M7.2b", "M7.3", "M7.5",
    "M8.0", "M8.1", "M8.2", "M8.3", "M8.4", "M8.5"].map((n) => `docs/prds/gortyn/results/${n}`),
  ...["T9", "T4b", "EmudhraGuest", "T7d", "T13", "T8.1", "T9r", "T7e", "T13b", "T7g", "T7f", "HarnessImage",
    "T13c", "T13d", "T7i", "T8.3", "T7h", "T13e", "T13f", "T13g", "T13h", "T13i", "T8.4"].map((n) => `docs/prds/release-readiness/results/${n}`),
]);

class InstrumentError extends Error {}

// A git hook exports GIT_DIR (absolute, in a linked worktree), and GIT_DIR
// outranks `-C`: an inherited one would point every command below — the
// self-test's `init`, `add -A`, `commit` and `checkout --orphan` included — at
// the repository being pushed, not the one named. Every spawn drops the
// repository-local variables so `-C` alone decides.
const GIT_ENV = (() => {
  const local = spawnSync("git", ["rev-parse", "--local-env-vars"], { encoding: "utf8" });
  if (local.status !== 0) throw new InstrumentError(`git rev-parse --local-env-vars: ${local.stderr}`);
  const env = { ...process.env };
  for (const name of local.stdout.split("\n").filter(Boolean)) delete env[name];
  return env;
})();

function git(repo, args) {
  return spawnSync("git", ["-C", repo, ...args], { encoding: "utf8", maxBuffer: 1 << 28, env: GIT_ENV });
}

function readAtRev(repo, rev, file) {
  const r = git(repo, ["show", `${rev}:${file}`]);
  if (r.status !== 0) throw new Error(`cannot read ${file} at ${rev}: ${r.stderr.trim()}`);
  return r.stdout;
}

// A missing or incomplete registry is a FAILED CHECK (exit 1), never an
// instrument gap: the pre-push lane lets exit 2 through, and only a shallow
// clone earns that (README "What `validate` refuses"). Deleting the registry
// must not be a way past the hook.
function loadRegistry(repo, scope) {
  const path = join(repo, scope, REGISTRY);
  if (!existsSync(path)) throw new Error(`scope ${scope} has no ${REGISTRY}`);
  let reg;
  try { reg = JSON.parse(readFileSync(path, "utf8")); } catch (e) { throw new Error(`${scope}/${REGISTRY} is not JSON: ${e.message}`); }
  for (const k of ["file", "id_pattern", "require_registered", "records"]) {
    if (reg === null || typeof reg !== "object" || !(k in reg)) throw new Error(`${scope}/${REGISTRY} lacks ${k}`);
  }
  return reg;
}

// A record's own PRD and item grammar, else the registry's: one results
// directory can index more than one phase's PRD (gortyn/phase-5's records sit
// beside phase-4's), so a record entry may name its `file` and `id_pattern`.
// It may also name its block's `end`: a literal line opening what follows the
// block, for a block that no milestone heading closes (gortyn/5.3's is
// followed by the fleet-ops window, whose normative items share the
// close-text shape).
function sourceOf(reg, name) {
  const entry = reg.records[name];
  return { file: entry.file ?? reg.file, idPattern: entry.id_pattern ?? reg.id_pattern, end: entry.end };
}

// One criterion per `- **<id> — headline.** body` item of the block that
// `anchor` opens. The ` — ` INSIDE the bold is what separates a close-text
// item from a normative one (`- **P4-11** text`), which shares the list shape.
function parseBlock(prd, anchor, idPattern, end) {
  const start = prd.indexOf(anchor);
  if (start === -1) throw new Error(`the close-text block moved: no ${JSON.stringify(anchor)}`);
  // The block runs to the next top-level heading, the next close-text block,
  // or the next milestone group heading, whichever comes first. "The next
  // `## `" alone was right only while 4.3's block was the last one: read at a
  // later rev it hands 4.1 every later milestone's items too.
  const rest = prd.slice(start);
  const ends = [/\n## /, /\n\*Close texts \(/, /\n\*\*\d+\.\d+[a-z]? — /]
    .map((re) => rest.search(re))
    .filter((i) => i > 0);
  // A registered `end` must be THERE: one that moved would silently hand the
  // block every item after it, which is the failure it exists to prevent.
  if (end !== undefined) {
    const at = rest.indexOf(`\n${end}`);
    if (at <= 0) throw new Error(`the close-text block's end moved: no ${JSON.stringify(end)} after its anchor`);
    ends.push(at);
  }
  const block = ends.length ? rest.slice(0, Math.min(...ends)) : rest;

  // Split by INDEX rather than with a terminator lookahead. The first attempt
  // used `(?=^- \*\*|\Z)` — and JavaScript has no `\Z`, so that reads as "the
  // next item, OR the literal character Z". Every splice run id contains one
  // (`20260918-223817Z-...`), so 37 of the 43 bodies were silently truncated
  // mid-id while the record still claimed to be a verbatim copy of the PRD.
  // Index splitting has no end-of-input escape to get wrong: each item runs
  // from its own start to the next one's, and the last runs to the block end.
  const blockStartLine = prd.slice(0, start).split("\n").length;
  const starts = [...block.matchAll(new RegExp(`^- \\*\\*(${idPattern}) — `, "gm"))].map((m) => ({ id: m[1], at: m.index }));
  const items = [];
  for (let i = 0; i < starts.length; i += 1) {
    const from = starts[i].at;
    // The LAST item stops at the next italic section (`*The light review …*`),
    // not at the block end — the block carries prose after the items, and
    // without this the final criterion silently absorbs it.
    let to = i + 1 < starts.length ? starts[i + 1].at : block.length;
    if (i + 1 === starts.length) {
      const tail = /\n\n\*[A-Z]/.exec(block.slice(from));
      if (tail) to = from + tail.index;
    }
    const chunk = block.slice(from, to);
    // The headline ends at the closing `**`, matched with `[\s\S]` because
    // these docs are HARD-WRAPPED and a bold headline routinely spans two
    // lines (a `.`-based match lost five items outright).
    const m = new RegExp(`^- \\*\\*(?:${idPattern}) — ([\\s\\S]+?)\\*\\*\\s*([\\s\\S]*)$`).exec(chunk);
    if (!m) throw new Error(`could not split item ${starts[i].id} — the item shape moved`);
    items.push({
      id: starts[i].id,
      expected: m[1].replace(/\s+/g, " ").replace(/\.$/, "").trim(),
      close_text_line: block.slice(0, from).split("\n").length + blockStartLine - 1,
      body: m[2],
      text: chunk,
    });
  }

  // Truncation canary. Run ids and symbols are backticked, so a body cut
  // mid-token leaves an ODD number of backticks — which is exactly what the
  // `\Z` bug produced, and what a silent re-break would produce again.
  const ragged = items.filter((b) => (b.body.match(/`/g) || []).length % 2 !== 0);
  if (ragged.length > 0) {
    throw new Error(
      `${ragged.length} close texts have unbalanced backticks (${ragged.map((b) => b.id).join(", ")}) — the parse is truncating; fix it, do not record it`,
    );
  }
  // A scrape is only trustworthy if it finds everything the document lists.
  // An entry is matched to an item by POSITION, never by id: this scan has
  // nothing after the id, so an alternation can stop at a shorter arm (`V-10`
  // of `V-104`), and a lost line whose short id equals a real item's would pass.
  // The listed id can be such a prefix, so each lost entry is named by its line.
  const listed = [...block.matchAll(new RegExp(`^- \\*\\*(${idPattern})`, "gm"))].map((m) => ({ id: m[1], at: m.index }));
  const lost = listed.filter((l) => !starts.some((s) => s.at === l.at));
  if (lost.length > 0) {
    const named = lost.map((l) => `line ${block.slice(0, l.at).split("\n").length + blockStartLine - 1}, listed as ${l.id}`);
    throw new Error(
      `the scrape lost ${lost.length} of ${listed.length} items (${named.join("; ")}) — the item shape moved; fix the pattern rather than recording a short record`,
    );
  }
  if (items.length === 0) throw new Error("scraped zero criteria — the item shape moved");

  // Splice run ids, scraped from the same prose.
  const splices = [...new Set([...block.matchAll(/`(\d{8}-\d{6}Z-\d+-\d{6})`/g)].map((m) => m[1]))];
  return { items, splices };
}

// A close that holds only in part, or an item the operator dropped, says so
// in its bold headline; the status mirrors that word so a reader of the
// fields alone is not told MET (M8.4's P8-25 and P8-27 were `evaluated`
// because nothing else existed). The verdict is the text after the headline's
// FIRST `: `, and its status is the word it starts with. A status word anywhere
// else in the headline (a negated or quoted mention, a later `: DESCOPED`, a
// headline with no `: `) is refused, never guessed at: reword the headline.
const HEADLINE_STATUS = [["PARTLY MET", "partly_met"], ["DESCOPED", "descoped"]];
const STATUSES = ["evaluated", ...HEADLINE_STATUS.map(([, s]) => s)];

// The status a headline's verdict names, or `null` when a status word sits
// anywhere outside it.
function statusOf(expected) {
  const at = expected.indexOf(": ");
  const verdict = at < 0 ? "" : expected.slice(at + 2);
  const named = HEADLINE_STATUS.find(([word]) => verdict.startsWith(word));
  const rest = named ? expected.slice(0, at + 2) + verdict.slice(named[0].length) : expected;
  if (HEADLINE_STATUS.some(([word]) => rest.includes(word))) return null;
  return named ? named[1] : "evaluated";
}
const OUTSIDE_VERDICT = `names ${HEADLINE_STATUS.map(([w]) => w).join(" or ")} outside its verdict (the text after its first ": "); reword it`;

function criterion(item) {
  // Every item in a close-text block is a CLOSED item by construction: the
  // block only exists for items that shipped. A criterion that did not hold
  // would not have a close text, it would have an open question. So `pass`
  // is always true (the close text holds), and only `status` says how.
  const status = statusOf(item.expected);
  if (status === null) throw new Error(`item ${item.id}'s headline ${OUTSIDE_VERDICT}: ${JSON.stringify(item.expected)}`);
  return { id: item.id, expected: item.expected, close_text_line: item.close_text_line, pass: true, status };
}

// An author-sourced field is history, and `JSON.parse` → `JSON.stringify` is
// not the identity: a measured `75.0` comes back `75`, an escaped `\u2014`
// comes back as the character. So those fields are re-emitted from their RAW
// text — every token's bytes survive, and only the whitespace BETWEEN tokens
// is dropped, which is what makes a pretty-printed stub one line.
function minify(raw) {
  let out = "";
  for (let i = 0; i < raw.length; i += 1) {
    if (raw[i] === '"') {
      const end = stringEnd(raw, i);
      out += raw.slice(i, end);
      i = end - 1;
    } else if (!" \t\n\r".includes(raw[i])) out += raw[i];
  }
  return out;
}

function stringEnd(raw, open) {
  for (let i = open + 1; i < raw.length; i += 1) {
    if (raw[i] === "\\") i += 1;
    else if (raw[i] === '"') return i + 1;
  }
  throw new Error("unterminated JSON string");
}

// The members of the MINIFIED object opening at `raw[open]`, as raw spans.
function members(raw, open) {
  if (raw[open] !== "{") throw new Error("expected a JSON object");
  const out = [];
  let i = open + 1;
  while (raw[i] !== "}") {
    const keyEnd = stringEnd(raw, i);
    const m = { key: JSON.parse(raw.slice(i, keyEnd)), start: i, valueStart: keyEnd + 1 };
    let depth = 0;
    for (i = m.valueStart; ; i += 1) {
      if (i >= raw.length) throw new Error("unterminated JSON object");
      if (raw[i] === '"') i = stringEnd(raw, i) - 1;
      else if ("{[".includes(raw[i])) depth += 1;
      else if ("}]".includes(raw[i])) { if (depth === 0) break; depth -= 1; }
      else if (raw[i] === "," && depth === 0) break;
    }
    m.end = i;
    out.push(m);
    if (raw[i] === ",") i += 1;
  }
  return out;
}

// `derivation.splices` with the two scraped keys set, every other byte kept.
function withSplices(derivation, ids) {
  const set = (raw, key, value, make) => {
    const ms = members(raw, 0);
    const parts = ms.map((m) => (m.key === key ? `${JSON.stringify(key)}:${value(raw.slice(m.valueStart, m.end))}` : raw.slice(m.start, m.end)));
    if (!ms.some((m) => m.key === key)) parts.push(`${JSON.stringify(key)}:${make()}`);
    return `{${parts.join(",")}}`;
  };
  const splices = (raw) => {
    const listed = set(raw, "run_ids_in_close_texts", () => JSON.stringify(ids), () => JSON.stringify(ids));
    return set(listed, "count_in_close_texts", () => String(ids.length), () => String(ids.length));
  };
  return set(derivation, "splices", splices, () => splices("{}"));
}

// A name two scopes register is refused, never resolved to the first: names
// repeat across tracks (byzantion and gortyn each have an M8.5), and `build`
// or `verdicts` aimed at the wrong scope's record reads the wrong close texts.
function scopeOf(repo, scopes, name) {
  const found = [];
  for (const scope of scopes) {
    const reg = loadRegistry(repo, scope);
    if (name in reg.records) found.push({ scope, reg });
  }
  if (found.length > 1) throw new Error(`${name} is registered in ${found.map((f) => f.scope).join(" and ")} — rename the new record`);
  if (found.length === 0) throw new Error(`${name} is in no ${REGISTRY} — register its anchor first`);
  return found[0];
}

export function build({ repo = REPO, scopes = SCOPES, record, rev, base, scrapeSplices = false, note }) {
  const { reg } = scopeOf(repo, scopes, record);
  if (!/^[0-9a-f]{8,40}$/.test(rev ?? "")) throw new Error(`--rev must be 8–40 hex digits, got ${JSON.stringify(rev)}`);
  const parsed = JSON.parse(base);
  for (const k of BASE_KEYS) if (!(k in parsed)) throw new Error(`--base lacks ${k} — this tool does not invent a judgement`);
  if (parsed.hypothesis !== record) throw new Error(`--base is ${JSON.stringify(parsed.hypothesis)}, not ${record}`);
  const { file, idPattern, end } = sourceOf(reg, record);
  const { items, splices } = parseBlock(readAtRev(repo, rev, file), reg.records[record].anchor, idPattern, end);

  const source = {
    file,
    rev,
    // A re-emit keeps the note it already carries; a new or converted record
    // gets the standing one, plus whatever the author adds about THIS record.
    note: note ? `${NOTE} ${note}` : (parsed.criteria_source?.note ?? NOTE),
  };
  const built = `"criteria":${JSON.stringify(items.map(criterion))},"criteria_count":${items.length}`;
  const raw = minify(base);
  const parts = [];
  for (const m of members(raw, 0)) {
    if (BUILT_KEYS.includes(m.key)) {
      if (m.key === "criteria") parts.push(built);
      continue;
    }
    // A stub carries no `criteria` placeholder: the built pair then sits where
    // every committed record has it, ahead of the verdict.
    if (m.key === "verdict" && !("criteria" in parsed)) parts.push(built);
    if (m.key === "derivation" && scrapeSplices) parts.push(`"derivation":${withSplices(raw.slice(m.valueStart, m.end), splices)}`);
    else parts.push(raw.slice(m.start, m.end));
    if (m.key === "pin") parts.push(`"criteria_source":${JSON.stringify(source)}`);
  }
  return `{${parts.join(",")}}\n`;
}

// The verdict line for each run id the record's close texts cite, from the
// live store (`show(id)`: `panoptest show <id> --json`, or null when the store
// has no such run) or else from a run directory's `meta.json` under one of
// `from` (a run copied out before it was pruned, or a box run copied back).
// `show --json` is `meta.json` plus the derived `run_dir` and `state`, so the
// two arms differ only in those keys, and each line names its source.
// The bytes are panoptest's, minified, except each string that is shortened
// (decoded, its root or home replaced, re-encoded): the run's worktree root
// becomes `<worktree>` and each home `~`, and anything left is refused, so no
// local path is committed. An id found nowhere is returned in `missing` and
// nothing is written: a record with a hole in it is the failure this exists
// to prevent.
export function collectVerdicts({ repo = REPO, scopes = SCOPES, record, show, from = [], home, localHome = homedir() }) {
  const { scope, reg } = scopeOf(repo, scopes, record);
  const recPath = join(repo, scope, `${record}.jsonl`);
  if (!existsSync(recPath)) throw new Error(`${scope}/${record}.jsonl does not exist — build the record first; its rev names the close texts`);
  const rev = JSON.parse(readFileSync(recPath, "utf8")).criteria_source?.rev;
  if (!/^[0-9a-f]{8,40}$/.test(rev ?? "")) throw new Error(`${record}'s criteria_source.rev is ${JSON.stringify(rev)}`);
  const { file, idPattern, end } = sourceOf(reg, record);
  const ids = parseBlock(readAtRev(repo, rev, file), reg.records[record].anchor, idPattern, end).splices;
  // `home` is one directory or several: a record whose cited runs came from
  // more than one host names each host's home (`--home`, repeatable). The
  // local home is always among them, shortened and checked, so naming another
  // host's home never drops this host's (a home that is not home-shaped, such
  // as `/root`, would otherwise pass every refusal). Longest first, so a home
  // nested in another is shortened whole.
  const homes = [localHome, home].flat().filter((h) => typeof h === "string" && h.length > 1).sort((a, b) => b.length - a.length);
  const lines = [];
  const sources = [];
  const missing = [];
  for (const id of ids) {
    let source = "show";
    let raw = show(id);
    if (raw === null) {
      source = "meta";
      const dir = from.find((d) => existsSync(join(d, id, "meta.json")));
      raw = dir === undefined ? null : readFileSync(join(dir, id, "meta.json"), "utf8");
    }
    if (raw === null) { missing.push(id); continue; }
    let text = minify(raw);
    const parsed = JSON.parse(text);
    if (parsed.run_id !== id) throw new Error(`the ${source} object for ${id} names run ${JSON.stringify(parsed.run_id)}`);
    const roots = [parsed.context?.git?.worktree_root, parsed.context?.config_root].filter((r) => typeof r === "string" && r.length > 1);
    // Shortening works on each string's DECODED value, never on the JSON
    // text: a root or home is replaced only where it is the value's whole
    // leading path (the value itself, or followed by `/`, or by `\` when the
    // path is itself Windows-shaped, a drive (`C:\`) or UNC (`\\`) path: on
    // Unix `\` is a filename character, so `/home/x\y` is a sibling, not under
    // the home, even when the home itself holds a `\`), after
    // nothing, after `panoptest:`, or after one `--flag=`. Anything else (a
    // path inside a longer one such as `/var/home/x` or `C:/home/x`, a sibling
    // such as `<root>+2`, a path after a space or any other text) is left
    // whole and refused below, never rewritten into another path. Only a
    // string that changed is re-encoded; every other byte stays panoptest's.
    // Roots and homes together, longest first, so a home nested inside a root
    // (or a root inside a home) is shortened by the more specific path.
    const targets = [
      ...[...new Set(roots)].map((p) => [p, "<worktree>"]),
      ...homes.map((p) => [p, "~"]),
    ].sort((a, b) => b[0].length - a[0].length).map(([p, to]) => ({ p, to, windows: /^(?:[A-Za-z]:\\|\\\\)/.test(p) }));
    const shortenValue = (v) => {
      const pre = /^(?:panoptest:|--[A-Za-z0-9][A-Za-z0-9-]*=)?/.exec(v)[0];
      const rest = v.slice(pre.length);
      for (const { p, to, windows } of targets) {
        if (rest === p || rest.startsWith(`${p}/`) || (windows && rest.startsWith(`${p}\\`))) return pre + to + rest.slice(p.length);
      }
      return v;
    };
    let shortened = "";
    for (let i = 0; i < text.length; i += 1) {
      if (text[i] !== '"') { shortened += text[i]; continue; }
      const end = stringEnd(text, i);
      const tok = text.slice(i, end);
      const value = JSON.parse(tok);
      const out = shortenValue(value);
      shortened += out === value ? tok : JSON.stringify(out);
      i = end - 1;
    }
    text = shortened;
    // Read back as values, so a path spelled with other escapes is seen too.
    const strings = [];
    // Keys too: a path can sit in an object key, and every key is a string
    // token the shortening above already read.
    const walk = (v) => { if (typeof v === "string") strings.push(v); else if (Array.isArray(v)) v.forEach(walk); else if (v && typeof v === "object") Object.entries(v).forEach(([k, x]) => { strings.push(k); walk(x); }); };
    walk(JSON.parse(text));
    const left = [...roots, ...homes].find((p) => strings.some((x) => x.includes(p)));
    if (left !== undefined) throw new Error(`the ${source} object for ${id} still holds the local path ${JSON.stringify(left)} after shortening — nothing written`);
    // Any other home directory too: a run copied from another host carries
    // that host's paths, which neither shortening knows.
    const elsewhere = strings.map((x) => HOME_SHAPED.exec(x)?.[0]).find((m) => m !== undefined);
    if (elsewhere !== undefined) throw new Error(`the ${source} object for ${id} holds the home directory ${JSON.stringify(elsewhere)} after shortening — nothing written`);
    lines.push(`{"id":${JSON.stringify(id)},${JSON.stringify(source)}:${text}}\n`);
    sources.push(source);
  }
  return { path: verdictsFile(scope, record), ids, lines, sources, missing };
}

// One verdicts file, line by line: each line well-formed and naming its own
// run, no id twice. `seen` is the ids in file order.
function checkVerdictLines(repo, rel) {
  const problems = [];
  const seen = [];
  const lines = readFileSync(join(repo, rel), "utf8").split("\n").filter((l) => l.trim() !== "");
  for (const [i, l] of lines.entries()) {
    let v;
    try { v = JSON.parse(l); } catch (e) { problems.push(`${rel}:${i + 1} is not JSON: ${e.message}`); continue; }
    const keys = v !== null && typeof v === "object" && !Array.isArray(v) ? Object.keys(v) : [];
    const source = keys.find((k) => k === "show" || k === "meta");
    if (keys.length !== 2 || keys[0] !== "id" || source === undefined) { problems.push(`${rel}:${i + 1} keys are ${keys.join(",")}, not id,show or id,meta`); continue; }
    const obj = v[source];
    if (obj?.run_id !== v.id) problems.push(`${rel}:${i + 1}: ${source}.run_id is ${JSON.stringify(obj?.run_id)}, the line is for ${v.id}`);
    if (!VERDICT_KINDS.includes(obj?.verdict?.kind)) problems.push(`${rel}:${i + 1}: verdict.kind is ${JSON.stringify(obj?.verdict?.kind)}, not one of ${VERDICT_KINDS.join(", ")}`);
    if (seen.includes(v.id)) problems.push(`${rel}: duplicate line for ${v.id}`);
    seen.push(v.id);
  }
  return { problems, seen };
}

// The record's verdicts file against the ids its block cites at its rev.
function checkVerdicts(repo, scope, name, ids) {
  const rel = verdictsFile(scope, name);
  if (!existsSync(join(repo, rel))) return ids.length ? [`${rel} is missing — its close texts cite ${ids.length} run ids (evidence.mjs verdicts --record ${name})`] : [];
  const { problems, seen } = checkVerdictLines(repo, rel);
  for (const id of ids) if (!seen.includes(id)) problems.push(`${rel} has no verdict for ${id}, which the close texts cite`);
  for (const id of new Set(seen)) if (!ids.includes(id)) problems.push(`${rel} holds ${id}, which the close texts do not cite`);
  // The same ids, once each, can still be out of order: the file is the
  // block's order, as `verdicts` writes it.
  const sameIds = seen.length === ids.length && new Set(seen).size === seen.length && ids.every((id) => seen.includes(id));
  if (sameIds && seen.join(",") !== ids.join(",")) problems.push(`${rel}'s lines are not in the close texts' order`);
  return problems;
}

// Every check pushes a line to `problems`; an empty list is the pass.
export function validate({ repo = REPO, scopes = SCOPES, preVerdicts = PRE_VERDICTS } = {}) {
  if (git(repo, ["rev-parse", "--is-shallow-repository"]).stdout.trim() === "true") {
    throw new InstrumentError("this is a shallow clone — a record's rev cannot be resolved here (CI: fetch-depth: 0)");
  }
  const problems = [];
  const owners = new Map();
  for (const scope of scopes) {
    let reg;
    try { reg = loadRegistry(repo, scope); } catch (e) { problems.push(e.message); continue; }
    for (const name of Object.keys(reg.records)) owners.set(name, [...(owners.get(name) ?? []), scope]);
    const must = new RegExp(reg.require_registered);
    // A record nobody registered is a record nothing checks.
    for (const f of readdirSync(join(repo, scope)).sort()) {
      if (must.test(f) && !(f.replace(/\.jsonl$/, "") in reg.records)) {
        problems.push(`${scope}/${f}: not in ${REGISTRY} — register its anchor`);
      }
    }
    for (const name of Object.keys(reg.records)) {
      for (const p of validateRecord(repo, scope, reg, name, preVerdicts)) problems.push(`${name}: ${p}`);
    }
  }
  // `build`, `resolve` and `verdicts` refuse such a name (scopeOf); so does CI.
  for (const [name, where] of owners) if (where.length > 1) problems.push(`${name}: registered in ${where.join(" and ")} — rename the new record`);
  return problems;
}

// The docs-only form (README "The docs-only form"): a record built at a docs
// commit D, whose code CI last accepted at H, names H's run in `ci_run` with
// this exact parenthetical. Text that reads as one (the loose form: any
// parenthetical holding no parenthesis that opens with the word `accepted` and
// closes with `docs` and `only`, joined by `-`, `_`, whitespace or nothing, in
// any case and with spaces inside either end) is held to it, so a near-miss or
// a second copy is refused, never read as prose; a record with no such text
// takes none of the checks below.
const DOCS_ONLY_LOOSE = /\(\s*accepted\b[^()]*\bdocs[\s_-]*only\s*\)/gi;
const DOCS_ONLY_MARKER = /^\(accepted ([0-9a-f]{8,40}); ([0-9a-f]{8,40})\.\.([0-9a-f]{8,40}) docs-only\)$/;
const DOCS_ONLY_DIRS = ["docs/", "changelog.d/"];

function checkDocsOnly(repo, ciRun, rev) {
  const found = typeof ciRun === "string" ? ciRun.match(DOCS_ONLY_LOOSE) ?? [] : [];
  if (found.length === 0) return [];
  const problems = [];
  const fail = (rule, what) => problems.push(`the docs-only marker: ${rule}: ${what}`);
  if (found.length > 1) { fail("the marker appears once", `ci_run holds ${found.length} parentheticals that read as the docs-only marker`); return problems; }
  const m = DOCS_ONLY_MARKER.exec(found[0]);
  if (!m) { fail("the marker's grammar", `${JSON.stringify(found[0])} reads as the docs-only marker but is not its grammar, (accepted <H>; <H>..<D> docs-only), each of H and D 8 to 40 lowercase hex: write the marker exactly, or reword prose that is not meant as one`); return problems; }
  const [, h, rangeH, d] = m;
  // A malformed marker names no range to check.
  if (rangeH !== h) fail("H is spelled once", `the marker names H as ${h} and as ${rangeH}`);
  if (d !== rev) fail("D is the record's rev", `the marker's D is ${d}, criteria_source.rev is ${rev}`);
  if (problems.length) return problems;
  const commit = (x) => {
    const r = git(repo, ["rev-parse", "--verify", "--quiet", `${x}^{commit}`]);
    return r.status === 0 ? r.stdout.trim() : null;
  };
  const hSha = commit(h), dSha = commit(rev);
  if (hSha === null) { fail("H resolves", `${h} does not resolve to one commit`); return problems; }
  if (hSha === dSha) { fail("H is not D", `${h} is the docs commit itself`); return problems; }
  if (git(repo, ["merge-base", "--is-ancestor", hSha, dSha]).status !== 0) { fail("H is an ancestor of D", `${h} is not an ancestor of ${rev}`); return problems; }
  const list = (args) => {
    const r = git(repo, args);
    if (r.status !== 0) { fail("the range is readable", `git ${args[0]} failed: ${r.stderr.trim()}`); return null; }
    return r.stdout.split(args.includes("-z") ? "\0" : "\n").filter(Boolean);
  };
  const range = `${hSha}..${dSha}`;
  // A merge of main brings code that no CI run on H saw.
  const merges = list(["rev-list", "--reverse", "--merges", range]);
  if (merges?.length) fail("no merge commit in H..D", `${merges[0]} is a merge`);
  // `--no-renames`: a code file renamed into docs/ would otherwise list only
  // its new name. `-z`: a path is matched as git stores it, never quoted.
  const outside = (p) => !DOCS_ONLY_DIRS.some((dir) => p.startsWith(dir));
  const net = list(["diff", "--name-only", "--no-renames", "-z", hSha, dSha]);
  if (net !== null) {
    if (net.length === 0) fail("H..D changes docs", `the net diff ${h}..${rev} is empty`);
    const first = net.find(outside);
    if (first !== undefined) fail("every path is under docs/ or changelog.d/", `the net diff changes ${JSON.stringify(first)}`);
  }
  // Each commit's own paths too: a code path added and later removed leaves
  // the net diff clean while a commit in the range was never accepted.
  for (const c of list(["rev-list", "--reverse", range]) ?? []) {
    const paths = list(["diff-tree", "-r", "--no-commit-id", "--name-only", "--no-renames", "-z", c]);
    const first = paths?.find(outside);
    if (first !== undefined) { fail("every path is under docs/ or changelog.d/", `commit ${c} changes ${JSON.stringify(first)}`); break; }
  }
  return problems;
}

// Each `derivation.raw_archive` entry: the pointer's shape, never whether the
// archive exists (CI cannot reach a private one; `archive-verify` checks the
// bytes where they are).
function checkRawArchive(derivation) {
  if (derivation === null || typeof derivation !== "object" || !("raw_archive" in derivation)) return [];
  const list = derivation.raw_archive;
  if (!Array.isArray(list) || list.length === 0) return ["derivation.raw_archive is not a non-empty array"];
  const problems = [];
  const labels = new Set();
  list.forEach((e, i) => {
    const at = `derivation.raw_archive[${i}]`;
    if (e === null || typeof e !== "object" || Array.isArray(e)) { problems.push(`${at} is not an object`); return; }
    const keys = Object.keys(e);
    if (ARCHIVE_KEYS.some((k) => !(k in e)) || keys.some((k) => !ARCHIVE_KEYS.includes(k) && !ARCHIVE_OPTIONAL.includes(k))) {
      problems.push(`${at} keys are ${keys.join(",")}, not ${ARCHIVE_KEYS.join(",")} plus optional ${ARCHIVE_OPTIONAL.join(",")}`);
    }
    for (const k of keys) if (typeof e[k] !== "string" || e[k].trim() === "") problems.push(`${at}.${k} is not a non-empty string`);
    if (typeof e.label === "string") {
      if (labels.has(e.label)) problems.push(`${at}: duplicate label ${JSON.stringify(e.label)}`);
      labels.add(e.label);
    }
    if (typeof e.sha256 === "string" && !/^[0-9a-f]{64}$/.test(e.sha256)) problems.push(`${at}.sha256 is not 64 lowercase hex digits`);
    if (typeof e.visibility === "string" && !VISIBILITIES.includes(e.visibility)) problems.push(`${at}.visibility is ${JSON.stringify(e.visibility)}, not one of ${VISIBILITIES.join(", ")}`);
    if (e.visibility === "public" && !(typeof e.uri === "string" && /^https:\/\/\S+$/.test(e.uri))) problems.push(`${at}: a public archive needs an https:// uri`);
    if (e.visibility === "private" && typeof e.uri === "string" && !PRIVATE_URI.test(e.uri)) problems.push(`${at}.uri is not <store>:<path> — a private archive is named, never linked`);
    for (const k of keys) {
      if (typeof e[k] !== "string") continue;
      const home = HOME_SHAPED.exec(e[k])?.[0];
      if (home !== undefined) problems.push(`${at}.${k} holds the home directory ${JSON.stringify(home)}`);
      // The note is prose ("~30 MB of screenshots"); only the two names are paths.
      else if ((k === "label" || k === "uri") && LOCAL_SHAPED.test(e[k])) problems.push(`${at}.${k} is a local path`);
    }
  });
  return problems;
}

// A capture directory's manifest: one `<sha256 of the file>  <path>` line per
// file, `/`-separated and sorted by bytes, and the digest of that text — the
// same bytes on any host and from any packaging, where a tarball's own hash
// depends on the tar and zstd versions and on mtimes. Only plain files, named
// in printable ASCII other than `\`: a symlink or special file has no bytes of
// its own, and a name's Unicode normalization or a shell's escaping would
// change the text between hosts. `(cd DIR && find . -type f | sed 's|^\./||' |
// LC_ALL=C sort | while IFS= read -r f; do shasum -a 256 "$f"; done) | shasum
// -a 256` gives the same digest.
export function archiveManifest(dir) {
  const files = [];
  const walk = (rel) => {
    for (const name of readdirSync(rel ? join(dir, rel) : dir)) {
      const r = rel ? `${rel}/${name}` : name;
      if (!/^[\x20-\x7e]+$/.test(name) || name.includes("\\")) throw new Error(`${JSON.stringify(r)}: a capture's names are printable ASCII without \`\\\` — rename it`);
      // A leading `-` reads as an option to the README's `shasum` one-liner.
      if (name.startsWith("-")) throw new Error(`${JSON.stringify(r)}: a name starting with \`-\` — rename it`);
      // The OS writes these beside a capture (a file browser opening the
      // folder, a copy onto SMB, exFAT or a USB volume): refused, file or
      // directory, at any depth, so the digest cannot change under a capture
      // nobody edited.
      if ([".ds_store", "thumbs.db", "desktop.ini", "ehthumbs.db", ".directory", ".fseventsd", ".spotlight-v100", ".trashes", "$recycle.bin"].includes(name.toLowerCase()) || name.startsWith("._")) throw new Error(`${r}: the OS's metadata, not the capture — remove it and hash again`);
      const st = lstatSync(join(dir, r));
      if (st.isDirectory()) walk(r);
      else if (st.isFile()) files.push(r);
      else throw new Error(`${r} is not a plain file or directory: a capture is plain files`);
    }
  };
  walk("");
  if (files.length === 0) throw new Error(`${dir} holds no files`);
  files.sort((a, b) => Buffer.compare(Buffer.from(a), Buffer.from(b)));
  let bytes = 0;
  // In chunks: a screen recording passes the 2 GiB one read can return.
  const chunk = Buffer.alloc(ARCHIVE_CHUNK);
  const manifest = files.map((f) => {
    const h = createHash("sha256");
    const fd = openSync(join(dir, f), "r");
    try {
      for (let n; (n = readSync(fd, chunk, 0, chunk.length, null)) > 0; ) { h.update(chunk.subarray(0, n)); bytes += n; }
    } finally { closeSync(fd); }
    return `${h.digest("hex")}  ${f}\n`;
  }).join("");
  return { manifest, sha256: createHash("sha256").update(manifest).digest("hex"), files: files.length, bytes };
}

// A capture against the record's pointer to it.
export function verifyArchive({ repo = REPO, scopes = SCOPES, dir, record, label }) {
  const { scope } = scopeOf(repo, scopes, record);
  const rec = JSON.parse(readFileSync(join(repo, scope, `${record}.jsonl`), "utf8"));
  const entries = Array.isArray(rec.derivation?.raw_archive) ? rec.derivation.raw_archive : [];
  const entry = entries.find((e) => e?.label === label);
  if (!entry) throw new Error(`${record} has no derivation.raw_archive entry labelled ${JSON.stringify(label)} (it has ${entries.map((e) => JSON.stringify(e?.label)).join(", ") || "none"})`);
  const got = archiveManifest(dir);
  return { ok: got.sha256 === entry.sha256, want: entry.sha256, got };
}

function validateRecord(repo, scope, reg, name, preVerdicts) {
  const problems = [];
  const fail = (m) => problems.push(m);
  const path = join(repo, scope, `${name}.jsonl`);
  if (!existsSync(path)) return [`record missing: ${scope}/${name}.jsonl`];
  const lines = readFileSync(path, "utf8").split("\n").filter((l) => l.trim() !== "");
  if (lines.length !== 1) fail(`record must be exactly one JSON line (found ${lines.length})`);
  let rec;
  try { rec = JSON.parse(lines[0] ?? ""); } catch (e) { return [`record is not JSON: ${e.message}`]; }
  if (rec.hypothesis !== name) fail(`hypothesis is ${JSON.stringify(rec.hypothesis)}, not ${JSON.stringify(name)}`);
  for (const k of [...BASE_KEYS, ...BUILT_KEYS]) if (!(k in rec)) fail(`record lacks ${k}`);
  for (const p of checkRawArchive(rec.derivation)) fail(p);

  const criteria = Array.isArray(rec.criteria) ? rec.criteria : [];
  if (rec.criteria_count !== criteria.length) fail(`criteria_count is ${rec.criteria_count}, the array has ${criteria.length}`);
  const seen = new Set();
  for (const c of criteria) {
    const keys = Object.keys(c);
    // The copied form does not creep back: `actual` was the 80%.
    if ("actual" in c) fail(`criterion ${c.id} carries \`actual\` — the close text is referenced, never copied`);
    else if (keys.length !== CRITERION_KEYS.length || CRITERION_KEYS.some((k) => !(k in c))) fail(`criterion ${c.id ?? "?"} keys are ${keys.join(",")}, not ${CRITERION_KEYS.join(",")}`);
    if (seen.has(c.id)) fail(`duplicate criterion id ${c.id}`);
    seen.add(c.id);
    if (!STATUSES.includes(c.status)) fail(`criterion ${c.id} status is ${c.status}, not one of ${STATUSES.join(", ")}`);
    else if (typeof c.expected === "string") {
      // Both directions: a PARTLY MET headline left `evaluated` reads as MET,
      // and a `partly_met` beside a plain headline claims a gap no text names.
      const named = statusOf(c.expected);
      if (named === null) fail(`criterion ${c.id}'s headline ${OUTSIDE_VERDICT}`);
      else if (c.status !== named) fail(`criterion ${c.id} status is ${c.status}, its headline says ${named}`);
    }
    if (c.pass !== true) fail(`criterion ${c.id} pass is ${c.pass}`);
  }

  const src = rec.criteria_source ?? {};
  const { file, idPattern, end } = sourceOf(reg, name);
  if (src.file !== file) fail(`criteria_source.file is ${JSON.stringify(src.file)}, the registry says ${JSON.stringify(file)}`);
  if (!/^[0-9a-f]{8,40}$/.test(src.rev ?? "")) return [...problems, `criteria_source.rev is ${JSON.stringify(src.rev)} — the rev is load-bearing and must never be dropped`];
  if (git(repo, ["rev-parse", "--verify", "--quiet", `${src.rev}^{commit}`]).status !== 0) return [...problems, `rev ${src.rev} does not resolve to one commit`];
  // A reference into an unreachable tree is unresolvable for the next reader.
  if (git(repo, ["merge-base", "--is-ancestor", src.rev, "HEAD"]).status !== 0) fail(`rev ${src.rev} is not an ancestor of HEAD`);
  for (const p of checkDocsOnly(repo, rec.ci_run, src.rev)) fail(p);

  let prd, derived;
  try {
    prd = readAtRev(repo, src.rev, file);
    derived = parseBlock(prd, reg.records[name].anchor, idPattern, end);
  } catch (e) { return [...problems, e.message]; }
  const want = derived.items;
  for (const w of want) if (!seen.has(w.id)) fail(`missing item ${w.id} — the close texts at ${src.rev} list it`);
  for (const c of criteria) if (!want.some((w) => w.id === c.id)) fail(`extra item ${c.id} — no such close text in the block at ${src.rev}`);
  const common = (list, other) => list.map((x) => x.id).filter((id) => other.some((o) => o.id === id)).join(",");
  if (common(criteria, want) !== common(want, criteria)) fail("criteria are not in the close texts' order");
  const prdLines = prd.split("\n");
  for (const c of criteria) {
    const w = want.find((x) => x.id === c.id);
    if (!w) continue;
    if (c.expected !== w.expected) fail(`criterion ${c.id}: headline is ${JSON.stringify(w.expected)} at ${src.rev}, the record says ${JSON.stringify(c.expected)}`);
    if (c.close_text_line !== w.close_text_line) fail(`criterion ${c.id}: its close text starts at line ${w.close_text_line}, the record says ${c.close_text_line}`);
    // Read the cited line directly, WITHOUT the block parse: a parser defect
    // that build and validate share cannot also pass this.
    if (!(prdLines[c.close_text_line - 1] ?? "").startsWith(`- **${c.id} — `)) fail(`criterion ${c.id}: line ${c.close_text_line} at ${src.rev} does not start that item`);
  }

  const cited = rec.derivation?.splices?.run_ids_in_close_texts;
  if (Array.isArray(cited)) {
    if (JSON.stringify(cited) !== JSON.stringify(derived.splices)) fail(`derivation.splices.run_ids_in_close_texts disagrees with the ${derived.splices.length} ids in the close texts`);
    if (rec.derivation.splices.count_in_close_texts !== cited.length) fail(`derivation.splices.count_in_close_texts is ${rec.derivation.splices.count_in_close_texts}, the list has ${cited.length}`);
  }
  const closed = preVerdicts.has(`${scope}/${name}`);
  if (!closed) for (const p of checkVerdicts(repo, scope, name, derived.splices)) fail(p);
  // A closed record is never held to its close texts, but every verdicts file
  // it carries (a dated salvage) is checked line by line, so it cannot rot; so
  // is any verdicts file beside an open record's own.
  const dir = dirname(verdictsFile(scope, name));
  if (existsSync(join(repo, dir))) {
    for (const f of readdirSync(join(repo, dir)).sort()) {
      if (/^verdicts.*\.jsonl$/.test(f) && (closed || f !== "verdicts.jsonl")) for (const p of checkVerdictLines(repo, join(dir, f)).problems) fail(p);
    }
  }
  return problems;
}

export function resolveCriterion({ repo = REPO, scopes = SCOPES, record, id }) {
  const { scope, reg } = scopeOf(repo, scopes, record);
  const rec = JSON.parse(readFileSync(join(repo, scope, `${record}.jsonl`), "utf8"));
  const { file, rev } = rec.criteria_source ?? {};
  if (!rev) throw new Error(`${record} has no criteria_source.rev — it is not a referenced record`);
  const { items } = parseBlock(readAtRev(repo, rev, file), reg.records[record].anchor, sourceOf(reg, record).idPattern, sourceOf(reg, record).end);
  const item = items.find((x) => x.id === id);
  if (!item) throw new Error(`${record} has no close text ${id} at ${rev}`);
  return `${file}:${item.close_text_line} @ ${rev}\n\n${item.text.trimEnd()}\n`;
}

// --- touched: a change must not quietly weaken a closed record's pins --------
//
// CI re-runs every pinning test on every push, so a pin that still passes is
// covered. What CI cannot see is a pin edited together with the code it pins:
// the claim weakens and stays green. So: every test fn a registered record's
// close texts name in backticks (read at the record's own rev) is a PIN. Its
// span runs from its first attribute or doc line to its closing brace (the `}`
// at the fn line's own indentation). A diff that deletes a pin's file, lands a
// hunk inside its span, or changes its attribute block as re-walked at the head
// fails unless a commit in the range, at or after the last commit that changes
// the pin, says how it was re-verified, in one of three forms (operator ruling
// 2026-10-17: a CI run proves nothing about a pin weakened with its code):
//
//   Re-verified: <record> <pin> — splice <text naming a panoptest run id> at <sha>
//   Re-verified: <record> <pin> — mechanical: <why the assertions are unchanged>
//   Re-verified: <record> [<pin>] — operator ruling <YYYY-MM-DD>[ …]
//
// A splice names the panoptest run that re-proved it (operator, 2026-10-29: a
// prose "red" proves nothing; the `testing` skill's "Discrimination proofs").
// Only an operator ruling may name the record alone and cover all its pins.
// Any other line is refused: listed, and covering nothing.
// A pin cited only as a suite, generated by a macro, or switched off from
// outside its own block (a cfg on its module or file, a Cargo [[test]] edit) is
// invisible here; the review's closed-phase question covers it (README
// "touched").

// A citation may qualify the name with its module path (`ssh_e2e::notice::x`);
// the last segment is the fn name.
const IDENT = /`(?:[A-Za-z0-9_]+::)*([a-z][a-z0-9]*(?:_[a-z0-9]+)+)`/g;
const PATHISH = /`([A-Za-z0-9_.-]+(?:\/[A-Za-z0-9_.-]+)+\/?)`/g;
export const TEST_ATTR = /^\s*#\[[a-z_:]*test\b/;
export const FN_LINE = /^\s*(?:pub(?:\([^)]*\))?\s+)?(?:const\s+)?(?:async\s+)?(?:unsafe\s+)?fn\s+([a-z_][a-z0-9_]*)/;
export const TRAILER = /^Re-verified: (\S+)(?: (\S+))? — (\S.*)$/;
// A screenshot or recording added or changed under any track's results
// transcripts (README "Evidence tiers"): the newest commit that writes it
// must keep it by name (`keptBy`). `s`: git allows a line terminator in a path.
// A capture is kept only by name: a `Capture-kept: <path> — <ruling id>` line
// in the commit that writes it, the id also in that commit's `Ruling:` trailer
// (so CI's `ruling trailers` step checks its ledger row), and never one of the
// rulings that set this policy: they keep captures out, so they keep none. A
// bare `Ruling:` line, an unrelated decision, keeps nothing. Returns the id,
// or null.
const POLICY_RULINGS = ["rr-evidence-tiers-1", "rr-evidence-tiers-review1-picks-1"];
export function keptBy(body, file) {
  const lines = body.split("\n").map((l) => l.replace(/\r$/, ""));
  // Read as CI's `ruling trailers` step reads git's parse: any case, blanks
  // before the colon, and a value on the continuation line.
  const ids = lines.flatMap((l, i) => {
    const m = l.match(/^ruling[ \t]*:[ \t]*(\S*)\s*$/i);
    if (!m) return [];
    if (m[1]) return [m[1]];
    const next = (lines[i + 1] ?? "").match(/^[ \t]+(\S+)\s*$/);
    return next ? [next[1]] : [];
  });
  for (const l of lines) {
    const m = l.match(/^Capture-kept: (.+) — (\S+)$/);
    if (m && m[1] === file && !POLICY_RULINGS.includes(m[2]) && ids.includes(m[2])) return m[2];
  }
  return null;
}
export const RAW_MEDIA = /^docs\/prds\/[^/]+\/results\/transcripts\/.+\.(?:png|jpe?g|heic|heif|avif|gif|webp|bmp|tiff?|mov|mp4|m4v|webm|mkv|avi)$/is;
export const HOW = { splice: /^splice (?=.*(?<![0-9])\d{8}-\d{6}Z-\d+-\d{6}(?![0-9])).* at [0-9a-f]{7,40}$/, mechanical: /^mechanical: \S/, ruling: /^operator ruling \d{4}-\d{2}-\d{2}\b/ };

// One `Re-verified:` line as touched reads it: its parts, plus `problem` when
// the rule refuses it. scripts/checks.py imports this, so the two never differ.
export function readTrailer(line) {
  const m = line.match(TRAILER);
  if (!m) return { problem: "not `Re-verified: <record> [<pin>] — <how>`" };
  const t = { record: m[1], pin: m[2] ?? null, how: m[3] };
  if (HOW.ruling.test(t.how)) return t;
  if (!HOW.splice.test(t.how) && !HOW.mechanical.test(t.how)) return { ...t, problem: "the how must be `splice <text naming a panoptest run id> at <sha>`, `mechanical: <why the assertions are unchanged>` or `operator ruling <date>`" };
  if (t.pin === null) return { ...t, problem: "only an operator ruling may cover a whole record; name the pin" };
  return t;
}

// The attribute and doc block above the fn on 1-based line `start`: its first
// line, and whether a `#[…test]` attribute is in it. A multi-line attribute
// (`#[cfg_attr(` … `)]`) is crossed whole. Read on both sides of the diff.
function attributeBlock(lines, start) {
  let first = start;
  let isTest = false;
  for (let k = start - 2; k >= 0; ) {
    let open = k;
    if (!/^\s*(#\[|\/\/|\/\*|\*)/.test(lines[k])) {
      // Any line ending in `]` starts a crossing up to the nearest `#[`. It can
      // over-reach (an inner `#![proptest_config(…)]` crosses to the module's
      // `#[cfg(test)]`), which only widens the block: fail-closed, and it keeps
      // a cut case count or a `))]`-closed cfg inside it (#678 review, ruled).
      if (!/\]\s*(\/\/.*)?$/.test(lines[k])) break;
      while (open >= 0 && lines[open].trim() !== "" && !/^\s*#\[/.test(lines[open])) open -= 1;
      if (open < 0 || lines[open].trim() === "") break;
    }
    if (TEST_ATTR.test(lines[open])) isTest = true;
    first = open + 1;
    k = open - 1;
  }
  return { first, isTest, text: lines.slice(first - 1, start - 1).join("\n") };
}

function mustGit(repo, args) {
  const r = git(repo, args);
  if (r.status !== 0) throw new InstrumentError(`git ${args.join(" ")}: ${r.stderr.trim()}`);
  return r.stdout;
}

// The pin whose fn line is 1-based line `start` of `lines`, if it is a test fn
// with one of `names`, else null.
function pinAt(lines, start, names) {
  const name = lines[start - 1].match(FN_LINE)?.[1];
  if (!name || !names.includes(name)) return null;
  // The span starts at the first attribute or doc line above the fn, so an
  // added `#[ignore]` or `#[cfg]`, or a dropped `#[test]`, lands inside it.
  const { first, isTest, text: attrs } = attributeBlock(lines, start);
  if (!isTest) return null;
  // Which same-named fn of this file it is, so the head's block is matched
  // to this pin's own, never a sibling module's identical one.
  const nth = lines.slice(0, start - 1).filter((l) => l.match(FN_LINE)?.[1] === name).length;
  // And how many there are: a same-named fn added or removed shifts `nth`.
  const count = lines.filter((l) => l.match(FN_LINE)?.[1] === name).length;
  // It ends at the fn's closing brace: the `}` at the fn line's own
  // indentation (rustfmt's layout), so a nested helper fn cannot end it
  // early and code after the last test in a file is outside it.
  const fnLine = lines[start - 1];
  const indent = fnLine.match(/^\s*/)[0];
  let end = lines.length;
  const opens = (fnLine.match(/\{/g) ?? []).length;
  if (opens > 0 && opens === (fnLine.match(/\}/g) ?? []).length) end = start;
  else for (let j = start; j < lines.length; j += 1) if (lines[j].replace(/\r$/, "").replace(/\s*\/\/.*$/, "") === `${indent}}`) { end = j + 1; break; }
  return { name, start: first, end, attrs, nth, count };
}

// The diff `from..to`, old-side hunks per file; renames as delete + add.
// The parse below needs porcelain output whatever the user's config says
// (diff.noprefix, color.diff, diff.external, core.quotePath would each
// empty it).
function diffHunks(repo, from, to, pathspec = "*.rs") {
  const diff = mustGit(repo, ["-c", "core.quotePath=false", "diff", "--no-color", "--no-ext-diff", "--src-prefix=a/", "--dst-prefix=b/", "--no-renames", "--unified=0", from, to, "--", pathspec]);
  const hunks = new Map(); // file -> [{ from, to, insertion }] (old side; an insertion lands after line `from`)
  const deleted = new Set();
  let cur = null;
  for (const line of diff.split("\n")) {
    const a = line.match(/^--- (?:a\/(.*)|\/dev\/null)$/);
    if (a) { cur = a[1] ?? null; continue; }
    if (line === "+++ /dev/null" && cur) { deleted.add(cur); continue; }
    const h = line.match(/^@@ -(\d+)(?:,(\d+))? \+/);
    if (h && cur) {
      const start = Number(h[1]), count = h[2] === undefined ? 1 : Number(h[2]);
      hunks.set(cur, [...(hunks.get(cur) ?? []), { from: start, to: count === 0 ? start : start + count - 1, insertion: count === 0 }]);
    }
  }
  return { hunks, deleted };
}

// Why the diff to `to` changes `pin`, or null. An attribute added ON TOP of a
// span (a multi-line one, one followed by a comment, one replacing the blank
// line) sits outside its old-side lines, so each pin in a changed file also
// has its block re-walked on the new side: a block that differs is a change.
function whyHit(repo, pin, name, hunks, deleted, to, linesAt) {
  // An insertion lands inside when it follows a line of the span but the last.
  const inside = (hunks.get(pin.file) ?? []).some(({ from, to: last, insertion }) =>
    insertion ? from >= pin.start && from < pin.end : from <= pin.end && last >= pin.start);
  if (deleted.has(pin.file)) return "its file is deleted";
  if (inside) return "a hunk lands inside it";
  if (!hunks.has(pin.file)) return null;
  const key = `${to}:${pin.file}`;
  if (!linesAt.has(key)) linesAt.set(key, readAtRev(repo, to, pin.file).split("\n"));
  const lines = linesAt.get(key);
  const blocks = lines.flatMap((l, i) => (l.match(FN_LINE)?.[1] === name ? [attributeBlock(lines, i + 1).text] : []));
  return blocks.length !== pin.count || blocks[pin.nth] !== pin.attrs ? "its attributes or doc lines changed" : null;
}

// Whether `from..to` changes the test fns named `name` in `file`, located at
// `from`: the reason, or null. A file or fn absent at `from` is a change only
// if it is back at `to` (a pin deleted under its trailer stays deleted).
export function spanChange(repo, from, to, file, name) {
  const at = (rev) => { const r = git(repo, ["show", `${rev}:${file}`]); return r.status === 0 ? r.stdout.split("\n") : null; };
  const testsIn = (lines) => (lines ?? []).flatMap((l, i) => { const p = l.match(FN_LINE)?.[1] === name ? pinAt(lines, i + 1, [name]) : null; return p ? [{ file, ...p }] : []; });
  const spans = testsIn(at(from));
  if (spans.length === 0) return testsIn(at(to)).length > 0 ? `a test fn of that name is back at ${to.slice(0, 8)}` : null;
  const { hunks, deleted } = diffHunks(repo, from, to, file);
  const linesAt = new Map();
  for (const s of spans) { const why = whyHit(repo, s, name, hunks, deleted, to, linesAt); if (why) return why; }
  return null;
}

// A merge's OWN change to the pin, or null: a line of the merge's result
// inside the pin's span (located in the result) that differs from EVERY
// parent, git's `--cc` reading. A line only one side changed came in from
// that side; what a merge of main brings in was main's own PR's to answer.
function mergeOwnChange(repo, x, parents, file, name) {
  const at = (rev) => { const r = git(repo, ["show", `${rev}:${file}`]); return r.status === 0 ? r.stdout.split("\n") : null; };
  const testsIn = (lines) => (lines ?? []).flatMap((l, i) => { const p = l.match(FN_LINE)?.[1] === name ? pinAt(lines, i + 1, [name]) : null; return p ? [p] : []; });
  const spans = testsIn(at(x));
  if (spans.length === 0) return parents.every((p) => testsIn(at(p)).length > 0) ? "the merge drops it" : null;
  // Each parent's diff, as the result's lines it changes; a pure deletion
  // after line n is the point n + 0.5.
  const changedIn = parents.map((p) => {
    const set = new Set();
    const diff = mustGit(repo, ["-c", "core.quotePath=false", "diff", "--no-color", "--no-ext-diff", "--no-renames", "--unified=0", p, x, "--", file]);
    for (const line of diff.split("\n")) {
      const h = line.match(/^@@ -\d+(?:,\d+)? \+(\d+)(?:,(\d+))? @@/);
      if (!h) continue;
      const c = Number(h[1]), d = h[2] === undefined ? 1 : Number(h[2]);
      if (d === 0) set.add(c + 0.5);
      for (let k = c; k < c + d; k += 1) set.add(k);
    }
    return set;
  });
  const own = [...changedIn[0]].filter((n) => changedIn.every((s) => s.has(n)));
  return spans.some((s) => own.some((n) => n >= s.start - 0.5 && n <= s.end)) ? "the merge's own resolution changes it" : null;
}

// What changes a pin after the trailer's commit `c`, or null. The branch's
// own commits after `c` are read one by one along the tip's first-parent
// chain. A merge of the base (every parent but the first is an ancestor of
// `base`) is read by `mergeOwnChange`; any other merge, a side branch's, is a
// plain change from its first parent, so a pin change it brings in is the
// branch's. Read one by one, a change a later commit reverts still counts.
// With no merge after `c`, or a carrier off that chain, the whole `c..tip`
// diff is read instead: its net change, so a reverted change does not count.
function changedAfter(repo, c, tip, file, name, firstParents, base) {
  if (c === tip) return null;
  const merges = mustGit(repo, ["rev-list", "--merges", `${c}..${tip}`]).trim();
  if (!merges || !firstParents.has(c)) return spanChange(repo, c, tip, file, name);
  const onBase = (p) => git(repo, ["merge-base", "--is-ancestor", p, base]).status === 0;
  for (const x of mustGit(repo, ["rev-list", "--first-parent", `${c}..${tip}`]).split("\n").filter(Boolean)) {
    const parents = mustGit(repo, ["rev-list", "--parents", "-n", "1", x]).trim().split(" ").slice(1);
    const why = parents.length > 1 && parents.slice(1).every(onBase) ? mergeOwnChange(repo, x, parents, file, name) : spanChange(repo, parents[0], x, file, name);
    if (why) return `${why}, in ${x.slice(0, 8)}`;
  }
  return null;
}

// CI checks out the merge commit GitHub builds: the PR merged into its base,
// or a queue entry merged onto the entry ahead of it. Its second parent is the
// PR head, the shape the walk reads; from the merge itself, a PR commit off the
// first-parent chain falls back to a net diff that holds the base's changes.
// A merge-commit queue is assumed: any other HEAD is an instrument error, never
// read as the head itself (rr-tooling-t2-v2-1).
export function prHead(repo, rev = "HEAD") {
  noShallow(repo);
  const parents = mustGit(repo, ["rev-list", "--parents", "-n", "1", rev]).trim().split(" ").slice(1);
  if (parents.length !== 2) throw new InstrumentError(`--from-merge: ${rev} has ${parents.length} parent(s), not the two of the merge commit CI checks out`);
  return parents[1];
}

// A shallow clone grafts parents away: the records' revs, the merge-base and
// the merge's second parent cannot be read from it.
function noShallow(repo) {
  if (git(repo, ["rev-parse", "--is-shallow-repository"]).stdout.trim() === "true") {
    throw new InstrumentError("this is a shallow clone — the records' revs and the merge-base cannot be resolved here (CI: fetch-depth: 0)");
  }
}

export function touched({ repo = REPO, scopes = SCOPES, base, head = "HEAD" }) {
  noShallow(repo);
  const mb = mustGit(repo, ["merge-base", base, head]).trim();
  const tip = mustGit(repo, ["rev-parse", head]).trim();

  // What each record's close texts name: identifiers (pin candidates) and paths.
  const named = []; // { record, idents:Set, paths:Set }
  for (const scope of scopes) {
    const reg = loadRegistry(repo, scope);
    for (const record of Object.keys(reg.records)) {
      const path = join(repo, scope, `${record}.jsonl`);
      if (!existsSync(path)) continue; // validate's finding
      const { file, rev } = JSON.parse(readFileSync(path, "utf8")).criteria_source ?? {};
      if (!rev) continue;
      const { idPattern, end } = sourceOf(reg, record);
      const { items } = parseBlock(readAtRev(repo, rev, file), reg.records[record].anchor, idPattern, end);
      const text = items.map((i) => i.text).join("\n");
      named.push({ record, idents: new Set([...text.matchAll(IDENT)].map((m) => m[1])), paths: new Set([...text.matchAll(PATHISH)].map((m) => m[1])) });
    }
  }

  // Resolve the candidates to test fns at the merge-base (the diff's old side).
  const all = [...new Set(named.flatMap((n) => [...n.idents]))];
  const pins = new Map(); // name -> [{ file, start, end }]
  if (all.length > 0) {
    const grep = git(repo, ["-c", "core.quotePath=false", "grep", "--no-color", "-n", "-E", `fn (${all.join("|")})`, mb, "--", "*.rs"]);
    if (grep.status > 1) throw new InstrumentError(`git grep: ${grep.stderr.trim()}`);
    const files = new Map();
    for (const line of grep.stdout.split("\n").filter(Boolean)) {
      const [, file, n] = line.slice(mb.length + 1).match(/^(.*?):(\d+):/) ?? [];
      if (!file) continue;
      if (!files.has(file)) files.set(file, readAtRev(repo, mb, file).split("\n"));
      const pin = pinAt(files.get(file), Number(n), all);
      if (pin) pins.set(pin.name, [...(pins.get(pin.name) ?? []), { file, ...pin }]);
    }
  }

  const { hunks, deleted } = diffHunks(repo, mb, tip);
  const tipLines = new Map();
  const changed = mustGit(repo, ["-c", "core.quotePath=false", "diff", "--no-color", "--no-ext-diff", "--no-renames", "--name-only", mb, tip]).split("\n").filter(Boolean);
  // Added, overwritten or changed in type on net, so a capture added and
  // removed again in the range is gone; `--no-renames`, so a capture moved to
  // a new path is an add. A merge whose own resolution writes it is a
  // writer too, found below. Only the newest commit that adds or
  // changes the path counts: an earlier ruled one does not cover bytes a
  // later commit wrote.
  // `--no-show-signature`: a user's `log.showSignature` prints the signature
  // check into stdout, between the hashes and inside the bodies. `--no-follow`:
  // a user's `log.follow` would follow a moved capture to its old path and
  // credit the commit that added it there. `--topo-order`: "newest" is by
  // ancestry, never by a commit date a cherry-pick or a skewed clock wrote.
  // `git log` lists no merge for a path, so a merge whose result differs
  // there from every parent (its own resolution wrote the bytes) is found by
  // asking each merge in the range; it counts only when its bytes are the
  // tip's (a merge whose write a later merge discarded wrote nothing that
  // lands), it is the writer when it comes first in topological order, and a
  // merge's write is never ruled.
  const mediaPaths = mustGit(repo, ["diff", "--no-color", "--no-ext-diff", "--no-renames", "--diff-filter=AMT", "--name-only", "-z", mb, tip])
    .split("\0").filter((f) => RAW_MEDIA.test(f));
  const topo = mediaPaths.length ? mustGit(repo, ["rev-list", "--topo-order", `${mb}..${tip}`]).split("\n").filter(Boolean) : [];
  const mergesIn = mediaPaths.length ? mustGit(repo, ["rev-list", "--merges", `${mb}..${tip}`]).split("\n").filter(Boolean) : [];
  const blobAt = (rev, file) => lsTreeBlob(rev, file, git(repo, ["ls-tree", "-z", "--full-tree", rev, "--", `:(literal)${file}`]));
  const parentsOf = new Map(mergesIn.map((c) => [c, mustGit(repo, ["rev-list", "--parents", "-n", "1", c]).trim().split(" ").slice(1)]));
  const media = mediaPaths.map((file) => {
    const writers = mustGit(repo, ["log", "--no-show-signature", "--no-follow", "--topo-order", "--format=%H", "--diff-filter=AMT", "--no-renames", `${mb}..${tip}`, "--", `:(literal)${file}`]).split("\n").filter(Boolean);
    const atTip = blobAt(tip, file);
    for (const m of mergesIn) { const own = blobAt(m, file); if (own !== null && own === atTip && parentsOf.get(m).every((p) => blobAt(p, file) !== own)) writers.push(m); }
    writers.sort((x, y) => topo.indexOf(x) - topo.indexOf(y));
    const by = writers[0] ?? null;
    const merge = by !== null && mergesIn.includes(by);
    const kept = by !== null && !merge ? keptBy(mustGit(repo, ["log", "--no-show-signature", "-1", "--format=%B", by]), file) : null;
    return { file, by, merge, kept, ruled: kept ? by : null };
  });

  // Each trailer keeps the commit it sits on: it covers a pin's changes in
  // that commit and the commits before it, never a later commit's.
  const parsed = mustGit(repo, ["log", "--no-show-signature", "--format=%x1e%H%n%B", `${mb}..${tip}`]).split("\x1e").filter(Boolean)
    .flatMap((entry) => {
      const [commit, ...body] = entry.split("\n");
      return body.map((l) => l.trim()).filter((l) => l.startsWith("Re-verified:")).map((line) => ({ line, commit }));
    })
    // A trailer covers pins only in a form the rule admits; the reason otherwise.
    .map(({ line, commit }) => ({ line, commit, ...readTrailer(line) }));
  const trailers = parsed.filter((t) => !t.problem);
  const refused = parsed.filter((t) => t.problem);

  // Commits newest first, so a pin's latest carrier is tried first.
  const order = mustGit(repo, ["rev-list", "--topo-order", `${mb}..${tip}`]).split("\n").filter(Boolean);
  const firstParents = new Set(mustGit(repo, ["rev-list", "--first-parent", `${mb}..${tip}`]).split("\n").filter(Boolean));
  const later = new Map(); // `${commit} ${file} ${name}` -> why | null
  const hits = [];
  for (const { record, idents } of named) {
    for (const name of idents) {
      for (const pin of pins.get(name) ?? []) {
        const why = whyHit(repo, pin, name, hunks, deleted, tip, tipLines);
        if (!why) continue;
        const carriers = trailers.filter((t) => t.record === record && (t.pin === null || t.pin === name))
          .sort((x, y) => order.indexOf(x.commit) - order.indexOf(y.commit));
        let cover = null;
        let late = null;
        for (const t of carriers) {
          const key = `${t.commit} ${pin.file} ${name}`;
          if (!later.has(key)) later.set(key, changedAfter(repo, t.commit, tip, pin.file, name, firstParents, base));
          const after = later.get(key);
          if (!after) { cover = t; break; }
          late ??= `changed after its Re-verified trailer at ${t.commit.slice(0, 8)} (${after})`;
        }
        hits.push({ record, pin: name, file: pin.file, start: pin.start, end: pin.end, why: cover ? why : (late ?? why), cover });
      }
    }
  }
  const advisory = named.map(({ record, paths }) => ({
    record,
    files: changed.filter((f) => [...paths].some((p) => f === p || f.startsWith(p.endsWith("/") ? p : `${p}/`))),
  })).filter((a) => a.files.length > 0);
  return { mb, tip, records: named.length, pins: pins.size, hits, advisory, refused, media };
}

// The object `file` names at `rev`, from `ls-tree -z`'s answer; null when
// `rev` has no such path. Not `rev-parse <rev>:<file>`: it exits 1 both for a
// path the commit lacks and for a tree it cannot read, so a failed read would
// pass as absent and drop a merge from the writers. `ls-tree` answers an
// absent path with exit 0 and no entry, and fails on a tree it cannot read
// (measured, git 2.54.0, 2026-12-08: exit 1 with a subtree object removed).
export function lsTreeBlob(rev, file, { status, stdout, stderr, error }) {
  if (error || status !== 0) throw new InstrumentError(`git ls-tree ${rev} -- ${file}: ${error ? error.message : stderr.trim()}`);
  if (stdout === "") return null;
  const m = stdout.match(/^\d+ \w+ ([0-9a-f]+)\t([^\0]*)\0$/);
  if (!m || m[2] !== file) throw new InstrumentError(`git ls-tree ${rev} -- ${file} answered ${JSON.stringify(stdout)}`);
  return m[1];
}

// One capture's line in `touched`'s report; every self-test case builds it,
// so no capture's shape can crash the report.
export function mediaLine(m) {
  if (m.ruled) return `  ok    ${m.file} — a screenshot or recording, kept at ${m.ruled.slice(0, 8)} under ${m.kept}`;
  const fix = m.by === null
    ? `or, where a ruling keeps it: no commit in the range writes it (a merge kept bytes from before the base), so remove it and add it back in a plain commit that carries \`Capture-kept: ${m.file} — <ruling id>\` and that ruling's \`Ruling:\` trailer`
    : m.merge
      ? `or, where a ruling keeps it: merge ${m.by.slice(0, 8)}'s own resolution wrote it, and a merge's write is never kept, so write it in a plain commit that carries \`Capture-kept: ${m.file} — <ruling id>\` and that ruling's \`Ruling:\` trailer`
      : `or, where a ruling keeps it, add \`Capture-kept: ${m.file} — <ruling id>\` and that ruling's \`Ruling:\` trailer to ${m.by.slice(0, 8)}, the newest commit that writes it`;
  return `  FAIL  ${m.file} — a screenshot or recording stays out of the repository: archive it and name it in the record's derivation.raw_archive (tools/evidence/README.md "Evidence tiers"), ${fix}`;
}

// The one pass rule `touched`'s exit reads, so the self-test checks the exit's own decision.
export const touchedPasses = (t) => t.hits.every((h) => h.cover) && t.media.every((m) => m.ruled);

function printTouched(t) {
  const failed = t.hits.filter((h) => !h.cover);
  console.log(`touched: ${t.pins} pin(s) named by ${t.records} record(s); ${t.mb.slice(0, 8)}..${t.tip.slice(0, 8)} touches ${t.hits.length}, ${failed.length} without a Re-verified trailer; writes ${t.media.length} screenshot(s) or recording(s), ${t.media.filter((m) => !m.ruled).length} not kept by a Capture-kept trailer`);
  for (const h of t.hits) {
    const where = `${h.file}:${h.start}-${h.end}`;
    if (h.cover) console.log(`  ok    ${h.record} \`${h.pin}\` (${where}) — Re-verified: ${h.cover.how}`);
    else console.log(`  FAIL  ${h.record} \`${h.pin}\` (${where}) — ${h.why}; add \`Re-verified: ${h.record} ${h.pin} — <splice <text naming a panoptest run id> at <sha> | mechanical: <why> | operator ruling <date>>\` to a commit in the range at or after the last commit that changes it`);
  }
  for (const r of t.refused) console.log(`  refused trailer: ${r.line} — ${r.problem}`);
  for (const m of t.media) console.log(mediaLine(m));
  if (t.advisory.length) {
    console.log("advisory — records whose close texts name a path this diff touches (the PR template's \"Evidence touched\" block):");
    for (const a of t.advisory) console.log(`  ${a.record}: ${a.files.join(", ")}`);
  }
  return touchedPasses(t);
}

// --- census: owed/release-readiness/t9/75, once, before the public release ---
//
// `touched` guards later PRs, and only for pins a registered record names
// (t9/74). Work merged before then may have edited a test that a closed doc
// cites with no `Re-verified:` trailer. The census reads every backticked
// test name in the closed docs, takes the commit that first cited it in each
// doc, and compares the test's span there with the release head, by the same
// `pinAt` / `spanChange` reading as `touched`. A change is covered by a
// trailer naming the pin (any record) in a form `readTrailer` accepts, on a
// commit between the citation and the head, with no change to the pin after
// it. Blind spots: README "census".

// The closed docs: whole folders of closed tracks, the byzantion phases its
// README marks CLOSED (1 to 10), the two other PRDs whose headers read CLOSED
// at H (byzantion's vLLM backend and repo-correctness hardening), the
// release-readiness PRD's close-text section, and every owed or future item
// that is closed.
const CENSUS_WHOLE = [/^docs\/prds\/gortyn\/(?!owed\/).*\.md$/, /^docs\/prds\/v1\.0\/.*\.md$/, /^docs\/foundation\/.*\.md$/, /^docs\/prds\/byzantion\/phase-(?:[1-9]|10)-[^/]*\.md$/, /^docs\/prds\/byzantion\/vllm-backend\.md$/, /^docs\/prds\/repo-correctness-hardening\.md$/];
const CENSUS_SECTIONS = { "docs/prds/release-readiness/README.md": "## Close texts" };
const CENSUS_ITEM = /^docs\/(?:future|prds\/[^/]+\/owed\/[^/]+)\/(?!README\.md$)[^/]+\.md$/;
const CENSUS_CLOSED = /^> \*\*Status:\*\* (?:Fixed|Resolved)\b/m;

export function censusCorpus(repo, head) {
  const files = mustGit(repo, ["-c", "core.quotePath=false", "ls-tree", "-r", "--name-only", head, "--", "docs"]).split("\n").filter(Boolean);
  const docs = [];
  for (const file of files) {
    if (CENSUS_WHOLE.some((re) => re.test(file))) docs.push({ file });
    else if (file in CENSUS_SECTIONS) docs.push({ file, section: CENSUS_SECTIONS[file] });
    else if (CENSUS_ITEM.test(file) && CENSUS_CLOSED.test(readAtRev(repo, head, file))) docs.push({ file });
  }
  return docs;
}

// The text from the line that starts with `heading` to the next `## `.
function sectionOf(text, heading, file) {
  const lines = text.split("\n");
  const from = lines.findIndex((l) => l.startsWith(heading));
  if (from < 0) throw new InstrumentError(`${file}: no line starting ${JSON.stringify(heading)}`);
  const to = lines.findIndex((l, i) => i > from && l.startsWith("## "));
  return lines.slice(from, to < 0 ? lines.length : to).join("\n");
}

// Each commit in `file`'s history (renames followed), oldest first, with the
// lines it added. A merge shows no diff, so a citation is dated by the
// branch commit that wrote it.
function addedLines(repo, head, file) {
  const log = mustGit(repo, ["-c", "core.quotePath=false", "log", "--follow", "-p", "--no-color", "--no-ext-diff", "--unified=0", "--format=%x1e%H", head, "--", file]);
  return log.split("\x1e").filter(Boolean).map((entry) => {
    const [commit, ...rest] = entry.split("\n");
    return { commit, added: rest.filter((l) => l.startsWith("+") && !l.startsWith("+++")).join("\n") };
  }).reverse();
}

const word = (name) => new RegExp(`(?<![A-Za-z0-9_])${name}(?![A-Za-z0-9_])`);

// The test fns named `name` at `rev`, by file (`pinAt`'s reading).
function testFilesAt(repo, rev, name, cache) {
  const key = `${rev} ${name}`;
  if (cache.has(key)) return cache.get(key);
  const grep = git(repo, ["-c", "core.quotePath=false", "grep", "--no-color", "-n", "-E", `fn ${name}([^A-Za-z0-9_]|$)`, rev, "--", "*.rs"]);
  if (grep.status > 1) throw new InstrumentError(`git grep: ${grep.stderr.trim()}`);
  const files = new Set();
  const read = new Map();
  for (const line of grep.stdout.split("\n").filter(Boolean)) {
    const [, file, n] = line.slice(rev.length + 1).match(/^(.*?):(\d+):/) ?? [];
    // An unparsed line is never dropped: a test it hides would read `not_a_test`.
    if (!file) throw new InstrumentError(`git grep: an unparsed line ${JSON.stringify(line)}`);
    if (!read.has(file)) read.set(file, readAtRev(repo, rev, file).split("\n"));
    if (pinAt(read.get(file), Number(n), [name])) files.add(file);
  }
  cache.set(key, [...files]);
  return cache.get(key);
}

export function census({ repo = REPO, head = "HEAD", docs } = {}) {
  noShallow(repo);
  const tip = mustGit(repo, ["rev-parse", head]).trim();
  docs ??= censusCorpus(repo, tip);

  // Every Re-verified line in the head's history, with the commit it sits on.
  const trailers = mustGit(repo, ["log", "--format=%x1e%H%n%B", tip]).split("\x1e").filter(Boolean).flatMap((entry) => {
    const [commit, ...body] = entry.split("\n");
    return body.map((l) => l.trim()).filter((l) => l.startsWith("Re-verified:")).map((line) => ({ line, commit, ...readTrailer(line) }));
  });
  const ancestor = new Map();
  const isAncestor = (a, b) => {
    const key = `${a} ${b}`;
    if (!ancestor.has(key)) ancestor.set(key, git(repo, ["merge-base", "--is-ancestor", a, b]).status === 0);
    return ancestor.get(key);
  };
  const changes = new Map();
  const changed = (from, file, name) => {
    const key = `${from} ${file} ${name}`;
    if (!changes.has(key)) changes.set(key, spanChange(repo, from, tip, file, name));
    return changes.get(key);
  };
  const tests = new Map();

  const rows = [];
  for (const { file: doc, section } of docs) {
    const whole = readAtRev(repo, tip, doc);
    const text = section ? sectionOf(whole, section, doc) : whole;
    const names = [...new Set([...text.matchAll(IDENT)].map((m) => m[1]))].sort();
    if (names.length === 0) continue;
    const history = addedLines(repo, tip, doc);
    for (const name of names) {
      const cite = history.find((h) => word(name).test(h.added))?.commit ?? null;
      // A later commit that wrote the name into the doc again: an edit made
      // before it may be one the doc's author already saw.
      const last = history.findLast((h) => word(name).test(h.added))?.commit ?? null;
      const row = { doc, name, cited_at: cite, last_cited_at: last, class: null, pins: [] };
      rows.push(row);
      if (!cite) { row.class = "no_citing_commit"; continue; }
      const files = testFilesAt(repo, cite, name, tests);
      if (files.length === 0) {
        row.class = testFilesAt(repo, tip, name, tests).length > 0 ? "test_after_citation" : "not_a_test";
        continue;
      }
      for (const file of files) {
        const why = changed(cite, file, name);
        if (!why) { row.pins.push({ file, why: null, since_last: null, cover: null }); continue; }
        // `spanChange` reads a test fn absent at both ends as no change, so a
        // test removed from a file that stays is named here, never left null.
        const goneAt = (rev) => !testFilesAt(repo, rev, name, tests).includes(file);
        const whyAt = why !== "its file is deleted" && goneAt(tip) ? `its test fn is gone at ${tip.slice(0, 12)}` : why;
        const sinceLast = last === cite ? whyAt : goneAt(last) ? "gone" : changed(last, file, name);
        // The newest accepted trailer after the citation that the pin has not changed since.
        const cover = trailers.find((t) => !t.problem && t.pin === name && isAncestor(cite, t.commit) && !changed(t.commit, file, name));
        const refused = trailers.filter((t) => t.problem && t.pin === name && isAncestor(cite, t.commit)).map((t) => `${t.commit.slice(0, 12)} ${t.line}`);
        row.pins.push({ file, why: whyAt, since_last: sinceLast, cover: cover ? `${cover.commit.slice(0, 12)} ${cover.line}` : null, ...(refused.length ? { refused } : {}) });
      }
      row.class = row.pins.some((p) => p.why && !p.cover) ? "changed_uncovered" : row.pins.some((p) => p.why) ? "changed_covered" : "unchanged";
    }
  }
  return { head: tip, docs: docs.length, rows };
}

const CENSUS_CLASSES = ["unchanged", "changed_covered", "changed_uncovered", "test_after_citation", "not_a_test", "no_citing_commit"];

function printCensus(c) {
  for (const r of c.rows) console.log(JSON.stringify(r));
  const counts = CENSUS_CLASSES.map((k) => `${k} ${c.rows.filter((r) => r.class === k).length}`).join(", ");
  console.error(`census: ${c.head}, ${c.docs} closed doc(s), ${c.rows.length} (doc, name) pair(s): ${counts}`);
}

const USAGE = `usage: evidence.mjs build --record NAME --rev SHA --base FILE [--scrape-splices] [--note TEXT]
       evidence.mjs validate
       evidence.mjs resolve NAME ID
       evidence.mjs touched BASE [HEAD | --from-merge]
       evidence.mjs verdicts --record NAME [--root DIR] [--from DIR]... [--home DIR]... [--out FILE]
       evidence.mjs census [HEAD]
       evidence.mjs archive-hash DIR [--manifest]
       evidence.mjs archive-verify DIR --record NAME --label LABEL
       evidence.mjs --self-test`;

// What one `panoptest show <id> --json` answered. Its exit code is the stored
// run's VERDICT, not the call's success: 0 met, 2 violated, 4 instrument_error,
// each with the verdict object on stdout (measured, panoptest 0.6.0-dev
// 804cc6b, 2026-11-03), so a splice's VIOLATED run exits 2 and must still be
// collected. Exit 1 with "no stored run" is the store's miss (null, so a
// `--from` copy is tried); anything else (no panoptest, a `--root` with no
// registry) is an instrument gap, never a miss.
export function showOutcome(id, { status, stdout, stderr, error }) {
  if (error) throw new InstrumentError(`panoptest: ${error.message}`);
  if ([0, 2, 4].includes(status)) {
    let obj;
    try { obj = JSON.parse(stdout); } catch { obj = null; }
    if (obj !== null && typeof obj === "object" && typeof obj.run_id === "string") return stdout;
    throw new InstrumentError(`panoptest show ${id} exited ${status} with no verdict object on stdout: ${stderr.trim()}`);
  }
  if (status === 1 && stderr.includes("no stored run")) return null;
  throw new InstrumentError(`panoptest show ${id} exited ${status}: ${stderr.trim()}`);
}

function panoptestShow(root) {
  return (id) => showOutcome(id, spawnSync("panoptest", ["show", id, "--json", "--root", root], { encoding: "utf8", maxBuffer: 1 << 26 }));
}

function main(argv) {
  const [cmd, ...rest] = argv;
  if (cmd === "--self-test") return countedSelfTest(selfTest, process.env.PANOPTEST_COUNTS_FILE);
  if (cmd === "validate" && rest.length === 0) {
    const problems = validate();
    if (problems.length) { for (const p of problems) console.error(`FAIL: ${p}`); process.exit(1); }
    console.log(`evidence: every registered record under ${SCOPES.join(", ")} agrees with its close texts at its own rev`);
    return;
  }
  if (cmd === "resolve" && rest.length === 2) return void process.stdout.write(resolveCriterion({ record: rest[0], id: rest[1] }));
  if (cmd === "touched" && rest.length === 2 && rest[1] === "--from-merge") {
    if (!printTouched(touched({ base: rest[0], head: prHead(REPO) }))) process.exit(1);
    return;
  }
  if (cmd === "touched" && (rest.length === 1 || rest.length === 2)) {
    if (!printTouched(touched({ base: rest[0], head: rest[1] ?? "HEAD" }))) process.exit(1);
    return;
  }
  if (cmd === "census" && rest.length <= 1) return printCensus(census({ head: rest[0] ?? "HEAD" }));
  if (cmd === "verdicts") {
    const opts = { from: [], home: [] };
    for (let i = 0; i < rest.length; i += 1) {
      if (rest[i] === "--from" && i + 1 < rest.length) opts.from.push(resolve(rest[++i]));
      else if (rest[i] === "--home" && i + 1 < rest.length) opts.home.push(rest[++i]);
      else if (["--record", "--root", "--out"].includes(rest[i]) && i + 1 < rest.length) opts[rest[i].slice(2)] = rest[++i];
      else { console.error(USAGE); process.exit(2); }
    }
    if (!opts.record) { console.error(USAGE); process.exit(2); }
    // `--out` only ever creates: a salvage never replaces a file already there.
    if (opts.out && existsSync(resolve(opts.out))) {
      console.error(`${resolve(opts.out)} already exists; --out writes only a new file`);
      process.exit(2);
    }
    // A record merged before the verdicts file existed is closed: its
    // evidence directory takes dated notes, never a file written over it.
    if (PRE_VERDICTS.has(`${scopeOf(REPO, SCOPES, opts.record).scope}/${opts.record}`) && !opts.out) {
      console.error(`${opts.record} predates the verdicts file and is closed; write a salvage elsewhere with --out FILE`);
      process.exit(2);
    }
    const root = resolve(opts.root ?? process.cwd());
    const got = collectVerdicts({ record: opts.record, show: panoptestShow(root), from: opts.from, home: opts.home });
    if (got.missing.length) {
      for (const id of got.missing) console.error(`FAIL: ${id}: no stored run under ${root}, and no ${id}/meta.json under ${opts.from.join(", ") || "any --from"}`);
      console.error(`nothing written: ${got.missing.length} of ${got.ids.length} cited runs were not found`);
      process.exit(1);
    }
    if (got.ids.length === 0) return void console.log(`${opts.record}: its close texts cite no run ids; nothing to write`);
    const out = opts.out ? resolve(opts.out) : join(REPO, got.path);
    mkdirSync(dirname(out), { recursive: true });
    writeFileSync(out, got.lines.join(""), { flag: opts.out ? "wx" : "w" });
    const meta = got.sources.filter((src) => src === "meta").length;
    return void console.log(`${out}: ${got.ids.length} verdicts (${got.ids.length - meta} from the store, ${meta} from run directories)`);
  }
  // `--manifest` prints the manifest itself, whose sha256 is the digest: a
  // reader can check the one against the other with any sha256 tool.
  if (cmd === "archive-hash" && rest.length >= 1 && rest.length <= 2 && (rest.length === 1 || rest[1] === "--manifest")) {
    let got;
    try { got = archiveManifest(resolve(rest[0])); } catch (e) { console.error(e.message); process.exit(2); }
    if (rest[1] === "--manifest") return void process.stdout.write(got.manifest);
    return void console.log(`${got.sha256}  (${got.files} files, ${got.bytes} bytes)`);
  }
  if (cmd === "archive-verify") {
    const opts = {};
    for (let i = 1; i < rest.length; i += 1) {
      if (["--record", "--label"].includes(rest[i]) && i + 1 < rest.length) opts[rest[i].slice(2)] = rest[++i];
      else { console.error(USAGE); process.exit(2); }
    }
    if (!rest[0] || rest[0].startsWith("--") || !opts.record || !opts.label) { console.error(USAGE); process.exit(2); }
    let r;
    try { r = verifyArchive({ dir: resolve(rest[0]), record: opts.record, label: opts.label }); } catch (e) { console.error(e.message); process.exit(2); }
    if (!r.ok) { console.error(`FAIL: ${opts.record} ${opts.label}: the record pins ${r.want}, ${rest[0]} hashes to ${r.got.sha256} (${r.got.files} files)`); process.exit(1); }
    return void console.log(`${opts.record} ${opts.label}: ${r.got.sha256} matches (${r.got.files} files, ${r.got.bytes} bytes)`);
  }
  if (cmd === "build") {
    const opts = {};
    for (let i = 0; i < rest.length; i += 1) {
      if (rest[i] === "--scrape-splices") opts.scrapeSplices = true;
      else if (["--record", "--rev", "--base", "--note"].includes(rest[i]) && i + 1 < rest.length) opts[rest[i].slice(2)] = rest[++i];
      else { console.error(USAGE); process.exit(2); }
    }
    if (!opts.record || !opts.rev || !opts.base) { console.error(USAGE); process.exit(2); }
    opts.base = readFileSync(opts.base, "utf8");
    return void process.stdout.write(build(opts));
  }
  console.error(USAGE);
  process.exit(2);
}

// panoptest's evidence-self-test (expect pass) and its discriminate-evidence
// twin (expect fail) read the self-test's counts with the `declared` parser.
// The self-test stops at its first miss, so each check that passes adds one
// to selfTestRan. When panoptest names a counts file, a clean run writes
// {"run": the checks passed, "failed": 0}; a miss, or any other exception
// from a case, {"run": the checks passed + 1, "failed": 1}, and exits 1. A
// FixtureError or an InstrumentError writes nothing, which panoptest reads as
// instrument_error. The fixture faults are exactly these: a fixture git
// command (`g`, and the holed repository's set-up), git resolving another
// repository than the fixture (an inherited GIT_DIR), a fixture file write
// (`w`, and the census fixture's `edit` missing the text it replaces) and
// the temp dir; any other fault inside a check (a symlink, a removal, a
// read) counts as its miss.
// A FixtureError still exits 1, not 2: the pre-push hook reads 2 as a host
// gap and lets the push through.
class FixtureError extends Error {}
// A temp dir that cannot be made is the fixture's fault, not a miss: under
// the discriminate-evidence twin a counted failure would read MET.
const fixtureTempDir = (prefix) => {
  try { return mkdtempSync(join(tmpdir(), prefix)); } catch (e) { throw new FixtureError(`self-test: cannot make a temp dir: ${e.message}`); }
};
let selfTestRan = 0;
function countedSelfTest(body, countsFile) {
  const write = (failed) => { if (countsFile) writeFileSync(countsFile, `${JSON.stringify({ run: selfTestRan + failed, failed })}\n`); };
  try { body(); } catch (e) { if (!(e instanceof InstrumentError || e instanceof FixtureError)) write(1); throw e; }
  write(0);
}

// Hermetic: a throwaway git repo holding a synthetic PRD, a registry and two
// built records that validate — then one mutation per check, each of which
// must be refused. The instrument proves it discriminates before it is trusted.
function selfTest() {
  const root = fixtureTempDir("evidence-");
  const env = { ...GIT_ENV, GIT_CONFIG_GLOBAL: "/dev/null", GIT_CONFIG_SYSTEM: "/dev/null" };
  const g = (...args) => {
    const r = spawnSync("git", ["-C", root, "-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", ...args], { encoding: "utf8", env });
    if (r.status !== 0) throw new FixtureError(`self-test: git ${args.join(" ")}: ${r.stderr}`);
    return r.stdout.trim();
  };
  const w = (p, s) => {
    try { mkdirSync(dirname(join(root, p)), { recursive: true }); writeFileSync(join(root, p), s); } catch (e) { throw new FixtureError(`self-test: cannot write ${p}: ${e.message}`); }
  };
  const SCOPE = "results";
  const reg = {
    file: "prd.md",
    id_pattern: "T-\\d+[a-z]?|SR-\\d+",
    require_registered: "^T\\d.*\\.jsonl$",
    records: {
      "T1.1": { anchor: "*Close texts (2026-01-01, test/1.1" },
      "T1.2": { anchor: "**1.2 — the second group**" },
      // A second PRD in the same directory: the entry names its own source,
      // and its own end — no milestone heading follows its block.
      "T2.1": { anchor: "*Close texts (2026-01-02, test/2.1", file: "prd2.md", id_pattern: "U-\\d+", end: "**Next window**" },
    },
  };
  const prd2 = `# PRD two

*Close texts (2026-01-02, test/2.1 — evidence \`results/T2.1.jsonl\`).*

- **U-1 — the other phase's item.** Shipped. Splice \`20260102-000000Z-1-000003\`.
- **U-2 — and its second.** Shipped. Run \`20261104-052044Z-70297-000000\`.
- **U-4 — the third: PARTLY MET; the rest is \`future/0001\`.** Shipped in part.
- **U-5 — the fourth: DESCOPED by the operator's ruling.** Not built.

**Next window**

- **U-3 — a normative item in the close-text shape.** Not a close text.
`;
  // Every shape that has bitten: a hard-wrapped headline, a run id carrying a
  // `Z`, a non-`T-` id whose bold closes without a period, an in-place group
  // with no italic anchor, prose after the last item, a normative list.
  const prd = (lead = "") => `${lead}# PRD

## Items

**1.1 — the first group**
- **T-1** the normative text, which is not a close text.
- **T-2** likewise.

*Close texts (2026-01-01, test/1.1 — evidence \`results/T1.1.jsonl\`).*

- **T-1 — the first headline.** Shipped. Splice \`20260101-000000Z-1-000001\`
  turned it red, and the text goes on after the id.
- **T-2 — a headline that is long enough to be hard-wrapped onto
  a second line.** Shipped: \`thing\`.

*The light review (one pass).* Nothing here belongs to T-2.

**1.2 — the second group**
- **T-3a — in place.** Shipped. Splice \`20260101-000000Z-1-000002\`.
- **SR-1 — added by the review** (not a kickoff item). Shipped.

**1.3 — the third group**
- **T-4** still normative.

## Tail
`;
  // Pretty-printed, with a float and an escape that a parse → stringify round
  // trip would both rewrite.
  const stub = (name) => `{\n  "hypothesis": "${name}", "run_id": "r", "ci_run": "c", "host": "h", "pin": "p",\n  "derivation": { "gates_local": "g \\u2014 \\"q\\"", "elapsed_secs": 75.0, "tests": "t", "splices": {"instrument": "i"} },\n  "verdict": "MET", "notes": "n, with  two spaces"\n}\n`;
  // A fixed local home, so no case depends on who runs the suite.
  const opts = { repo: root, scopes: [SCOPE], localHome: join(root, "localhome") };
  const load = (name) => JSON.parse(readFileSync(join(root, SCOPE, `${name}.jsonl`), "utf8"));
  const save = (name, rec) => w(`${SCOPE}/${name}.jsonl`, JSON.stringify(rec) + "\n");
  let refused = 0;
  const expectFail = (label, needle) => {
    // A throw is NOT a refusal: an InstrumentError exits 2, which the pre-push
    // lane lets through.
    let p;
    try { p = validate(opts); } catch (e) { throw new Error(`self-test: ${label} threw instead of failing a check: ${e.message}`); }
    if (!p.some((m) => m.includes(needle))) throw new Error(`self-test: ${label} was not refused (problems: ${JSON.stringify(p)})`); selfTestRan += 1;
    refused += 1;
  };
  const expectThrow = (label, needle, fn) => {
    try { fn(); } catch (e) { if (e.message.includes(needle)) { refused += 1; selfTestRan += 1; return; } throw new Error(`self-test: ${label} failed otherwise: ${e.message}`); }
    throw new Error(`self-test: ${label} was not refused`);
  };
  try {
    g("init", "-q", "-b", "main");
    // The fixture must be the repository every later command writes to.
    const gitDir = g("rev-parse", "--absolute-git-dir");
    if (realpathSync(gitDir) !== realpathSync(join(root, ".git"))) throw new FixtureError(`self-test: git resolves ${gitDir}, not the fixture — an inherited GIT_DIR?`); selfTestRan += 1;
    w("prd.md", prd());
    w("prd2.md", prd2);
    w(`${SCOPE}/${REGISTRY}`, JSON.stringify(reg));
    g("add", "-A"); g("commit", "-qm", "the PRD");
    const rev = g("rev-parse", "--short=8", "HEAD");
    // The PRD then MOVES under the records, as it does every milestone: the
    // lines are true at `rev` and wrong in the working tree.
    w("prd.md", prd("a line\nanother\n\n"));
    const built = {};
    for (const name of ["T1.1", "T1.2", "T2.1"]) built[name] = build({ ...opts, record: name, rev, base: stub(name), scrapeSplices: true });
    const verdictFiles = {};
    const base = () => {
      for (const f of readdirSync(join(root, SCOPE))) if (f !== REGISTRY) rmSync(join(root, SCOPE, f), { recursive: true });
      for (const [n, s] of Object.entries(built)) w(`${SCOPE}/${n}.jsonl`, s);
      w(`${SCOPE}/T1.1-baselines.md`, "a sibling, not a record\n");
      for (const [path, s] of Object.entries(verdictFiles)) w(path, s);
    };
    base();

    // The cited runs' verdicts, collected by the real collector: T1.1's and
    // T2.1's from a stand-in store, T1.2's from a run directory copied out
    // before the store pruned it. The worktree sits under the home directory,
    // so a home replaced first would leave `~/wt` where `<worktree>` belongs.
    const home = join(root, "home");
    const wt = join(home, "wt");
    const run = (id, kind) => `{\n  "context": {"config_root": ${JSON.stringify(wt)}, "git": {"common_dir": ${JSON.stringify(`${home}/repo/.git`)}, "worktree_root": ${JSON.stringify(wt)}}},\n  "duration_secs": 13.0,\n  "run_id": "${id}",\n  "target": {"argv": ["cargo", ${JSON.stringify(`panoptest:${wt}/.panoptest/runs/${id}/x.toml`)}]},\n  "verdict": {"kind": "${kind}"}\n}\n`;
    const [r1, r2, r3] = ["20260101-000000Z-1-000001", "20260101-000000Z-1-000002", "20260102-000000Z-1-000003"];
    // A real `panoptest show --json` (0.6.0-dev 804cc6b, 2026-11-04, a scratch
    // registry whose suite sets PROBE_SECRET), byte for byte but its scratch
    // root: the run record keeps the variable's NAME and never its value
    // (`probe-value-7f3a`, absent from the run directory too), and a tree
    // with no git carries no `git` context, so only `config_root` is shortened.
    const r4 = "20261104-052044Z-70297-000000";
    const real = `{
  "context": {
    "config_root": ${JSON.stringify(wt)},
    "root_source": "flag"
  },
  "duration_secs": 0.1058095,
  "finished": "2026-11-04T05:20:44.927011Z",
  "run_dir": ".panoptest/runs/20261104-052044Z-70297-000000",
  "run_id": "20261104-052044Z-70297-000000",
  "schema": 1,
  "started": "2026-11-04T05:20:44.808781Z",
  "state": "finished",
  "target": {
    "argv": [
      "sh",
      "-c",
      "test -n \\"$PROBE_SECRET\\""
    ],
    "cwd": ".",
    "env_names": [
      "PROBE_SECRET"
    ],
    "kind": "suite",
    "name": "envprobe"
  },
  "tool_exit": 0,
  "verdict": {
    "counts": {},
    "evidence": "weak",
    "kind": "met"
  }
}
`;
    const store = { [r1]: run(r1, "met"), [r3]: run(r3, "instrument_error"), [r4]: real };
    const show = (id) => store[id] ?? null;
    const copied = join(root, "copied-runs");
    w(`copied-runs/${r2}/meta.json`, run(r2, "violated"));
    for (const name of ["T1.1", "T1.2", "T2.1"]) {
      const got = collectVerdicts({ ...opts, record: name, show, from: [join(root, "nowhere"), copied], home });
      if (got.missing.length) throw new Error(`self-test: ${name}'s verdicts missed ${got.missing.join(", ")}`); selfTestRan += 1;
      verdictFiles[got.path] = got.lines.join("");
    }
    const hole = collectVerdicts({ ...opts, record: "T1.2", show, from: [], home });
    if (JSON.stringify(hole.missing) !== JSON.stringify([r2]) || hole.lines.length !== 0) throw new Error(`self-test: a run found nowhere was not reported missing: ${JSON.stringify(hole)}`); selfTestRan += 1;
    expectThrow("a store answering for another run", "names run", () => collectVerdicts({ ...opts, record: "T1.1", show: () => run(r2, "met"), home }));
    base();
    g("add", "-A"); g("commit", "-qm", "the records; the PRD moved");

    const p0 = validate(opts);
    if (p0.length) throw new Error(`self-test: the clean fixture failed: ${JSON.stringify(p0)}`); selfTestRan += 1;
    // Checked AFTER the clean fixture validates: a collector that drops a
    // line must red the check itself, not only this comparison.
    const line = (id, source, kind) => `{"id":"${id}","${source}":{"context":{"config_root":"<worktree>","git":{"common_dir":"~/repo/.git","worktree_root":"<worktree>"}},"duration_secs":13.0,"run_id":"${id}","target":{"argv":["cargo","panoptest:<worktree>/.panoptest/runs/${id}/x.toml"]},"verdict":{"kind":"${kind}"}}}\n`;
    const wantVerdicts = {
      [verdictsFile(SCOPE, "T1.1")]: line(r1, "show", "met"),
      [verdictsFile(SCOPE, "T1.2")]: line(r2, "meta", "violated"),
      [verdictsFile(SCOPE, "T2.1")]: line(r3, "show", "instrument_error") +
        `{"id":"${r4}","show":{"context":{"config_root":"<worktree>","root_source":"flag"},"duration_secs":0.1058095,"finished":"2026-11-04T05:20:44.927011Z","run_dir":".panoptest/runs/${r4}","run_id":"${r4}","schema":1,"started":"2026-11-04T05:20:44.808781Z","state":"finished","target":{"argv":["sh","-c","test -n \\"$PROBE_SECRET\\""],"cwd":".","env_names":["PROBE_SECRET"],"kind":"suite","name":"envprobe"},"tool_exit":0,"verdict":{"counts":{},"evidence":"weak","kind":"met"}}}\n`,
    };
    if (JSON.stringify(verdictFiles) !== JSON.stringify(wantVerdicts)) throw new Error(`self-test: collected ${JSON.stringify(verdictFiles)}, expected ${JSON.stringify(wantVerdicts)}`); selfTestRan += 1;
    const sample = JSON.parse(verdictFiles[verdictsFile(SCOPE, "T2.1")].split("\n")[1]).show.target;
    if (JSON.stringify(sample.env_names) !== '["PROBE_SECRET"]' || JSON.stringify(sample).includes("probe-value")) throw new Error(`self-test: the real sample's environment is ${JSON.stringify(sample)}`); selfTestRan += 1;
    // Synthetic paths, so the case does not depend on where the temp dir is.
    // Shortened only as a value's whole leading path: the root's `-wt2`
    // sibling is not rewritten into `<worktree>-wt2` (the home, which a
    // separator follows there, shortens it), nor is the root before `:`.
    const siblings = `{"context":{"config_root":"/srv/h/wt"},"run_id":"${r1}","target":{"argv":["/srv/h/wt-wt2/y","/srv/h/wt","--root=/srv/h/wt:/x"]},"verdict":{"kind":"met"}}`;
    const sib = collectVerdicts({ ...opts, record: "T1.1", show: () => siblings, home: "/srv/h" }).lines[0];
    if (!sib.includes('"argv":["~/wt-wt2/y","<worktree>","--root=~/wt:/x"]')) throw new Error(`self-test: a sibling path was rewritten: ${sib}`); selfTestRan += 1;
    // Any other occurrence of the root or the home is refused, never guessed
    // at: the root before `:`, a sibling of the root or of the home, outside
    // any home-shaped directory.
    for (const [what, arg] of [["the root before a colon", "--root=/srv/r/wt:/x"], ["a sibling of the root", "/srv/r/wt+2/y"], ["a sibling of the home", "/srv/hfs/z"], ["the root after a space", "root /srv/r/wt is gone"]]) {
      const left = `{"context":{"config_root":"/srv/r/wt"},"run_id":"${r1}","target":{"argv":[${JSON.stringify(arg)}]},"verdict":{"kind":"met"}}`;
      expectThrow(what, "still holds the local path", () => collectVerdicts({ ...opts, record: "T1.1", show: () => left, home: "/srv/h" }));
    }
    // A root spelled with JSON's `\/` escape is the same value once decoded,
    // so it is shortened; only that string is re-encoded.
    const hidden = `{"context":{"config_root":"/srv/r/wt"},"run_id":"${r1}","target":{"argv":["\\/srv\\/r\\/wt\\/x"]},"verdict":{"kind":"met"}}`;
    const unhid = collectVerdicts({ ...opts, record: "T1.1", show: () => hidden, home: "/srv/h" }).lines[0];
    if (!unhid.includes('"argv":["<worktree>/x"]')) throw new Error(`self-test: an escaped root was not shortened: ${unhid}`); selfTestRan += 1;
    // Another host's home directory, which neither shortening knows.
    for (const other of ["/home/box/fleet/x", "/var/home/box/fleet/x", "/Users/someone/x", "C:\\Users\\someone\\x", "/mnt/c/Users/someone/x", "/System/Volumes/Data/Users/someone/x", "--root=/home/box/x"]) {
      const boxed = run(r1, "met").replace('"argv": ["cargo", ', `"argv": ["cargo", ${JSON.stringify(other)}, `);
      expectThrow(`another host's home (${other})`, "holds the home directory", () => collectVerdicts({ ...opts, record: "T1.1", show: () => boxed, home }));
    }
    // A record whose runs came from two hosts: each host's home is named,
    // and a line holding both is shortened whole; with either home alone the
    // other is refused, as it is for any home not named.
    const twoHost = `{"context":{"config_root":"/srv/r/wt","git":{"common_dir":"/Users/someone/repo/.git"}},"run_id":"${r1}","target":{"argv":["panoptest:/home/box/fleet/x"]},"verdict":{"kind":"met"}}`;
    const both = collectVerdicts({ ...opts, record: "T1.1", show: () => twoHost, home: ["/home/box", "/Users/someone"] }).lines[0];
    if (!both.includes('"common_dir":"~/repo/.git"') || !both.includes('"argv":["panoptest:~/fleet/x"]')) throw new Error(`self-test: a two-host line was not shortened: ${both}`); selfTestRan += 1;
    // A named home inside a longer path (odin's physical `/var/home/<x>`) is
    // not shortened into `/var~`: it is left whole and refused.
    const physical = twoHost.replace('"config_root":"/srv/r/wt"', '"config_root":"/srv/r/wt","cwd":"/var/home/box/fleet/x"');
    expectThrow("a named home inside a longer path", "still holds the local path", () => collectVerdicts({ ...opts, record: "T1.1", show: () => physical, home: ["/home/box", "/Users/someone"] }));
    // Every other place a named home can sit inside a value is refused, not
    // shortened: each shape #805's rounds measured (rr-b20-record-9).
    for (const [what, cwd] of [
      ["a non-ASCII prefix", "/mnt/caf\u00e9/home/box/x"], ["a `+` prefix", "/srv/c++/home/box/x"],
      ["a space in a directory name", "/mnt/my dir/home/box/x"], ["a Unix `:` directory", "/srv/a:/home/box/x"],
      ["a drive letter", "C:/home/box/x"], ["a drive letter after `;`", "a;C:/home/box/x"],
      ["a drive letter after `,`", "a,C:/home/box/x"], ["a drive letter after `(`", "(C:/home/box/x"],
      ["a drive letter after a newline", "line\nC:/home/box/x"], ["a verbatim drive path", "\\\\?\\C:/home/box/x"],
      ["a verbatim prefix", "\\\\?\\/home/box/x"], ["a newline", "line\n/home/box/x"], ["a glued flag", "-I/home/box/inc"],
      ["a single-dash flag", "-D=/home/box/x"], ["a Unix `\\` sibling", "/home/box\\evil/y"],
    ]) {
      const inside = twoHost.replace('"config_root":"/srv/r/wt"', `"config_root":"/srv/r/wt","cwd":${JSON.stringify(cwd)}`);
      expectThrow(`a named home after ${what}`, "still holds the local path", () => collectVerdicts({ ...opts, record: "T1.1", show: () => inside, home: ["/home/box", "/Users/someone"] }));
    }
    // The local home is kept when other homes are named: a run of this host
    // under a home that is not home-shaped (`/root`) is still shortened.
    const local = `{"context":{"config_root":"/srv/r/wt"},"run_id":"${r1}","target":{"cwd":"/srv/localhome/x"},"verdict":{"kind":"met"}}`;
    const localLine = collectVerdicts({ ...opts, record: "T1.1", show: () => local, home: ["/home/box"], localHome: "/srv/localhome" }).lines[0];
    if (!localLine.includes('"cwd":"~/x"')) throw new Error(`self-test: the local home was dropped when another was named: ${localLine}`); selfTestRan += 1;
    // A path in an object key is checked like any value.
    const keyed = local.replace('"cwd":"/srv/localhome/x"', '"files":{"/srv/localhomefs/z":1}');
    expectThrow("a local-home sibling in an object key", "still holds the local path", () => collectVerdicts({ ...opts, record: "T1.1", show: () => keyed, home: ["/home/box"], localHome: "/srv/localhome" }));
    // A home nested inside the root is shortened by the home, the longer path.
    const nested = `{"context":{"config_root":"/srv"},"run_id":"${r1}","target":{"cwd":"/srv/h/x"},"verdict":{"kind":"met"}}`;
    const nestedLine = collectVerdicts({ ...opts, record: "T1.1", show: () => nested, home: "/srv/h" }).lines[0];
    if (!nestedLine.includes('"cwd":"~/x"')) throw new Error(`self-test: a home nested in the root was not shortened as the home: ${nestedLine}`); selfTestRan += 1;
    // And checked: a sibling of that local home is refused, though it is not
    // home-shaped.
    const localSib = local.replace("/srv/localhome/x", "/srv/localhomefs/z");
    expectThrow("a sibling of the local home", "still holds the local path", () => collectVerdicts({ ...opts, record: "T1.1", show: () => localSib, home: ["/home/box"], localHome: "/srv/localhome" }));
    for (const one of ["/home/box", "/Users/someone"]) expectThrow(`a two-host line with one home (${one})`, "holds the home directory", () => collectVerdicts({ ...opts, record: "T1.1", show: () => twoHost, home: one }));
    // A home the record spells with a JSON escape is the same value once
    // decoded, so it is shortened too.
    const escaped = run(r1, "met").replace(JSON.stringify(`${home}/repo/.git`), JSON.stringify(`${home}/repo/.git`).replace(/\//g, "\\/"));
    const unesc = collectVerdicts({ ...opts, record: "T1.1", show: () => escaped, home }).lines[0];
    if (!unesc.includes('"common_dir":"~/repo/.git"')) throw new Error(`self-test: an escaped home was not shortened: ${unesc}`); selfTestRan += 1;
    // A Unix home that itself holds a `\` is not Windows-shaped: a value that
    // continues it with another `\` names a sibling, and is refused.
    const unixBs = `{"context":{"config_root":"/srv/r/wt"},"run_id":"${r1}","target":{"cwd":"/srv/a\\\\b\\\\c/y"},"verdict":{"kind":"met"}}`;
    expectThrow("a Unix home containing `\\`", "still holds the local path", () => collectVerdicts({ ...opts, record: "T1.1", show: () => unixBs, home: "/srv/a\\b" }));
    // A Windows home followed by `\` is a whole leading path.
    const win = `{"context":{"config_root":"/srv/r/wt"},"run_id":"${r1}","target":{"cwd":"C:\\\\Users\\\\someone\\\\x"},"verdict":{"kind":"met"}}`;
    const winLine = collectVerdicts({ ...opts, record: "T1.1", show: () => win, home: "C:\\Users\\someone" }).lines[0];
    if (!winLine.includes('"cwd":"~\\\\x"')) throw new Error(`self-test: a Windows home was not shortened: ${winLine}`); selfTestRan += 1;
    // The same Windows home behind the verbatim prefix `\\?\` is inside a
    // longer path, and is refused (the shape #805 measured).
    const verbatim = win.replace('"cwd":"C:', '"cwd":"\\\\\\\\?\\\\C:');
    expectThrow("a Windows home behind the verbatim prefix", "still holds the local path", () => collectVerdicts({ ...opts, record: "T1.1", show: () => verbatim, home: "C:\\Users\\someone" }));
    const t11 = load("T1.1"), t12 = load("T1.2"), t21 = load("T2.1");
    if (t21.criteria_source.file !== "prd2.md" || t21.criteria.map((c) => `${c.id}@${c.close_text_line}`).join(" ") !== "U-1@5 U-2@6 U-4@7 U-5@8") throw new Error(`self-test: the second PRD's record built ${JSON.stringify(t21)}`); selfTestRan += 1;
    const shape = [t11.criteria.map((c) => `${c.id}@${c.close_text_line}`).join(" "), t12.criteria.map((c) => `${c.id}@${c.close_text_line}`).join(" "), t11.criteria[1].expected, t12.criteria[1].expected].join(" | ");
    const wantShape = "T-1@11 T-2@13 | T-3a@19 SR-1@20 | a headline that is long enough to be hard-wrapped onto a second line | added by the review";
    if (shape !== wantShape) throw new Error(`self-test: built ${JSON.stringify(shape)}, expected ${JSON.stringify(wantShape)}`); selfTestRan += 1;
    // One criterion per status, each derived from its headline alone.
    const statuses = [t11.criteria[0], ...t21.criteria].map((c) => `${c.id}:${c.status}`).join(" ");
    if (statuses !== "T-1:evaluated U-1:evaluated U-2:evaluated U-4:partly_met U-5:descoped") throw new Error(`self-test: statuses built ${statuses}`); selfTestRan += 1;
    if (Object.keys(t11).join(",") !== "hypothesis,run_id,ci_run,host,pin,criteria_source,derivation,criteria,criteria_count,verdict,notes") throw new Error(`self-test: key order is ${Object.keys(t11)}`); selfTestRan += 1;
    if (build({ ...opts, record: "T1.1", rev, base: built["T1.1"], scrapeSplices: true }) !== built["T1.1"]) throw new Error("self-test: re-emitting a record from itself is not byte-identical"); selfTestRan += 1;
    const kept = '"derivation":{"gates_local":"g \\u2014 \\"q\\"","elapsed_secs":75.0,"tests":"t","splices":{"instrument":"i","run_ids_in_close_texts":["20260101-000000Z-1-000001"],"count_in_close_texts":1}},';
    if (!built["T1.1"].includes(kept) || !built["T1.1"].includes('"notes":"n, with  two spaces"}')) throw new Error(`self-test: an author-sourced field did not survive byte for byte: ${built["T1.1"]}`); selfTestRan += 1;
    const t1 = resolveCriterion({ ...opts, record: "T1.1", id: "T-1" }), t2 = resolveCriterion({ ...opts, record: "T1.1", id: "T-2" });
    if (!t1.includes("goes on after the id")) throw new Error("self-test: a body was truncated at the Z of its run id"); selfTestRan += 1;
    if (t2.includes("light review")) throw new Error("self-test: the last item absorbed the prose after it"); selfTestRan += 1;

    const mutate = (name, fn) => { base(); const rec = load(name); fn(rec); save(name, rec); };
    mutate("T1.1", (r) => { r.criteria.pop(); r.criteria_count = 1; }); expectFail("a dropped item", "missing item T-2");
    mutate("T1.1", (r) => { r.criteria.push({ ...r.criteria[0], id: "T-9" }); r.criteria_count = 3; }); expectFail("an extra item", "extra item T-9");
    mutate("T1.1", (r) => { r.criteria.reverse(); }); expectFail("reordered items", "not in the close texts' order");
    mutate("T1.2", (r) => { r.criteria[1].close_text_line += 1; }); expectFail("a shifted line", "does not start that item");
    mutate("T1.2", (r) => { r.criteria[0].close_text_line = 20; }); expectFail("a line pointing at another item", "starts at line 19");
    mutate("T1.1", (r) => { r.criteria[0].expected = "the first headline, reworded"; }); expectFail("a reworded headline", 'headline is "the first headline"');
    mutate("T1.1", (r) => { r.criteria_count = 3; }); expectFail("a criteria_count that disagrees", "criteria_count is 3");
    mutate("T1.1", (r) => { r.criteria[0].actual = "copied prose"; }); expectFail("the copied form", "carries `actual`");
    mutate("T1.1", (r) => { delete r.criteria[0].status; }); expectFail("a criterion missing a key", "keys are");
    mutate("T1.1", (r) => { r.criteria[1] = { ...r.criteria[1], id: "T-1" }; }); expectFail("a duplicate id", "duplicate criterion id T-1");
    mutate("T1.1", (r) => { r.criteria[0].pass = false; }); expectFail("a failing criterion", "pass is false");
    mutate("T2.1", (r) => { r.criteria[2].status = "evaluated"; }); expectFail("a PARTLY MET headline left evaluated", "U-4 status is evaluated, its headline says partly_met");
    mutate("T2.1", (r) => { r.criteria[3].status = "evaluated"; }); expectFail("a DESCOPED headline left evaluated", "U-5 status is evaluated, its headline says descoped");
    mutate("T2.1", (r) => { r.criteria[2].status = "descoped"; }); expectFail("a status naming the other gap", "U-4 status is descoped, its headline says partly_met");
    mutate("T2.1", (r) => { r.criteria[2].expected = "the third: PARTLY MET, then DESCOPED"; }); expectFail("a recorded headline with a status word outside its verdict", "U-4's headline names PARTLY MET or DESCOPED outside its verdict");
    mutate("T1.1", (r) => { r.criteria[0].status = "partly_met"; }); expectFail("partly_met beside a plain headline", "T-1 status is partly_met, its headline says evaluated");
    mutate("T1.1", (r) => { r.criteria[0].status = "descoped"; }); expectFail("descoped beside a plain headline", "T-1 status is descoped, its headline says evaluated");
    mutate("T1.1", (r) => { r.criteria[0].status = "deferred"; }); expectFail("a status outside the grammar", "T-1 status is deferred, not one of");
    mutate("T1.1", (r) => { r.criteria_source.rev = "deadbeef"; }); expectFail("an unknown rev", "does not resolve");
    mutate("T1.1", (r) => { delete r.criteria_source.rev; }); expectFail("a dropped rev", "must never be dropped");
    mutate("T1.1", (r) => { r.criteria_source.file = "other.md"; }); expectFail("another source file", "the registry says");
    mutate("T2.1", (r) => { r.criteria_source.file = "prd.md"; }); expectFail("the registry's default file for a record that names its own", 'the registry says "prd2.md"');
    mutate("T1.1", (r) => { r.hypothesis = "T1.2"; }); expectFail("a record under another name", 'hypothesis is "T1.2"');
    mutate("T1.1", (r) => { r.derivation.splices.run_ids_in_close_texts.push("20260101-000000Z-1-000009"); r.derivation.splices.count_in_close_texts = 2; }); expectFail("an edited splice list", "run_ids_in_close_texts disagrees");
    mutate("T1.1", (r) => { delete r.verdict; }); expectFail("a dropped historical field", "record lacks verdict");
    // The verdicts file: each way it can disagree with the close texts.
    const v11 = verdictsFile(SCOPE, "T1.1");
    const withVerdicts = (text) => { base(); w(v11, text); };
    base(); rmSync(join(root, v11)); expectFail("a cited record without its verdicts", "is missing");
    withVerdicts(""); expectFail("a verdict dropped", `has no verdict for ${r1}`);
    withVerdicts(wantVerdicts[v11] + line(r3, "show", "met")); expectFail("a verdict for a run not cited", `holds ${r3}`);
    withVerdicts(wantVerdicts[v11] + wantVerdicts[v11]); expectFail("a duplicate verdict", `duplicate line for ${r1}`);
    withVerdicts(line(r1, "show", "met").replace(`"run_id":"${r1}"`, `"run_id":"${r2}"`)); expectFail("a verdict for another run", `show.run_id is "${r2}"`);
    withVerdicts(line(r1, "show", "passed")); expectFail("a verdict kind outside panoptest's", 'verdict.kind is "passed"');
    withVerdicts(line(r1, "copy", "met")); expectFail("a line from neither source", "keys are id,copy");
    withVerdicts(`{"id":"${r1}",`); expectFail("a line that is not JSON", ":1 is not JSON");
    const v21 = verdictsFile(SCOPE, "T2.1");
    base(); w(v21, wantVerdicts[v21].split("\n").filter(Boolean).reverse().join("\n") + "\n"); expectFail("verdicts out of the close texts' order", "not in the close texts' order");
    // Reordered AND one line malformed: both are reported in one run.
    base(); w(v21, [line(r4, "show", "met").replace('"kind":"met"', '"kind":"passed"'), line(r3, "show", "instrument_error")].join(""));
    { const p = validate(opts); if (!p.some((m) => m.includes('verdict.kind is "passed"')) || !p.some((m) => m.includes("not in the close texts' order"))) throw new Error(`self-test: a reordered file with a bad line reported ${JSON.stringify(p)}`); refused += 1; selfTestRan += 1; }
    // A verdicts file beside an open record's own is checked line by line too.
    base(); w(join(dirname(v11), "verdicts-salvaged.jsonl"), line(r2, "show", "met") + line(r2, "show", "met")); expectFail("an open record's malformed extra verdicts file", "verdicts-salvaged.jsonl: duplicate line for");
    // A record registered before the file existed is skipped, and only that one.
    base(); rmSync(join(root, v11));
    const elsewhere = validate({ ...opts, preVerdicts: new Set(["other/T1.1"]) });
    if (!elsewhere.some((m) => m.startsWith("T1.1: ") && m.includes("is missing"))) throw new Error(`self-test: another scope's T1.1 excused this one: ${JSON.stringify(elsewhere)}`); selfTestRan += 1;
    refused += 1;
    const grandfathered = validate({ ...opts, preVerdicts: new Set([`${SCOPE}/T1.1`]) });
    if (grandfathered.length) throw new Error(`self-test: a record that predates the verdicts file was checked: ${JSON.stringify(grandfathered)}`); selfTestRan += 1;
    rmSync(join(root, verdictsFile(SCOPE, "T1.2")));
    const others = validate({ ...opts, preVerdicts: new Set([`${SCOPE}/T1.1`]) });
    if (!others.some((m) => m.startsWith("T1.2: ") && m.includes("is missing"))) throw new Error(`self-test: the grandfather set excused a record outside it: ${JSON.stringify(others)}`); selfTestRan += 1;
    refused += 1;
    // A closed record's verdicts files are checked line by line, never against
    // its close texts: an uncited id passes, a malformed line does not.
    const closed = { ...opts, preVerdicts: new Set([`${SCOPE}/T1.1`]) };
    base(); w(v11, wantVerdicts[v11] + line(r3, "show", "met"));
    const extra = validate(closed);
    if (extra.length) throw new Error(`self-test: a closed record's uncited verdict was refused: ${JSON.stringify(extra)}`); selfTestRan += 1;
    w(join(dirname(v11), "verdicts-salvaged.jsonl"), line(r2, "show", "met") + line(r2, "show", "met"));
    if (!validate(closed).some((m) => m.startsWith("T1.1: ") && m.includes("duplicate line for"))) throw new Error("self-test: a closed record's malformed salvage was not refused"); selfTestRan += 1;
    refused += 1;
    // A name two scopes register is refused by validate, as by scopeOf: a real
    // second scope whose registry also names T1.1.
    base(); w(`results2/${REGISTRY}`, JSON.stringify({ ...reg, records: { "T1.1": reg.records["T1.1"] } }));
    if (!validate({ ...opts, scopes: [SCOPE, "results2"] }).some((m) => m === "T1.1: registered in results and results2 — rename the new record")) throw new Error("self-test: validate passed a name two scopes register"); selfTestRan += 1;
    refused += 1;
    expectThrow("a record registered in two scopes", "is registered in results and results2", () => collectVerdicts({ ...opts, scopes: [SCOPE, "results2"], record: "T1.1", show, home }));
    rmSync(join(root, "results2"), { recursive: true });

    // A raw capture kept outside the repository, and the record's pointer to it.
    // Written in two orders; the names sort differently by bytes than by locale
    // (`Z` before `a`, ` ` before `/`).
    const capture = (dir, order) => { for (const f of order) w(`${dir}/${f}`, `bytes of ${f}\n`); return join(root, dir); };
    const names = ["b.txt", "a/c.png", "a b.txt", "Z.txt"];
    const capA = capture("capture-a", names), capB = capture("capture-b", [...names].reverse());
    const ma = archiveManifest(capA);
    const wantManifest = ["Z.txt", "a b.txt", "a/c.png", "b.txt"].map((f) => `${createHash("sha256").update(`bytes of ${f}\n`).digest("hex")}  ${f}\n`).join("");
    if (ma.manifest !== wantManifest || ma.sha256 !== createHash("sha256").update(wantManifest).digest("hex") || ma.files !== 4) throw new Error(`self-test: the manifest is ${JSON.stringify(ma)}`); selfTestRan += 1;
    if (archiveManifest(capB).sha256 !== ma.sha256) throw new Error("self-test: one capture written in another order hashed differently"); selfTestRan += 1;
    symlinkSync(join(capA, "b.txt"), join(capA, "link.txt"));
    expectThrow("a symlink in a capture", "is not a plain file or directory", () => archiveManifest(capA));
    rmSync(join(capA, "link.txt"));
    w("capture-a/caf\u00e9.png", "x");
    expectThrow("a non-ASCII name in a capture", "printable ASCII", () => archiveManifest(capA));
    rmSync(join(capA, "caf\u00e9.png"));
    for (const junk of ["a/.DS_Store", "Thumbs.db", "a/thumbs.db", "a/Desktop.ini", "._b.txt", "a/ehthumbs.db", "a/.directory"]) {
      w(`capture-a/${junk}`, "x");
      expectThrow(`the OS's ${junk} in a capture`, "the OS's metadata", () => archiveManifest(capA));
      rmSync(join(capA, junk));
    }
    // A directory the OS writes is refused by its name, at any depth.
    for (const junk of [".fseventsd", "a/.Spotlight-V100", ".Trashes", "a/$RECYCLE.BIN", "a/.trashes"]) {
      w(`capture-a/${junk}/x`, "x");
      expectThrow(`the OS's ${junk} in a capture`, "the OS's metadata", () => archiveManifest(capA));
      rmSync(join(capA, junk), { recursive: true });
    }
    // A file past one chunk hashes as its whole bytes do.
    const big = Buffer.alloc(2 * ARCHIVE_CHUNK + 7, 0x61);
    big[ARCHIVE_CHUNK] = 0x62;
    w("capture-big/big.bin", big);
    if (archiveManifest(join(root, "capture-big")).manifest !== `${createHash("sha256").update(big).digest("hex")}  big.bin\n`) throw new Error("self-test: a file past one chunk hashed otherwise than its bytes"); selfTestRan += 1;
    w("capture-a/a/-x.png", "x");
    expectThrow("a name starting with `-` in a capture", "a name starting with `-`", () => archiveManifest(capA));
    rmSync(join(capA, "a/-x.png"));
    mkdirSync(join(root, "capture-empty"));
    expectThrow("an empty capture", "holds no files", () => archiveManifest(join(root, "capture-empty")));
    const pointer = (extra = {}) => ({ label: "screens", sha256: ma.sha256, visibility: "private", uri: "corporate-records:evidence/T1.1", note: "~4 files of screenshots", ...extra });
    const publicPointer = { label: "bundle", sha256: ma.sha256, visibility: "public", uri: "https://example.com/evidence/T1.1.tar.zst" };
    const withArchive = (list) => mutate("T1.1", (r) => { r.derivation.raw_archive = list; });
    withArchive([pointer(), publicPointer]);
    { const p = validate(opts); if (p.length) throw new Error(`self-test: a record with a private and a public raw archive failed: ${JSON.stringify(p)}`); selfTestRan += 1; }
    { const r = verifyArchive({ ...opts, dir: capA, record: "T1.1", label: "screens" }); if (!r.ok) throw new Error(`self-test: archive-verify refused its own capture: ${JSON.stringify(r)}`); selfTestRan += 1; }
    w("capture-a/b.txt", "bytes of b.txt, changed\n");
    if (verifyArchive({ ...opts, dir: capA, record: "T1.1", label: "screens" }).ok) throw new Error("self-test: archive-verify passed a changed byte"); selfTestRan += 1;
    refused += 1;
    expectThrow("an unknown archive label", 'no derivation.raw_archive entry labelled "nope"', () => verifyArchive({ ...opts, dir: capA, record: "T1.1", label: "nope" }));
    withArchive([]); expectFail("an empty raw_archive", "raw_archive is not a non-empty array");
    withArchive({ ...pointer() }); expectFail("a raw_archive that is no array", "raw_archive is not a non-empty array");
    withArchive(["screens"]); expectFail("an entry that is no object", "raw_archive[0] is not an object");
    withArchive([{ ...pointer(), size: "4" }]); expectFail("an extra key", "raw_archive[0] keys are");
    withArchive([(({ visibility: _v, ...rest }) => rest)(pointer())]); expectFail("a missing visibility", "raw_archive[0] keys are");
    withArchive([pointer({ label: "" })]); expectFail("an empty label", "raw_archive[0].label is not a non-empty string");
    withArchive([pointer(), publicPointer, pointer()]); expectFail("a duplicate label", 'raw_archive[2]: duplicate label "screens"');
    withArchive([pointer({ sha256: ma.sha256.toUpperCase() })]); expectFail("an uppercase digest", "sha256 is not 64 lowercase hex digits");
    withArchive([pointer({ sha256: ma.sha256.slice(1) })]); expectFail("a short digest", "sha256 is not 64 lowercase hex digits");
    withArchive([pointer({ visibility: "internal" })]); expectFail("a visibility outside the two", 'visibility is "internal"');
    withArchive([{ ...publicPointer, uri: "http://example.com/x" }]); expectFail("a public archive over http", "a public archive needs an https:// uri");
    withArchive([(({ uri: _u, ...rest }) => rest)(publicPointer)]); expectFail("a public archive with no uri", "a public archive needs an https:// uri");
    withArchive([pointer({ uri: "https://example.com/private" })]); expectFail("a private archive linked", "is not <store>:<path>");
    withArchive([pointer({ uri: "/srv/evidence/T1.1" })]); expectFail("a private uri that is an absolute path", "is not <store>:<path>");
    withArchive([pointer({ label: "~/captures/T1.1" })]); expectFail("a label that is a home-relative path", "raw_archive[0].label is a local path");
    withArchive([pointer({ label: "file:captures" })]); expectFail("a label that is a file: path", "raw_archive[0].label is a local path");
    withArchive([pointer({ label: "D:\\captures\\T1.1" })]); expectFail("a label that is a drive-letter path", "raw_archive[0].label is a local path");
    withArchive([pointer({ note: "copied from C:\\Users\\someone\\captures" })]); expectFail("a home directory in the note", "raw_archive[0].note holds the home directory");
    withArchive([pointer({ uri: "corporate-records:C:\\Users\\someone\\x" })]); expectFail("a Windows home in the uri", "raw_archive[0].uri holds the home directory");
    withArchive([pointer({ note: 3 })]); expectFail("a note that is no string", "raw_archive[0].note is not a non-empty string");

    base(); w(`${SCOPE}/T1.1.jsonl`, built["T1.1"] + built["T1.1"]); expectFail("two JSON lines", "exactly one JSON line");
    base(); rmSync(join(root, SCOPE, "T1.2.jsonl")); expectFail("a registered record that is gone", "record missing");
    base(); w(`${SCOPE}/T1.3.jsonl`, built["T1.1"]); expectFail("an unregistered record", "T1.3.jsonl: not in");
    // A missing or incomplete registry is a failed check, not an instrument gap.
    base(); rmSync(join(root, SCOPE, REGISTRY)); expectFail("a deleted registry", `has no ${REGISTRY}`);
    const { records: _dropped, ...noRecords } = reg;
    base(); w(`${SCOPE}/${REGISTRY}`, JSON.stringify(noRecords)); expectFail("an incomplete registry", `${REGISTRY} lacks records`);
    base(); w(`${SCOPE}/${REGISTRY}`, "{"); expectFail("a registry that is not JSON", `${REGISTRY} is not JSON`);
    w(`${SCOPE}/${REGISTRY}`, JSON.stringify(reg));

    // A rev that exists but that HEAD does not descend from.
    g("checkout", "-q", "--orphan", "side"); g("commit", "-qm", "unreachable from main");
    const orphan = g("rev-parse", "--short=8", "HEAD");
    g("checkout", "-q", "-f", "main");
    mutate("T1.1", (r) => { r.criteria_source.rev = orphan; }); expectFail("a non-ancestor rev", "is not an ancestor of HEAD");

    // The docs-only marker. Each range is a run of commits on main, so every
    // D is an ancestor of HEAD; T1.1 is rebuilt at each D, where the PRD has
    // moved, so only the marker decides.
    base();
    const step = (files, msg) => {
      for (const [p, s] of Object.entries(files)) {
        if (s === null) g("rm", "-q", "--", p); else { w(p, s); g("add", "--", p); }
      }
      g("commit", "-qm", msg);
      return g("rev-parse", "--short=8", "HEAD");
    };
    const h0 = g("rev-parse", "--short=8", "HEAD");
    const dA = step({ "docs/a.md": "a\n" }, "docs only");
    step({ "crates/x/src/lib.rs": "// code\n" }, "code");
    const dB = step({ "docs/b.md": "b\n" }, "docs after code");
    step({ "CLAUDE.md": "guide\n" }, "the agent guide");
    const dC = step({ "docs/c.md": "c\n" }, "docs after the guide");
    step({ "crates/y/src/lib.rs": "// code\n" }, "code added");
    const dD = step({ "crates/y/src/lib.rs": null, "docs/d.md": "d\n" }, "code removed, docs added");
    step({ "docs/e.md": "e\n" }, "docs added");
    const dE = step({ "docs/e.md": null }, "docs removed");
    g("checkout", "-q", "-b", "side2");
    step({ "docs/f.md": "f\n" }, "docs on a side branch");
    g("checkout", "-q", "main");
    step({ "docs/g.md": "g\n" }, "docs on main");
    g("merge", "-q", "--no-ff", "-m", "a merge", "side2");
    const dM = g("rev-parse", "--short=8", "HEAD");
    const marked = (d, ciRun) => {
      base();
      const rec = JSON.parse(build({ ...opts, record: "T1.1", rev: d, base: built["T1.1"], scrapeSplices: true }));
      rec.ci_run = ciRun;
      save("T1.1", rec);
    };
    const marker = (h, d, rangeH = h) => `run 1 on the code head (accepted ${h}; ${rangeH}..${d} docs-only), then prose`;
    const expectPass = (label) => {
      const p = validate(opts);
      if (p.length) throw new Error(`self-test: ${label} was refused: ${JSON.stringify(p)}`); selfTestRan += 1;
    };
    marked(dA, marker(h0, dA)); expectPass("(a) a docs-only range under the marker");
    marked(dB, marker(dA, dB)); expectFail("(b) a crates/ path in H..D", `the net diff changes "crates/x/src/lib.rs"`);
    marked(dC, marker(dB, dC)); expectFail("(c) a CLAUDE.md path in H..D", `the net diff changes "CLAUDE.md"`);
    marked(dM, marker(dE, dM)); expectFail("(d) a merge commit in H..D", "no merge commit in H..D");
    marked(dA, marker(orphan, dA)); expectFail("(e) H not an ancestor of D", `${orphan} is not an ancestor of ${dA}`);
    marked(dB, marker(h0, dA)); expectFail("(f) the marker's D is not the rev", `the marker's D is ${dA}, criteria_source.rev is ${dB}`);
    marked(dA, marker("deadbeef", dA)); expectFail("(g) an unresolvable H", "deadbeef does not resolve to one commit");
    marked(dA, marker(dA, dA)); expectFail("(h) H equal to D", "is the docs commit itself");
    marked(dB, `run 1, docs-only (accepted ${dA}): prose that does not match the grammar`); expectPass("(i) an unmarked record over a code range");
    // Each refusal the plan's six checks name beyond (a) to (i).
    marked(dA, marker(h0, dA, g("rev-parse", "--short=12", h0))); expectFail("two spellings of H", "the marker names H as");
    marked(dD, marker(dC, dD)); expectFail("a code path added and removed inside H..D", `changes "crates/y/src/lib.rs"`);
    marked(dE, marker(dD, dE)); expectFail("an empty net diff", "is empty");
    // Text that reads as a marker is held to the grammar, never read as prose.
    marked(dA, `${marker(h0, dA)}; ${marker(h0, dA)}`); expectFail("a second marker", "the marker appears once");
    marked(dA, marker(h0.slice(0, 7), dA)); expectFail("a 7-hex H", "the marker's grammar");
    // A fixed spelling: an uppercased sha with no letter in it would not change.
    marked(dA, marker("DEADBEEF", dA)); expectFail("an uppercase-hex marker", "the marker's grammar");
    // A code file moved into docs/ is a delete outside the set: renames are not followed.
    const hR = g("rev-parse", "--short=8", "HEAD");
    g("mv", "--", "crates/x/src/lib.rs", "docs/moved.rs"); g("commit", "-qm", "code moved into docs");
    const dR = g("rev-parse", "--short=8", "HEAD");
    marked(dR, marker(hR, dR)); expectFail("a code file moved into docs/", `the net diff changes "crates/x/src/lib.rs"`);
    // The loose form's other spellings are held to the grammar too.
    for (const [what, text] of [
      ["a colon after accepted", `(accepted: ${h0}; ${h0}..${dA} docs-only)`],
      ["docs only, unhyphenated", `(accepted ${h0}; ${h0}..${dA} docs only)`],
      ["docs_only", `(accepted ${h0}; ${h0}..${dA} docs_only)`],
      ["a space before the close", `(accepted ${h0}; ${h0}..${dA} docs-only )`],
      ["a space after the open", `( accepted ${h0}; ${h0}..${dA} docs-only)`],
      ["docs and only joined by nothing", `(accepted ${h0}; ${h0}..${dA} docsonly)`],
      ["a tab inside the open", `(\taccepted ${h0}; ${h0}..${dA} docs-only)`],
    ]) { marked(dA, `run 1 ${text}`); expectFail(`a near-miss marker: ${what}`, "the marker's grammar"); }
    marked(dA, `run 1 (Accepted ${h0}; ${h0}..${dA} Docs-Only)`); expectFail("a marker in another case", "the marker's grammar");
    // changelog.d/ is in the set: a range adding a fragment beside docs passes.
    const hL = g("rev-parse", "--short=8", "HEAD");
    const dL = step({ "changelog.d/x.md": "fragment\n", "docs/h.md": "h\n" }, "a changelog fragment and docs");
    marked(dL, marker(hL, dL)); expectPass("a changelog.d/ fragment beside docs under the marker");
    base();

    // The build-side refusals, against PRDs committed on top.
    base();
    const commitPrd = (text) => { w("prd.md", text); g("add", "-A"); g("commit", "-qm", "a broken PRD"); return g("rev-parse", "--short=8", "HEAD"); };
    const at = (text) => () => build({ ...opts, record: "T1.1", rev: commitPrd(text), base: stub("T1.1") });
    expectThrow("a truncating parse", "unbalanced backticks", at(prd().replace("Shipped: `thing`.", "Shipped: `thing.")));
    expectThrow("a registered end that moved", "the close-text block's end moved", () => {
      w("prd2.md", prd2.replace("**Next window**", "**Renamed window**"));
      g("add", "-A"); g("commit", "-qm", "the end moved");
      return build({ ...opts, record: "T2.1", rev: g("rev-parse", "--short=8", "HEAD"), base: stub("T2.1") });
    });
    // A status word outside the verdict is refused, never guessed at.
    for (const [what, headline] of [
      ["a headline naming both statuses", "the first headline: PARTLY MET, then DESCOPED."],
      ["a later `: DESCOPED`", "the first headline: MET, with a deviation: DESCOPED Linux leg."],
      ["a negated mention", "the first headline: MET (NOT DESCOPED, unlike U-5)."],
      ["a verdict with no `: `", "the first headline — PARTLY MET."],
    ]) expectThrow(what, "outside its verdict", at(prd().replace("the first headline.", headline)));
    expectThrow("an item the pattern loses", "the scrape lost 1 of 2", at(prd().replace("- **T-2 — a headline", "- **T-2 - a headline")));
    // An id that may end in a digit, in a third scope: the lost-item check
    // matches by position, so (i) a two-digit-first pattern keeps a three-digit
    // item, and (ii) a two-digit pattern's lost three-digit line is refused even
    // beside a real item named by its prefix. Both run before either can throw,
    // so one run shows each case's outcome.
    const prd3 = (items) => `# PRD three\n\n*Close texts (2026-01-03, test/3.1 — evidence \`results3/T3.1.jsonl\`).*\n\n${items}\n## Tail\n`;
    const third = { ...opts, scopes: ["results3"] };
    const reg3 = (idPattern) => JSON.stringify({ file: "prd3.md", id_pattern: idPattern, require_registered: "^T\\d.*\\.jsonl$", records: { "T3.1": { anchor: "*Close texts (2026-01-03, test/3.1" } } });
    const commit3 = (idPattern, items) => { w(`results3/${REGISTRY}`, reg3(idPattern)); w("prd3.md", prd3(items)); g("add", "-A"); g("commit", "-qm", "a third PRD"); return g("rev-parse", "--short=8", "HEAD"); };
    const pinFailures = [];
    try {
      const rev3 = commit3("V-(?:\\d{2}|[1-9]\\d{2})", "- **V-07 — a two-digit item.** Shipped.\n- **V-104 — a three-digit item.** Shipped.\n");
      w("results3/T3.1.jsonl", build({ ...third, record: "T3.1", rev: rev3, base: stub("T3.1") }));
      const p3 = validate(third);
      if (p3.length) pinFailures.push(`(i) a three-digit item under a two-digit-first pattern did not validate: ${JSON.stringify(p3)}`);
    } catch (e) { pinFailures.push(`(i) a three-digit item under a two-digit-first pattern did not build: ${e.message}`); }
    try {
      expectThrow("(ii) a lost three-digit line beside its two-digit prefix", "the scrape lost 1 of 2", () => build({ ...third, record: "T3.1", rev: commit3("V-\\d{2}", "- **V-10 — the prefix, a real item.** Shipped.\n- **V-104 — a three-digit item.** Shipped.\n"), base: stub("T3.1") }));
    } catch (e) { pinFailures.push(e.message); }
    if (pinFailures.length) throw new Error(`self-test: ${pinFailures.join("; ")}`); selfTestRan += 1;
    g("rm", "-rq", "--", "results3", "prd3.md"); g("commit", "-qm", "the third PRD and its scope removed");
    expectThrow("a block that moved", "the close-text block moved", at(prd().replace("*Close texts (2026-01-01", "*Close texts (2026-01-02")));
    expectThrow("a stub without a verdict", "lacks verdict", () => build({ ...opts, record: "T1.1", rev, base: stub("T1.1").replace('"verdict": "MET", ', "") }));
    expectThrow("an unregistered build", "is in no", () => build({ ...opts, record: "T9.9", rev, base: stub("T9.9") }));

    // Node canonicalizes the loaded module, but argv keeps the caller's
    // checkout spelling. A symlinked checkout must still run the CLI: exit 0
    // with no output would make every evidence command a silent no-op.
    const entry = fileURLToPath(import.meta.url);
    const alias = join(root, "entry through a symlink");
    symlinkSync(dirname(entry), alias, process.platform === "win32" ? "junction" : "dir");
    const cli = spawnSync(process.execPath, [join(alias, basename(entry)), "--not-a-command"], { encoding: "utf8", env: GIT_ENV });
    if (cli.status !== 2 || cli.stderr.trim() !== USAGE) throw new Error(`self-test: the symlinked CLI did not run (status ${cli.status}, stderr ${JSON.stringify(cli.stderr)})`); selfTestRan += 1;

    // `show`'s exit code is the stored verdict: every arm is collected, the
    // store's miss falls through to `--from`, and nothing else is a miss.
    const obj = '{"run_id":"i"}';
    const outcome = (status, stdout, stderr, error) => { try { return showOutcome("i", { status, stdout, stderr, error }); } catch (e) { return e instanceof InstrumentError ? "gap" : "other"; } };
    const table = [[0, obj, "", undefined, obj], [2, obj, "", undefined, obj], [4, obj, "", undefined, obj],
      [4, "", "panoptest: meta.json is corrupt", undefined, "gap"], [2, "not json", "", undefined, "gap"],
      [1, "", "panoptest: no stored run `i` (see `panoptest runs`)", undefined, null],
      [1, "", "panoptest: no panoptest.toml in `/x` (--root names the directory holding it)", undefined, "gap"],
      [3, "", "", undefined, "gap"], [null, "", "", new Error("spawnSync panoptest ENOENT"), "gap"]];
    for (const [status, stdout, stderr, error, want] of table) {
      const got = outcome(status, stdout, stderr, error);
      if (got !== want) throw new Error(`self-test: show exit ${status} (${JSON.stringify(stdout)}, ${JSON.stringify(stderr)}) read as ${JSON.stringify(got)}, not ${JSON.stringify(want)}`); selfTestRan += 1;
      refused += 1;
    }

    // `ls-tree`'s answer: an absent path is null, and a failed read is an
    // instrument gap, never absent (a merge's own write would go unseen). The
    // first two rows are controls (absent, present), not refusals.
    const blob = (status, stdout, stderr, error, file) => { try { return lsTreeBlob("r", file, { status, stdout, stderr, error }); } catch (e) { return e instanceof InstrumentError ? "gap" : "other"; } };
    const oid = "0123456789abcdef0123456789abcdef01234567";
    // The real case the fix is for: a repository missing a subtree object
    // on the path, which `rev-parse <rev>:<file>` reads as absent.
    const holed = join(root, "holed");
    mkdirSync(join(holed, "d"), { recursive: true });
    writeFileSync(join(holed, "d", "a b.png"), "x");
    for (const args of [["init", "-q"], ["add", "-A"], ["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "commit", "-qm", "x"]]) {
      const r = spawnSync("git", ["-C", holed, ...args], { encoding: "utf8", env });
      if (r.status !== 0) throw new FixtureError(`self-test: git ${args.join(" ")} in the holed repository: ${r.stderr}`);
    }
    const sub = git(holed, ["rev-parse", "HEAD:d"]).stdout.trim();
    rmSync(join(holed, ".git", "objects", sub.slice(0, 2), sub.slice(2)));
    const holedRead = git(holed, ["ls-tree", "-z", "--full-tree", "HEAD", "--", ":(literal)d/a b.png"]);
    const blobTable = [[0, "", "", undefined, null], [0, `100644 blob ${oid}\ta b.png\0`, "", undefined, oid],
      // First among the refusals, so a splice of the status arm fails here.
      [holedRead.status, holedRead.stdout, holedRead.stderr, holedRead.error, "gap", "d/a b.png"],
      [0, `100644 blob ${oid}\tother.png\0`, "", undefined, "gap"], [0, "garbled", "", undefined, "gap"],
      [1, "", `error: Could not read ${oid}`, undefined, "gap"], [128, "", "fatal: not a tree object", undefined, "gap"],
      [null, "", "", new Error("spawnSync git EAGAIN"), "gap"],
      // An error beside exit 0 and an entry (synthetic): the error arm alone refuses it.
      [0, `100644 blob ${oid}\ta b.png\0`, "", new Error("spawnSync git ENOBUFS"), "gap"]];
    for (const [status, stdout, stderr, error, want, file = "a b.png"] of blobTable) {
      const got = blob(status, stdout, stderr, error, file);
      if (got !== want) throw new Error(`self-test: ls-tree exit ${status} (${JSON.stringify(stdout)}, ${JSON.stringify(stderr)}) read as ${JSON.stringify(got)}, not ${JSON.stringify(want)}`); selfTestRan += 1;
      if (want === "gap") refused += 1;
    }

    // `--out` only creates: an existing file is refused before anything is read.
    const taken = join(root, "taken.jsonl");
    w("taken.jsonl", "kept\n");
    const over = spawnSync(process.execPath, [entry, "verdicts", "--record", "T1.1", "--out", taken], { encoding: "utf8", env: GIT_ENV });
    if (over.status !== 2 || !over.stderr.includes("already exists") || readFileSync(taken, "utf8") !== "kept\n") throw new Error(`self-test: --out over an existing file was not refused (status ${over.status}, stderr ${JSON.stringify(over.stderr)})`); selfTestRan += 1;
    refused += 1;

    const touchedCases = selfTestTouched(env);
    const censusCases = selfTestCensus(env);
    // countedSelfTest on stub bodies: what each ending writes and throws.
    const countsAt = join(root, "counts.json");
    const miss = new Error("self-test: a stub miss");
    const fault = new InstrumentError("a stub instrument fault");
    const broken = new FixtureError("a stub fixture fault");
    for (const [label, body, file, wantThrown, wantCounts] of [
      ["a clean run", () => { selfTestRan += 2; }, countsAt, null, '{"run":2,"failed":0}\n'],
      ["a miss", () => { selfTestRan += 2; throw miss; }, countsAt, miss, '{"run":3,"failed":1}\n'],
      ["an instrument fault", () => { selfTestRan += 2; throw fault; }, countsAt, fault, null],
      ["a fixture fault", () => { selfTestRan += 2; throw broken; }, countsAt, broken, null],
      ["no counts file named", () => { selfTestRan += 2; }, undefined, null, null],
    ]) {
      const saved = selfTestRan;
      rmSync(countsAt, { force: true });
      selfTestRan = 0;
      let thrown = null;
      try { countedSelfTest(body, file); } catch (e) { thrown = e; } finally { selfTestRan = saved; }
      const counts = existsSync(countsAt) ? readFileSync(countsAt, "utf8") : null;
      if (thrown !== wantThrown || counts !== wantCounts) throw new Error(`self-test: the counts of ${label}: threw ${thrown?.message}, wrote ${JSON.stringify(counts)}`);
      selfTestRan += 1;
    }
    console.log(`self-test: three records (two PRDs) build and validate at a rev the working tree has moved past, a fourth from a third PRD builds and validates with a three-digit item, ${refused} mutations are refused, the symlinked CLI runs, touched decides ${touchedCases} cases, and census decides ${censusCases} cases`);
  } finally { rmSync(root, { recursive: true, force: true }); }
}

// `touched` against its own throwaway repo: a record whose close text names
// two test fns (one of them twice-defined: a test and a same-named helper) and
// a path; each case is a branch off the base, and its verdict is checked.
function selfTestTouched(env) {
  const root = fixtureTempDir("evidence-touched-");
  const g = (...args) => {
    const r = spawnSync("git", ["-C", root, "-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", ...args], { encoding: "utf8", env });
    if (r.status !== 0) throw new FixtureError(`self-test: git ${args.join(" ")}: ${r.stderr}`);
    return r.stdout.trim();
  };
  const w = (p, s) => {
    try { mkdirSync(dirname(join(root, p)), { recursive: true }); writeFileSync(join(root, p), s); } catch (e) { throw new FixtureError(`self-test: cannot write ${p}: ${e.message}`); }
  };
  const rust = (body = "    assert!(guarded());", extra = "") => `fn guarded() -> bool { true }

#[test]
fn the_pinned_case() {
${body}
}

#[test]
fn an_uncited_case() {
    assert!(true);
}

fn a_helper_named_in_prose() {}
${extra}`;
  const prd = `# PRD

*Close texts (2026-01-01, test/1.1 — evidence \`results/T1.1.jsonl\`).*

- **T-1 — the claim.** Shipped in \`src/door.rs\`; pinned by \`the_pinned_case\`, proved to discriminate.
  \`a_helper_named_in_prose\` is named but is no test; the live leg is \`live_e2e::live_case\`, and \`twin_case\` runs in two modules; also \`closer_case\`, \`prop_case\` and \`unicode_case\`.
`;
  // A test whose closing brace carries a comment, last in its file.
  const closer = (extra = "") => `#[test]\nfn closer_case() {\n    assert!(true);\n} // linux only\n${extra}`;
  // A proptest block: an inner #![…] (the case count) sits above the test attribute.
  const props = (between = "") => `#[cfg(test)]\nmod pt {\n${between}    proptest! {\n        #![proptest_config(ProptestConfig::with_cases(8))]\n        #[test]\n        fn prop_case(x in 0u8..4) {\n            prop_assert!(x < 4);\n        }\n    }\n}\n`;
  // Two sibling modules, each with an identical test of one name.
  const twins = (aTop = "") => ["a", "b"].map((m) => `mod ${m} {\n${m === "a" ? aTop : ""}    #[test]\n    fn twin_case() {\n        assert!(true);\n    }\n}\n`).join("\n");
  // A platform-gated live test: a multi-line attribute between the test
  // attribute and the fn, a nested helper fn, and the last item in its file.
  const live = (tail = "    assert!(ready);", extra = "") => `#[tokio::test]
#[cfg_attr(
    not(target_os = "linux"),
    ignore
)]
async fn live_case() {
    fn setup() -> bool {
        true
    }
    let ready = setup();
${tail}
}
${extra}`;
  let cases = 0;
  try {
    g("init", "-q", "-b", "main");
    w("prd.md", prd);
    w("src/door.rs", rust());
    w("src/other.rs", "fn x() {}\n");
    w("tests/live_e2e.rs", live());
    w("src/twins.rs", twins());
    w("src/closer.rs", closer());
    w("src/props.rs", props());
    w("src/ünïcode.rs", "#[test]\nfn unicode_case() {\n    assert!(true);\n}\n");
    w("results/evidence-registry.json", JSON.stringify({ file: "prd.md", id_pattern: "T-\\d+", require_registered: "^T\\d.*\\.jsonl$", records: { "T1.1": { anchor: "*Close texts (2026-01-01, test/1.1" } } }));
    const shots = "docs/prds/x/results/transcripts";
    w(`${shots}/T0/old.png`, "an image committed before the rule");
    g("add", "-A"); g("commit", "-qm", "base");
    const rev = g("rev-parse", "--short=8", "HEAD");
    w("results/T1.1.jsonl", JSON.stringify({ hypothesis: "T1.1", criteria_source: { file: "prd.md", rev } }) + "\n");
    g("add", "-A"); g("commit", "-qm", "the record");
    const opts = { repo: root, scopes: ["results"], base: "main" };
    const commit = (change, message) => { change(); g("add", "-A"); g("commit", "-q", "--allow-empty", "-m", message); };
    const expect = (label, change, message, want) => seq(label, [[change, message]], want);
    // Several commits on one case branch, then the verdict against `base`.
    const seq = (label, steps, want, base = "main", after = () => {}, head = () => "HEAD") => {
      g("checkout", "-q", "-B", `case-${cases}`, "main");
      for (const [change, message] of steps) commit(change, message);
      after();
      const t = touched({ ...opts, base, head: head() });
      const got = { failed: t.hits.filter((h) => !h.cover).map((h) => h.pin).join(","), covered: t.hits.filter((h) => h.cover).map((h) => h.pin).join(","), advisory: t.advisory.map((a) => a.files.join(",")).join(";"), refused: String(t.refused.length), late: String(t.hits.some((h) => h.cover && h.why.startsWith("changed after"))), media: t.media.filter((m) => !m.ruled).map((m) => m.file).join(","), mediaRuled: t.media.filter((m) => m.ruled).map((m) => m.file).join(","), pass: String(touchedPasses(t)), lines: t.media.map(mediaLine).join("\n") };
      // `linesHas`: a fragment the report's capture lines must hold, so a row
      // names WHICH failure it saw, not only that one happened.
      for (const [k, v] of Object.entries(want)) if (k === "linesHas" ? !got.lines.includes(v) : got[k] !== v) throw new Error(`self-test: touched, ${label}: ${k} is ${JSON.stringify(k === "linesHas" ? got.lines : got[k])}, expected ${k === "linesHas" ? "it to hold " : ""}${JSON.stringify(v)} (${JSON.stringify(got)})`);
      cases += 1; selfTestRan += 1;
    };
    expect("an unrelated file", () => w("src/other.rs", "fn y() {}\n"), "other", { failed: "", covered: "", advisory: "" });
    expect("the cited pin edited", () => w("src/door.rs", rust("    assert!(true);")), "weaken", { failed: "the_pinned_case", advisory: "src/door.rs", pass: "false" });
    expect("a line inserted inside the pin", () => w("src/door.rs", rust("    assert!(guarded());\n    let _ = 1;")), "insert", { failed: "the_pinned_case" });
    const weaken = () => w("src/door.rs", rust("    assert!(true);"));
    expect("re-proved by a splice", weaken, "weaken\n\nRe-verified: T1.1 the_pinned_case — splice 20261017-120000Z-1-000001 at abc1234", { failed: "", covered: "the_pinned_case" });
    expect("a mechanical edit, named", weaken, "weaken\n\nRe-verified: T1.1 the_pinned_case — mechanical: the call gained an argument; the assertions are unchanged", { failed: "", covered: "the_pinned_case" });
    expect("an operator ruling for the whole record", weaken, "weaken\n\nRe-verified: T1.1 — operator ruling 2026-10-17", { failed: "", covered: "the_pinned_case" });
    expect("a bare CI run is refused", weaken, "weaken\n\nRe-verified: T1.1 the_pinned_case — CI run", { failed: "the_pinned_case", refused: "1" });
    expect("a record-wide line that is no ruling is refused", weaken, "weaken\n\nRe-verified: T1.1 — mechanical: nothing changed", { failed: "the_pinned_case", refused: "1" });
    expect("a splice with no sha is refused", weaken, "weaken\n\nRe-verified: T1.1 the_pinned_case — splice it went red", { failed: "the_pinned_case", refused: "1" });
    expect("a splice with a label and a backticked run id", weaken, "weaken\n\nRe-verified: T1.1 the_pinned_case — splice S3 `20261017-120000Z-1-000001` at abc1234", { failed: "", covered: "the_pinned_case" });
    expect("a run id with no sha is refused", weaken, "weaken\n\nRe-verified: T1.1 the_pinned_case — splice 20261017-120000Z-1-000001", { failed: "the_pinned_case", refused: "1" });
    expect("an uppercase sha is refused", weaken, "weaken\n\nRe-verified: T1.1 the_pinned_case — splice 20261017-120000Z-1-000001 at ABC1234", { failed: "the_pinned_case", refused: "1" });
    expect("a run id followed by a note", weaken, "weaken\n\nRe-verified: T1.1 the_pinned_case — splice 20261017-120000Z-1-000001 (s1, the guard dropped → red) at abc1234", { failed: "", covered: "the_pinned_case" });
    expect("a nextest run id is not a panoptest one", weaken, "weaken\n\nRe-verified: T1.1 the_pinned_case — splice bb02ef7c-97a2-44c2-a126-e280e4ad80f8 at abc1234", { failed: "the_pinned_case", refused: "1" });
    expect("a run id glued into a longer number is not one", weaken, "weaken\n\nRe-verified: T1.1 the_pinned_case — splice 920261017-120000Z-1-0000019 at abc1234", { failed: "the_pinned_case", refused: "1" });
    expect("a prose splice with a sha is refused", weaken, "weaken\n\nRe-verified: T1.1 the_pinned_case — splice S3 red on odin at abc1234", { failed: "the_pinned_case", refused: "1" });
    expect("a trailer naming another pin", weaken, "weaken\n\nRe-verified: T1.1 an_uncited_case — splice 20261017-120000Z-1-000001 at abc1234", { failed: "the_pinned_case", refused: "0" });
    expect("a trailer naming another record", weaken, "weaken\n\nRe-verified: T9.9 — operator ruling 2026-10-17", { failed: "the_pinned_case" });
    expect("an uncited test and a named non-test edited", () => w("src/door.rs", rust().replace("    assert!(true);", "    assert!(!false);").replace("fn a_helper_named_in_prose() {}", "fn a_helper_named_in_prose() { let _ = 2; }")), "uncited", { failed: "", advisory: "src/door.rs" });
    expect("code after the pin appended", () => w("src/door.rs", rust(undefined, "\nfn more() {}\n")), "append", { failed: "" });
    const head = "#[test]\nfn the_pinned_case()";
    expect("#[ignore] between the test attribute and the pin", () => w("src/door.rs", rust().replace(head, "#[test]\n#[ignore]\nfn the_pinned_case()")), "ignore", { failed: "the_pinned_case" });
    expect("#[ignore] on top of the test attribute", () => w("src/door.rs", rust().replace(head, `#[ignore]\n${head}`)), "ignore on top", { failed: "the_pinned_case" });
    expect("a multi-line attribute added on top", () => w("src/door.rs", rust().replace(head, `#[cfg_attr(\n    not(target_os = "linux"),\n    ignore = "needs a native Linux host"\n)]\n${head}`)), "cfg on top", { failed: "the_pinned_case" });
    expect("an attribute and a comment added on top", () => w("src/door.rs", rust().replace(head, `#[ignore]\n// flaky on CI\n${head}`)), "ignore and comment", { failed: "the_pinned_case" });
    expect("the blank line above the pin replaced by an attribute", () => w("src/door.rs", rust().replace(`}\n\n${head}`, `}\n#[ignore]\n${head}`)), "blank replaced", { failed: "the_pinned_case" });
    expect("an attribute and a block comment added on top", () => w("src/door.rs", rust().replace(head, `#[ignore]\n/* flaky */\n${head}`)), "block comment", { failed: "the_pinned_case" });
    expect("a multi-line attribute with a trailing comment added on top", () => w("src/door.rs", rust().replace(head, `#[cfg_attr(\n    not(target_os = "linux"),\n    ignore = "needs a native Linux host"\n)] // why\n${head}`)), "cfg comment", { failed: "the_pinned_case" });
    expect("#[ignore] on one of two same-named tests in sibling modules", () => w("src/twins.rs", twins("    #[ignore]\n")), "twin ignore", { failed: "twin_case" });
    expect("a same-named test added above while #[ignore] goes on another", () => w("src/twins.rs", `mod c {\n    #[test]\n    fn twin_case() {\n        assert!(true);\n    }\n}\n\n` + twins().replace("mod b {\n    #[test]", "mod b {\n    #[ignore]\n    #[test]")), "twin shift", { failed: "twin_case,twin_case" });
    expect("a test appended after one whose closing brace has a comment", () => w("src/closer.rs", closer("\n#[test]\nfn another() {}\n")), "closer append", { failed: "" });
    expect("a cited proptest's case count cut", () => w("src/props.rs", props().replace("with_cases(8)", "with_cases(1)")), "cases cut", { failed: "prop_case" });
    expect("a multi-line cfg closed by `))]` added on top", () => w("src/door.rs", rust().replace(head, `#[cfg(all(\n    target_os = "linux",\n    feature = "live"\n))]\n${head}`)), "cfg all on top", { failed: "the_pinned_case" });
    expect("a pin in a non-ASCII path edited", () => w("src/ünïcode.rs", "#[test]\nfn unicode_case() {\n    assert!(false);\n}\n"), "unicode", { failed: "unicode_case" });
    expect("the test attribute dropped", () => w("src/door.rs", rust().replace(head, "fn the_pinned_case()")), "untest", { failed: "the_pinned_case" });
    expect("a new test added directly above the pin", () => w("src/door.rs", rust().replace(head, `#[test]\nfn a_new_case() {\n    assert!(guarded());\n}\n\n${head}`)), "new above", { failed: "" });
    expect("a cited live test weakened after its nested fn", () => w("tests/live_e2e.rs", live("    let _ = ready;")), "weaken live", { failed: "live_case" });
    expect("a test appended after the last test in a file", () => w("tests/live_e2e.rs", live(undefined, "\n#[test]\nfn another() {}\n")), "append live", { failed: "" });
    expect("the pin's file deleted", () => rmSync(join(root, "src/door.rs")), "delete", { failed: "the_pinned_case" });
    expect("the pin's file renamed", () => { g("mv", "src/door.rs", "src/door2.rs"); }, "rename", { failed: "the_pinned_case" });
    // A trailer covers its own commit and the ones before it, never a later one.
    const splice = "Re-verified: T1.1 the_pinned_case — splice 20261017-120000Z-1-000001 at abc1234";
    const again = () => w("src/door.rs", rust("    assert!(false);"));
    seq("a trailer, then a later commit changes the pin", [[weaken, `weaken\n\n${splice}`], [again, "again"]], { failed: "the_pinned_case", covered: "" });
    seq("a change, then the trailer on a later commit", [[weaken, "weaken"], [() => {}, `re-proved\n\n${splice}`]], { failed: "", covered: "the_pinned_case" });
    seq("a change, the trailer, another change", [[weaken, "weaken"], [() => {}, `re-proved\n\n${splice}`], [again, "again"]], { failed: "the_pinned_case" });
    seq("a change, a trailer, a change, a second trailer", [[weaken, `weaken\n\n${splice}`], [again, `again\n\n${splice}`]], { failed: "", covered: "the_pinned_case" });
    seq("a later change answered by a record-wide ruling after it", [[weaken, `weaken\n\n${splice}`], [again, "again"], [() => {}, "ruled\n\nRe-verified: T1.1 — operator ruling 2026-11-26"]], { failed: "", covered: "the_pinned_case" });
    seq("a later change reverted before the tip", [[weaken, `weaken\n\n${splice}`], [again, "again"], [weaken, "back"]], { failed: "", covered: "the_pinned_case" });
    // The newer trailer sees the revert as a later change; the older one covers, and a covered hit keeps its own reason.
    seq("a second trailer, then a revert: covered by the first, with no late reason", [[weaken, `weaken\n\n${splice}`], [again, `again\n\n${splice}`], [weaken, "back"]], { failed: "", covered: "the_pinned_case", late: "false" });
    // Main moves under the branch and is merged in: main's change to another
    // line of the pin is main's; a line the merge itself writes is the branch's.
    const liveSplice = "Re-verified: T1.1 live_case — mechanical: the helper's literal is spelled differently; the assertions are unchanged";
    const branchSide = () => w("tests/live_e2e.rs", live().replace("        true\n", "        !false\n"));
    const mainMoves = (resolve) => () => {
      const side = `upstream-${cases}`;
      g("checkout", "-q", "-B", side, "main");
      commit(() => w("tests/live_e2e.rs", live("    assert!(ready && true);")), "main moves");
      g("checkout", "-q", `case-${cases}`);
      g("merge", "-q", "--no-ff", "--no-commit", side);
      resolve();
      g("add", "-A"); g("commit", "-q", "--no-edit");
      return side;
    };
    {
      const n = cases;
      seq("main merged in after the trailer, main having changed another line of the pin", [[branchSide, `branch\n\n${liveSplice}`]], { failed: "", covered: "live_case" }, `upstream-${n}`, mainMoves(() => {}));
    }
    {
      const n = cases;
      const evil = () => { const p = join(root, "tests/live_e2e.rs"); writeFileSync(p, readFileSync(p, "utf8").replace("let ready = setup();", "let ready = setup() || true;")); };
      seq("a merge whose own resolution changes the pin after the trailer", [[branchSide, `branch\n\n${liveSplice}`]], { failed: "live_case", covered: "" }, `upstream-${n}`, mainMoves(evil));
    }
    {
      // With a merge after the trailer the commits are read one by one, so a
      // change a later commit reverts still counts (the plain path reads the
      // net diff and lets it through: the row above "a later change reverted").
      const n = cases;
      const edit = (from, to) => () => { const p = join(root, "tests/live_e2e.rs"); writeFileSync(p, readFileSync(p, "utf8").replace(from, to)); };
      seq("a change and its revert after the trailer, with a merge of the base after them", [[branchSide, `branch\n\n${liveSplice}`], [edit("let ready = setup();", "let ready = setup() && true;"), "change"], [edit("let ready = setup() && true;", "let ready = setup();"), "revert"]], { failed: "live_case", covered: "" }, `upstream-${n}`, mainMoves(() => {}));
    }
    {
      // A side branch off the PR's own branch, not the base: its change is the branch's.
      const sideMerge = () => {
        const side = `side-${cases}`;
        g("checkout", "-q", "-B", side, `case-${cases}`);
        commit(() => w("tests/live_e2e.rs", readFileSync(join(root, "tests/live_e2e.rs"), "utf8").replace("    assert!(ready);", "    assert!(ready || true);")), "side change");
        g("checkout", "-q", `case-${cases}`);
        commit(() => w("src/other.rs", "fn z() {}\n"), "branch moves on");
        g("merge", "-q", "--no-ff", "--no-edit", side);
      };
      seq("a side branch's pin change merged in after the trailer", [[branchSide, `branch\n\n${liveSplice}`]], { failed: "live_case", covered: "" }, "main", sideMerge);
    }
    {
      // CI's head: GitHub's merge commit, read with --from-merge from its second
      // parent, the PR head. A pull request's merge into a base that has since
      // changed another line of the pin (the base is the merge's first parent,
      // as origin/<base> is in CI), and a second queue entry merged onto an
      // earlier entry that did (the base is merge_group.base_sha, main here).
      const moved = (name) => { g("checkout", "-q", "-B", name, "main"); commit(() => w("tests/live_e2e.rs", live("    assert!(ready && true);")), name); };
      const prMerge = (n) => () => { moved(`base-${n}`); g("merge", "-q", "--no-ff", "--no-edit", `case-${n}`); };
      const queueEntry2 = (n) => () => {
        moved(`entry1-${n}`);
        g("checkout", "-q", "-B", `queue-${n}`, "main");
        g("merge", "-q", "--no-ff", "--no-edit", `entry1-${n}`);
        g("merge", "-q", "--no-ff", "--no-edit", `case-${n}`);
      };
      const fromMerge = () => prHead(root);
      let n = cases;
      seq("a pull request's merge, read --from-merge", [[branchSide, `branch\n\n${liveSplice}`]], { failed: "", covered: "live_case" }, `base-${n}^1`, prMerge(n), fromMerge);
      n = cases;
      seq("a second queue entry, read --from-merge", [[branchSide, `branch\n\n${liveSplice}`]], { failed: "", covered: "live_case" }, "main", queueEntry2(n), fromMerge);
      // The same entry with its base read as the entry ahead of it, the
      // merge group's parent commit, the other reading of merge_group.base_sha.
      n = cases;
      seq("a second queue entry, its base the entry ahead, read --from-merge", [[branchSide, `branch\n\n${liveSplice}`]], { failed: "", covered: "live_case" }, `queue-${n}^1`, queueEntry2(n), fromMerge);
      // A known limit of the walk, pinned: from the merge commit itself, the
      // PR's commit is off the first-parent chain, its trailer falls back to the
      // net diff to the merge, and the base's change reads as a later one.
      n = cases;
      seq("a pull request's merge read as the head: the walk's known false failure", [[branchSide, `branch\n\n${liveSplice}`]], { failed: "live_case", covered: "" }, `base-${n}^1`, prMerge(n));
      // --from-merge on a HEAD that is no merge is an instrument error, never HEAD.
      g("checkout", "-q", "main");
      let refused = false;
      try { prHead(root); } catch (e) { if (!(e instanceof InstrumentError)) throw e; refused = true; }
      if (!refused) throw new Error("self-test: touched, --from-merge on a one-parent HEAD: no instrument error"); selfTestRan += 1;
      cases += 1;
    }
    // A screenshot or recording added under a results transcripts folder.
    const shot = `${shots}/T1/screen.png`;
    const kept = (f = shot, id = "rr-x-1") => `Ruling: ${id}\nCapture-kept: ${f} — ${id}`;
    const addShot = (f = shot) => () => w(f, "png bytes");
    expect("a screenshot added", addShot(), "capture", { failed: "", media: shot, pass: "false" });
    expect("a screenshot kept by name under a ruling", addShot(), `capture\n\n${kept()}`, { media: "", mediaRuled: shot, pass: "true" });
    expect("a Ruling: trailer alone keeps no capture", addShot(), "capture\n\nRuling: rr-x-1", { media: shot, pass: "false", linesHas: "the newest commit that writes it" });
    expect("a Ruling: word inside a line is no trailer for a Capture-kept id", addShot(), `capture, see Ruling: rr-x-1\n\nCapture-kept: ${shot} — rr-x-1`, { media: shot, pass: "false" });
    expect("a Capture-kept line whose id is no Ruling: trailer", addShot(), `capture\n\nRuling: rr-x-2\nCapture-kept: ${shot} — rr-x-1`, { media: shot, pass: "false" });
    expect("a Capture-kept line naming another path", addShot(), `capture\n\n${kept(`${shots}/T1/other.png`)}`, { media: shot, pass: "false" });
    expect("the policy's own ruling keeps no capture", addShot(), `capture\n\n${kept(shot, "rr-evidence-tiers-1")}`, { media: shot, pass: "false" });
    expect("the policy's review ruling keeps no capture", addShot(), `capture\n\n${kept(shot, "rr-evidence-tiers-review1-picks-1")}`, { media: shot, pass: "false" });
    expect("an uppercase extension and a space in the name", addShot(`${shots}/T1/Screen Shot 1.PNG`), "capture", { media: `${shots}/T1/Screen Shot 1.PNG` });
    expect("a recording added", addShot(`${shots}/T1/demo.mov`), "capture", { media: `${shots}/T1/demo.mov` });
    expect("a WebM recording added", addShot(`${shots}/T1/demo.webm`), "capture", { media: `${shots}/T1/demo.webm` });
    expect("a text capture added", addShot(`${shots}/T1/audit.jsonl`), "capture", { media: "", pass: "true" });
    expect("an image outside a results transcripts folder", addShot("docs/img/diagram.png"), "diagram", { media: "" });
    expect("a committed screenshot overwritten", addShot(`${shots}/T0/old.png`), "re-crop", { media: `${shots}/T0/old.png`, pass: "false" });
    expect("a committed screenshot overwritten with a Ruling: trailer", addShot(`${shots}/T0/old.png`), `re-crop\n\n${kept(`${shots}/T0/old.png`)}`, { media: "", mediaRuled: `${shots}/T0/old.png` });
    seq("a ruled add, then new bytes with no trailer", [[addShot(), `capture\n\n${kept()}`], [() => w(shot, "other bytes"), "swap"]], { media: shot, pass: "false" });
    expect("a line separator in the name", addShot(`${shots}/T1/a\u2028b.png`), "capture", { media: `${shots}/T1/a\u2028b.png` });
    expect("an M4V recording added", addShot(`${shots}/T1/demo.m4v`), "capture", { media: `${shots}/T1/demo.m4v` });
    expect("a committed screenshot moved", () => g("mv", `${shots}/T0/old.png`, `${shots}/T0/moved.png`), "move", { media: `${shots}/T0/moved.png` });
    expect("a Capture-kept inside a line is no trailer", addShot(), `capture, see Capture-kept: ${shot} — rr-x-1\n\nRuling: rr-x-1`, { media: shot });
    seq("the Ruling: trailer on a later commit than the add", [[addShot(), "capture"], [() => {}, `ruled\n\n${kept()}`]], { media: shot });
    seq("a ruled add removed, then re-added without a trailer", [[addShot(), `capture\n\n${kept()}`], [() => rmSync(join(root, shot)), "removed"], [addShot(), "capture again"]], { media: shot, pass: "false" });
    seq("a screenshot added, then removed", [[addShot(), "capture"], [() => rmSync(join(root, shot)), "removed"]], { media: "" });
    // A merge's own resolution writes the capture after ruled commits on both
    // sides: the merge is the writer, and fails; taking one side's ruled bytes
    // as they are is no write of its own.
    const mergeSide = (own, message) => () => {
      const side = `side-shot-${cases}`;
      g("checkout", "-q", "-B", side, `case-${cases}`);
      commit(() => w(shot, "side bytes"), `side\n\n${kept()}`);
      g("checkout", "-q", `case-${cases}`);
      commit(() => w("src/other.rs", "fn q() {}\n"), "branch moves on");
      g("merge", "-q", "--no-ff", "--no-commit", side);
      if (own) w(shot, "the merge's own bytes");
      g("add", "-A"); if (message) g("commit", "-q", "-m", message); else g("commit", "-q", "--no-edit");
    };
    seq("a merge's own resolution writes a capture after ruled commits", [[addShot(), `capture\n\n${kept()}`]], { media: shot, pass: "false", linesHas: "own resolution wrote it" }, "main", mergeSide(true));
    seq("a merge's own write is not kept even by a Capture-kept line in the merge", [[addShot(), `capture\n\n${kept()}`]], { media: shot, pass: "false", linesHas: "own resolution wrote it" }, "main", mergeSide(true, `merge\n\n${kept()}`));
    seq("a merge takes one side's ruled capture as it is", [[addShot(), `capture\n\n${kept()}`]], { media: "", mediaRuled: shot, pass: "true" }, "main", mergeSide(false));
    // A merge's own write that a later merge discards is not the writer: the
    // ruled commit whose bytes reach the tip is.
    const mergeDiscarded = () => {
      const side = `side-shot-${cases}`;
      g("checkout", "-q", "-B", side, `case-${cases}`);
      g("checkout", "-q", `case-${cases}`);
      commit(() => w("src/other.rs", "fn r() {}\n"), "branch moves on");
      g("checkout", "-q", side);
      g("merge", "-q", "--no-ff", "--no-commit", `case-${cases}`);
      w(shot, "the side merge's own bytes");
      g("add", "-A"); g("commit", "-q", "--no-edit");
      g("checkout", "-q", `case-${cases}`);
      commit(() => w(shot, "the final bytes"), `final\n\n${kept()}`);
      g("merge", "-q", "--no-ff", "-s", "ours", "-m", "take ours", side);
    };
    seq("a side merge's own write discarded by a later merge", [[addShot(), `capture\n\n${kept()}`]], { media: "", mediaRuled: shot, pass: "true" }, "main", mergeDiscarded);
    // The base changes a committed capture after the branch forked, and the
    // branch merges the base keeping its own old bytes: no commit in the range
    // writes them, and the report still names the capture.
    {
      const n = cases;
      const baseMoves = () => {
        g("checkout", "-q", "-B", `upstream-${n}`, "main");
        commit(() => w(`${shots}/T0/old.png`, "the base's re-crop"), "base re-crops");
        g("checkout", "-q", `case-${n}`);
        g("merge", "-q", "--no-ff", "-s", "ours", "-m", "merge the base, keep ours", `upstream-${n}`);
      };
      seq("a merge keeps a capture's bytes from before the base", [[() => w("src/other.rs", "fn s() {}\n"), "branch"]], { media: `${shots}/T0/old.png`, pass: "false", linesHas: "no commit in the range writes it" }, `upstream-${n}`, baseMoves);
    }
    expect("a folded, lowercase Ruling trailer keeps a named capture", addShot(), `capture\n\nruling:\n rr-x-1\nCapture-kept: ${shot} — rr-x-1`, { media: "", mediaRuled: shot, pass: "true" });
    // The user's git config must not reshape the diff the parse reads.
    for (const [k, v] of [["diff.noprefix", "true"], ["color.ui", "always"], ["color.diff", "always"]]) g("config", k, v);
    expect("the pin edited under diff.noprefix and forced colour", weaken, "weaken", { failed: "the_pinned_case" });
    for (const k of ["diff.noprefix", "color.ui", "color.diff"]) g("config", "--unset", k);
    // Nor follow a moved capture back to a ruled add at its old path.
    g("config", "log.follow", "true");
    seq("a ruled add, then moved with no trailer, under log.follow", [[addShot(), `capture\n\n${kept()}`], [() => g("mv", shot, `${shots}/T1/moved.png`), "move"]], { media: `${shots}/T1/moved.png`, pass: "false" });
    g("config", "--unset", "log.follow");
  } finally { rmSync(root, { recursive: true, force: true }); }
  return cases;
}

// `census` against its own throwaway repo: one closed doc cites eight names
// at the first commit, a later commit edits some of the tests, a commit
// carries trailers, a last commit edits more and adds a second closed doc;
// every (doc, name) pair's class is checked, and the corpus filter too.
function selfTestCensus(env) {
  const root = fixtureTempDir("evidence-census-");
  const g = (...args) => {
    const r = spawnSync("git", ["-C", root, "-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", ...args], { encoding: "utf8", env });
    if (r.status !== 0) throw new FixtureError(`self-test: git ${args.join(" ")}: ${r.stderr}`);
    return r.stdout.trim();
  };
  const w = (p, s) => {
    try { mkdirSync(dirname(join(root, p)), { recursive: true }); writeFileSync(join(root, p), s); } catch (e) { throw new FixtureError(`self-test: cannot write ${p}: ${e.message}`); }
  };
  const edit = (p, from, to) => {
    const before = readFileSync(join(root, p), "utf8");
    if (!before.includes(from)) throw new FixtureError(`self-test: census fixture: ${p} lacks ${JSON.stringify(from)}`);
    w(p, before.replace(from, to));
  };
  const test = (name, body = "    assert!(true);") => `#[test]\nfn ${name}() {\n${body}\n}\n`;
  const commit = (message) => { g("add", "-A"); g("commit", "-q", "--allow-empty", "-m", message); };
  let cases = 0;
  try {
    g("init", "-q", "-b", "main");
    w("src/t.rs", ["kept_case", "edited_case", "covered_case", "late_case", "attr_case", "refused_case", "removed_case", "removed_late_case"].map((n) => test(n)).join("\n") + "\nfn not_a_test_case() {}\n");
    w("src/m.rs", test("moved_case"));
    w("docs/closed.md", "# Closed\n\nPinned by `kept_case`, `edited_case`, `covered_case`, `late_case`,\n`attr_case`, `refused_case`, `src::m::moved_case`, `future_case`,\n`removed_case`, `removed_late_case` and `not_a_test_case`.\n");
    w("docs/open.md", "# Open\n\n`kept_case` is cited in a doc outside the census.\n");
    w("docs/future/0001-closed.md", "# future/0001\n\n> **Status:** Fixed\n\n`attr_case` pins the fix.\n");
    w("docs/future/0002-open.md", "# future/0002\n\n> **Status:** Open\n\n`edited_case` is cited by an open item.\n");
    commit("the citations");
    edit("src/t.rs", "fn edited_case() {\n    assert!(true);", "fn edited_case() {\n    assert!(false || true);");
    edit("src/t.rs", "fn covered_case() {\n    assert!(true);", "fn covered_case() {\n    assert!(1 == 1);");
    edit("src/t.rs", "fn late_case() {\n    assert!(true);", "fn late_case() {\n    assert!(2 == 2);");
    edit("src/t.rs", "fn refused_case() {\n    assert!(true);", "fn refused_case() {\n    assert!(3 == 3);");
    edit("src/t.rs", `${test("removed_case")}\n`, "");
    commit("the edits");
    edit("docs/closed.md", "`not_a_test_case`.\n", "`not_a_test_case`.\n\n`late_case` again.\n`removed_case` and `removed_late_case` again.\n");
    commit("the re-verification\n\nRe-verified: X covered_case — mechanical: the assertion is the same truth\nRe-verified: X late_case — mechanical: the assertion is the same truth\nRe-verified: X refused_case — CI run green");
    edit("src/t.rs", "fn late_case() {\n    assert!(2 == 2);", "fn late_case() {\n    assert!(4 == 4);");
    edit("src/t.rs", "#[test]\nfn attr_case", "#[test]\n#[ignore]\nfn attr_case");
    edit("src/t.rs", test("removed_late_case"), "");
    g("mv", "src/m.rs", "src/n.rs");
    w("src/f.rs", test("future_case"));
    w("docs/later.md", "# Later\n\n`edited_case` cited after its edit.\n");
    edit("docs/closed.md", "`late_case` again.\n", "`late_case` again.\n`edited_case` again, after its edit.\n");
    for (const f of ["byzantion/phase-10-x.md", "byzantion/vllm-backend.md", "byzantion/vllm-backend-design-notes.md", "repo-correctness-hardening.md", "byzantion/phase-11-x.md"]) w(`docs/prds/${f}`, "# Doc\n");
    commit("after the trailers");
    // The closed docs outside a track's phase files are named one by one; an open phase or a design note is not read.
    const prds = censusCorpus(root, "HEAD").filter((d) => d.file.startsWith("docs/prds/")).map((d) => d.file).sort();
    if (JSON.stringify(prds) !== JSON.stringify(["docs/prds/byzantion/phase-10-x.md", "docs/prds/byzantion/vllm-backend.md", "docs/prds/repo-correctness-hardening.md"])) throw new Error(`self-test: census corpus took ${JSON.stringify(prds)} of the prds docs`); selfTestRan += 1;
    cases += 1;
    const docs = censusCorpus(root, "HEAD").filter((d) => d.file.startsWith("docs/future/")).map((d) => d.file);
    if (JSON.stringify(docs) !== JSON.stringify(["docs/future/0001-closed.md"])) throw new Error(`self-test: census corpus took ${JSON.stringify(docs)} of the items, not the Fixed one alone`); selfTestRan += 1;
    cases += 1;
    const got = census({ repo: root, docs: [{ file: "docs/closed.md" }, { file: "docs/later.md" }, { file: "docs/future/0001-closed.md" }] });
    const want = {
      "docs/closed.md kept_case": "unchanged",
      "docs/closed.md edited_case": "changed_uncovered",
      "docs/closed.md covered_case": "changed_covered",
      "docs/closed.md late_case": "changed_uncovered",
      "docs/closed.md attr_case": "changed_uncovered",
      "docs/closed.md refused_case": "changed_uncovered",
      "docs/closed.md moved_case": "changed_uncovered",
      "docs/closed.md future_case": "test_after_citation",
      "docs/closed.md not_a_test_case": "not_a_test",
      "docs/closed.md removed_case": "changed_uncovered",
      "docs/closed.md removed_late_case": "changed_uncovered",
      "docs/later.md edited_case": "unchanged",
      "docs/future/0001-closed.md attr_case": "changed_uncovered",
    };
    const seen = Object.fromEntries(got.rows.map((r) => [`${r.doc} ${r.name}`, r.class]));
    for (const [k, v] of Object.entries(want)) {
      if (seen[k] !== v) throw new Error(`self-test: census reads ${k} as ${JSON.stringify(seen[k])}, not ${v}`); selfTestRan += 1;
      cases += 1;
    }
    if (Object.keys(seen).length !== Object.keys(want).length) throw new Error(`self-test: census read ${JSON.stringify(Object.keys(seen))}`); selfTestRan += 1;
    // The column beside the class: changed since the doc's last citation.
    const since = (doc, name) => got.rows.find((r) => r.doc === doc && r.name === name).pins.map((p) => p.since_last !== null);
    for (const [doc, name, want] of [["docs/closed.md", "edited_case", false], ["docs/closed.md", "late_case", true], ["docs/closed.md", "attr_case", true]]) {
      if (JSON.stringify(since(doc, name)) !== JSON.stringify([want])) throw new Error(`self-test: census reads ${doc} ${name} as changed since its last citation ${JSON.stringify(since(doc, name))}, not [${want}]`); selfTestRan += 1;
      cases += 1;
    }
    // A test removed from a file that stays: named gone at the head, and
    // "gone" at a later citation it was already gone at, never null.
    for (const [name, sinceWant] of [["removed_case", "gone"], ["removed_late_case", null]]) {
      const p = got.rows.find((r) => r.doc === "docs/closed.md" && r.name === name).pins;
      const ok = p.length === 1 && /^its test fn is gone at [0-9a-f]{12}$/.test(p[0].why) && (sinceWant === null ? p[0].since_last !== null && p[0].since_last !== "gone" : p[0].since_last === sinceWant);
      if (!ok) throw new Error(`self-test: census reads ${name} as ${JSON.stringify(p)}, not gone at the head with since_last ${sinceWant ?? "a change"}`); selfTestRan += 1;
      cases += 1;
    }
    const refusedRow = got.rows.find((r) => r.name === "refused_case");
    if (!refusedRow.pins[0].refused?.some((l) => l.includes("CI run green"))) throw new Error(`self-test: census did not list refused_case's refused trailer: ${JSON.stringify(refusedRow)}`); selfTestRan += 1;
    cases += 1;
  } finally { rmSync(root, { recursive: true, force: true }); }
  return cases;
}

const isMain = (() => {
  if (!process.argv[1]) return false;
  try { return realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url)); }
  catch { return false; } // An importer such as `node -` has no entry file.
})();
if (isMain) {
  try { main(process.argv.slice(2)); } catch (e) {
    console.error(`${e instanceof InstrumentError ? "INSTRUMENT" : "ERROR"}: ${e.message}`);
    process.exit(e instanceof InstrumentError ? 2 : 1);
  }
}
