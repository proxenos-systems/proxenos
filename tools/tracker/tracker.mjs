// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Docs tracker — the markdown docs under docs/decisions/ and docs/future/ are
// the source of truth for tracked items; GitHub issues are a generated mirror
// carrying each doc's full text (ADR 0025). This tool is the whole mechanism:
//
//   lint    validate every in-scope doc against the corpus schema (status enum,
//           date shape, ID uniqueness, filename↔H1 agreement) and check that
//           the generated README index regions are fresh. Exit nonzero on any
//           finding. Runs in CI on every PR (ci.yml `docs-tracker`).
//   index   regenerate the README index tables in place, between the
//           `<!-- tracker:index:begin -->` / `<!-- tracker:index:end -->`
//           markers. The prose around the region stays hand-written.
//   sync    reconcile GitHub issues to the docs (one issue per doc, identity
//           via a body marker, one-way — manual issue edits are drift and get
//           reverted). Runs from tracker.yml on pushes to main + a daily cron.
//           `--dry-run` prints the plan without writing; `--expect-clean`
//           makes a nonzero diff a failure (the post-sync idempotency check).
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
// A new corpus joins by adding its CORPORA config and its name here — the
// switch moves in the same commit as that corpus's normalization, never before
// (an unnormalized corpus fails the schema by construction).
const SCOPES = ['decisions', 'future'];

const INDEX_BEGIN = '<!-- tracker:index:begin -->';
const INDEX_END = '<!-- tracker:index:end -->';

