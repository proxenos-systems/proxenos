// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
// `tracker.mjs rulings`: every `Ruling:` trailer in a range is exactly one ruling
// id with a row in docs/decisions/rulings.md or a docs/decisions/pending/ fragment at the
// range's head. The decision (checkRulingTrailers) is table-tested; fixture repos pin that
// the reader takes git's trailers, refuses a Ruling: line git does not read, and reads the
// ledger and its fragments at head, and that `tracker cite` skips the ledger and its
// fragments alone. The fragment format and fold: tools/release/rulings-fold.test.mjs.
// TRACKER_SOURCE can point at a spliced tracker.mjs for discrimination.
import { execFileSync, spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import assert from 'node:assert/strict';
import test from 'node:test';

// An inherited GIT_DIR or GIT_INDEX_FILE (a hook exports them) outranks the cwd: the
// code under test would read the real repository, and the fixtures' `git add` would
// write its index. The repository-local variables are dropped from this process's own
// env, so the code under test (which passes no env) and the fixtures inherit the same
// scrub, as index.test.mjs does; the global and system config go too, so no signing or
// hook setting reaches a fixture. A failed rev-parse would leave the scrub empty, so it
// stops the file instead.
const localEnv = spawnSync('git', ['rev-parse', '--local-env-vars'], { encoding: 'utf8' });
if (localEnv.status !== 0 || !localEnv.stdout) {
  throw new Error(`git rev-parse --local-env-vars failed (${localEnv.error ?? localEnv.stderr}): the env scrub would be empty`);
}
for (const name of localEnv.stdout.split('\n').filter(Boolean)) {
  delete process.env[name];
}
process.env.GIT_CONFIG_GLOBAL = '/dev/null';
process.env.GIT_CONFIG_NOSYSTEM = '1';

// A throwaway repo removed after the test, and a git that commits there unsigned and runs
// no hook.
function fixtureRepo(t, prefix) {
  const dir = mkdtempSync(path.join(tmpdir(), prefix));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const git = (...args) =>
    execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@t', '-c', 'commit.gpgsign=false', '-c', 'core.hooksPath=/dev/null', ...args], {
      cwd: dir,
    }).toString().trim();
  git('init', '-q', '-b', 'main');
  return { dir, git };
}

const here = path.dirname(fileURLToPath(import.meta.url));
const trackerSource = process.env.TRACKER_SOURCE || path.join(here, 'tracker.mjs');
const { checkRulingTrailers, lintRulingsPrivacy, readLedgerAt, readRulingTrailers, rulingShapeFinding, runRulingMessage, runRulings, scanRulingsPrivacy } = await import(
  pathToFileURL(trackerSource).href
);

const LEDGER = `# Rulings ledger

## Summary

| Id | Date | Decision | Lands in |
|---|---|---|---|
| rr-ledger-1 | 2026-11-06 | Operator: the ledger. | #1 |
| gortyn-8.5-16 | 2026-10-22 | Arbiter: dated notes. | #2 |
| rr-avf-binding-spike-1a | 2026-10-30 | Spent. Arbiter: an addendum. | #3 |

## Rulings

### rr-only-a-section-9 — a heading with no row

- **Date:** 2026-11-06
- **Decision:** a table inside a section is not the summary table:

| Id | Note |
|---|---|
| rr-only-a-later-table-5 | not a row |
`;

// A pending fragment (rr-process-12): three columns, no Lands in.
const FRAGMENT = `| Id | Date | Decision |
|---|---|---|
| rr-pending-4 | 2026-11-09 | Operator: a fragment's entry. |

### rr-pending-section-only-2 — a heading with no row
`;

const sha = (n) => String(n).repeat(40);
const run = (values) =>
  checkRulingTrailers(values.map((value, i) => ({ sha: sha(i % 10), value })), LEDGER);

