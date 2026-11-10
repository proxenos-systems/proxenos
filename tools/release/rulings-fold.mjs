// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Rulings-ledger fragments. A PR writes its new ledger entries to one file of its own
// under docs/decisions/pending/ instead of editing docs/decisions/rulings.md, whose top
// every PR used to insert at, so two PRs adding entries always conflicted. The
// version-bump commit folds the fragments in, beside the changelog's `assemble`:
//
//   node tools/release/rulings-fold.mjs preview [--main <ref>]
//       print each fragment's PR and the entries it carries; touches nothing
//   node tools/release/rulings-fold.mjs fold [--main <ref>]
//       insert every entry into rulings.md at its rule-1 place, fill its "Lands in"
//       with the PR that brought the fragment onto <ref>, then `git rm` the fragments
//       and stage rulings.md; no fragments is a no-op
//
// It matches `changelog.mjs assemble` exactly (operator ruling rr-process-12-7): the PR
// comes from the same lookup (`resolvePr`), the "Merge pull request #N" that brought the
// fragment onto <ref>'s first-parent line, <ref> defaulting to origin/main; anything else
// is refused, never guessed. Like assemble, it runs in the version-bump commit after
// taking main, and nobody folds on an integration branch: a bump made on one leaves the
// fold to the next bump on main (operator ruling rr-process-12-10).
//
// The format lives in docs/decisions/pending/README.md. `lintRulingsFragments` is the
// tree-level half, run by `tools/tracker/tracker.mjs lint` (CI: docs-tracker).

import { readdirSync, readFileSync, realpathSync } from 'node:fs';
import path from 'node:path';
import process from 'node:process';
import { fileURLToPath } from 'node:url';
import { Refusal, git, mainRef, resolvePr, stageReplacing } from './changelog.mjs';

export const LEDGER = 'docs/decisions/rulings.md';
export const PENDING_DIR = 'docs/decisions/pending';
// One ruling id: a lowercase track, then `-<n>` with an optional letter suffix.
export const RULING_ID_RE = /^[a-z][a-z0-9]*(?:[.-][a-z0-9]+)*-\d+[a-z]?$/;
const SLUG = /^[a-z0-9][a-z0-9._-]*\.md$/;
const FRAGMENT_HEADER = '| Id | Date | Decision |';
const LEDGER_HEADER = '| Id | Date | Decision | Lands in |';
const DATE = /^\d{4}-\d{2}-\d{2}$/;
const SECTION = /^### (\S+) — \S/;

// Returns { rows: [{ id, date, cells }], sections: [{ id, date, lines }] } or { error, line }.
export function parseRulingsFragment(text) {
  const lines = text.replace(/\r\n/g, '\n').split('\n');
  if (lines[0] !== FRAGMENT_HEADER || !/^\|-+\|-+\|-+\|$/.test(lines[1] ?? '')) {
    return { error: `the first two lines are the table header \`${FRAGMENT_HEADER}\` and \`|---|---|---|\``, line: 1 };
  }
  const rows = [];
  let i = 2;
  for (; i < lines.length && lines[i].startsWith('|'); i += 1) {
    const m = lines[i].match(/^\| (\S+) \| (\S+) \| (.+) \|$/);
    if (!m) return { error: 'a row is `| <id> | <YYYY-MM-DD> | <decision> |`', line: i + 1 };
    if (!RULING_ID_RE.test(m[1])) return { error: `\`${m[1]}\` is not one ruling id`, line: i + 1 };
    if (/(?:^|[^\\])(?:\\\\)*\|/.test(m[3])) return { error: 'a row has three cells, no unescaped `|` in the decision (the fold adds Lands in)', line: i + 1 };
    if (!DATE.test(m[2])) return { error: `\`${m[2]}\` is not a YYYY-MM-DD date`, line: i + 1 };
    if (rows.some((r) => r.id === m[1])) return { error: `\`${m[1]}\` has two rows`, line: i + 1 };
    rows.push({ id: m[1], date: m[2], cells: lines[i].slice(0, -1) });
  }
  if (rows.length === 0) return { error: 'the table has no rows', line: 3 };
  const sections = [];
  for (; i < lines.length; i += 1) {
    const m = lines[i].match(SECTION);
    if (!m) {
      // A mistyped heading would otherwise ride inside the section above, unchecked.
      if (lines[i].startsWith('#')) return { error: 'a heading is `### <id> — <title>` (an em dash)', line: i + 1 };
      if (sections.length > 0) sections[sections.length - 1].lines.push(lines[i]);
      else if (lines[i].trim()) return { error: 'after the table, only `### <id> — <title>` sections', line: i + 1 };
      continue;
    }
    const row = rows.find((r) => r.id === m[1]);
    if (!row) return { error: `section \`${m[1]}\` has no row in this fragment's table`, line: i + 1 };
    if (sections.some((s) => s.id === m[1])) return { error: `\`${m[1]}\` has two sections`, line: i + 1 };
    sections.push({ id: m[1], date: row.date, lines: [lines[i]], at: i + 1 });
  }
  for (const s of sections) {
    const body = s.lines.slice(1);
    const date = body.find((l) => l.startsWith('- **Date:** '));
    if (date !== `- **Date:** ${s.date}`) return { error: `section \`${s.id}\`: its \`- **Date:**\` must equal its row's`, line: s.at };
    if (body.some((l) => l.startsWith('- **Lands in:**'))) {
      return { error: `section \`${s.id}\`: no \`- **Lands in:**\` line (the fold writes it)`, line: s.at };
    }
    if (!body.some((l) => l.startsWith('- **Supersedes:** '))) {
      return { error: `section \`${s.id}\`: a \`- **Supersedes:**\` line is required (the fold writes Lands in above it)`, line: s.at };
    }
    delete s.at;
    while (!s.lines[s.lines.length - 1].trim()) s.lines.pop();
  }
  return { rows, sections };
}

