// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
// The changelog tool against fixture repositories: assemble's ordering and
// deletions, preview, and every refusal leaving the tree untouched.
// CHANGELOG_TOOL can point at a spliced copy for discrimination.
import { spawnSync } from 'node:child_process';
import { existsSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, symlinkSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import assert from 'node:assert/strict';
import test from 'node:test';

const TOOL = process.env.CHANGELOG_TOOL || new URL('./changelog.mjs', import.meta.url).pathname;
const URL_ = 'https://github.com/proxenos-systems/proxenos/pull/';
const HEAD = '# Changelog\n\nIntro.\n\n';
const OLD = '## 0.1.0 — 2026-01-01\n\n### Fixed\n\n- **Old.**\n  ([#1](' + URL_ + '1))\n';

// A hook's GIT_DIR would aim the fixture's commits at the real repository.
const ENV = (() => {
  const env = { ...process.env };
  const local = spawnSync('git', ['rev-parse', '--local-env-vars'], { encoding: 'utf8' }).stdout ?? '';
  for (const name of local.split('\n').filter(Boolean)) delete env[name];
  return env;
})();

function git(dir, ...args) {
  const r = spawnSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@t', '-c', 'commit.gpgsign=false',
    '-c', 'core.hooksPath=/dev/null', ...args], { cwd: dir, encoding: 'utf8', env: ENV });
  assert.equal(r.status, 0, `git ${args.join(' ')}: ${r.stderr}`);
  return r.stdout;
}

function frag(section, lead, extra = '') {
  return `section: ${section}\n\n- **${lead}**${extra}\n`;
}

