// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Docs tracker — the markdown docs under docs/decisions/ (and, later,
// docs/future/) are the source of truth for tracked items; GitHub issues are a
// generated mirror (ADR 0025). This tool is the whole mechanism:
//
//   lint    validate every in-scope doc against the corpus schema (status enum,
//           date shape, ID uniqueness, filename↔H1 agreement) and check that
//           the generated README index regions are fresh. Exit nonzero on any
//           finding. Runs in CI on every PR (ci.yml `docs-tracker`).
//   index   regenerate the README index tables in place, between the
//           `<!-- tracker:index:begin -->` / `<!-- tracker:index:end -->`
//           markers. The prose around the region stays hand-written.
//
// Portable on purpose (same conventions as tools/offload/offload.mjs): plain
// ESM, `node:` builtins only, no npm deps, runs verbatim under node and bun.
// The schema this enforces is documented in tools/tracker/README.md.

import { readdir, readFile, writeFile } from 'node:fs/promises';
import { fileURLToPath } from 'node:url';
import path from 'node:path';
import process from 'node:process';

const SCRIPT_DIR = path.dirname(fileURLToPath(import.meta.url));
const REPO_ROOT = path.resolve(SCRIPT_DIR, '..', '..');

// Corpus scope switch: lint, index, and sync are all gated by this one list.
// 'future' flips on together with the docs/future/ normalization (PR 3) — the
// corpus fails the schema today by construction (duplicate 0021, missing
// Status headers, three title eras), so the switch must move with the fix.
const SCOPES = ['decisions'];

const INDEX_BEGIN = '<!-- tracker:index:begin -->';
const INDEX_END = '<!-- tracker:index:end -->';

const CORPORA = {
  decisions: {
    dir: 'docs/decisions',
    // `# ADR 0009 — Title` — em dash, zero-padded 4-digit ID matching the filename.
    h1: /^# ADR (\d{4}) — (.+)$/,
    h1Shape: '# ADR NNNN — Title',
    statusEnum: ['Draft', 'Proposed', 'Accepted', 'Superseded', 'Deprecated'],
    indexHeader: ['| # | Title | Status |', '|---|---|---|'],
    indexRow: (doc) =>
      `| [${doc.id}](./${doc.file}) | ${escapePipes(doc.title)} | ${doc.status} |`,
  },
};

function escapePipes(s) {
  return s.replaceAll('|', '\\|');
}

// --- parsing ----------------------------------------------------------------

// A doc's machine-read surface is its H1 plus the metadata blockquote directly
// under it. Inside the blockquote, `> **Field:** value` lines start fields;
// other `> …` lines are free prose/continuations (many fields wrap). Blank
// `>` lines break paragraphs. Only Status/Date/Superseded-by are validated —
// everything else in the blockquote is deliberately unconstrained.
const FIELD_RE = /^> \*\*([A-Za-z][A-Za-z0-9 ()-]*):\*\* ?(.*)$/;
// The drifted variant this repo used in places (`> **Status: Open**`) — match
// it only to produce a targeted error.
const COLON_INSIDE_RE = /^>\s*\*\*([A-Za-z][A-Za-z0-9 ()-]*):\s/;