// The ids in a ledger's summary table: its header and separator, then every row up to the
// first line that is not a table line, so an id-shaped first cell in a later table never
// counts. The same read for the ledger (four columns) and a fragment (three).
export function tableIds(text, header) {
  const lines = text.replace(/\r\n/g, '\n').split('\n');
  const at = lines.findIndex((l) => l.trim() === header);
  const ids = [];
  if (at < 0) return ids;
  for (const l of lines.slice(at + 2)) {
    if (!l.startsWith('|')) break;
    const m = l.match(/^\| ([^|\s]+) \|/);
    if (m) ids.push(m[1]);
  }
  return ids;
}
export const ledgerIds = (text) => tableIds(text, LEDGER_HEADER);
export const fragmentIds = (text) => tableIds(text, FRAGMENT_HEADER);

export function fragmentNames(root) {
  try {
    return readdirSync(path.join(root, PENDING_DIR)).filter((n) => n !== 'README.md').sort();
  } catch (e) {
    if (e.code === 'ENOENT') return [];
    throw e;
  }
}

// Tree-level: every fragment parses, and no id appears twice across rulings.md and the
// fragments (one entry per ruling id, rule 1).
export function lintRulingsFragments(root, findings) {
  const seen = new Map();
  try {
    for (const id of ledgerIds(readFileSync(path.join(root, LEDGER), 'utf8'))) seen.set(id, LEDGER);
  } catch (e) {
    if (e.code !== 'ENOENT') throw e;
  }
  for (const name of fragmentNames(root)) {
    const rel = `${PENDING_DIR}/${name}`;
    if (!SLUG.test(name)) {
      findings.push({ rel, line: 0, msg: 'a fragment is `<slug>.md`, slug lowercase [a-z0-9._-] (README.md aside)' });
      continue;
    }
    const parsed = parseRulingsFragment(readFileSync(path.join(root, rel), 'utf8'));
    if (parsed.error) {
      findings.push({ rel, line: parsed.line, msg: parsed.error });
      continue;
    }
    for (const { id } of parsed.rows) {
      if (seen.has(id)) findings.push({ rel, line: 0, msg: `\`${id}\` already has an entry in ${seen.get(id)} (one entry per ruling id)` });
      else seen.set(id, rel);
    }
  }
}

// --- the fold -------------------------------------------------------------------

// An id outside RULING_ID_RE (a hand-edited ledger heading) is its own track.
const idKey = (id) => {
  const m = id.match(/^(.*)-(\d+)([a-z]?)$/);
  return m ? { track: m[1], n: Number(m[2]), suffix: m[3] } : { track: id, n: 0, suffix: '' };
};