const NOT_ONE = (v) => `not one: ${v}`;
const CASES = [
  // [name, trailer values, expected refusals (an id without a row, or NOT_ONE(value)), expected ids]
  ['an empty range', [], [], 0],
  ['an id with a row', ['rr-ledger-1'], [], 1],
  ['a dotted track and a letter suffix', ['gortyn-8.5-16', 'rr-avf-binding-spike-1a'], [], 2],
  ['an id with no row', ['rr-ledger-2'], ['rr-ledger-2'], 1],
  ['an id only in a section heading', ['rr-only-a-section-9'], ['rr-only-a-section-9'], 1],
  ['an id only in a later table', ['rr-only-a-later-table-5'], ['rr-only-a-later-table-5'], 1],
  ['surrounding whitespace', ['  rr-ledger-1 '], [], 1],
  ['several, one missing', ['rr-ledger-1', 'rr-missing-3', 'gortyn-8.5-16'], ['rr-missing-3'], 3],
  // A trailer is exactly one id: every other value is refused, none skipped.
  ['an id with a note', ['rr-egress-hardening-24 (provisional PROCEED).'], [NOT_ONE('rr-egress-hardening-24 (provisional PROCEED).')], 0],
  ['prose', ['option B of three'], [NOT_ONE('option B of three')], 0],
  ['a trailing period', ['rr-ledger-1.'], [NOT_ONE('rr-ledger-1.')], 0],
  ['two ids on one line', ['rr-ledger-1, gortyn-8.5-16'], [NOT_ONE('rr-ledger-1, gortyn-8.5-16')], 0],
  ['uppercase', ['RR-LEDGER-1'], [NOT_ONE('RR-LEDGER-1')], 0],
  ['no number', ['rr-ledger'], [NOT_ONE('rr-ledger')], 0],
  ['an empty value (a bare Ruling: trailer)', [''], [NOT_ONE('(empty)')], 0],
];

const refusal = (f) => {
  const missing = f.match(/Ruling: (\S+) has no row/);
  if (missing) return missing[1];
  const notOne = f.match(/Ruling: (.*) is not one ruling id/);
  return notOne ? NOT_ONE(notOne[1]) : `unrecognised: ${f}`;
};

for (const [name, values, refused, ids] of CASES) {
  test(`checkRulingTrailers: ${name}`, () => {
    const r = run(values);
    assert.deepEqual(r.findings.map(refusal), refused);
    assert.equal(r.ids, ids);
  });
}

// rr-process-12: the ledger is rulings.md plus its pending fragments, read as one.
test('checkRulingTrailers: an id in a pending fragment\'s table has a row; one only in its section does not', () => {
  const entries = ['rr-pending-4', 'rr-ledger-1', 'rr-pending-section-only-2'].map((value, i) => ({ sha: sha(i), value }));
  const r = checkRulingTrailers(entries, LEDGER, [FRAGMENT]);
  assert.deepEqual(r.findings.map(refusal), ['rr-pending-section-only-2']);
  assert.equal(r.ids, 3);
  assert.deepEqual(checkRulingTrailers(entries.slice(0, 1), LEDGER).findings.map(refusal), ['rr-pending-4']);
});

test('a finding names the commit, the value and what is wrong', () => {
  const [missing, notOne] = run(['rr-ledger-2', 'rr-ledger-1.']).findings;
  assert.equal(missing, `${sha(0).slice(0, 12)}: Ruling: rr-ledger-2 has no row in docs/decisions/rulings.md or docs/decisions/pending/ (an entry rides the PR that carries the ruling)`);
  assert.equal(notOne, `${sha(1).slice(0, 12)}: Ruling: rr-ledger-1. is not one ruling id (one id per trailer line)`);
});