const CORPORA = {
  decisions: {
    dir: 'docs/decisions',
    // `# ADR 0009 — Title` — em dash, zero-padded 4-digit ID matching the filename.
    h1: /^# ADR (\d{4}) — (.+)$/,
    h1Shape: '# ADR NNNN — Title',
    statusEnum: ['Draft', 'Proposed', 'Accepted', 'Superseded', 'Deprecated'],
    // Fields whose value must be a single bare line (no trailing narrative,
    // no continuation) — the machine-consumed ones.
    singleLine: ['Status', 'Date'],
    validate(doc, fields, fail) {
      const date = fields.get('Date');
      if (!date) {
        fail(doc.bqStart + 1, 'missing `> **Date:** YYYY-MM-DD`');
      } else if (!/^\d{4}-\d{2}-\d{2}$/.test(date.value)) {
        fail(date.line, `Date must be a bare YYYY-MM-DD (got \`${date.value}\`)`);
      }
      if (doc.status === 'Superseded') {
        const by = fields.get('Superseded-by');
        if (!by || !/^\[?ADR (\d{4})\]?/.test(by.value)) {
          fail(
            (by ?? fields.get('Status')).line,
            'Status: Superseded requires `> **Superseded-by:** ADR NNNN` (link form allowed)',
          );
        }
      }
    },
    indexHeader: ['| # | Title | Status |', '|---|---|---|'],
    indexRow: (doc) =>
      `| [${doc.id}](./${doc.file}) | ${escapePipes(doc.title)} | ${doc.status} |`,
    issue: (doc) => {
      const state =
        doc.status === 'Draft' || doc.status === 'Proposed'
          ? { state: 'open', stateReason: null }
          : doc.status === 'Accepted'
            ? { state: 'closed', stateReason: 'completed' }
            : { state: 'closed', stateReason: 'not_planned' }; // Superseded | Deprecated
      return {
        title: `ADR ${doc.id} — ${doc.title}`,
        labels: ['tracker:adr', `status:${doc.status.toLowerCase()}`],
        ...state,
      };
    },
  },
  future: {
    dir: 'docs/future',
    h1: /^# future\/(\d{4}) — (.+)$/,
    h1Shape: '# future/NNNN — Title',
    statusEnum: ['Open', 'Resolved', 'Declined'],
    kindEnum: ['defect', 'deferred-feature', 'deferred-refinement', 'hardening', 'limitation', 'design-input'],
    severityEnum: ['trivial', 'low', 'minor', 'moderate', 'medium'],
    singleLine: ['Status'],
    validate(doc, fields, fail) {
      const kind = fields.get('Kind');
      if (!kind) {
        fail(doc.bqStart + 1, `missing \`> **Kind:** <${this.kindEnum.join('|')}>\``);
      } else if (!this.kindEnum.includes(kind.value)) {
        fail(kind.line, `Kind must be exactly one of ${this.kindEnum.join(' | ')} (got \`${kind.value}\`)`);
      }
      const sev = fields.get('Severity');
      if (sev && !this.severityEnum.includes(sev.value)) {
        fail(sev.line, `Severity must be one of ${this.severityEnum.join(' | ')} (got \`${sev.value}\`)`);
      }
      if (!sev && kind?.value === 'defect') {
        fail(kind.line, 'Kind: defect requires a `> **Severity:** …` line');
      }
      const blocking = fields.get('Blocking');
      if (!blocking?.value) {
        fail(doc.bqStart + 1, 'missing `> **Blocking:** …` (hoisted verbatim into the README index)');
      }
      if (doc.status === 'Resolved' && !fields.get('Resolved')?.value) {
        fail(fields.get('Status').line, 'Status: Resolved requires `> **Resolved:** <milestone> (<date>) — <note>`');
      }
    },
    indexHeader: [
      '| # | Title | Status | Kind | Severity | Blocking |',
      '|---|---|---|---|---|---|',
    ],
    indexRow: (doc) =>
      `| [${doc.id}](./${doc.file}) | ${escapePipes(doc.title)} | ${doc.status} | ` +
      `${doc.fields.get('Kind')?.value ?? '—'} | ${doc.fields.get('Severity')?.value ?? '—'} | ` +
      `${escapePipes(doc.fields.get('Blocking')?.value ?? '')} |`,
    issue: (doc) => {
      const state =
        doc.status === 'Open'
          ? { state: 'open', stateReason: null }
          : doc.status === 'Resolved'
            ? { state: 'closed', stateReason: 'completed' }
            : { state: 'closed', stateReason: 'not_planned' }; // Declined
      const labels = ['tracker:future', `status:${doc.status.toLowerCase()}`];
      const kind = doc.fields.get('Kind')?.value;
      if (kind) labels.push(`kind:${kind}`);
      const sev = doc.fields.get('Severity')?.value;
      if (sev) labels.push(`severity:${sev}`);
      return { title: `future/${doc.id} — ${doc.title}`, labels, ...state };
    },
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
    // Wrapped continuation of the previous field (fields may span lines and
    // the full value matters — e.g. `Blocking:` is hoisted into the index) —
    // except under the single-line machine fields, where narrative is refused.
    if (prevWasField && corpus.singleLine.includes(prevWasField)) {
      fail(i + 1, `\`${prevWasField}:\` must be a single line — move narrative to another field or the body`);
      prevWasField = null;
      continue;
    }
    if (prevWasField) {
      const f = fields.get(prevWasField);
      f.value = `${f.value} ${line.replace(/^>\s?/, '').trim()}`.trim();
      continue;
    }
    // Free-standing blockquote prose — allowed, attaches to nothing.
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

  const doc = {
    corpus: corpusName,
    file,
    rel,
    id: idFromName,
    title: title.trim(),
    status: status?.value ?? null,
    date: fields.get('Date')?.value ?? null,
    fields,
    bqStart,
    // Retained for the issue mirror: the doc's full text IS the issue body, so
    // the item reads on GitHub without a round trip to the repo.
    text,
  };
  corpus.validate?.(doc, fields, (line, msg) => findings.push({ rel, line, msg }));
  return doc;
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

// --- GitHub mirror (sync) ---------------------------------------------------

// Issue identity is this marker, never the title or labels: IDs come from
// filenames, so slug renames don't orphan issues, and humans can't make an
// issue invisible to the reconciler by stripping labels.
const MARKER_RE = /<!-- proxenos-tracker:v1 id=([a-z]+\/\d{4}) -->/;
const REVERT_NOTE_MARKER = '<!-- proxenos-tracker:revert-note -->';
// The reconciler owns exactly these label namespaces; labels outside them
// (e.g. `good first issue`) are the humans' and are never touched.
const MANAGED_LABEL_RE = /^(tracker|status|kind|severity):/;

const LABEL_STYLE = {
  'tracker:adr': {
    color: '1d76db',
    description: 'Mirrors docs/decisions/ — the doc is the source of truth (ADR 0025)',
  },
  'tracker:future': {
    color: '5319e7',
    description: 'Mirrors docs/future/ — the doc is the source of truth (ADR 0025)',
  },
  'tracker:orphaned': {
    color: 'b60205',
    description: 'Tracker-labeled issue with no matching doc — needs operator attention',
  },
};
const STATUS_COLORS = {
  draft: 'd4c5f9',
  proposed: 'fbca04',
  accepted: '0e8a16',
  superseded: 'd93f0b',
  deprecated: 'e4e669',
  open: 'fbca04',
  resolved: '0e8a16',
  declined: 'd93f0b',
};

function labelStyle(name) {
  if (LABEL_STYLE[name]) return LABEL_STYLE[name];
  const status = name.match(/^status:(.+)$/)?.[1];
  if (status) {
    return { color: STATUS_COLORS[status] ?? 'ededed', description: `Doc header Status: ${status}` };
  }
  const kind = name.match(/^kind:(.+)$/)?.[1];
  if (kind) return { color: 'c5def5', description: `Doc header Kind: ${kind}` };
  const sev = name.match(/^severity:(.+)$/)?.[1];
  if (sev) return { color: 'f9d0c4', description: `Doc header Severity: ${sev}` };
  return { color: 'ededed', description: '' };
}

// GitHub caps issue bodies at 65536 chars; stay clear of the ceiling and point
// at the doc for the (currently hypothetical — the largest note is ~25 KB)
// overflow case rather than truncating mid-sentence with no signpost.
const MAX_BODY = 60000;

// A doc's relative links resolve against its directory in the repo, which is
// meaningless inside an issue body — rewrite them to absolute blob URLs so the
// mirrored text stays navigable on the issue page.
function absolutizeLinks(md, doc, repo) {
  const docDir = path.posix.dirname(doc.rel);
  return md.replace(/\]\(([^)\s]+)((?:\s+"[^"]*")?)\)/g, (whole, target, title) => {
    if (/^(?:[a-z][a-z0-9+.-]*:|\/\/|#)/i.test(target)) return whole; // absolute, protocol-relative, anchor
    const [pathPart, anchor] = target.split(/(#.*)$/, 2);
    if (!pathPart) return whole;
    const resolved = path.posix.normalize(path.posix.join(docDir, pathPart));
    const kind = pathPart.endsWith('/') ? 'tree' : 'blob';
    return `](https://github.com/${repo}/${kind}/main/${resolved}${anchor ?? ''}${title})`;
  });
}

function issueBody(doc, repo) {
  const docUrl = `https://github.com/${repo}/blob/main/${doc.rel}`;
  // The H1 is dropped: the issue title already carries it.
  const withoutH1 = doc.text.replace(/^\s*#[^\n]*\n+/, '');
  let content = absolutizeLinks(withoutH1, doc, repo).trimEnd();
  const header = [
    `<!-- proxenos-tracker:v1 id=${doc.corpus}/${doc.id} -->`,
    '',
    `**Source of truth:** [\`${doc.rel}\`](${docUrl}) — this issue mirrors the doc (ADR 0025).`,
    "Manual edits here, including open/close, are reverted; to change the state, open a PR editing the doc's `Status:` line.",
    'Comments and 👍 reactions are the human space — use them freely.',
    '',
    '---',
    '',
    '',
  ].join('\n');
  const footer = `\n\n---\n\n_Mirrored from [\`${doc.rel}\`](${docUrl}) by [\`tools/tracker\`](https://github.com/${repo}/blob/main/tools/tracker/README.md)._`;
  const room = MAX_BODY - header.length - footer.length;
  if (content.length > room) {
    content = `${content.slice(0, room - 100).trimEnd()}\n\n…truncated — [read the rest in the doc](${docUrl}).`;
  }
  return header + content + footer;
}

// GitHub returns bodies with CRLF regardless of what was POSTed — comparing
// without normalizing would make every issue "drift" on every run.
function normalizeBody(s) {
  return (s ?? '').replaceAll('\r\n', '\n').trim();
}

let cachedToken = null;
async function ghAuthToken() {
  if (cachedToken) return cachedToken;
  cachedToken = process.env.GH_TOKEN || process.env.GITHUB_TOKEN || null;
  if (!cachedToken) {
    // Local runs ride the operator's gh login.
    const { execFile } = await import('node:child_process');
    cachedToken = await new Promise((resolve, reject) => {
      execFile('gh', ['auth', 'token'], (err, stdout) => {
        if (err) reject(new Error('no GH_TOKEN/GITHUB_TOKEN in the env and `gh auth token` failed'));
        else resolve(stdout.trim());
      });
    });
  }
  return cachedToken;
}

// Content writes are spaced ~1s apart (GitHub's secondary content-creation
// limits trip on tight bursts) and retried once on 403/429 honoring
// Retry-After. Reads are unthrottled.
const WRITE_SPACING_MS = 1000;
let lastWriteAt = 0;

async function ghApi(method, apiPath, body) {
  const isWrite = method !== 'GET';
  if (isWrite) {
    const wait = lastWriteAt + WRITE_SPACING_MS - Date.now();
    if (wait > 0) await new Promise((r) => setTimeout(r, wait));
  }
  for (let attempt = 0; ; attempt++) {
    const res = await fetch(`https://api.github.com${apiPath}`, {
      method,
      headers: {
        authorization: `Bearer ${await ghAuthToken()}`,
        accept: 'application/vnd.github+json',
        'x-github-api-version': '2022-11-28',
        ...(body ? { 'content-type': 'application/json' } : {}),
      },
      body: body ? JSON.stringify(body) : undefined,
    });
    if (isWrite) lastWriteAt = Date.now();
    if ((res.status === 403 || res.status === 429) && attempt === 0) {
      const after = Number(res.headers.get('retry-after')) || 60;
      console.error(`  rate-limited (${res.status}) on ${method} ${apiPath} — retrying once in ${after}s`);
      await new Promise((r) => setTimeout(r, after * 1000));
      continue;
    }
    const text = await res.text();
    let json = null;
    try {
      json = text ? JSON.parse(text) : null;
    } catch {
      /* non-JSON error body — surfaced via status below */
    }
    if (!res.ok) {
      const err = new Error(`${method} ${apiPath} → HTTP ${res.status}: ${json?.message ?? text.slice(0, 200)}`);
      err.status = res.status;
      throw err;
    }
    return json;
  }
}

async function ghPaginate(apiPath) {
  const sep = apiPath.includes('?') ? '&' : '?';
  const out = [];
  for (let page = 1; ; page++) {
    const batch = await ghApi('GET', `${apiPath}${sep}per_page=100&page=${page}`);
    out.push(...batch);
    if (batch.length < 100) return out;
  }
}

async function repoSlug() {
  if (process.env.GITHUB_REPOSITORY) return process.env.GITHUB_REPOSITORY;
  const { execFile } = await import('node:child_process');
  const url = await new Promise((resolve, reject) => {
    execFile('git', ['remote', 'get-url', 'origin'], { cwd: REPO_ROOT }, (err, stdout) => {
      if (err) reject(err);
      else resolve(stdout.trim());
    });
  });
  const m = url.match(/github\.com[:/]([^/]+\/[^/\s]+?)(\.git)?$/);
  if (!m) throw new Error(`cannot derive owner/repo from origin remote: ${url}`);
  return m[1];
}

async function postRevertNote(repo, issue, want) {
  let comments = [];
  try {
    comments = await ghPaginate(`/repos/${repo}/issues/${issue.number}/comments`);
  } catch {
    /* comment listing failed — post anyway */
  }
  // One note per disagreement, ever: a human re-closing daily must not
  // accumulate a comment per cron tick.
  if (comments.at(-1)?.body?.includes(REVERT_NOTE_MARKER)) return;
  const body = [
    REVERT_NOTE_MARKER,
    `This issue mirrors \`${want.doc.rel}\`, which is the source of truth (ADR 0025) — the tracker has restored the doc-derived state (**${want.state}**).`,
    "To change the state, open a PR editing the doc's `Status:` line. Comments and reactions here are always welcome.",
  ].join('\n\n');
  try {
    await ghApi('POST', `/repos/${repo}/issues/${issue.number}/comments`, { body });
  } catch (e) {
    if (e.status === 403) console.error(`  #${issue.number}: locked — state reverted, note skipped`);
    else throw e;
  }
}

async function cmdSync({ dryRun, expectClean }) {
  // Lint is a hard precondition: on any schema/duplicate-ID failure the sync
  // exits nonzero with ZERO API writes (a duplicate ID on main must surface as
  // a red tracker.yml run, never as issue flapping).
  const findings = [];
  const docs = [];
  for (const scope of SCOPES) {
    const loaded = await loadCorpus(scope, findings);
    await checkOrWriteIndex(scope, loaded, { write: false }, findings);
    docs.push(...loaded);
  }
  if (findings.length > 0) {
    report(findings);
    console.error('\ntracker sync: refusing to reconcile with schema findings above (zero API writes)');
    process.exit(1);
  }

  const repo = await repoSlug();
  const desired = new Map(
    docs.map((doc) => {
      const spec = CORPORA[doc.corpus].issue(doc);
      return [`${doc.corpus}/${doc.id}`, { doc, ...spec, body: issueBody(doc, repo) }];
    }),
  );

  // One unfiltered list drives everything: the issues API returns PRs too
  // (filtered — a mislabeled PR must never be PATCHed), and label-filtered
  // listing would let a stripped label cause duplicate creation.
  const scan = async () => {
    const live = (await ghPaginate(`/repos/${repo}/issues?state=all`)).filter((i) => !i.pull_request);
    const byMarker = new Map();
    const orphans = [];
    for (const issue of live) {
      const marker = (issue.body ?? '').match(MARKER_RE);
      if (marker) {
        const id = marker[1];
        if (!SCOPES.includes(id.split('/')[0])) continue; // out-of-scope corpus: leave alone
        const prev = byMarker.get(id);
        if (!prev) {
          byMarker.set(id, issue);
        } else {
          // Pathological duplicate markers: lowest issue number is canonical,
          // the other is flagged — never flap between them.
          const [canon, dup] = prev.number < issue.number ? [prev, issue] : [issue, prev];
          byMarker.set(id, canon);
          orphans.push({ issue: dup, reason: `duplicate marker ${id} (canonical: #${canon.number})` });
        }
      } else if (issue.labels.some((l) => MANAGED_LABEL_RE.test(l.name) && l.name.startsWith('tracker:'))) {
        orphans.push({ issue, reason: 'tracker-labeled but no parseable marker in the body' });
      }
    }
    for (const [id, issue] of byMarker) {
      if (!desired.has(id)) orphans.push({ issue, reason: `no doc for ${id} (deleted or renumbered?)` });
    }
    return { live, byMarker, orphans };
  };

  let { live, byMarker, orphans } = await scan();
  // The issues list lags its own writes: right after a bulk backfill it can
  // omit just-created issues, which reads as "missing" and would double-create
  // on the next run. Never conclude an issue is absent from a single read —
  // re-scan once before planning any create. (Found live: the 0.20.0 backfill's
  // self-check planned two phantom creates for issues that already existed.)
  if ([...desired.keys()].some((id) => !byMarker.has(id))) {
    await new Promise((r) => setTimeout(r, 5000));
    ({ live, byMarker, orphans } = await scan());
  }

  const actions = [];

  // Labels first, so creates can carry them.
  const wantedLabels = new Set([...desired.values()].flatMap((w) => w.labels));
  if (orphans.length > 0) wantedLabels.add('tracker:orphaned');
  const existingLabels = new Set((await ghPaginate(`/repos/${repo}/labels`)).map((l) => l.name));
  for (const name of wantedLabels) {
    if (existingLabels.has(name)) continue;
    actions.push({
      describe: `create label ${name}`,
      apply: async () => {
        try {
          await ghApi('POST', `/repos/${repo}/labels`, { name, ...labelStyle(name) });
        } catch (e) {
          if (e.status !== 422) throw e; // 422 = already exists (race) — fine
        }
      },
    });
  }

  for (const [id, want] of desired) {
    const have = byMarker.get(id);
    if (!have) {
      const born = want.state === 'closed' ? ` [born-closed: ${want.stateReason}]` : '';
      actions.push({
        describe: `create ${id} — "${want.title}"${born}`,
        apply: async () => {
          // Labels ride the create payload — a crash between create and a
          // separate label call would strand an unlabeled issue.
          const created = await ghApi('POST', `/repos/${repo}/issues`, {
            title: want.title,
            body: want.body,
            labels: want.labels,
          });
          if (want.state === 'closed') {
            await ghApi('PATCH', `/repos/${repo}/issues/${created.number}`, {
              state: 'closed',
              state_reason: want.stateReason,
            });
          }
        },
      });
      continue;
    }

    const patch = {};
    if (have.title !== want.title) patch.title = want.title;
    if (normalizeBody(have.body) !== normalizeBody(want.body)) patch.body = want.body;
    const haveManaged = have.labels.map((l) => l.name).filter((n) => MANAGED_LABEL_RE.test(n)).sort();
    const wantManaged = [...want.labels].sort();
    if (JSON.stringify(haveManaged) !== JSON.stringify(wantManaged)) {
      const foreign = have.labels.map((l) => l.name).filter((n) => !MANAGED_LABEL_RE.test(n));
      patch.labels = [...foreign, ...want.labels];
    }
    // state_reason is part of the diff (completed vs not-planned drift must be
    // visible); open issues compare equal regardless of reason ('reopened').
    const stateEq =
      have.state === want.state && (want.state === 'open' || have.state_reason === want.stateReason);
    const contentEq = !patch.title && !patch.body && !patch.labels;
    if (!stateEq) {
      patch.state = want.state;
      patch.state_reason = want.state === 'closed' ? want.stateReason : 'reopened';
    }
    if (Object.keys(patch).length === 0) continue;

    // Doc-driven changes always alter the rendered body (it embeds Status);
    // a state-only diff therefore means a manual edit on the GitHub side.
    const manualDrift = !stateEq && contentEq;
    const supersededBy = want.doc.fields.get('Superseded-by');
    actions.push({
      describe:
        `patch #${have.number} (${id}): ${Object.keys(patch).join(', ')}` +
        (manualDrift ? ' — manual state drift: revert + note' : ''),
      apply: async () => {
        await ghApi('PATCH', `/repos/${repo}/issues/${have.number}`, patch);
        if (manualDrift) {
          await postRevertNote(repo, have, want);
        } else if (!stateEq && want.stateReason === 'not_planned' && supersededBy) {
          await ghApi('POST', `/repos/${repo}/issues/${have.number}/comments`, {
            body: `Superseded by ${supersededBy.value} — see the doc for the successor.`,
          }).catch(() => {});
        }
      },
    });
  }

  for (const { issue, reason } of orphans) {
    if (issue.labels.some((l) => l.name === 'tracker:orphaned')) continue; // already flagged
    actions.push({
      describe: `orphan #${issue.number}: ${reason}`,
      apply: async () => {
        await ghApi('POST', `/repos/${repo}/issues/${issue.number}/labels`, {
          labels: ['tracker:orphaned'],
        });
        await ghApi('POST', `/repos/${repo}/issues/${issue.number}/comments`, {
          body: `${REVERT_NOTE_MARKER}\n\nFlagged by the tracker: ${reason}. Left untouched otherwise — operator attention needed.`,
        }).catch(() => {});
      },
    });
  }

  if (actions.length === 0) {
    console.log(
      `tracker sync: in sync (${desired.size} docs, ${live.length} issues examined) — zero writes`,
    );
    return;
  }
  console.log(`tracker sync${dryRun ? ' (dry-run)' : ''}: ${actions.length} action(s)`);
  for (const a of actions) console.log(`  ${a.describe}`);
  if (dryRun) {
    if (expectClean) {
      console.error('tracker sync: --expect-clean, but the diff is nonzero — sync is not idempotent');
      process.exit(1);
    }
    return;
  }
  for (const a of actions) await a.apply();
  console.log('tracker sync: applied');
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

const USAGE = `tracker — docs-as-source-of-truth tracker (see tools/tracker/README.md)

USAGE
  node tools/tracker/tracker.mjs lint     validate doc schemas + index freshness (CI: docs-tracker)
  node tools/tracker/tracker.mjs index    regenerate the README index regions in place
  node tools/tracker/tracker.mjs sync [--dry-run] [--expect-clean]
                                          reconcile GitHub issues to the docs (CI: tracker.yml;
                                          needs GH_TOKEN/GITHUB_TOKEN or a local gh login)
`;

const cmd = process.argv[2];
const flags = process.argv.slice(3);
if (cmd === 'lint') await cmdLint();
else if (cmd === 'index') await cmdIndex();
else if (cmd === 'sync')
  await cmdSync({ dryRun: flags.includes('--dry-run'), expectClean: flags.includes('--expect-clean') });
else {
  console.error(USAGE);
  process.exit(cmd === undefined || cmd === 'help' || cmd === '--help' ? 0 : 1);
}