// Where an entry dated `date` with id `id` goes in `list` ([{ id, date }], newest first):
// above every entry of an older date and every same-date entry already there (which merged
// earlier), but below a same-date entry of its own track with a higher number (rule 1).
// An undated entry (`—`, source not recovered) sorts below every date.
function place(list, id, date) {
  const mine = idKey(id);
  let at = list.findIndex((e) => e.date === '—' || e.date <= date);
  if (at < 0) at = list.length;
  list.forEach((e, i) => {
    if (e.date !== date) return;
    const k = idKey(e.id);
    if (k.track === mine.track && (k.n > mine.n || (k.n === mine.n && k.suffix > mine.suffix))) at = Math.max(at, i + 1);
  });
  return at;
}

// Every line of the old ledger, in order, in the new one: the fold only inserts, since a
// merged entry is immutable (rule 3).
export function keepsEveryLine(before, after) {
  const old = before.replace(/\r\n/g, '\n').split('\n');
  let i = 0;
  for (const line of after.replace(/\r\n/g, '\n').split('\n')) if (i < old.length && line === old[i]) i += 1;
  return i === old.length;
}

export function foldLedger(ledgerText, fragments) {
  const cr = ledgerText.match(/\r?\n/)?.[0] === '\r\n' ? '\r' : '';
  const lines = ledgerText.replace(/\r\n/g, '\n').split('\n');
  const head = lines.findIndex((l) => l === LEDGER_HEADER);
  if (head < 0) throw new Refusal(`${LEDGER}: no summary table header \`${LEDGER_HEADER}\``);
  let tableEnd = head + 2;
  while (tableEnd < lines.length && lines[tableEnd].startsWith('|')) tableEnd += 1;
  const rows = lines.slice(head + 2, tableEnd).map((l) => {
    const m = l.match(/^\| (\S+) \| (\S+) \|/);
    return { id: m?.[1] ?? '', date: m?.[2] ?? '—', text: [l] };
  });
  const rulingsAt = lines.findIndex((l, i) => i >= tableEnd && l === '## Rulings');
  if (rulingsAt < 0) throw new Refusal(`${LEDGER}: no \`## Rulings\` heading after the summary table`);
  // The section template sits in an HTML comment under the heading; its `### <id> — …`
  // line is not a section.
  let first = lines.length;
  for (let i = rulingsAt + 1, comment = false; i < lines.length; i += 1) {
    if (comment || lines[i].trimStart().startsWith('<!--')) {
      comment = !lines[i].includes('-->');
      continue;
    }
    if (SECTION.test(lines[i])) { first = i; break; }
  }
  const sections = [];
  for (let i = first; i < lines.length; i += 1) {
    const m = lines[i].match(SECTION);
    if (m) sections.push({ id: m[1], date: '—', text: [] });
    const s = sections[sections.length - 1];
    s.text.push(lines[i]);
    const d = lines[i].match(/^- \*\*Date:\*\* (\d{4}-\d{2}-\d{2})$/);
    if (d && s.date === '—') s.date = d[1];
  }
  const known = new Set(rows.map((r) => r.id));
  // Fragments in merge order, oldest first, and each one's entries bottom up, so a later
  // merge and an earlier-written entry each end higher.
  for (const f of fragments) {
    for (const r of [...f.rows].reverse()) {
      if (known.has(r.id)) throw new Refusal(`${f.rel}: \`${r.id}\` already has an entry in ${LEDGER}`);
      known.add(r.id);
      rows.splice(place(rows, r.id, r.date), 0, { id: r.id, date: r.date, text: [`${r.cells}| ${f.landsIn} |`] });
    }
    for (const s of [...f.sections].reverse()) {
      const sup = s.lines.findIndex((l) => l.startsWith('- **Supersedes:** '));
      const text = [...s.lines.slice(0, sup), `- **Lands in:** ${f.landsIn}`, ...s.lines.slice(sup), ''];
      sections.splice(place(sections, s.id, s.date), 0, { id: s.id, date: s.date, text });
    }
  }
  let tail = sections.flatMap((s) => s.text);
  // The last section of the old file carried the file's final newline as an empty line;
  // keep exactly one empty last line whatever moved to the end.
  while (tail.length > 0 && tail[tail.length - 1] === '') tail.pop();
  if (lines[lines.length - 1] === '') tail.push('');
  if (first === lines.length) tail = ['', ...tail];
  const out = [...lines.slice(0, head + 2), ...rows.flatMap((r) => r.text), ...lines.slice(tableEnd, first), ...tail];
  return out.join(`${cr}\n`);
}