test('readRulingTrailers takes the trailer block only', (t) => {
  const { dir, git } = fixtureRepo(t, 'rulings-');
  mkdirSync(path.join(dir, 'docs', 'decisions'), { recursive: true });
  writeFileSync(path.join(dir, 'docs', 'decisions', 'rulings.md'), LEDGER);
  git('add', '.');
  git('commit', '-q', '-m', 'base');
  const base = git('rev-parse', 'HEAD');
  git('commit', '-q', '--allow-empty', '-m',
    'one\n\nRuling: rr-in-the-body-1\nis prose, not a trailer.\n\nCo-Authored-By: A <a@a>\nRuling: rr-ledger-1\nRuling: gortyn-8.5-16');
  git('commit', '-q', '--allow-empty', '-m', 'two\n\nNo trailers here.');
  git('commit', '-q', '--allow-empty', '-m', 'three\n\nRuling: rr-egress-hardening-24 (provisional PROCEED).');
  // A bare trailer with the id forgotten, and a lowercase key, which git also parses.
  git('commit', '-q', '--allow-empty', '-m', 'four\n\nCo-Authored-By: A <a@a>\nRuling:');
  git('commit', '-q', '--allow-empty', '-m', 'five\n\nruling: rr-ledger-1');
  const all = readRulingTrailers(base, 'HEAD', dir);
  const got = all.filter((e) => !e.outside).map((e) => e.value);
  assert.deepEqual(got.sort(), ['', 'gortyn-8.5-16', 'rr-egress-hardening-24 (provisional PROCEED).', 'rr-ledger-1', 'rr-ledger-1']);
  // The body-prose line is not a trailer: it comes back marked outside, and nothing else does.
  assert.deepEqual(all.filter((e) => e.outside).map((e) => e.value), ['rr-in-the-body-1']);
  // The bare trailer reaches the check and is refused there.
  const bare = all.filter((e) => e.value === '' && !e.outside);
  assert.equal(checkRulingTrailers(bare, LEDGER).findings.length, 1);
  assert.equal(readRulingTrailers('HEAD', 'HEAD', dir).length, 0);

  // The ledger is read at the head, not from the working tree: a row added only on
  // disk does not count.
  writeFileSync(path.join(dir, 'docs', 'decisions', 'rulings.md'), `${LEDGER}| rr-on-disk-only-1 | 2026-11-06 | Not committed. | #4 |\n`);
  const atHead = readLedgerAt('HEAD', dir);
  assert.equal(checkRulingTrailers([{ sha: sha(1), value: 'rr-on-disk-only-1' }], atHead).findings.length, 1);
});

// rr-rulings-ledger-28: git reads a last paragraph as trailers only when it is all trailers
// (or holds one git writes itself), but the commit-msg hook accepts any `Key: ` line there.
test('a Ruling: line git does not read as a trailer is refused', (t) => {
  const { dir, git } = fixtureRepo(t, 'rulings-outside-');
  mkdirSync(path.join(dir, 'docs', 'decisions'), { recursive: true });
  writeFileSync(path.join(dir, 'docs', 'decisions', 'rulings.md'), LEDGER);
  git('add', '.');
  git('commit', '-q', '-m', 'base');
  const base = git('rev-parse', 'HEAD');
  // A last paragraph mixed with prose, so git parses no trailer in it.
  git('commit', '-q', '--allow-empty', '-m', 'mixed\n\nCo-Authored-By: A <a@a>\nRuling: rr-ledger-2\nSee the PR body.');
  const mixed = git('rev-parse', 'HEAD');
  // Its own paragraph above the trailer block.
  git('commit', '-q', '--allow-empty', '-m', 'above\n\nRuling: rr-ledger-3\n\nCo-Authored-By: A <a@a>');
  const above = git('rev-parse', 'HEAD');
  // A body line whose value is a prefix of a real trailer's: the finding names the body line.
  git('commit', '-q', '--allow-empty', '-m', 'prefix\n\nRuling: rr-ledger-1\n\nCo-Authored-By: A <a@a>\nRuling: rr-ledger-12');
  const prefix = git('rev-parse', 'HEAD');
  // Real trailers that git trims, folds and matches lowercase: none of them is outside.
  // The fold is read as git joins it, with a space, so an id split across the fold
  // reaches the check as two words and is refused there, not outside.
  git('commit', '-q', '--allow-empty', '-m', 'fine\n\n  Ruling: indented prose is not read\n\nRuling:   rr-ledger-1\nruling: gortyn-8.5-16\nRuling: rr-avf-binding-\n spike-1a');
  const fine = git('rev-parse', 'HEAD');
  const all = readRulingTrailers(base, 'HEAD', dir);
  assert.deepEqual(
    all.filter((e) => e.outside).map((e) => [e.sha, e.value]).sort(),
    [[mixed, 'rr-ledger-2'], [above, 'rr-ledger-3'], [prefix, 'rr-ledger-1']].sort(),
  );
  const r = runRulings(base, 'HEAD', dir);
  assert.equal(r.code, 1);
  assert.deepEqual(r.err.filter((l) => l.includes('outside the trailer block')).length, 3);
  assert.deepEqual(
    r.err.filter((l) => l.startsWith(fine.slice(0, 12))),
    [`${fine.slice(0, 12)}: Ruling: rr-avf-binding- spike-1a is not one ruling id (one id per trailer line)`],
  );
  assert.equal(
    checkRulingTrailers([{ sha: sha(0), value: 'rr-ledger-1', outside: true }], LEDGER).findings[0],
    `${sha(0).slice(0, 12)}: a \`Ruling:\` line outside the trailer block (git does not read it): Ruling: rr-ledger-1`,
  );
});