function parseDoc(corpusName, file, text, findings) {
  const corpus = CORPORA[corpusName];
  const rel = `${corpus.dir}/${file}`;
  const lines = text.split('\n');
  const fail = (line, msg) => findings.push({ rel, line, msg });

  const idFromName = file.match(/^(\d{4})-[a-z0-9-]+\.md$/)?.[1];
  if (!idFromName) {
    fail(0, 'filename must match NNNN-<lower-kebab-slug>.md');
    return null;
  }

  // H1 must be the first content line.
  let i = 0;
  while (i < lines.length && lines[i].trim() === '') i++;
  const h1 = lines[i]?.match(corpus.h1);
  if (!h1) {
    fail(i + 1, `first content line must be \`${corpus.h1Shape}\``);
    return null;
  }
  const [, id, title] = h1;
  if (id !== idFromName) {
    fail(i + 1, `H1 number ${id} does not match filename number ${idFromName}`);
  }

  // The metadata blockquote: consecutive `>` lines after the H1 (blank lines
  // between H1 and blockquote are fine).
  i++;
  while (i < lines.length && lines[i].trim() === '') i++;
  const bqStart = i;
  const fields = new Map(); // name -> { value, line }
  let prevWasField = null; // name of the field a bare continuation would extend
  for (; i < lines.length && lines[i].startsWith('>'); i++) {
    const line = lines[i];
    const field = line.match(FIELD_RE);
    if (field) {
      const [, name, value] = field;
      if (fields.has(name)) {
        fail(i + 1, `duplicate \`${name}:\` field (first at line ${fields.get(name).line})`);
      } else {
        fields.set(name, { value: value.trim(), line: i + 1 });
      }
      prevWasField = name;
      continue;
    }
    if (COLON_INSIDE_RE.test(line)) {
      fail(i + 1, 'field colon belongs outside the bold: `> **Field:** value`, not `> **Field: value**`');
      prevWasField = null;
      continue;
    }
    if (line.trim() === '>') {
      prevWasField = null; // paragraph break
      continue;
    }
    // Free prose / wrapped continuation. Directly under Status or Date it
    // defeats the single-token/bare-date rule, so refuse it there.
    if (prevWasField === 'Status' || prevWasField === 'Date') {
      fail(i + 1, `\`${prevWasField}:\` must be a single line — move narrative to another field or the body`);
    }
    prevWasField = null;
  }
  if (i === bqStart) {
    fail(bqStart + 1, 'H1 must be followed by the metadata blockquote (`> **Status:** …`)');
    return null;
  }

  // Status: required, first field of the blockquote, bare enum token.
  const status = fields.get('Status');
  if (!status) {
    fail(bqStart + 1, `missing \`> **Status:** <${corpus.statusEnum.join('|')}>\``);
  } else {
    if (status.line !== bqStart + 1) {
      fail(status.line, 'Status must be the first line of the metadata blockquote');
    }
    if (!corpus.statusEnum.includes(status.value)) {
      fail(
        status.line,
        `Status must be exactly one of ${corpus.statusEnum.join(' | ')} (got \`${status.value}\`); ` +
          'move trailing prose to another field or the body',
      );
    }
  }

  // Date: required, bare ISO date.
  const date = fields.get('Date');
  if (!date) {
    fail(bqStart + 1, 'missing `> **Date:** YYYY-MM-DD`');
  } else if (!/^\d{4}-\d{2}-\d{2}$/.test(date.value)) {
    fail(date.line, `Date must be a bare YYYY-MM-DD (got \`${date.value}\`)`);
  }

  // Superseded needs a machine-readable successor.
  if (status?.value === 'Superseded') {
    const by = fields.get('Superseded-by');
    if (!by || !/^\[?ADR (\d{4})\]?/.test(by.value)) {
      fail(
        (by ?? status).line,
        'Status: Superseded requires `> **Superseded-by:** ADR NNNN` (link form allowed)',
      );
    }
  }

  return {
    corpus: corpusName,
    file,
    rel,
    id: idFromName,
    title: title.trim(),
    status: status?.value ?? null,
    date: date?.value ?? null,
    fields,
  };
}

// --- corpus loading ---------------------------------------------------------

async function loadCorpus(corpusName, findings) {
  const corpus = CORPORA[corpusName];
  const dirAbs = path.join(REPO_ROOT, corpus.dir);
  const entries = await readdir(dirAbs, { withFileTypes: true });
  // Top-level regular NNNN-*.md files only: README.md is the index, and
  // digit-prefixed *directories* (0013-evidence/, 0023-evidence/) hold
  // non-tracked material.
  const files = entries
    .filter((e) => e.isFile() && /^\d{4}-.+\.md$/.test(e.name))
    .map((e) => e.name)
    .sort();

  const docs = [];
  const byId = new Map();
  for (const file of files) {
    const text = await readFile(path.join(dirAbs, file), 'utf8');
    const doc = parseDoc(corpusName, file, text, findings);
    if (!doc) continue;
    const clash = byId.get(doc.id);
    if (clash) {
      findings.push({
        rel: doc.rel,
        line: 0,
        msg: `duplicate ID ${doc.id} (also ${clash.file}) — IDs are append-only and unique`,
      });
    } else {
      byId.set(doc.id, doc);
    }
    docs.push(doc);
  }
  return docs;
}

