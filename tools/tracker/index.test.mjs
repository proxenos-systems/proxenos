// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
// The generated index regions must merge cleanly when concurrent PRs file
// notes or edit headers (renderIndex's slot-stable layout): each case builds a
// throwaway git repo, regenerates on two branches with the real `index`
// command, merges, and requires a clean merge whose result is already fresh.
// TRACKER_SOURCE can point at a pre-fix tracker.mjs for discrimination.
import { execFileSync, spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import assert from 'node:assert/strict';
import test from 'node:test';

const here = path.dirname(fileURLToPath(import.meta.url));
const trackerSource = process.env.TRACKER_SOURCE || path.join(here, 'tracker.mjs');
const changelogSource = path.join(here, '..', 'release', 'changelog.mjs');
const marked = '<!-- tracker:index:begin -->\n<!-- tracker:index:end -->\n';

// An inherited GIT_DIR (a hook exports one) outranks the cwd and would aim
// these throwaway repos' commits and merges at the real repository; drop the
// repository-local variables so the cwd alone names the repository (as
// tools/release/changelog.mjs does). The global and system config are
// dropped too, so a setting such as merge.ff=only cannot fail a case falsely.
const GIT_ENV = (() => {
  const local = spawnSync('git', ['rev-parse', '--local-env-vars'], { encoding: 'utf8' });
  const env = { ...process.env, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1' };
  for (const name of (local.stdout ?? '').split('\n').filter(Boolean)) delete env[name];
  return env;
})();

function git(dir, ...args) {
  return execFileSync('git', args, { cwd: dir, encoding: 'utf8', stdio: 'pipe', env: GIT_ENV });
}

function fileNote(dir, n, blocking = `Not blocking. Note ${n}.`) {
  const id = String(n).padStart(4, '0');
  writeFileSync(
    path.join(dir, 'docs/future', `${id}-note-${n}.md`),
    `# future/${id} — Note ${n}\n\n> **Status:** Open\n> **Kind:** design-input\n> **Blocking:** ${blocking}\n`,
  );
}

function index(dir) {
  execFileSync('node', ['tools/tracker/tracker.mjs', 'index'], { cwd: dir, stdio: 'pipe', env: GIT_ENV });
}

function commit(dir, message) {
  index(dir);
  git(dir, 'add', '-A');
  git(dir, 'commit', '-q', '-m', message);
}

// A repo whose main holds notes 1..newest, regenerated; removed after the case.
function repo(t, newest) {
  const dir = mkdtempSync(path.join(tmpdir(), 'tracker-index-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  for (const d of ['tools/tracker', 'tools/release', 'docs/future', 'docs/decisions']) {
    mkdirSync(path.join(dir, d), { recursive: true });
  }
  copyFileSync(trackerSource, path.join(dir, 'tools/tracker/tracker.mjs'));
  copyFileSync(changelogSource, path.join(dir, 'tools/release/changelog.mjs'));
  copyFileSync(path.join(here, '..', 'release', 'rulings-fold.mjs'), path.join(dir, 'tools/release/rulings-fold.mjs'));
  mkdirSync(path.join(dir, 'tools/evidence'), { recursive: true });
  copyFileSync(path.join(here, '..', 'evidence', 'scopes.mjs'), path.join(dir, 'tools/evidence/scopes.mjs'));
  writeFileSync(path.join(dir, 'docs/future/README.md'), `# Futures\n\n${marked}`);
  writeFileSync(path.join(dir, 'docs/decisions/README.md'), `# Decisions\n\n${marked}`);
  writeFileSync(
    path.join(dir, 'docs/decisions/0001-one.md'),
    '# ADR 0001 — One\n\n> **Status:** Accepted\n> **Date:** 2026-01-01\n',
  );
  for (let n = 1; n <= newest; n++) fileNote(dir, n);
  git(dir, 'init', '-q', '-b', 'main');
  for (const [k, v] of [['user.name', 't'], ['user.email', 't@t'], ['commit.gpgsign', 'false'], ['core.hooksPath', '/dev/null']]) {
    git(dir, 'config', k, v);
  }
  commit(dir, 'base');
  return dir;
}

function branch(dir, name, change) {
  git(dir, 'checkout', '-q', '-b', name, 'main');
  change(dir);
  commit(dir, name);
}

// Merges `b` into `a`; returns whether git merged without a conflict.
function mergesCleanly(dir) {
  git(dir, 'checkout', '-q', 'a');
  const r = spawnSync('git', ['merge', '-q', '--no-edit', 'b'], { cwd: dir, stdio: 'pipe', env: GIT_ENV });
  return r.status === 0;
}

// Clean, and already fresh: regenerating changes neither README.
function assertCleanAndFresh(dir) {
  assert.equal(mergesCleanly(dir), true, 'the two branches conflicted');
  index(dir);
  assert.equal(git(dir, 'status', '--porcelain'), '', 'the merged index is stale');
}

test('adjacent new notes', (t) => {
  const dir = repo(t, 3);
  branch(dir, 'a', (d) => fileNote(d, 4));
  branch(dir, 'b', (d) => fileNote(d, 5));
  assertCleanAndFresh(dir);
});

test('a header edit beside a new note', (t) => {
  const dir = repo(t, 3);
  branch(dir, 'a', (d) => fileNote(d, 4));
  branch(dir, 'b', (d) => fileNote(d, 3, 'Now gating a release.'));
  assertCleanAndFresh(dir);
});

test('one branch moves the ceiling, the other does not', (t) => {
  const dir = repo(t, 24); // ceiling 50; filing 25 brings the newest within the margin
  branch(dir, 'a', (d) => fileNote(d, 25));
  branch(dir, 'b', (d) => fileNote(d, 10, 'Edited.'));
  assertCleanAndFresh(dir);
});

test('both branches move the ceiling', (t) => {
  const dir = repo(t, 24);
  branch(dir, 'a', (d) => fileNote(d, 25));
  branch(dir, 'b', (d) => fileNote(d, 30));
  assertCleanAndFresh(dir);
});

test('a twenty-note branch beside a one-note branch', (t) => {
  const dir = repo(t, 20);
  branch(dir, 'a', (d) => { for (let n = 21; n <= 40; n++) fileNote(d, n); });
  branch(dir, 'b', (d) => fileNote(d, 41));
  assertCleanAndFresh(dir);
});

// The largest batch measured (twenty futures in one merge) filed while main's
// newest sits just under a grid line: both branches must find their IDs
// already slotted, which is what INDEX_SLOT_MARGIN buys.
test('a twenty-note batch filed just under a grid line', (t) => {
  const dir = repo(t, 38);
  branch(dir, 'a', (d) => { for (let n = 39; n <= 58; n++) fileNote(d, n); });
  branch(dir, 'b', (d) => fileNote(d, 59));
  assertCleanAndFresh(dir);
});

// The control: two branches editing one note's header two ways must still
// conflict IN THE INDEX, not only in the note file itself.
test('the same note edited two ways still conflicts in the index', (t) => {
  const dir = repo(t, 3);
  branch(dir, 'a', (d) => fileNote(d, 2, 'One way.'));
  branch(dir, 'b', (d) => fileNote(d, 2, 'Another way.'));
  assert.equal(mergesCleanly(dir), false);
  const conflicted = git(dir, 'diff', '--name-only', '--diff-filter=U').split('\n');
  assert.ok(conflicted.includes('docs/future/README.md'), `the index did not conflict: ${conflicted}`);
});