// rr-rulings-ledger-34: git also reads a trailer whose value starts on the continuation
// line, and one spelled `Ruling : x` (it prints both as `Ruling: x`); a `Ruling : x` line
// outside the block is still not read.
test('folded and spaced trailers are read; a spaced body line is refused', (t) => {
  const { dir, git } = fixtureRepo(t, 'rulings-spacing-');
  mkdirSync(path.join(dir, 'docs', 'decisions'), { recursive: true });
  writeFileSync(path.join(dir, 'docs', 'decisions', 'rulings.md'), LEDGER);
  git('add', '.');
  git('commit', '-q', '-m', 'base');
  const base = git('rev-parse', 'HEAD');
  git('commit', '-q', '--allow-empty', '-m', 'folded\n\nCo-Authored-By: A <a@a>\nRuling:\n rr-ledger-1');
  git('commit', '-q', '--allow-empty', '-m', 'spaced\n\nCo-Authored-By: A <a@a>\nRuling : gortyn-8.5-16\nRuling\t: rr-ledger-1\nRuling  : rr-avf-binding-spike-1a');
  const good = git('rev-parse', 'HEAD');
  assert.deepEqual(readRulingTrailers(base, good, dir), [
    { sha: good, value: 'gortyn-8.5-16' },
    { sha: good, value: 'rr-ledger-1' },
    { sha: good, value: 'rr-avf-binding-spike-1a' },
    { sha: git('rev-parse', 'HEAD~1'), value: 'rr-ledger-1' },
  ]);
  assert.equal(runRulings(base, good, dir).code, 0);

  // Any spacing and any case: a space, a tab after a lowercase key, and two blanks.
  git('commit', '-q', '--allow-empty', '-m', 'body\n\nRuling : rr-ledger-3\nruling\t: rr-ledger-2\nRuling  : rr-ledger-4\n\nCo-Authored-By: A <a@a>');
  const body = git('rev-parse', 'HEAD');
  // An empty body line above a folded trailer: the folded line takes its own trailer, and
  // the finding names the empty line.
  git('commit', '-q', '--allow-empty', '-m', 'empty\n\nRuling:\n\nCo-Authored-By: A <a@a>\nRuling: rr-avf-binding-\n spike-1a');
  const empty = git('rev-parse', 'HEAD');
  assert.deepEqual(
    readRulingTrailers(good, 'HEAD', dir).filter((e) => e.outside).map((e) => [e.sha, e.value]),
    [[empty, ''], [body, 'rr-ledger-3'], [body, 'rr-ledger-2'], [body, 'rr-ledger-4']],
  );
  const r = runRulings(good, 'HEAD', dir);
  assert.equal(r.code, 1);
  assert.equal(r.err.filter((l) => l.includes('outside the trailer block')).length, 4);
});