function fixture(t) {
  const dir = mkdtempSync(path.join(tmpdir(), 'changelog-test-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  git(dir, 'init', '-q', '-b', 'main');
  mkdirSync(path.join(dir, 'changelog.d'));
  writeFileSync(path.join(dir, 'changelog.d', 'README.md'), 'format\n');
  writeFileSync(path.join(dir, 'CHANGELOG.md'), HEAD + OLD);
  git(dir, 'add', '-A');
  git(dir, 'commit', '-q', '-m', 'init');
  return dir;
}

function write(dir, files) {
  for (const [rel, text] of Object.entries(files)) {
    mkdirSync(path.dirname(path.join(dir, rel)), { recursive: true });
    writeFileSync(path.join(dir, rel), text);
  }
}

// A PR branch carrying `files`, merged with GitHub's subject into `into`.
function mergePr(dir, n, files, { into = 'main', subject } = {}) {
  git(dir, 'checkout', '-q', '-b', `pr${n}`, into);
  write(dir, files);
  git(dir, 'add', '-A');
  git(dir, 'commit', '-q', '-m', `change ${n}`);
  git(dir, 'checkout', '-q', into);
  git(dir, 'merge', '-q', '--no-ff', '-m', subject ?? `Merge pull request #${n} from org/pr${n}`, `pr${n}`);
}

function run(dir, ...args) {
  return spawnSync(process.execPath, [TOOL, ...args], { cwd: dir, encoding: 'utf8', env: ENV });
}

function snapshot(dir) {
  return JSON.stringify({
    status: git(dir, '-c', 'filter.broken.clean=cat', 'status', '--porcelain'),
    index: git(dir, 'ls-files', '--stage'),
    changelog: readFileSync(path.join(dir, 'CHANGELOG.md'), 'utf8'),
    fragments: readdirSync(path.join(dir, 'changelog.d')).sort().map((name) =>
      [name, readFileSync(path.join(dir, 'changelog.d', name), 'utf8')]),
  });
}

test('assemble: section order, newest PR first, slug order, PR links, fragments deleted', (t) => {
  const dir = fixture(t);
  mergePr(dir, 10, {
    'changelog.d/b-fix.md': frag('Fixed', 'Fix b.', '\n  Second line.'),
    'changelog.d/a-fix.md': frag('Fixed', 'Fix a.'),
  });
  mergePr(dir, 12, { 'changelog.d/zz-sec.md': frag('Security', 'Sec.') });
  mergePr(dir, 11, {
    'changelog.d/add.md': frag('Added', 'Add.'),
    'changelog.d/fix-later.md': frag('Fixed', 'Fix later.'),
  });
  // Migrated from a released `## Unreleased`: its own link wins over #13.
  mergePr(dir, 13, { 'changelog.d/kept.md': frag('Changed', 'Kept.', `\n  ([#7](${URL_}7))`) });
  write(dir, { 'unrelated.txt': 'keep this staged\n' });
  git(dir, 'add', 'unrelated.txt');
  const staged = git(dir, 'ls-files', '--stage', 'unrelated.txt');
  const r = run(dir, 'assemble', '0.2.0', '2026-10-05');
  assert.equal(r.status, 0, r.stderr);
  assert.equal(readFileSync(path.join(dir, 'CHANGELOG.md'), 'utf8'), HEAD
    + '## 0.2.0 — 2026-10-05\n\n'
    + `### Added\n\n- **Add.**\n  ([#11](${URL_}11))\n\n`
    + `### Changed\n\n- **Kept.**\n  ([#7](${URL_}7))\n\n`
    + `### Fixed\n\n- **Fix later.**\n  ([#11](${URL_}11))\n- **Fix a.**\n  ([#10](${URL_}10))\n`
    + `- **Fix b.**\n  Second line.\n  ([#10](${URL_}10))\n\n`
    + `### Security\n\n- **Sec.**\n  ([#12](${URL_}12))\n\n`
    + OLD);
  assert.deepEqual(git(dir, 'status', '--porcelain').split('\n').filter(Boolean).sort(), [
    'A  unrelated.txt',
    'D  changelog.d/a-fix.md', 'D  changelog.d/add.md', 'D  changelog.d/b-fix.md',
    'D  changelog.d/fix-later.md', 'D  changelog.d/kept.md', 'D  changelog.d/zz-sec.md', 'M  CHANGELOG.md',
  ]);
  assert.ok(existsSync(path.join(dir, 'changelog.d', 'README.md')));
  assert.equal(git(dir, 'ls-files', '--stage', 'unrelated.txt'), staged);
  assert.ok(!readdirSync(path.join(dir, '.git')).some((name) => name.startsWith('index.')));
});

test('assemble: a fragment brought in by a phase-integration PR links the integration PR', (t) => {
  const dir = fixture(t);
  git(dir, 'branch', 'phase');
  mergePr(dir, 20, { 'changelog.d/sub.md': frag('Added', 'Sub.') }, { into: 'phase', subject: 'Merge pull request #20 from org/pr20' });
  git(dir, 'checkout', '-q', 'main');
  git(dir, 'merge', '-q', '--no-ff', '-m', 'Merge pull request #21 from org/phase', 'phase');
  assert.equal(run(dir, 'assemble', '0.2.0', '2026-10-05').status, 0);
  assert.match(readFileSync(path.join(dir, 'CHANGELOG.md'), 'utf8'), /- \*\*Sub\.\*\*\n {2}\(\[#21\]/);
});

test('assemble: a PR branch that took main still links its own PR', (t) => {
  const dir = fixture(t);
  git(dir, 'checkout', '-q', '-b', 'pr31');
  write(dir, { 'changelog.d/late.md': frag('Fixed', 'Late.') });
  git(dir, 'add', '-A');
  git(dir, 'commit', '-q', '-m', 'late');
  git(dir, 'checkout', '-q', 'main');
  mergePr(dir, 30, { 'changelog.d/early.md': frag('Fixed', 'Early.') });
  git(dir, 'checkout', '-q', 'pr31');
  git(dir, 'merge', '-q', '--no-ff', '-m', "Merge branch 'main' into pr31", 'main');
  git(dir, 'checkout', '-q', 'main');
  git(dir, 'merge', '-q', '--no-ff', '-m', 'Merge pull request #31 from org/pr31', 'pr31');
  assert.equal(run(dir, 'assemble', '0.2.0', '2026-10-05').status, 0);
  const text = readFileSync(path.join(dir, 'CHANGELOG.md'), 'utf8');
  assert.match(text, /- \*\*Late\.\*\*\n {2}\(\[#31\]/);
  assert.match(text, /- \*\*Early\.\*\*\n {2}\(\[#30\]/);
});

test('preview: an empty section on a tree with no fragments', (t) => {
  const dir = fixture(t);
  const r = run(dir, 'preview');
  assert.equal(r.status, 0, r.stderr);
  assert.equal(r.stdout, '## <next version> — <date>\n\n(no fragments in changelog.d/)\n');
});

test('preview: a symlinked tool path still executes the CLI', (t) => {
  const dir = fixture(t);
  const alias = path.join(dir, 'tool.mjs');
  symlinkSync(TOOL, alias);
  const r = spawnSync(process.execPath, [alias, 'preview'], { cwd: dir, encoding: 'utf8', env: ENV });
  assert.equal(r.status, 0, r.stderr);
  assert.equal(r.stdout, '## <next version> — <date>\n\n(no fragments in changelog.d/)\n');
});

test('preview: renders what assemble would, marks an unmerged fragment, and touches nothing', (t) => {
  const dir = fixture(t);
  mergePr(dir, 40, { 'changelog.d/merged.md': frag('Fixed', 'Merged.') });
  write(dir, { 'changelog.d/local.md': frag('Added', 'Local.') });
  const before = snapshot(dir);
  const r = run(dir, 'preview');
  assert.equal(r.status, 0, r.stderr);
  assert.equal(r.stdout, '## <next version> — <date>\n\n'
    + '### Added\n\n- **Local.**\n  ([#?] — not on main yet (added on this branch, or main needs a fetch))\n\n'
    + `### Fixed\n\n- **Merged.**\n  ([#40](${URL_}40))\n`);
  assert.match(r.stderr, /1 fragment\(s\) without a PR yet/);
  assert.equal(snapshot(dir), before);
});

test('preview: --main names the ref; origin/main wins over main by default', (t) => {
  const dir = fixture(t);
  mergePr(dir, 50, { 'changelog.d/x.md': frag('Fixed', 'X.') });
  git(dir, 'update-ref', 'refs/remotes/origin/main', 'HEAD~1');
  assert.match(run(dir, 'preview').stdout, /\[#\?\] — not on origin\/main yet/);
  assert.match(run(dir, 'preview', '--main', 'main').stdout, /\(\[#50\]/);
});

const REFUSALS = [
  ['an index lock', (d) => {
    mergePr(d, 60, { 'changelog.d/x.md': frag('Fixed', 'X.') });
    write(d, { '.git/index.lock': 'another git process\n' });
  }, ['0.2.0', '2026-10-05'], /index.lock/],
  ['a failing CHANGELOG clean filter after fragment removal', (d) => {
    mergePr(d, 60, { 'changelog.d/x.md': frag('Fixed', 'X.') });
    // Install locally after the clean commit: only the staging step fails.
    write(d, { '.git/info/attributes': 'CHANGELOG.md filter=broken\n' });
    git(d, 'config', 'filter.broken.clean', `node -e 'const text = require("node:fs").readFileSync(0, "utf8"); process.stdout.write(text); process.exit(Number(text.includes("## 0.2.0")))'`);
    git(d, 'config', 'filter.broken.required', 'true');
    // An unrelated staged blob must survive the rollback too.
    write(d, { 'unrelated.txt': 'keep staged\n' });
    git(d, 'add', 'unrelated.txt');
  }, ['0.2.0', '2026-10-05'], /clean filter .* failed/],
  ['no fragments', () => {}, ['0.2.0', '2026-10-05'], /no fragments in changelog\.d\/: nothing to assemble/],
  ['unknown section', (d) => mergePr(d, 60, { 'changelog.d/x.md': frag('Removed', 'X.') }), ['0.2.0', '2026-10-05'], /unknown section `Removed`/],
  ['missing section line', (d) => mergePr(d, 60, { 'changelog.d/x.md': '- **X.**\n' }), ['0.2.0', '2026-10-05'], /first line must be `section: <name>`/],
  ['no bold lead', (d) => mergePr(d, 60, { 'changelog.d/x.md': 'section: Fixed\n\n- X.\n' }), ['0.2.0', '2026-10-05'], /bold lead/],
  ['two bullets', (d) => mergePr(d, 60, { 'changelog.d/x.md': frag('Fixed', 'X.', '\n- **Y.**') }), ['0.2.0', '2026-10-05'], /continuation lines/],
  ['bad link', (d) => mergePr(d, 60, { 'changelog.d/x.md': frag('Fixed', 'X.', `\n  ([#7](${URL_}8))`) }), ['0.2.0', '2026-10-05'], /PR link must read \(\[#7\]/],
  ['bad slug', (d) => mergePr(d, 60, { 'changelog.d/X Y.md': frag('Fixed', 'X.') }), ['0.2.0', '2026-10-05'], /slug lowercase/],
  ['version exists', (d) => mergePr(d, 60, { 'changelog.d/x.md': frag('Fixed', 'X.') }), ['0.1.0', '2026-10-05'], /CHANGELOG\.md already has a 0\.1\.0 section/],
  ['older version', (d) => mergePr(d, 60, { 'changelog.d/x.md': frag('Fixed', 'X.') }), ['0.0.9', '2026-10-05'], /0\.0\.9 is not newer than the newest section, 0\.1\.0/],
  ['bad version', (d) => mergePr(d, 60, { 'changelog.d/x.md': frag('Fixed', 'X.') }), ['v0.2.0', '2026-10-05'], /version must be X\.Y\.Z/],
  ['bad date', (d) => mergePr(d, 60, { 'changelog.d/x.md': frag('Fixed', 'X.') }), ['0.2.0', '2026-02-30'], /date must be a real YYYY-MM-DD/],
  ['an Unreleased section', (d) => {
    mergePr(d, 60, { 'changelog.d/x.md': frag('Fixed', 'X.'), 'CHANGELOG.md': HEAD + '## Unreleased\n\n' + OLD });
  }, ['0.2.0', '2026-10-05'], /CHANGELOG\.md:5 has a `## Unreleased` section/],
  ['committed on main directly', (d) => {
    write(d, { 'changelog.d/x.md': frag('Fixed', 'X.') });
    git(d, 'add', '-A');
    git(d, 'commit', '-q', '-m', 'direct');
  }, ['0.2.0', '2026-10-05'], /changelog\.d\/x\.md: no PR to link: added by [0-9a-f]{12}, committed on main directly/],
  ['not a PR merge', (d) => mergePr(d, 60, { 'changelog.d/x.md': frag('Fixed', 'X.') }, { subject: "Merge branch 'pr60'" }),
    ['0.2.0', '2026-10-05'], /not a "Merge pull request #N" merge/],
  ['only on this branch', (d) => {
    git(d, 'checkout', '-q', '-b', 'bump');
    write(d, { 'changelog.d/x.md': frag('Fixed', 'X.') });
    git(d, 'add', '-A');
    git(d, 'commit', '-q', '-m', 'on the branch');
  }, ['0.2.0', '2026-10-05'], /no PR to link: not on main yet/],
  ['created by a merge itself', (d) => {
    git(d, 'checkout', '-q', '-b', 'pr72');
    write(d, { 'unrelated.txt': 'branch\n' });
    git(d, 'add', '-A');
    git(d, 'commit', '-q', '-m', 'branch');
    git(d, 'checkout', '-q', 'main');
    git(d, 'merge', '-q', '--no-commit', '--no-ff', 'pr72');
    write(d, { 'changelog.d/x.md': frag('Fixed', 'Merge-added.') });
    git(d, 'add', '-A');
    git(d, 'commit', '-q', '-m', 'Merge pull request #72 from org/pr72');
  }, ['0.2.0', '2026-10-05'], /changelog\.d\/x\.md: no PR to link: on main, but no commit on it adds changelog\.d\/x\.md \(a merge created it\?\); add its canonical PR link by hand/],
  ['one unresolved among resolved', (d) => {
    mergePr(d, 60, { 'changelog.d/ok.md': frag('Fixed', 'Ok.') });
    git(d, 'checkout', '-q', '-b', 'bump');
    write(d, { 'changelog.d/x.md': frag('Fixed', 'X.') });
    git(d, 'add', '-A');
    git(d, 'commit', '-q', '-m', 'on the branch');
  }, ['0.2.0', '2026-10-05'], /changelog\.d\/x\.md: no PR to link/],
  ['a dirty CHANGELOG', (d) => {
    mergePr(d, 60, { 'changelog.d/x.md': frag('Fixed', 'X.') });
    writeFileSync(path.join(d, 'CHANGELOG.md'), HEAD + 'edit\n\n' + OLD);
  }, ['0.2.0', '2026-10-05'], /commit or discard these first/],
  ['an untracked fragment', (d) => {
    mergePr(d, 60, { 'changelog.d/x.md': frag('Fixed', 'X.') });
    write(d, { 'changelog.d/y.md': frag('Fixed', 'Y.') });
  }, ['0.2.0', '2026-10-05'], /commit or discard these first:\n\?\? changelog\.d\/y\.md/],
];

for (const [name, setup, args, want] of REFUSALS) {
  test(`assemble refuses: ${name}, and writes nothing`, (t) => {
    const dir = fixture(t);
    setup(dir);
    const before = snapshot(dir);
    const r = run(dir, 'assemble', ...args);
    assert.equal(r.status, 1, `exit ${r.status}: ${r.stdout}${r.stderr}`);
    assert.match(r.stderr, /^changelog: refused: /);
    assert.match(r.stderr, want);
    assert.equal(snapshot(dir), before);
    if (name === 'an index lock') {
      assert.equal(readFileSync(path.join(dir, '.git/index.lock'), 'utf8'), 'another git process\n');
    } else {
      assert.ok(!readdirSync(path.join(dir, '.git')).some((n) => n.startsWith('index.')));
    }
  });
}

test('usage: an unknown command or arity exits 2', (t) => {
  const dir = fixture(t);
  assert.equal(run(dir, 'assemble', '0.2.0').status, 2);
  assert.equal(run(dir, 'frobnicate').status, 2);
  assert.equal(run(dir, 'preview', '--main').status, 2);
});

test('assemble: assembly inserts outside a fenced example', (t) => {
  const dir = fixture(t);
  const intro = HEAD + '```md\n## 0.0.0 — example\n```\n\n';
  mergePr(dir, 80, { 'CHANGELOG.md': intro + OLD, 'changelog.d/x.md': frag('Fixed', 'X.') });
  const r = run(dir, 'assemble', '0.2.0', '2026-10-05');
  assert.equal(r.status, 0, r.stderr);
  assert.ok(readFileSync(path.join(dir, 'CHANGELOG.md'), 'utf8').startsWith(intro + '## 0.2.0 —'));
});

test('assemble: assembly preserves CRLF and no trailing newline', (t) => {
  const dir = fixture(t);
  const original = (HEAD + OLD).trimEnd().replaceAll('\n', '\r\n');
  mergePr(dir, 80, { 'CHANGELOG.md': original, 'changelog.d/x.md': frag('Fixed', 'X.') });
  const r = run(dir, 'assemble', '0.2.0', '2026-10-05');
  assert.equal(r.status, 0, r.stderr);
  const text = readFileSync(path.join(dir, 'CHANGELOG.md'), 'utf8');
  assert.ok(!/(?<!\r)\n/.test(text));
  assert.ok(text.endsWith(OLD.trimEnd().replaceAll('\n', '\r\n')));
});

test('assemble: version components compare numerically', (t) => {
  const dir = fixture(t);
  mergePr(dir, 80, { 'CHANGELOG.md': HEAD + OLD.replace('0.1.0', '0.28.9'), 'changelog.d/x.md': frag('Fixed', 'X.') });
  const r = run(dir, 'assemble', '0.28.10', '2026-10-05');
  assert.equal(r.status, 0, r.stderr);
});

for (const heading of ['## Earlier versions', '## 0.1.0']) {
  test(`assemble: invalid first heading ${heading} refuses without writing`, (t) => {
    const dir = fixture(t);
    mergePr(dir, 80, { 'CHANGELOG.md': HEAD + OLD.replace('## 0.1.0 — 2026-01-01', heading), 'changelog.d/x.md': frag('Fixed', 'X.') });
    const before = snapshot(dir);
    const r = run(dir, 'assemble', '0.2.0', '2026-10-05');
    assert.equal(r.status, 1, r.stderr);
    assert.match(r.stderr, /first `## ` heading/);
    assert.equal(snapshot(dir), before);
  });
}

test('assemble: a reused slug only on a branch must not link its released predecessor', (t) => {
  const dir = fixture(t);
  mergePr(dir, 70, { 'changelog.d/x.md': frag('Fixed', 'Old incarnation.') });
  git(dir, 'rm', 'changelog.d/x.md');
  git(dir, 'commit', '-qm', 'release old fragment');
  git(dir, 'checkout', '-qb', 'next');
  write(dir, { 'changelog.d/x.md': frag('Fixed', 'New incarnation.') });
  git(dir, 'add', '-A');
  git(dir, 'commit', '-qm', 'new fragment, not merged');
  const before = snapshot(dir);
  const r = run(dir, 'assemble', '0.2.0', '2026-10-05');
  assert.equal(r.status, 1, r.stdout + r.stderr);
  assert.match(r.stderr, /not on main yet/);
  assert.equal(snapshot(dir), before);
});

test('assemble: a re-added fragment on main links the second PR', (t) => {
  const dir = fixture(t);
  mergePr(dir, 70, { 'changelog.d/x.md': frag('Fixed', 'Old incarnation.') });
  git(dir, 'rm', 'changelog.d/x.md');
  git(dir, 'commit', '-qm', 'release old fragment');
  mergePr(dir, 71, { 'changelog.d/x.md': frag('Fixed', 'New incarnation.') });
  const r = run(dir, 'assemble', '0.2.0', '2026-10-05');
  assert.equal(r.status, 0, r.stderr);
  assert.match(readFileSync(path.join(dir, 'CHANGELOG.md'), 'utf8'), /New incarnation\.\*\*\n {2}\(\[#71\]/);
});

test('assemble: an ours merge must not own a fragment delivered by a later merge', (t) => {
  const dir = fixture(t);
  git(dir, 'checkout', '-qb', 'pr73');
  write(dir, { 'changelog.d/x.md': frag('Fixed', 'Ours.') });
  git(dir, 'add', '-A');
  git(dir, 'commit', '-qm', 'add on branch');
  git(dir, 'checkout', '-q', 'main');
  git(dir, 'merge', '--no-ff', '-s', 'ours', '-m', 'Merge pull request #73 from org/pr73', 'pr73');
  git(dir, 'checkout', '-q', 'pr73');
  write(dir, { 'unrelated.txt': 'advance branch\n' });
  git(dir, 'add', '-A');
  git(dir, 'commit', '-qm', 'advance');
  git(dir, 'checkout', '-q', 'main');
  git(dir, 'merge', '--no-commit', '--no-ff', 'pr73');
  git(dir, 'checkout', 'pr73', '--', 'changelog.d/x.md');
  git(dir, 'commit', '-qm', 'Merge pull request #74 from org/pr73');
  const r = run(dir, 'assemble', '0.2.0', '2026-10-05');
  assert.equal(r.status, 1, r.stdout + r.stderr);
  assert.match(r.stderr, /landing merge.*does not contain changelog.d\/x.md/);
});

for (const sameBytes of [false, true]) {
  test(`assemble: refuse a branch-only incarnation even when main has the slug (same bytes: ${sameBytes})`, (t) => {
    const dir = fixture(t);
    mergePr(dir, 75, { 'changelog.d/x.md': frag('Fixed', 'X.') });
    git(dir, 'checkout', '-qb', 'next');
    if (sameBytes) {
      git(dir, 'rm', 'changelog.d/x.md');
      git(dir, 'commit', '-qm', 'remove old incarnation');
    }
    write(dir, { 'changelog.d/x.md': frag('Fixed', sameBytes ? 'X.' : 'Edited on branch.') });
    git(dir, 'add', '-A');
    git(dir, 'commit', '-qm', 'unmerged incarnation');
    const before = snapshot(dir);
    const r = run(dir, 'assemble', '0.2.0', '2026-10-05');
    assert.equal(r.status, 1, r.stdout + r.stderr);
    assert.match(r.stderr, /not on main yet/);
    assert.equal(snapshot(dir), before);
  });
}

test('assemble: HTML comment example is not an insertion point', (t) => {
  const dir = fixture(t);
  const intro = HEAD + '<!--\n## 0.0.0 — example\n-->\n\n';
  mergePr(dir, 91, { 'CHANGELOG.md': intro + OLD, 'changelog.d/x.md': frag('Fixed', 'X.') });
  const r = run(dir, 'assemble', '0.2.0', '2026-10-05');
  assert.equal(r.status, 0, r.stdout + r.stderr);
  assert.ok(readFileSync(path.join(dir, 'CHANGELOG.md'), 'utf8').startsWith(intro + '## 0.2.0 —'));
});
