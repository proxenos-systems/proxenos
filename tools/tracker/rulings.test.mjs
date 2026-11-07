// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
// `tracker.mjs rulings`: every `Ruling:` trailer in a range is exactly one ruling
// id with a row in docs/decisions/rulings.md at the range's head. The decision
// (checkRulingTrailers) is table-tested; one fixture repo pins that the reader
// takes git's trailers and nothing else, and that the ledger is read at head.
// TRACKER_SOURCE can point at a spliced tracker.mjs for discrimination.
import { execFileSync } from 'node:child_process';
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import assert from 'node:assert/strict';
import test from 'node:test';

const here = path.dirname(fileURLToPath(import.meta.url));
const { checkRulingTrailers, readLedgerAt, readRulingTrailers, runRulings, scanRulingsPrivacy } = await import(
  pathToFileURL(process.env.TRACKER_SOURCE || path.join(here, 'tracker.mjs')).href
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

test('a finding names the commit, the value and what is wrong', () => {
  const [missing, notOne] = run(['rr-ledger-2', 'rr-ledger-1.']).findings;
  assert.equal(missing, `${sha(0).slice(0, 12)}: Ruling: rr-ledger-2 has no row in docs/decisions/rulings.md (an entry rides the PR that carries the ruling)`);
  assert.equal(notOne, `${sha(1).slice(0, 12)}: Ruling: rr-ledger-1. is not one ruling id (one id per trailer line)`);
});

test('readRulingTrailers takes the trailer block only', (t) => {
  const dir = mkdtempSync(path.join(tmpdir(), 'rulings-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  // Hermetic: no global or system config, so no signing or hooks reach the fixture.
  const env = { ...process.env, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1' };
  delete env.GIT_DIR;
  delete env.GIT_WORK_TREE;
  const git = (...args) =>
    execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@t', '-c', 'commit.gpgsign=false', ...args], {
      cwd: dir,
      env,
    }).toString().trim();
  git('init', '-q', '-b', 'main');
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
  const got = readRulingTrailers(base, 'HEAD', dir).map((e) => e.value);
  assert.deepEqual(got.sort(), ['', 'gortyn-8.5-16', 'rr-egress-hardening-24 (provisional PROCEED).', 'rr-ledger-1', 'rr-ledger-1']);
  // The bare trailer reaches the check and is refused there.
  const bare = readRulingTrailers(base, 'HEAD', dir).filter((e) => e.value === '');
  assert.equal(checkRulingTrailers(bare, LEDGER).findings.length, 1);
  assert.equal(readRulingTrailers('HEAD', 'HEAD', dir).length, 0);

  // The ledger is read at the head, not from the working tree: a row added only on
  // disk does not count.
  writeFileSync(path.join(dir, 'docs', 'decisions', 'rulings.md'), `${LEDGER}| rr-on-disk-only-1 | 2026-11-06 | Not committed. | #4 |\n`);
  const atHead = readLedgerAt('HEAD', dir);
  assert.equal(checkRulingTrailers([{ sha: sha(1), value: 'rr-on-disk-only-1' }], atHead).findings.length, 1);
});

test('runRulings: no trailers passes without a ledger; trailers without one fail with a finding', (t) => {
  const dir = mkdtempSync(path.join(tmpdir(), 'rulings-noledger-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  const env = { ...process.env, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1' };
  delete env.GIT_DIR;
  delete env.GIT_WORK_TREE;
  const git = (...args) =>
    execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@t', '-c', 'commit.gpgsign=false', ...args], {
      cwd: dir,
      env,
    }).toString().trim();
  git('init', '-q', '-b', 'main');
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

// The ledger's rule 4, value-shaped half (scanRulingsPrivacy): one hit and one near
// miss per class, the tracked-.claude allow-list on both sides, and the file:line
// shapes the time rule must never take for a time.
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
  ['a private .claude path', 'the .claude/rr-questions.md file', ['a private .claude']],
  ['a tracked .claude path is public', '.claude/hooks/git-destructive-guard.py, .claude/rules/mesh.md, .claude/skills/testing/SKILL.md, .claude/settings.json', []],
  ['a tmp path', 'under /tmp/x and /private/var/folders/y', ['a tmp']],
  ['a run dir under /run is not tmp', 'the guest reads /run/proxenos/egress-refusal', []],
  ['a session link', 'https://claude.ai/code/session/abc', ['a chat']],
  ['a time of day', 'ruled at 14:03', ['a time']],
  ['a time with seconds and Z', 'at 23:10:34Z', ['a time']],
  ['a redacted time', 'about ~13:1x', ['a time']],
  ['a zone', 'late, PST', ['a time']],
  ['a zone inside a word is not a zone', 'the PSTN and UPDATE paths', []],
  ['a timestamp', 'frozen 2026-11-07T00:48:33Z', ['a timestamp']],
  ['file:line cites are not times', 'mesh.rs:128-133, invariants.md:3967, ssh.rs:129, hostkey.rs:140–142, README:21', []],
  ['a date alone is fine', 'on 2026-11-06, rr-ledger-1', []],
];
for (const [name, line, classes] of PRIVACY) {
  test(`scanRulingsPrivacy: ${name}`, () => {
    const hits = scanRulingsPrivacy(`# ledger\n${line}\n`);
    assert.deepEqual(hits.map((h) => h.line), classes.map(() => 2));
    for (const [i, c] of classes.entries()) assert.ok(hits[i].msg.startsWith(c), `${hits[i].msg} vs ${c}`);
  });
}