function collect(root, flag) {
  const fragments = [];
  const findings = [];
  for (const name of fragmentNames(root)) {
    const rel = `${PENDING_DIR}/${name}`;
    if (!SLUG.test(name)) {
      findings.push(`${rel}: a fragment is \`<slug>.md\`, slug lowercase [a-z0-9._-]`);
      continue;
    }
    const parsed = parseRulingsFragment(readFileSync(path.join(root, rel), 'utf8'));
    if (parsed.error) findings.push(`${rel}:${parsed.line}: ${parsed.error}`);
    else fragments.push({ rel, ...parsed });
  }
  if (findings.length > 0) throw new Refusal(findings.join('\n'));
  if (fragments.length === 0) return fragments;
  const ref = mainRef(root, flag);
  const chain = git(root, ['rev-list', '--first-parent', '--reverse', ref]).stdout.split('\n').filter(Boolean);
  for (const f of fragments) {
    const r = resolvePr(root, ref, chain, f.rel);
    if (r.reason) f.unresolved = r.reason;
    else Object.assign(f, { at: r.at, landsIn: `#${r.pr}` });
  }
  return fragments;
}

function cmdPreview(root, flag) {
  const fragments = collect(root, flag);
  if (fragments.length === 0) console.log(`(no fragments in ${PENDING_DIR}/)`);
  for (const f of fragments) {
    console.log(`${f.rel}: ${f.landsIn ?? `[#?] — ${f.unresolved}`}: ${f.rows.map((r) => r.id).join(', ')}`);
  }
}

function cmdFold(root, flag) {
  const dirty = git(root, ['status', '--porcelain', '--', LEDGER, PENDING_DIR]).stdout.trim();
  if (dirty) throw new Refusal(`commit or discard these first:\n${dirty}`);
  const fragments = collect(root, flag);
  if (fragments.length === 0) {
    console.log(`rulings fold: no fragments in ${PENDING_DIR}/; nothing to fold`);
    return;
  }
  const unresolved = fragments.filter((f) => f.landsIn === undefined);
  if (unresolved.length > 0) throw new Refusal(unresolved.map((f) => `${f.rel}: no PR to fill Lands in: ${f.unresolved}`).join('\n'));
  fragments.sort((a, b) => a.at - b.at || a.rel.localeCompare(b.rel));
  const before = readFileSync(path.join(root, LEDGER), 'utf8');
  const folded = foldLedger(before, fragments);
  if (!keepsEveryLine(before, folded)) throw new Refusal(`the fold would change or drop a line of ${LEDGER}; nothing written`);
  stageReplacing(root, LEDGER, folded, fragments.map((f) => f.rel));
  const n = fragments.reduce((k, f) => k + f.rows.length, 0);
  console.log(`rulings fold: ${n} entr${n === 1 ? 'y' : 'ies'} from ${fragments.length} fragment(s) folded; `
    + `${LEDGER} and the ${PENDING_DIR}/ deletions are staged for the bump commit`);
}

const USAGE = `rulings-fold — rulings-ledger fragments (format: ${PENDING_DIR}/README.md)

USAGE
  node tools/release/rulings-fold.mjs preview [--main <ref>]
  node tools/release/rulings-fold.mjs fold [--main <ref>]
`;

function main(argv) {
  const args = [...argv];
  let flag = null;
  const i = args.indexOf('--main');
  if (i >= 0) {
    flag = args[i + 1];
    if (!flag) { console.error(USAGE); return 2; }
    args.splice(i, 2);
  }
  const [cmd, ...rest] = args;
  try {
    const top = git(process.cwd(), ['rev-parse', '--show-toplevel']).stdout.trim();
    if (cmd === 'preview' && rest.length === 0) cmdPreview(top, flag);
    else if (cmd === 'fold' && rest.length === 0) cmdFold(top, flag);
    else { console.error(USAGE); return cmd === undefined || cmd === 'help' || cmd === '--help' ? 0 : 2; }
  } catch (e) {
    if (!(e instanceof Refusal)) throw e;
    console.error(`rulings fold: refused: ${e.message}`);
    return 1;
  }
  return 0;
}

if (process.argv[1] && realpathSync(process.argv[1]) === realpathSync(fileURLToPath(import.meta.url))) {
  process.exitCode = main(process.argv.slice(2));
}
