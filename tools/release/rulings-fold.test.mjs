// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
// The rulings fold (operator ruling rr-process-12) against fixture repositories: entries
// land at their rule-1 place, Lands in is the PR that brought each fragment onto the ref
// (the changelog's own lookup, rr-process-12-7), every refusal leaves the tree untouched,
// and the fold keeps every old ledger line; plus the fragment lint.
// FOLD_TOOL can point at a spliced rulings-fold.mjs for discrimination.
import { spawnSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import assert from 'node:assert/strict';
import test from 'node:test';

const TOOL = process.env.FOLD_TOOL || new URL('./rulings-fold.mjs', import.meta.url).pathname;
const { foldLedger, keepsEveryLine, lintRulingsFragments } = await import(pathToFileURL(TOOL).href);
const LEDGER = 'docs/decisions/rulings.md';
const PENDING = 'docs/decisions/pending';

// A hook's GIT_DIR would aim the fixture's commits at the real repository.
const ENV = (() => {
  const env = { ...process.env, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1' };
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

const section = (id, date) => `### ${id} — t\n\n- **Date:** ${date}\n- **Decision:** d\n- **Supersedes:** none\n`;
const landed = (id, date, pr) => `### ${id} — t\n\n- **Date:** ${date}\n- **Decision:** d\n- **Lands in:** ${pr}\n- **Supersedes:** none\n`;

const BASE = `# Rulings ledger

## Summary

| Id | Date | Decision | Lands in |
|---|---|---|---|
| rr-a-2 | 2026-11-09 | Old a. | #1 |
| rr-b-1 | 2026-11-07 | Old b. | #1 |
| rr-lost-1 | — | Source not recovered. | #1 |

## Rulings

<!-- New sections go directly below this line, newest first:

### <id> — <short title>
-->

${landed('rr-a-2', '2026-11-09', '#1')}
${landed('rr-b-1', '2026-11-07', '#1')}`;

// A fragment: rows [id, date] and the ids among them that get a section.
function frag(rows, sections = []) {
  const table = ['| Id | Date | Decision |', '|---|---|---|', ...rows.map(([id, date]) => `| ${id} | ${date} | New ${id}. |`)];
  const secs = sections.map((id) => section(id, rows.find((r) => r[0] === id)[1]));
  return [table.join('\n'), ...secs].join('\n\n') + (secs.length ? '' : '\n');
}

function fixture(t) {
  const dir = mkdtempSync(path.join(tmpdir(), 'rulings-fold-test-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  git(dir, 'init', '-q', '-b', 'main');
  write(dir, { [LEDGER]: BASE, [`${PENDING}/README.md`]: 'format\n' });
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

// A PR branch from `from` carrying `files`, merged with GitHub's subject into `into`.
function mergePr(dir, n, files, { into = 'main', from = into } = {}) {
  git(dir, 'checkout', '-q', '-b', `pr${n}`, from);
  write(dir, files);
  git(dir, 'add', '-A');
  git(dir, 'commit', '-q', '-m', `change ${n}`);
  git(dir, 'checkout', '-q', into);
  git(dir, 'merge', '-q', '--no-ff', '-m', `Merge pull request #${n} from org/pr${n}`, `pr${n}`);
}

const run = (dir, ...args) => spawnSync(process.execPath, [TOOL, ...args], { cwd: dir, encoding: 'utf8', env: ENV });
const ledger = (dir) => readFileSync(path.join(dir, LEDGER), 'utf8');
const tableIds = (text) => text.split('\n').filter((l) => /^\| [a-z]/.test(l)).map((l) => l.split(' | ')[0].slice(2));
const sectionIds = (text) => text.split('\n').filter((l) => /^### [a-z]/.test(l)).map((l) => l.split(' ')[1]);
function snapshot(dir) {
  return JSON.stringify({
    status: git(dir, 'status', '--porcelain'),
    index: git(dir, 'ls-files', '--stage'),
    ledger: ledger(dir),
    pending: readdirSync(path.join(dir, PENDING)).sort(),
  });
}

test('fold: entries land in rule-1 order, Lands in from the merge, fragments removed and staged', (t) => {
  const dir = fixture(t);
  mergePr(dir, 5, { [`${PENDING}/five.md`]: frag(
    [['rr-a-3', '2026-11-09'], ['rr-a-1', '2026-11-09'], ['rr-c-1', '2026-11-08'], ['rr-old-1', '2020-01-01']],
    ['rr-a-3', 'rr-a-1', 'rr-c-1', 'rr-old-1'],
  ) });
  mergePr(dir, 6, { [`${PENDING}/six.md`]: frag([['rr-d-1', '2026-11-09']], ['rr-d-1']) });
  // A bump branch cut from main folds as main would.
  git(dir, 'checkout', '-q', '-b', 'bump');
  git(dir, 'commit', '-q', '--allow-empty', '-m', 'bump: 0.32.0');
  const r = run(dir, 'fold');
  assert.equal(r.status, 0, r.stderr);
  const text = ledger(dir);
  // Same date: the later merge (#6) above #5, both above the older ledger entry, except
  // rr-a-1, which sits below its own track's rr-a-2; undated entries stay last.
  const order = ['rr-d-1', 'rr-a-3', 'rr-a-2', 'rr-a-1', 'rr-c-1', 'rr-b-1', 'rr-old-1', 'rr-lost-1'];
  assert.deepEqual(tableIds(text), order);
  assert.deepEqual(sectionIds(text), order.filter((id) => id !== 'rr-lost-1'));
  assert.match(text, /^\| rr-d-1 \| 2026-11-09 \| New rr-d-1\. \| #6 \|$/m);
  assert.match(text, /^\| rr-c-1 \| 2026-11-08 \| New rr-c-1\. \| #5 \|$/m);
  assert.ok(text.includes(landed('rr-d-1', '2026-11-09', '#6')));
  assert.ok(text.includes(landed('rr-old-1', '2020-01-01', '#5')));
  assert.ok(text.endsWith('- **Supersedes:** none\n') && !text.endsWith('\n\n'));
  assert.deepEqual(readdirSync(path.join(dir, PENDING)), ['README.md']);
  assert.equal(git(dir, 'status', '--porcelain'), `D  ${PENDING}/five.md\nD  ${PENDING}/six.md\nM  ${LEDGER}\n`);
});

test('fold: a PR branch that merged main in before its merge names its own PR alone', (t) => {
  const dir = fixture(t);
  git(dir, 'checkout', '-q', '-b', 'pr10', 'main');
  write(dir, { [`${PENDING}/ten.md`]: frag([['rr-f-1', '2026-11-09']], ['rr-f-1']) });
  git(dir, 'add', '-A');
  git(dir, 'commit', '-q', '-m', 'change 10');
  git(dir, 'checkout', '-q', 'main');
  mergePr(dir, 9, { 'other.txt': 'x\n' });
  git(dir, 'checkout', '-q', 'pr10');
  git(dir, 'merge', '-q', '--no-ff', '-m', "Merge branch 'main' into pr10", 'main');
  git(dir, 'checkout', '-q', 'main');
  git(dir, 'merge', '-q', '--no-ff', '-m', 'Merge pull request #10 from org/pr10', 'pr10');
  const r = run(dir, 'fold');
  assert.equal(r.status, 0, r.stderr);
  assert.ok(ledger(dir).includes(landed('rr-f-1', '2026-11-09', '#10')));
});

// A fragment that reached an integration branch by a main-to-branch sync, and returns to
// main inside the branch's PR, keeps the PR that first brought it onto main.
test('fold: a fragment synced into a release branch and back names its original PR', (t) => {
  const dir = fixture(t);
  git(dir, 'branch', 'beta');
  mergePr(dir, 5, { [`${PENDING}/five.md`]: frag([['rr-j-1', '2026-11-09']]) });
  git(dir, 'checkout', '-q', 'beta');
  git(dir, 'merge', '-q', '--no-ff', '-m', "Merge branch 'main' into beta", 'main');
  mergePr(dir, 7, { 'beta.txt': 'x\n' }, { into: 'beta' });
  git(dir, 'checkout', '-q', 'main');
  git(dir, 'merge', '-q', '--no-ff', '-m', 'Merge pull request #8 from org/beta', 'beta');
  const r = run(dir, 'fold');
  assert.equal(r.status, 0, r.stderr);
  assert.match(ledger(dir), /^\| rr-j-1 \| 2026-11-09 \| New rr-j-1\. \| #5 \|$/m);
});

// --main names another ref, as assemble takes it (rr-process-12-7), and the fold names the
// PR that merged onto that ref. Nobody folds on an integration branch: a bump made on one
// leaves the fold to the next bump on main (rr-process-12-10).
test('fold: --main names the ref; a PR into an integration branch gets its own number', (t) => {
  const dir = fixture(t);
  git(dir, 'branch', 'phase');
  mergePr(dir, 5, { [`${PENDING}/five.md`]: frag([['rr-k-1', '2026-11-09']]) }, { into: 'phase' });
  assert.match(run(dir, 'fold').stderr, /five\.md: no PR to fill Lands in: not on main yet/);
  const r = run(dir, 'fold', '--main', 'phase');
  assert.equal(r.status, 0, r.stderr);
  assert.match(ledger(dir), /^\| rr-k-1 \| 2026-11-09 \| New rr-k-1\. \| #5 \|$/m);
});

// The self-check: the fold only inserts, so every old line survives in order.
const KEEPS = [
  ['an insertion', 'a\nb\nc\n', 'a\nx\nb\nc\ny\n', true],
  ['CRLF on both sides', 'a\r\nb\r\n', 'a\r\nx\r\nb\r\n', true],
  ['a dropped line', 'a\nb\nc\n', 'a\nc\n', false],
  ['an edited line', 'a\nb\nc\n', 'a\nB\nc\n', false],
  ['two lines swapped', 'a\nb\nc\n', 'a\nc\nb\n', false],
  ['a lost final newline', 'a\nb\n', 'a\nb', false],
];
for (const [name, before, after, ok] of KEEPS) {
  test(`keepsEveryLine: ${name}`, () => assert.equal(keepsEveryLine(before, after), ok));
}

test('keepsEveryLine holds for a real fold of the fixture ledger', () => {
  const f = { rel: 'x', landsIn: '#9', rows: [{ id: 'rr-z-1', date: '2026-11-08', cells: '| rr-z-1 | 2026-11-08 | z. ' }],
    sections: [{ id: 'rr-z-1', date: '2026-11-08', lines: section('rr-z-1', '2026-11-08').trimEnd().split('\n') }] };
  assert.ok(keepsEveryLine(BASE, foldLedger(BASE, [f])));
});

test('fold: no fragments is a no-op that exits 0', (t) => {
  const dir = fixture(t);
  const before = snapshot(dir);
  const r = run(dir, 'fold');
  assert.equal(r.status, 0, r.stderr);
  assert.match(r.stdout, /nothing to fold/);
  assert.equal(snapshot(dir), before);
});

// Each refusal names the fragment and writes nothing; a fragment's PR is never guessed.
const REFUSALS = [
  ['a fragment committed on main directly', (dir) => {
    write(dir, { [`${PENDING}/direct.md`]: frag([['rr-g-1', '2026-11-09']]) });
    git(dir, 'add', '-A');
    git(dir, 'commit', '-q', '-m', 'direct');
  }, /direct\.md: no PR to fill Lands in: added by \w+, committed on main directly/],
  ['a merge that is not a PR\'s', (dir) => {
    mergePr(dir, 11, { [`${PENDING}/plain.md`]: frag([['rr-g-1', '2026-11-09']]) });
    git(dir, 'commit', '-q', '--amend', '-m', "Merge branch 'pr11'");
  }, /plain\.md: no PR to fill Lands in: reached main in \w+ \("Merge branch 'pr11'"\)/],
  ['a fragment not on main yet', (dir) => {
    git(dir, 'checkout', '-q', '-b', 'topic');
    write(dir, { [`${PENDING}/topic.md`]: frag([['rr-g-1', '2026-11-09']]) });
    git(dir, 'add', '-A');
    git(dir, 'commit', '-q', '-m', 'topic');
  }, /topic\.md: no PR to fill Lands in: not on main yet/],
  ['an id the ledger already has', (dir) => {
    mergePr(dir, 12, { [`${PENDING}/dup.md`]: frag([['rr-a-2', '2026-11-09']]) });
  }, /dup\.md: `rr-a-2` already has an entry in docs\/decisions\/rulings\.md/],
  // A fragment kept at the branch's own path (its `/` kept) is refused, never skipped.
  ['a fragment under a sub-directory', (dir) => {
    mergePr(dir, 16, { [`${PENDING}/release-readiness/p16.md`]: frag([['rr-g-1', '2026-11-09']]) });
  }, /docs\/decisions\/pending\/release-readiness: a fragment is `<slug>\.md`/],
  ['a fragment that does not parse', (dir) => {
    mergePr(dir, 13, { [`${PENDING}/bad.md`]: '| Id | Date |\n' });
  }, /bad\.md:1: the first two lines are the table header/],
];
for (const [name, setup, message] of REFUSALS) {
  test(`fold refuses: ${name}`, (t) => {
    const dir = fixture(t);
    setup(dir);
    const before = snapshot(dir);
    const r = run(dir, 'fold');
    assert.equal(r.status, 1, r.stdout + r.stderr);
    assert.match(r.stderr, message);
    assert.equal(snapshot(dir), before);
  });
}

test('preview: names each fragment\'s Lands in, marks an unmerged one, and touches nothing', (t) => {
  const dir = fixture(t);
  mergePr(dir, 5, { [`${PENDING}/five.md`]: frag([['rr-h-1', '2026-11-09']]) });
  write(dir, { [`${PENDING}/later.md`]: frag([['rr-h-2', '2026-11-09']]) });
  git(dir, 'add', '-A');
  git(dir, 'commit', '-q', '-m', 'on main, no PR');
  const before = snapshot(dir);
  const r = run(dir, 'preview');
  assert.equal(r.status, 0, r.stderr);
  assert.match(r.stdout, /^docs\/decisions\/pending\/five\.md: #5: rr-h-1$/m);
  assert.match(r.stdout, /^docs\/decisions\/pending\/later\.md: \[#\?\] — added by \w+, committed on main directly .*: rr-h-2$/m);
  assert.equal(snapshot(dir), before);
});

// The lint half (tracker.mjs lint): every fragment parses, and one id has one entry
// across rulings.md and every fragment.
const GOOD = frag([['rr-i-1', '2026-11-09']], ['rr-i-1']);
const LINT = [
  // [name, { fragment name: text }, expected findings as `rel:line: msg-start`]
  ['a fragment with a section', { 'good.md': GOOD }, []],
  ['README.md is not a fragment', { 'README.md': 'anything\n' }, []],
  ['an id in the ledger and a fragment', { 'dup.md': frag([['rr-a-2', '2026-11-09']]) },
    [`${PENDING}/dup.md:0: \`rr-a-2\` already has an entry in docs/decisions/rulings.md`]],
  ['an id in two fragments', { 'a.md': GOOD, 'b.md': GOOD }, [`${PENDING}/b.md:0: \`rr-i-1\` already has an entry in ${PENDING}/a.md`]],
  ['a bad slug', { 'Bad.md': GOOD }, [`${PENDING}/Bad.md:0: a fragment is`]],
  ['a fragment under a sub-directory', { 'release-readiness/p.md': GOOD }, [`${PENDING}/release-readiness:0: a fragment is`]],
  ['no table header', { 'x.md': '### rr-i-1 — t\n' }, [`${PENDING}/x.md:1: the first two lines are the table header`]],
  ['a four-column row', { 'x.md': '| Id | Date | Decision |\n|---|---|---|\n| rr-i-1 | 2026-11-09 | d | #4 |\n' },
    [`${PENDING}/x.md:3: a row has three cells`]],
  ['an unspaced pipe in the decision', { 'x.md': '| Id | Date | Decision |\n|---|---|---|\n| rr-i-1 | 2026-11-09 | a|b choice |\n' },
    [`${PENDING}/x.md:3: a row has three cells`]],
  ['an escaped backslash before a pipe', { 'x.md': '| Id | Date | Decision |\n|---|---|---|\n| rr-i-1 | 2026-11-09 | C:\\\\|other |\n' },
    [`${PENDING}/x.md:3: a row has three cells`]],
  ['an escaped pipe in the decision', { 'x.md': '| Id | Date | Decision |\n|---|---|---|\n| rr-i-1 | 2026-11-09 | a\\|b choice |\n' }, []],
  ['not one id', { 'x.md': frag([['rr-i', '2026-11-09']]) }, [`${PENDING}/x.md:3: \`rr-i\` is not one ruling id`]],
  ['a bad date', { 'x.md': frag([['rr-i-1', '11/09']]) }, [`${PENDING}/x.md:3: \`11/09\` is not a YYYY-MM-DD date`]],
  ['a mistyped later heading', { 'x.md': `${frag([['rr-i-2', '2026-11-09'], ['rr-i-1', '2026-11-09']], ['rr-i-2'])}\n### rr-i-1 - t\n` },
    [`${PENDING}/x.md:12: a heading is`]],
  ['a section with no row', { 'x.md': `${frag([['rr-i-1', '2026-11-09']])}\n${section('rr-i-2', '2026-11-09')}` },
    [`${PENDING}/x.md:5: section \`rr-i-2\` has no row`]],
  ['a section dated unlike its row', { 'x.md': GOOD.replace('- **Date:** 2026-11-09', '- **Date:** 2026-11-08') },
    [`${PENDING}/x.md:5: section \`rr-i-1\`: its \`- **Date:**\` must equal its row's`]],
  ['a section with Lands in', { 'x.md': GOOD.replace('- **Supersedes:**', '- **Lands in:** #NNN\n- **Supersedes:**') },
    [`${PENDING}/x.md:5: section \`rr-i-1\`: no \`- **Lands in:**\` line`]],
  ['a section without Supersedes', { 'x.md': GOOD.replace('- **Supersedes:** none\n', '') },
    [`${PENDING}/x.md:5: section \`rr-i-1\`: a \`- **Supersedes:**\` line is required`]],
];
for (const [name, files, expected] of LINT) {
  test(`lintRulingsFragments: ${name}`, (t) => {
    const dir = mkdtempSync(path.join(tmpdir(), 'rulings-lint-test-'));
    t.after(() => rmSync(dir, { recursive: true, force: true }));
    write(dir, { [LEDGER]: BASE, ...Object.fromEntries(Object.entries(files).map(([n, text]) => [`${PENDING}/${n}`, text])) });
    const findings = [];
    lintRulingsFragments(dir, findings);
    assert.equal(findings.length, expected.length, JSON.stringify(findings));
    findings.forEach((f, i) => assert.ok(`${f.rel}:${f.line}: ${f.msg}`.startsWith(expected[i]), `${f.rel}:${f.line}: ${f.msg}`));
  });
}