// rr-hook-lints-plan-1: the commit-msg hook (rule 6) refuses what CI refuses for the message's
// own shape, no more and no less: a `Ruling:` line git does not read, and a value that is not
// one ruling id. Each message is committed in a fixture repo and judged three ways: CI's range
// reader (with the shape test checkRulingTrailers applies), `tracker.mjs ruling-message` on
// the file the hook would get, and the hook itself. All three must give the expected class.
const CAB = 'Co-Authored-By: A <a@a>';
const SC = '# ------------------------ >8 ------------------------';
const DIFF = '# Do not modify or remove the line above.\ndiff --git a/x b/x\n--- a/x\n+++ b/x\n@@ -1 +1 @@\n-a\n+Ruling: rr-x-2';
const AGREE = [
  // [name, message file, expected class, cleanup]
  ['P1 a Ruling line in a body paragraph', `s\n\nRuling: rr-x-1\nis prose.\n\n${CAB}\n`, 'outside'],
  ['P2 a last paragraph mixed with prose', `s\n\n${CAB}\nRuling: rr-x-1\nSee the PR body.\n`, 'outside'],
  ['P3 its own paragraph above the block', `s\n\nRuling: rr-x-1\n\n${CAB}\n`, 'outside'],
  ['P4 a body line a prefix of a block trailer', `s\n\nRuling: rr-x-1\n\n${CAB}\nRuling: rr-x-12\n`, 'outside'],
  ['P5 an id split across a fold', `s\n\n${CAB}\nRuling: rr-x-\n 1\n`, 'id'],
  ['P6 the value on the continuation line', `s\n\n${CAB}\nRuling:\n rr-x-1\n`, 'accept'],
  ['P7 Ruling : x in the block', `s\n\n${CAB}\nRuling : rr-x-1\n`, 'accept'],
  ['P8 Ruling : x in a body paragraph', `s\n\nRuling : rr-x-1\n\n${CAB}\n`, 'outside'],
  ['P9 a bare Ruling: in the block', `s\n\n${CAB}\nRuling:\n`, 'id'],
  ['P11 no trailers', 'Merge pull request #1 from x/y\n\nfeat: x\n', 'accept'],
  ['P12 a commented-out Ruling in the block', `s\n\n${CAB}\n# Ruling: rr-x-1\n`, 'accept'],
  ['P13 a comment line inside the block', `s\n\n${CAB}\n# a comment\nRuling: rr-x-1\n`, 'accept'],
  ['P14 a diff Ruling line below the scissors line', `s\n\n${CAB}\nRuling: rr-x-1\n${SC}\n${DIFF}\n`, 'accept', 'scissors'],
  ['P15 a --- line in the body', `s\n\nbody\n---\nmore\n\n${CAB}\nRuling: rr-x-1\n`, 'accept'],
  ['P16 a lowercase key', `s\n\n${CAB}\nruling: rr-x-1\n`, 'accept'],
  ['P17 CRLF line ends', `s\r\n\r\n${CAB}\r\nRuling: rr-x-1\r\n`, 'accept'],
  ['P18 an indented line in the body', `s\n\n  Ruling: indented prose\n\n${CAB}\n`, 'accept'],
  ['P22 a value with a note', `s\n\n${CAB}\nRuling: rr-x-1 (provisional PROCEED).\n`, 'id'],
  ['P23 two ids on one line', `s\n\n${CAB}\nRuling: rr-x-1 rr-x-2\n`, 'id'],
  ['P24 an uppercase id', `s\n\n${CAB}\nRuling: RR-X-1\n`, 'id'],
  ['P25 an id with no number', `s\n\n${CAB}\nRuling: rr-x\n`, 'id'],
  // Stored by -F (whitespace cleanup): git keeps the text below the scissors line, and CI's
  // line scan reads it; git's trailer parser stops at that line.
  ['P26 a column-0 Ruling line below the scissors line', `s\n\n${CAB}\nRuling: rr-x-1\n${SC}\nRuling: rr-x-2\n`, 'outside'],
];
const classOf = (texts) =>
  texts.some((t) => t.includes('outside the trailer block')) ? 'outside' : texts.some((t) => t.includes('is not one ruling id')) ? 'id' : 'accept';
// A hook refusal with no Ruling finding in it is its own class, so a message the hook refuses
// for another reason never reads as agreeing with CI's accept.
const hookClassOf = (status, text) => {
  if (status === 0) return 'accept';
  const c = classOf([text]);
  return c === 'accept' ? 'other' : c;
};
const HOOK = path.join(here, '..', '..', '.githooks', 'commit-msg');

// The hook's class from its exit and output: a refusal with no Ruling finding is `other`, never
// `accept`, so the agreement below cannot pass on a refusal for another reason.
test('the hook class: a refusal for another reason is other, not accept', () => {
  assert.equal(hookClassOf(0, ''), 'accept');
  assert.equal(hookClassOf(1, "commit-msg: Co-Authored-By value must be 'Name <email>':"), 'other');
  assert.equal(hookClassOf(1, 'commit-msg: a `Ruling:` line outside the trailer block (git does not read it): Ruling: rr-x-1'), 'outside');
  assert.equal(hookClassOf(1, 'commit-msg: Ruling: rr-x is not one ruling id (one id per trailer line)'), 'id');
});

test('the commit-msg hook and CI give each message the same verdict', (t) => {
  const { dir, git } = fixtureRepo(t, 'rulings-agree-');
  git('commit', '-q', '--allow-empty', '-m', 'base');
  for (const [name, msg, want, cleanup = 'default'] of AGREE) {
    const file = path.join(dir, 'MSG');
    writeFileSync(file, msg);
    const base = git('rev-parse', 'HEAD');
    git('commit', '-q', '--allow-empty', `--cleanup=${cleanup}`, '-F', file);
    const ci = classOf(readRulingTrailers(base, 'HEAD', dir).map(rulingShapeFinding).filter(Boolean));
    const door = classOf(runRulingMessage(file).err);
    const hook = spawnSync(HOOK, [file], { cwd: dir, encoding: 'utf8', env: { ...process.env, PROXENOS_ADDRESS_DENYLIST: path.join(dir, 'no-denylist') } });
    const hookClass = hookClassOf(hook.status, hook.stdout + hook.stderr);
    assert.deepEqual([ci, door, hookClass], [want, want, want], `${name}: CI ${ci}, ruling-message ${door}, hook ${hookClass} (${hook.stderr.trim()})`);
  }
});