// --- index generation -------------------------------------------------------

function renderIndex(corpusName, docs) {
  const corpus = CORPORA[corpusName];
  const rows = [...docs]
    .sort((a, b) => a.id.localeCompare(b.id))
    .map((d) => corpus.indexRow(d));
  return [INDEX_BEGIN, ...corpus.indexHeader, ...rows, INDEX_END].join('\n');
}

function spliceIndex(readmeText, rendered) {
  const begin = readmeText.indexOf(INDEX_BEGIN);
  const end = readmeText.indexOf(INDEX_END);
  if (begin === -1 || end === -1 || end < begin) return null;
  return readmeText.slice(0, begin) + rendered + readmeText.slice(end + INDEX_END.length);
}

async function checkOrWriteIndex(corpusName, docs, { write }, findings) {
  const corpus = CORPORA[corpusName];
  const readmeRel = `${corpus.dir}/README.md`;
  const readmeAbs = path.join(REPO_ROOT, readmeRel);
  const current = await readFile(readmeAbs, 'utf8');
  const rendered = renderIndex(corpusName, docs);
  const next = spliceIndex(current, rendered);
  if (next === null) {
    findings.push({
      rel: readmeRel,
      line: 0,
      msg: `missing ${INDEX_BEGIN} / ${INDEX_END} markers around the index table`,
    });
    return false;
  }
  if (next === current) return false;
  if (write) {
    await writeFile(readmeAbs, next);
    return true;
  }
  findings.push({
    rel: readmeRel,
    line: 0,
    msg: 'generated index region is stale — run `node tools/tracker/tracker.mjs index` and commit the result',
  });
  return false;
}

// --- commands ---------------------------------------------------------------

function report(findings) {
  for (const f of findings.sort((a, b) => a.rel.localeCompare(b.rel) || a.line - b.line)) {
    console.error(`${f.rel}${f.line ? `:${f.line}` : ''}: ${f.msg}`);
  }
}

async function cmdLint() {
  const findings = [];
  let total = 0;
  for (const scope of SCOPES) {
    const docs = await loadCorpus(scope, findings);
    total += docs.length;
    await checkOrWriteIndex(scope, docs, { write: false }, findings);
  }
  if (findings.length > 0) {
    report(findings);
    console.error(`\ntracker lint: ${findings.length} finding(s) across ${SCOPES.join(', ')}`);
    process.exit(1);
  }
  console.log(`tracker lint: OK (${total} docs across ${SCOPES.join(', ')})`);
}

async function cmdIndex() {
  const findings = [];
  for (const scope of SCOPES) {
    const docs = await loadCorpus(scope, findings);
    const wrote = await checkOrWriteIndex(scope, docs, { write: true }, findings);
    console.log(`${CORPORA[scope].dir}/README.md: ${wrote ? 'regenerated' : 'unchanged'}`);
  }
  if (findings.length > 0) {
    report(findings);
    console.error('\ntracker index: schema findings above — index written from parseable docs only');
    process.exit(1);
  }
}

const USAGE = `tracker — docs-as-source-of-truth tracker (lint + index; see tools/tracker/README.md)

USAGE
  node tools/tracker/tracker.mjs lint     validate doc schemas + index freshness (CI: docs-tracker)
  node tools/tracker/tracker.mjs index    regenerate the README index regions in place
`;

const cmd = process.argv[2];
if (cmd === 'lint') await cmdLint();
else if (cmd === 'index') await cmdIndex();
else {
  console.error(USAGE);
  process.exit(cmd === undefined || cmd === 'help' || cmd === '--help' ? 0 : 1);
}
