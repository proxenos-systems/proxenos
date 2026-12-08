// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
// The issue mirror carries only corpora with an `issue` spec: an owed item must
// never become a GitHub issue before its close triage promotes it. The case
// builds a throwaway repo holding a future and an owed item, runs the real
// `sync --dry-run` with `fetch` stubbed by a preloaded module (an empty repo:
// no issues, no labels), and reads the plan it prints. Any write the dry run
// attempted would fail the stub. TRACKER_SOURCE can point at a spliced
// tracker.mjs for discrimination.
import { spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import assert from 'node:assert/strict';
import test from 'node:test';

const here = path.dirname(fileURLToPath(import.meta.url));
const trackerSource = process.env.TRACKER_SOURCE || path.join(here, 'tracker.mjs');
const changelogSource = path.join(here, '..', 'release', 'changelog.mjs');
const marked = '<!-- tracker:index:begin -->\n<!-- tracker:index:end -->\n';

// Answers every GET with an empty page and refuses anything else; sync's
// re-scan pause (5 s before planning a create) is cut to zero.
const STUB = `
const realSetTimeout = globalThis.setTimeout;
globalThis.setTimeout = (fn, _ms, ...args) => realSetTimeout(fn, 0, ...args);
globalThis.fetch = async (url, init = {}) => {
  const method = init.method ?? 'GET';
  if (method !== 'GET') throw new Error('stub: a dry run attempted ' + method + ' ' + url);
  return new Response('[]', { status: 200, headers: { 'content-type': 'application/json' } });
};
`;

function write(dir, rel, text) {
  mkdirSync(path.join(dir, path.dirname(rel)), { recursive: true });
  writeFileSync(path.join(dir, rel), text);
}

test('sync plans issues for futures and never for owed items', (t) => {
  const dir = mkdtempSync(path.join(tmpdir(), 'tracker-sync-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  mkdirSync(path.join(dir, 'tools/tracker'), { recursive: true });
  mkdirSync(path.join(dir, 'tools/release'), { recursive: true });
  copyFileSync(trackerSource, path.join(dir, 'tools/tracker/tracker.mjs'));
  copyFileSync(changelogSource, path.join(dir, 'tools/release/changelog.mjs'));
  copyFileSync(path.join(here, '..', 'release', 'rulings-fold.mjs'), path.join(dir, 'tools/release/rulings-fold.mjs'));
  mkdirSync(path.join(dir, 'tools/evidence'), { recursive: true });
  copyFileSync(path.join(here, '..', 'evidence', 'scopes.mjs'), path.join(dir, 'tools/evidence/scopes.mjs'));
  write(dir, 'stub.mjs', STUB);
  write(dir, 'docs/decisions/README.md', `# Decisions\n\n${marked}`);
  write(dir, 'docs/decisions/0001-one.md', '# ADR 0001 — One\n\n> **Status:** Accepted\n> **Date:** 2026-01-01\n');
  write(dir, 'docs/future/README.md', `# Futures\n\n${marked}`);
  write(dir, 'docs/future/0001-a-future.md', '# future/0001 — A future\n\n> **Status:** Open\n> **Kind:** design-input\n> **Blocking:** Not blocking.\n');
  write(dir, 'docs/prds/gortyn/owed/phase-8/README.md', `# owed/gortyn/phase-8 — owed items\n\n> **Phase:** Open\n\n${marked}`);
  write(dir, 'docs/prds/gortyn/owed/phase-8/01-an-owed-item.md',
    '# owed/gortyn/phase-8/01 — An owed item\n\n> **Status:** Owed\n> **Kind:** hardening\n' +
    '> **Owed-because:** fix-optimization\n> **Filed:** 2026-10-17 — the phase-8 fix round\n\nThe gap.\n');
  const env = { ...process.env, GH_TOKEN: 'stub', GITHUB_REPOSITORY: 'owner/repo' };
  spawnSync('node', ['tools/tracker/tracker.mjs', 'index'], { cwd: dir, env, stdio: 'pipe' });

  const r = spawnSync('node', ['--import', pathToFileURL(path.join(dir, 'stub.mjs')).href, 'tools/tracker/tracker.mjs', 'sync', '--dry-run'],
    { cwd: dir, env, encoding: 'utf8' });
  assert.equal(r.status, 0, `sync --dry-run failed:\n${r.stdout}${r.stderr}`);
  const plan = r.stdout.split('\n').map((l) => l.trim()).filter((l) => l.startsWith('create '));
  assert.deepEqual(plan.sort(), [
    'create decisions/0001 — "ADR 0001 — One" [born-closed: completed]',
    'create future/0001 — "future/0001 — A future"',
    'create label status:accepted',
    'create label status:open',
    'create label tracker:adr',
    'create label tracker:future',
    'create label kind:design-input',
  ].sort());
  assert.doesNotMatch(r.stdout, /owed/);
});