// rr-rulings-ledger-30: `tracker cite` skips the ledger (its entries are immutable, so a
// renamed name could never be fixed there) and, by rr-process-12, its pending fragments,
// and nothing else under docs/decisions/.
test('tracker cite skips the rulings ledger and its fragments, and only those', (t) => {
  const { dir, git } = fixtureRepo(t, 'rulings-cite-');
  for (const d of ['tools/tracker', 'tools/release', 'docs/decisions/pending']) mkdirSync(path.join(dir, d), { recursive: true });
  copyFileSync(trackerSource, path.join(dir, 'tools/tracker/tracker.mjs'));
  copyFileSync(path.join(here, '..', 'release', 'changelog.mjs'), path.join(dir, 'tools/release/changelog.mjs'));
  copyFileSync(path.join(here, '..', 'release', 'rulings-fold.mjs'), path.join(dir, 'tools/release/rulings-fold.mjs'));
  mkdirSync(path.join(dir, 'tools/evidence'), { recursive: true });
  copyFileSync(path.join(here, '..', 'evidence', 'scopes.mjs'), path.join(dir, 'tools/evidence/scopes.mjs'));
  writeFileSync(path.join(dir, 'docs/decisions/rulings.md'), `${LEDGER}\nPinned by \`ledger_only_name\`.\n`);
  writeFileSync(path.join(dir, 'docs/decisions/pending/a-pr.md'), `${FRAGMENT}\nPinned by \`fragment_only_name\`.\n`);
  // The directory's README is the format spec, not a fragment: it stays in scope.
  writeFileSync(path.join(dir, 'docs/decisions/pending/README.md'), '# Format\n\nPinned by `readme_only_name`.\n');
  writeFileSync(path.join(dir, 'docs/decisions/0001-one.md'), '# ADR 0001 — One\n\nPinned by `adr_only_name`.\n');
  writeFileSync(path.join(dir, 'CLAUDE.md'), '# Guide\n');
  git('add', '.');
  const r = spawnSync('node', ['tools/tracker/tracker.mjs', 'cite'], { cwd: dir, encoding: 'utf8' });
  assert.equal(r.status, 1, r.stdout + r.stderr);
  assert.deepEqual(
    r.stderr.split('\n').filter((l) => l.includes('resolves to nothing')).map((l) => l.replace(/:\d+: .*`(\w+)`.*/, ' $1')),
    ['docs/decisions/0001-one.md adr_only_name', 'docs/decisions/pending/README.md readme_only_name'],
  );
});

// The fragment must ride the range too: one only in the working tree is not read.
test('runRulings: a trailer naming an id in a fragment committed at head passes; an uncommitted one fails', (t) => {
  const { dir, git } = fixtureRepo(t, 'rulings-pending-');
  mkdirSync(path.join(dir, 'docs', 'decisions', 'pending'), { recursive: true });
  writeFileSync(path.join(dir, 'docs', 'decisions', 'rulings.md'), LEDGER);
  writeFileSync(path.join(dir, 'docs', 'decisions', 'pending', 'README.md'), '| Id | Date | Decision |\n|---|---|---|\n| rr-readme-1 | 2026-11-09 | not a fragment |\n');
  git('add', '.');
  git('commit', '-q', '-m', 'base');
  const base = git('rev-parse', 'HEAD');
  git('commit', '-q', '--allow-empty', '-m', 'one\n\nRuling: rr-pending-4');
  writeFileSync(path.join(dir, 'docs', 'decisions', 'pending', 'a-pr.md'), FRAGMENT);
  const unread = runRulings(base, 'HEAD', dir);
  assert.equal(unread.code, 1);
  assert.match(unread.err[0], /Ruling: rr-pending-4 has no row/);
  git('add', '.');
  git('commit', '-q', '-m', 'two\n\nRuling: rr-pending-4');
  assert.deepEqual(runRulings(base, 'HEAD', dir), { code: 0, out: ['tracker rulings: OK (2 trailer id(s) in 2 commit(s))'], err: [] });
  git('commit', '-q', '--allow-empty', '-m', 'three\n\nRuling: rr-readme-1');
  assert.match(runRulings(base, 'HEAD', dir).err[0], /Ruling: rr-readme-1 has no row/);
});

// rr-process-12-6: a fragment merged at the base gains no id, trailers or none; an
// in-place edit of its entry (rule 3) passes.
test('runRulings: new ids in a fragment already at the base are refused; an in-place edit passes', (t) => {
  const { dir, git } = fixtureRepo(t, 'rulings-reuse-');
  const frag = path.join(dir, 'docs', 'decisions', 'pending', 'a-pr.md');
  mkdirSync(path.dirname(frag), { recursive: true });
  writeFileSync(path.join(dir, 'docs', 'decisions', 'rulings.md'), LEDGER);
  writeFileSync(frag, FRAGMENT);
  git('add', '.');
  git('commit', '-q', '-m', 'base');
  const base = git('rev-parse', 'HEAD');
  writeFileSync(frag, FRAGMENT.replace('Operator: a fragment\'s entry.', 'Spent. Operator: a fragment\'s entry.'));
  git('commit', '-q', '-am', 'a status edit in place');
  assert.equal(runRulings(base, 'HEAD', dir).code, 0);
  writeFileSync(frag, FRAGMENT.replace('|---|---|---|\n', '|---|---|---|\n| rr-pending-5 | 2026-11-10 | Appended. |\n'));
  git('commit', '-q', '-am', 'append');
  assert.deepEqual(runRulings(base, 'HEAD', dir), { code: 1, out: [], err: [
    'docs/decisions/pending/a-pr.md: adds rr-pending-5 to a fragment already merged at the base; a PR\'s new entries go in a new fragment',
    'tracker rulings: FAILED (1 merged fragment(s) gained entries)',
  ] });
  // Both checks report in one run: the reuse findings first, then a refused trailer.
  git('commit', '-q', '--allow-empty', '-m', 'typo\n\nRuling: rr-typo-1');
  const both = runRulings(base, 'HEAD', dir);
  assert.equal(both.code, 1);
  assert.equal(both.err.length, 4);
  assert.match(both.err[0], /^docs\/decisions\/pending\/a-pr\.md: adds rr-pending-5 /);
  assert.match(both.err[1], /: Ruling: rr-typo-1 has no row /);
  assert.equal(both.err[2], 'tracker rulings: FAILED (1 Ruling line(s) refused)');
  assert.equal(both.err[3], 'tracker rulings: FAILED (1 merged fragment(s) gained entries)');
});

test('lintRulingsPrivacy scans the pending fragments too', async (t) => {
  const { dir } = fixtureRepo(t, 'rulings-fragprivacy-');
  mkdirSync(path.join(dir, 'docs', 'decisions', 'pending'), { recursive: true });
  writeFileSync(path.join(dir, 'docs', 'decisions', 'rulings.md'), LEDGER);
  writeFileSync(path.join(dir, 'docs', 'decisions', 'pending', 'README.md'), 'mail someone@example.org\n');
  writeFileSync(path.join(dir, 'docs', 'decisions', 'pending', 'a-pr.md'), `${FRAGMENT}see /Users/someone/notes\n`);
  const findings = [];
  await lintRulingsPrivacy(findings, dir);
  assert.deepEqual(findings.map((f) => `${f.rel}:${f.line}: ${f.msg.split(' (')[0]}`), ['docs/decisions/pending/a-pr.md:6: a home-directory path']);
});

test('runRulings: no trailers passes without a ledger; trailers without one fail with a finding', (t) => {
  const { dir, git } = fixtureRepo(t, 'rulings-noledger-');
  git('commit', '-q', '--allow-empty', '-m', 'base');
  const base = git('rev-parse', 'HEAD');
  git('commit', '-q', '--allow-empty', '-m', 'no trailers');
  const quiet = runRulings(base, 'HEAD', dir);
  assert.equal(quiet.code, 0);
  assert.match(quiet.out[0], /no Ruling trailers/);
  git('commit', '-q', '--allow-empty', '-m', 'one\n\nRuling: rr-ledger-1');
  const missing = runRulings(base, 'HEAD', dir);
  assert.equal(missing.code, 1);
  assert.match(missing.err[0], /^docs\/decisions\/rulings\.md does not exist at HEAD, but the range carries 1 Ruling trailer/);
});

// An end of the range that names no commit (a typo, or a base CI never fetched) is an
// instrument error with one line, exit 2, never a stack trace or a "no ledger" refusal.
test('runRulings: an unresolvable base or head exits 2 with one line', (t) => {
  const { dir, git } = fixtureRepo(t, 'rulings-badref-');
  mkdirSync(path.join(dir, 'docs', 'decisions'), { recursive: true });
  writeFileSync(path.join(dir, 'docs', 'decisions', 'rulings.md'), LEDGER);
  git('add', '.');
  git('commit', '-q', '-m', 'base');
  git('commit', '-q', '--allow-empty', '-m', 'one\n\nRuling: rr-ledger-1');
  assert.deepEqual(runRulings('nosuchref', 'HEAD', dir), { code: 2, out: [], err: ['tracker rulings: cannot resolve nosuchref'] });
  assert.deepEqual(runRulings('HEAD~1', 'HEAD~999', dir), { code: 2, out: [], err: ['tracker rulings: cannot resolve HEAD~999'] });
  // A ref that resolves, but not to a commit (a tree), names no commit either.
  assert.deepEqual(runRulings('HEAD~1', 'HEAD^{tree}', dir), { code: 2, out: [], err: ['tracker rulings: cannot resolve HEAD^{tree}'] });
  assert.equal(runRulings('HEAD~1', 'HEAD', dir).code, 0);
});

// The ledger's rule 4, scanned part (scanRulingsPrivacy): one hit and one near miss
// per class, the tracked-.claude allow-list on both sides, and what is not scanned.
const PRIVACY = [
  // [name, line, expected classes hit (by the start of their message)]
  ['an email', 'mail me at someone@example.org later', ['an email']],
  ['an @ in code is not an email', 'the `@types/node` package and `foo@2`', []],
  ['a 16-hex run', 'fingerprint 0123456789abcdef0', ['a 16+']],
  ['a 12-hex short sha is fine', 'at c10af7c43390 and 2a2c1b28', []],
  ['a Team-ID shape', 'team AB12CD34EF signs it', ['a Team-ID']],
  ['an upper-snake constant is not a Team ID', 'the CONNECT_TOKEN_MAX_LEN cap and PROXENOS_X', []],
  ['a macOS home path', 'see /Users/someone/notes', ['a home']],
  ['a Linux home path', 'see /home/someone/notes', ['a home']],
  ['a tilde home path', 'see ~/notes', ['a home']],
  ['root\'s home path', 'built under /root/proxenos/target', ['a home']],
  ['a bare `/root` and a /rooted path are not a home path', 'a home that is not home-shaped (such as `/root`), and /srv/rooted/x', []],
  ['a private .claude path', 'the .claude/rr-questions.md file', ['a private .claude']],
  ['a tracked .claude path is public', '.claude/hooks/git-destructive-guard.py, .claude/rules/mesh.md, .claude/skills/testing/SKILL.md, .claude/settings.json', []],
  ['a tmp path', 'under /tmp/x and /private/var/folders/y', ['a tmp']],
  ['a macOS TMPDIR path', 'logs under /var/folders/ab/x', ['a tmp']],
  ['a /var/tmp path', 'kept under /var/tmp/run-xyz/', ['a tmp']],
  ['a /var/tmpfiles.d unit is not tmp', 'the /usr/lib/tmpfiles.d and /var/tmpfiles.d units', []],
  ['a run dir under /run is not tmp', 'the guest reads /run/proxenos/egress-refusal', []],
  ['a session link', 'https://claude.ai/code/session/abc', ['a chat']],
  // Times are not scanned (rr-rulings-ledger-21): git already publishes every commit's.
  ['times, zones and timestamps pass', 'ruled at 9:05am PST, 14:03-14:10, frozen 2026-11-07T00:48:33Z', []],
  ['file:line cites and a date pass', 'mesh.rs:128-133, hostkey.rs:140–142, README:21 on 2026-11-06', []],
];
for (const [name, line, classes] of PRIVACY) {
  test(`scanRulingsPrivacy: ${name}`, () => {
    const hits = scanRulingsPrivacy(`# ledger\n${line}\n`);
    assert.deepEqual(hits.map((h) => h.line), classes.map(() => 2));
    for (const [i, c] of classes.entries()) assert.ok(hits[i].msg.startsWith(c), `${hits[i].msg} vs ${c}`);
  });
}
