// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
// The phase-owed corpus (tools/tracker/README.md "Phase-owed items"): each case
// builds a throwaway repo holding a copy of tracker.mjs, regenerates the
// indexes with the real `index` command, then imports that copy's
// `lintCorpora` (REPO_ROOT follows the file) and checks the findings. The
// worked example walks one item through each fate, the promotion included.
// TRACKER_SOURCE can point at a spliced tracker.mjs for discrimination.
import { execFileSync, spawnSync } from 'node:child_process';
import { chmodSync, copyFileSync, existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, symlinkSync, utimesSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { fileURLToPath, pathToFileURL } from 'node:url';
import assert from 'node:assert/strict';
import test from 'node:test';

const here = path.dirname(fileURLToPath(import.meta.url));
const trackerSource = process.env.TRACKER_SOURCE || path.join(here, 'tracker.mjs');
const changelogSource = path.join(here, '..', 'release', 'changelog.mjs');
const marked = '<!-- tracker:index:begin -->\n<!-- tracker:index:end -->\n';
const P8 = 'docs/prds/gortyn/owed/phase-8';

function write(dir, rel, text) {
  mkdirSync(path.join(dir, path.dirname(rel)), { recursive: true });
  writeFileSync(path.join(dir, rel), text);
}

function future(n, extra = '') {
  const id = String(n).padStart(4, '0');
  return `# future/${id} — Note ${n}\n\n> **Status:** Open\n> **Kind:** design-input\n> **Blocking:** Not blocking.\n${extra}`;
}

function item(nn, status, fate = '', { body = 'The gap, its bounds, and the candidate fixes.\n', because = 'second-opinion', title = `Item ${nn}`, filed = '2026-10-17' } = {}) {
  return `# owed/gortyn/phase-8/${nn} — ${title}\n\n> **Status:** ${status}\n> **Kind:** defect\n> **Severity:** minor\n` +
    `> **Owed-because:** ${because}\n> **Filed:** ${filed} — the phase-8 security round, finding F3\n${fate}\n${body}`;
}

function readme(phase, closedAt) {
  return `# owed/gortyn/phase-8 — owed items\n\n> **Phase:** ${phase}\n${closedAt ? `> **Closed-at:** ${closedAt}\n` : ''}\n${marked}`;
}

// The worked example: 01 Fixed in the close, 02 a named follow-up, 03 an
// accepted residual, 04 promoted to future/0002 and left as a tombstone, and
// 05 still Owed (legal only while the phase is Open).
const WORKED = {
  [`${P8}/01-revocation-race.md`]: item('01', 'Fixed', '> **Fixed:** #690 (2026-10-18) — the race closed by ordering the recheck after the wake; no deviation; pinned by `revocation_recheck_after_wake`, proved to discriminate by reverting the order\n'),
  [`${P8}/02-noise-cut.md`]: item('02', 'Follow-up', '> **Follow-up:** .claude/kickoff-rr-selfhost-followups.md\n', { because: 'fix-optimization' }),
  [`${P8}/03-windows-loopback.md`]: item('03', 'Accepted', '> **Accepted:** results/M8.4.jsonl residuals — Windows seats keep :22 until the parity phase\n', { because: 'later-phase' }),
  [`${P8}/04-rate-limit.md`]: item('04', 'Promoted', '> **Promoted-to:** future/0002\n', { body: 'Promoted at the gortyn/phase-8 close: the content lives in future/0002.\n', because: 'cost' }),
  [`${P8}/05-still-open.md`]: item('05', 'Owed'),
  'docs/future/0002-note-2.md': future(2, '> **Origin:** owed/gortyn/phase-8/04\n\nThe full write-up, moved here at promotion.\n'),
};

// Builds the repo, regenerates the indexes, returns its lint findings.
async function lint(t, { files = WORKED, phase = 'Open', closedAt = null, version = '0.29.0', rows = '' } = {}) {
  const dir = mkdtempSync(path.join(tmpdir(), 'tracker-owed-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  mkdirSync(path.join(dir, 'tools/tracker'), { recursive: true });
  mkdirSync(path.join(dir, 'tools/release'), { recursive: true });
  copyFileSync(trackerSource, path.join(dir, 'tools/tracker/tracker.mjs'));
  copyFileSync(changelogSource, path.join(dir, 'tools/release/changelog.mjs'));
  copyFileSync(path.join(here, '..', 'release', 'rulings-fold.mjs'), path.join(dir, 'tools/release/rulings-fold.mjs'));
  mkdirSync(path.join(dir, 'tools/evidence'), { recursive: true });
  copyFileSync(path.join(here, '..', 'evidence', 'scopes.mjs'), path.join(dir, 'tools/evidence/scopes.mjs'));
  write(dir, 'Cargo.toml', `[workspace.package]\nversion = "${version}"\n`);
  write(dir, 'docs/versioning.md', `| Version | What it marks |\n|---|---|\n| \`0.29.0\` | gortyn/phase-6 close (Touch ID) |\n${rows}`);
  write(dir, 'docs/decisions/README.md', `# Decisions\n\n${marked}`);
  write(dir, 'docs/decisions/0001-one.md', '# ADR 0001 — One\n\n> **Status:** Accepted\n> **Date:** 2026-01-01\n');
  write(dir, 'docs/future/README.md', `# Futures\n\n${marked}`);
  write(dir, 'docs/future/0001-note-1.md', future(1));
  if (phase) write(dir, `${P8}/README.md`, readme(phase, closedAt));
  for (const [rel, text] of Object.entries(files)) if (text !== null) write(dir, rel, text);
  spawnSync('node', ['tools/tracker/tracker.mjs', 'index'], { cwd: dir, stdio: 'pipe' });
  const { lintCorpora } = await import(pathToFileURL(path.join(dir, 'tools/tracker/tracker.mjs')).href);
  const findings = [];
  await lintCorpora(findings);
  return { dir, findings, msgs: findings.map((f) => `${f.rel}:${f.line}: ${f.msg}`) };
}

function assertFinding(msgs, re) {
  assert.ok(msgs.some((m) => re.test(m)), `expected a finding matching ${re}; got:\n${msgs.join('\n') || '(none)'}`);
}

test('the worked example lints clean, and its index is slot-stable', async (t) => {
  const { dir, msgs } = await lint(t);
  assert.deepEqual(msgs, []);
  const idx = readFileSync(path.join(dir, P8, 'README.md'), 'utf8');
  assert.match(idx, /\*\*\[04\]\(\.\/04-rate-limit\.md\)\*\* Item 04 — Promoted · defect · minor · cost\. Promoted-to: future\/0002/);
  assert.match(idx, /<!-- owed\/gortyn\/phase-8\/06: unfiled -->\n\n<!-- owed\/gortyn\/phase-8\/07: unfiled -->/);
  assert.match(idx, /owed\/gortyn\/phase-8\/20: unfiled -->\n\n<!-- tracker:index:end -->/); // grid 10, margin 10
});

test('no owed dir: nothing changes for the flat corpora', async (t) => {
  const { msgs } = await lint(t, { files: {}, phase: null });
  assert.deepEqual(msgs, []);
});

test('Promoted requires Promoted-to', async (t) => {
  const files = { ...WORKED, [`${P8}/04-rate-limit.md`]: item('04', 'Promoted', '', { body: 'Gone.\n', because: 'cost' }) };
  const { msgs } = await lint(t, { files });
  assertFinding(msgs, /04-rate-limit\.md:3: Status: Promoted requires `> \*\*Promoted-to:\*\*/);
});

test('a fate field on another status is refused', async (t) => {
  const files = { ...WORKED, [`${P8}/05-still-open.md`]: item('05', 'Owed', '> **Fixed:** #1 (2026-10-18) — early\n') };
  assertFinding((await lint(t, { files })).msgs, /`Fixed:` belongs only on Status: Fixed/);
  // A cut follow-up keeps no Follow-up line once promoted: each status carries its own field alone.
  const cut = { ...WORKED, [`${P8}/04-rate-limit.md`]: item('04', 'Promoted', '> **Promoted-to:** future/0002\n> **Follow-up:** PR #700\n', { body: 'Gone.\n', because: 'cost' }) };
  assertFinding((await lint(t, { files: cut })).msgs, /04-rate-limit\.md:\d+: `Follow-up:` belongs only on Status: Follow-up \(this item is Promoted\)/);
});

test('each fate value has its shape', async (t) => {
  const files = { ...WORKED, [`${P8}/01-revocation-race.md`]: item('01', 'Fixed', '> **Fixed:** #690\n') };
  const { msgs } = await lint(t, { files });
  assertFinding(msgs, /Fixed must be `<PR or sha> \(YYYY-MM-DD\) — <close-text line>`/);
});

test('Owed-because and Filed are required, from their enums', async (t) => {
  const files = { [`${P8}/01-x.md`]: item('01', 'Owed', '', { because: 'review' }), [`${P8}/02-y.md`]: item('02', 'Owed').replace(/> \*\*Filed:\*\*.*\n/, '') };
  const { msgs } = await lint(t, { files });
  assertFinding(msgs, /01-x\.md:\d+: Owed-because must be exactly one of second-opinion \| fix-optimization \| cost \| later-phase/);
  assertFinding(msgs, /02-y\.md:\d+: missing `> \*\*Filed:\*\*/);
});

test('a tombstone keeps one body line', async (t) => {
  const files = { ...WORKED, [`${P8}/04-rate-limit.md`]: item('04', 'Promoted', '> **Promoted-to:** future/0002\n', { body: 'Line one.\n\nLine two.\n', because: 'cost' }) };
  const { msgs } = await lint(t, { files });
  assertFinding(msgs, /a Promoted item is a tombstone: its body is one nonblank line \(found 2\)/);
  const empty = { ...WORKED, [`${P8}/04-rate-limit.md`]: item('04', 'Promoted', '> **Promoted-to:** future/0002\n', { body: '', because: 'cost' }) };
  assertFinding((await lint(t, { files: empty })).msgs, /a Promoted item is a tombstone: its body is one nonblank line \(found 0\)/);
});

test('promotion is checked both ways', async (t) => {
  const noOrigin = { ...WORKED, 'docs/future/0002-note-2.md': future(2) };
  assertFinding((await lint(t, { files: noOrigin })).msgs, /future\/0002 must carry `> \*\*Origin:\*\* owed\/gortyn\/phase-8\/04`/);
  const missing = { ...WORKED, 'docs/future/0002-note-2.md': null };
  assertFinding((await lint(t, { files: missing })).msgs, /Promoted-to names future\/0002, which does not exist/);
  const stray = { ...WORKED, 'docs/future/0003-note-3.md': future(3, '> **Origin:** owed/gortyn/phase-8/02\n') };
  assertFinding((await lint(t, { files: stray })).msgs, /0003-note-3\.md:\d+: Origin names owed\/gortyn\/phase-8\/02, which must exist with `Status: Promoted`/);
  const shape = { ...WORKED, 'docs/future/0003-note-3.md': future(3, '> **Origin:** gortyn/phase-8 owed/02\n') };
  assertFinding((await lint(t, { files: shape })).msgs, /Origin must be the promoted owed item/);
  for (const bad of ['owed/gortyn/t8/01', 'owed/release-readiness/phase-1/01']) {
    const odd = { ...WORKED, 'docs/future/0003-note-3.md': future(3, `> **Origin:** ${bad}\n`) };
    assertFinding((await lint(t, { files: odd })).msgs, /0003-note-3\.md:\d+: Origin must be the promoted owed item/);
  }
});

test('names: 2- and 3-digit IDs, the H1 matches the filename and the dir', async (t) => {
  const files = {
    [`${P8}/100-big.md`]: item('100', 'Owed'),
    [`${P8}/1000-huge.md`]: item('1000', 'Owed'),
    [`${P8}/099-padded.md`]: item('099', 'Owed'),
    [`${P8}/007-padded.md`]: item('007', 'Owed'),
    [`${P8}/101-a.md`]: item('10', 'Owed'),
    [`${P8}/07-x.md`]: item('08', 'Owed'),
    [`${P8}/09-y.md`]: item('09', 'Owed').replace('owed/gortyn/phase-8/09', 'owed/gortyn/phase-7/09'),
    'docs/prds/gortyn/owed/Phase_9/README.md': '# x\n',
    'docs/prds/gortyn/owed/phase-8-capstone/README.md': '# x\n',
    'docs/prds/release-readiness/owed/phase-1/README.md': '# x\n',
    'docs/prds/byzantion/owed/t8/README.md': '# x\n',
  };
  const { msgs } = await lint(t, { files });
  assert.ok(!msgs.some((m) => /100-big\.md/.test(m)), `100-big.md is a valid item; got:\n${msgs.join('\n')}`);
  // Two digits, then three from 100 to 999: never four, never a zero-padded three.
  for (const bad of ['1000-huge', '099-padded', '007-padded']) {
    assertFinding(msgs, new RegExp(`${bad}\\.md:0: filename must match \\(NN\\|NNN\\)-<lower-kebab-slug>\\.md \\(2 digits, then 3 from 100: an owed dir holds at most 999 items\\)`));
  }
  assertFinding(msgs, /101-a\.md:1: H1 number 10 does not match filename number 101/);
  assertFinding(msgs, /07-x\.md:1: H1 number 08 does not match filename number 07/);
  assertFinding(msgs, /09-y\.md:1: first content line must be `# owed\/gortyn\/phase-8\/\(NN\|NNN\) — Title`/);
  for (const dir of ['gortyn/owed/Phase_9', 'gortyn/owed/phase-8-capstone', 'release-readiness/owed/phase-1', 'byzantion/owed/t8']) {
    assertFinding(msgs, new RegExp(`${dir}:0: an owed dir is docs/prds/<track>/owed/phase-N/, or docs/prds/release-readiness/owed/tN/`));
  }
});

test('the index ceiling clamps at 999', async (t) => {
  const near = await lint(t, { files: { [`${P8}/95-late.md`]: item('95', 'Owed') } });
  assert.deepEqual(near.msgs, []);
  const nearIdx = readFileSync(path.join(near.dir, P8, 'README.md'), 'utf8');
  assert.match(nearIdx, /phase-8\/110: unfiled -->\n\n<!-- tracker:index:end -->/); // grid 10, margin 10, past 99
  const top = await lint(t, { files: { [`${P8}/995-last.md`]: item('995', 'Owed') } });
  assert.deepEqual(top.msgs, []);
  const topIdx = readFileSync(path.join(top.dir, P8, 'README.md'), 'utf8');
  assert.match(topIdx, /\*\*\[995\]\(\.\/995-last\.md\)\*\* Item 995/);
  assert.match(topIdx, /phase-8\/999: unfiled -->\n\n<!-- tracker:index:end -->/);
  assert.doesNotMatch(topIdx, /phase-8\/1000:/);
});

test('a 3-digit item sorts after 99, in the index and in triage', async (t) => {
  const files = { [`${P8}/99-last-two.md`]: item('99', 'Owed'), [`${P8}/100-first-three.md`]: item('100', 'Owed') };
  const { dir, msgs } = await lint(t, { files });
  assert.deepEqual(msgs, []);
  const idx = readFileSync(path.join(dir, P8, 'README.md'), 'utf8');
  assert.match(idx, /\*\*\[99\]\(\.\/99-last-two\.md\)\*\* Item 99 — [^\n]*\n\n\*\*\[100\]\(\.\/100-first-three\.md\)\*\* Item 100 — /);
  const out = execFileSync('node', ['tools/tracker/tracker.mjs', 'triage', 'gortyn/phase-8'], { cwd: dir, encoding: 'utf8' });
  assert.match(out, /\n +99 +Owed [^\n]*\n +100 +Owed /);
});

test("a future's Origin may name a 3-digit owed item", async (t) => {
  const T13 = 'docs/prds/release-readiness/owed/t13';
  const files = {
    [`${T13}/README.md`]: '# owed/release-readiness/t13 — owed items\n\n> **Phase:** Open\n\n' + marked,
    [`${T13}/104-x.md`]: item('104', 'Promoted', '> **Promoted-to:** future/0003\n', { body: 'Promoted: the content lives in future/0003.\n', because: 'cost' })
      .replace('owed/gortyn/phase-8/104', 'owed/release-readiness/t13/104'),
    'docs/future/0003-note-3.md': future(3, '> **Origin:** owed/release-readiness/t13/104\n\nThe full write-up.\n'),
  };
  assert.deepEqual((await lint(t, { files, phase: null })).msgs, []);
});

test('OWED_NUM accepts two digits, or three from 100', async () => {
  const { OWED_NUM } = await import(pathToFileURL(trackerSource).href);
  const re = new RegExp(`^${OWED_NUM}$`);
  for (let n = 0; n <= 1200; n++) {
    for (let width = 1; width <= 4; width++) {
      const spelling = String(n).padStart(width, '0');
      if (spelling.length !== width) continue; // n is wider than this width
      const want = width === 2 || (width === 3 && n >= 100);
      assert.equal(re.test(spelling), want, `${spelling}: expected ${want ? 'accepted' : 'refused'}`);
    }
  }
});

test('a dir README is required, with its Phase header', async (t) => {
  assertFinding((await lint(t, { phase: null })).msgs, /phase-8\/README\.md:0: an owed dir needs a README/);
  assertFinding((await lint(t, { phase: 'Closed' })).msgs, /Phase: Closed requires `> \*\*Closed-at:\*\* X\.Y\.Z`/);
});

test('close rule 1: a Closed phase holds no Owed item', async (t) => {
  const row = '| `0.30.0` | gortyn/phase-8 close (the grant-plane hardening) |\n';
  const { msgs } = await lint(t, { phase: 'Closed', closedAt: '0.30.0', version: '0.30.0', rows: row });
  assertFinding(msgs, /05-still-open\.md:3: Status: Owed in a Closed phase/);
  assert.equal(msgs.length, 1, msgs.join('\n'));
});

test('close rule 2: the versioning row and the dir agree', async (t) => {
  const triaged = { ...WORKED, [`${P8}/05-still-open.md`]: null };
  const row = '| `0.30.0` | gortyn/phase-8 close (the grant-plane hardening) |\n';
  assertFinding((await lint(t, { files: triaged, version: '0.30.0', rows: row })).msgs, /records the gortyn\/phase-8 close at 0\.30\.0: this dir must say `Phase: Closed`/);
  assertFinding((await lint(t, { files: triaged, phase: 'Closed', closedAt: '0.30.1', version: '0.30.1', rows: row })).msgs, /with `Closed-at: 0\.30\.0`/);
  assertFinding((await lint(t, { files: triaged, phase: 'Closed', closedAt: '0.30.0', version: '0.30.0' })).msgs, /Phase: Closed, but docs\/versioning\.md has no `gortyn\/phase-8 close` row/);
  assert.deepEqual((await lint(t, { files: triaged, phase: 'Closed', closedAt: '0.30.0', version: '0.30.0', rows: row })).msgs, []);
});

test('close rule 3: a Follow-up expires at the next close', async (t) => {
  const triaged = { ...WORKED, [`${P8}/05-still-open.md`]: null };
  const row = '| `0.30.0` | gortyn/phase-8 close (the grant-plane hardening) |\n';
  const closed = { files: triaged, phase: 'Closed', closedAt: '0.30.0', rows: row };
  assert.deepEqual((await lint(t, { ...closed, version: '0.30.3' })).msgs, []); // patches between closes
  const { msgs } = await lint(t, { ...closed, version: '0.31.0' });
  assertFinding(msgs, /02-noise-cut\.md:3: Follow-up outlived the next close \(closed at 0\.30\.0, workspace now 0\.31\.0\)/);
  assert.equal(msgs.length, 1, msgs.join('\n'));
  assertFinding((await lint(t, { ...closed, version: '1.0.0' })).msgs, /Follow-up outlived the next close \(closed at 0\.30\.0, workspace now 1\.0\.0\)/);
});

test('a release-readiness track dir has no versioning row to match', async (t) => {
  const files = { 'docs/prds/release-readiness/owed/t8/README.md': '# owed/release-readiness/t8 — owed items\n\n> **Phase:** Closed\n> **Closed-at:** 0.29.0\n\n' + marked,
    'docs/prds/release-readiness/owed/t8/01-x.md': item('01', 'Accepted', '> **Accepted:** results/T8.1.jsonl — by design\n').replace('owed/gortyn/phase-8/01', 'owed/release-readiness/t8/01') };
  const { dir, msgs } = await lint(t, { files, phase: null });
  assert.deepEqual(msgs, []);
  assert.match(readFileSync(path.join(dir, 'docs/prds/release-readiness/owed/t8/README.md'), 'utf8'), /<!-- owed\/release-readiness\/t8\/02: unfiled -->/);
});

test('a release-readiness item still Owed is refused from 1.0.0', async (t) => {
  const files = { 'docs/prds/release-readiness/owed/t8/README.md': '# owed/release-readiness/t8 — owed items\n\n> **Phase:** Open\n\n' + marked,
    'docs/prds/release-readiness/owed/t8/01-x.md': item('01', 'Owed').replace('owed/gortyn/phase-8/01', 'owed/release-readiness/t8/01') };
  assert.deepEqual((await lint(t, { files, phase: null, version: '0.31.0' })).msgs, []);
  const { msgs } = await lint(t, { files, phase: null, version: '1.0.0' });
  assertFinding(msgs, /t8\/01-x\.md:3: Status: Owed at workspace 1\.0\.0: a release-readiness track's items take their fates by its gate's cut/);
  assert.equal(msgs.length, 1, msgs.join('\n'));
  // A gortyn phase dir is held by close rule 2 instead, never by this one.
  assert.deepEqual((await lint(t, { files: { [`${P8}/05-still-open.md`]: item('05', 'Owed') }, version: '1.0.0' })).msgs, []);
});

test('triage prints every item with its fate', async (t) => {
  const { dir } = await lint(t);
  const out = execFileSync('node', ['tools/tracker/tracker.mjs', 'triage', 'gortyn/phase-8'], { cwd: dir, encoding: 'utf8' });
  assert.match(out, /^owed\/gortyn\/phase-8 — Phase: Open/);
  assert.match(out, /04 +Promoted +defect +cost +future\/0002 +Item 04/);
  assert.match(out, /05 +Owed +defect +second-opinion +— +Item 05/);
  assert.match(out, /5 item\(s\); 1 still Owed/);
  const none = spawnSync('node', ['tools/tracker/tracker.mjs', 'triage', 'gortyn/phase-9'], { cwd: dir, encoding: 'utf8' });
  assert.equal(none.status, 1);
});

// rr-filed-date-1, checked by lintFiledDates (rr-hook-lints-plan-1): an item's Filed date is
// the author date, in the author's own offset, of the oldest commit that added its file,
// renames followed; an uncommitted item is held to today's local date; the check needs the
// full history and says so when it is missing. Each case is a real git repo.
// lintFiledDates runs git in this process, so an inherited GIT_DIR or GIT_INDEX_FILE (a hook
// exports them) is dropped from process.env itself, as rulings.test.mjs does.
const gitEnv = (() => {
  const local = spawnSync('git', ['rev-parse', '--local-env-vars'], { encoding: 'utf8' });
  if (local.status !== 0 || !local.stdout) throw new Error('git rev-parse --local-env-vars failed: the env scrub would be empty');
  for (const name of local.stdout.split('\n').filter(Boolean)) delete process.env[name];
  return { ...process.env, GIT_CONFIG_GLOBAL: '/dev/null', GIT_CONFIG_NOSYSTEM: '1' };
})();
const gitIn = (dir) => (args, date) =>
  execFileSync('git', ['-c', 'user.name=t', '-c', 'user.email=t@t', '-c', 'commit.gpgsign=false', '-c', 'core.hooksPath=/dev/null', ...args], {
    cwd: dir,
    env: date ? { ...gitEnv, GIT_AUTHOR_DATE: date, GIT_COMMITTER_DATE: date } : gitEnv,
    stdio: 'pipe',
  }).toString().trim();
const filedItem = (nn, filed) => item(nn, 'Owed', '', { filed });
const localToday = () => {
  const d = new Date();
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
};

// Lays the WORKED repo down (no item of its own), commits it as the base, then files each
// step's items in a commit of its own at that step's author date. Returns the dir and a
// runner for the dir's copy of lintFiledDates.
async function filedRepo(t, steps) {
  const { dir } = await lint(t, { files: {} });
  const git = gitIn(dir);
  git(['init', '-q', '-b', 'main']);
  git(['add', '.']);
  git(['commit', '-q', '-m', 'base'], '2026-10-01T12:00:00Z');
  for (const step of steps) step(git, dir);
  return { dir, git, run: (root = dir, today = localToday()) => filedFindings(root, today) };
}
async function filedFindings(root, today) {
  const mod = await import(`${pathToFileURL(path.join(root, 'tools/tracker/tracker.mjs')).href}?${Math.random()}`);
  const scratch = [];
  const { owed } = await mod.lintCorpora(scratch);
  const findings = [];
  mod.lintFiledDates(owed, findings, today);
  return findings.map((f) => `${f.rel}:${f.line}: ${f.msg}`);
}
const fileAt = (git, dir, rel, text, date, msg = 'file') => {
  write(dir, rel, text);
  git(['add', rel]);
  git(['commit', '-q', '-m', msg], date);
};

test('Filed: the filing commit\'s author date, in the author\'s own offset', async (t) => {
  const { run } = await filedRepo(t, [
    (git, dir) => {
      write(dir, `${P8}/01-same-day.md`, filedItem('01', '2026-11-20'));
      write(dir, `${P8}/02-a-day-early.md`, filedItem('02', '2026-11-19'));
      git(['add', '.']);
      git(['commit', '-q', '-m', 'file 01 and 02'], '2026-11-20T10:00:00-08:00');
    },
    // 23:30 at -08:00 is 07:30 UTC the next day: the author's own date is the 20th.
    (git, dir) => {
      write(dir, `${P8}/03-late-evening.md`, filedItem('03', '2026-11-20'));
      write(dir, `${P8}/04-utc-date.md`, filedItem('04', '2026-11-21'));
      git(['add', '.']);
      git(['commit', '-q', '-m', 'file 03 and 04'], '2026-11-20T23:30:00-08:00');
    },
  ]);
  const msgs = await run();
  assert.equal(msgs.length, 2, msgs.join('\n'));
  assertFinding(msgs, /02-a-day-early\.md:\d+: Filed 2026-11-19 is not the author date of the commit that files this item: [0-9a-f]{12} on 2026-11-20/);
  assertFinding(msgs, /04-utc-date\.md:\d+: Filed 2026-11-21 is not the author date of the commit that files this item: [0-9a-f]{12} on 2026-11-20/);
});

test('Filed: a rename is not a filing; the oldest add counts', async (t) => {
  const { run, git } = await filedRepo(t, [
    (git, dir) => {
      write(dir, `${P8}/05-kept-date.md`, filedItem('05', '2026-11-18'));
      write(dir, `${P8}/06-moved-date.md`, filedItem('06', '2026-11-19'));
      git(['add', '.']);
      git(['commit', '-q', '-m', 'file 05 and 06'], '2026-11-18T12:00:00Z');
    },
    (git) => {
      git(['mv', `${P8}/05-kept-date.md`, `${P8}/07-kept-date.md`]);
      git(['mv', `${P8}/06-moved-date.md`, `${P8}/08-moved-date.md`]);
      git(['commit', '-q', '-m', 'renumber'], '2026-11-19T12:00:00Z');
    },
  ]);
  const first = git(['rev-list', '--max-count=1', 'HEAD~1']).slice(0, 12);
  const msgs = await run();
  assert.deepEqual(msgs.map((m) => m.replace(/:\d+: /, ': ')), [
    `${P8}/08-moved-date.md: Filed 2026-11-19 is not the author date of the commit that files this item: ${first} on 2026-11-18 (rr-filed-date-1: the oldest commit that added the file, renames followed, in the author's own offset)`,
  ]);
});

test('Filed: an item not yet committed is held to today\'s local date', async (t) => {
  const { run, dir } = await filedRepo(t, []);
  write(dir, `${P8}/09-today.md`, filedItem('09', '2026-11-25'));
  write(dir, `${P8}/10-not-today.md`, filedItem('10', '2026-11-24'));
  const msgs = await run(dir, '2026-11-25');
  assert.equal(msgs.length, 1, msgs.join('\n'));
  assertFinding(msgs, /10-not-today\.md:\d+: Filed 2026-11-24, and this item is not committed yet: it is checked against today's local date, 2026-11-25, the author date a commit made today carries/);
});

test('Filed: an item only a merge adds has no filing commit', async (t) => {
  const { run } = await filedRepo(t, [
    (git, dir) => {
      git(['checkout', '-q', '-b', 'side']);
      git(['commit', '-q', '--allow-empty', '-m', 'side'], '2026-11-20T12:00:00Z');
      git(['checkout', '-q', 'main']);
      git(['commit', '-q', '--allow-empty', '-m', 'main'], '2026-11-20T12:00:00Z');
      git(['merge', '-q', '--no-ff', '--no-commit', 'side']);
      write(dir, `${P8}/11-in-a-merge.md`, filedItem('11', '2026-11-20'));
      git(['add', '.']);
      git(['commit', '-q', '-m', 'merge'], '2026-11-20T12:00:00Z');
    },
  ]);
  const msgs = await run();
  assert.equal(msgs.length, 1, msgs.join('\n'));
  assertFinding(msgs, /11-in-a-merge\.md:\d+: no commit adds this item's file \(a merge's own change is not a filing\)/);
});

test('Filed: a shallow clone or a tree without git is a finding, never a pass', async (t) => {
  const { dir } = await filedRepo(t, [
    (git, d) => fileAt(git, d, `${P8}/12-x.md`, filedItem('12', '2026-11-20'), '2026-11-20T12:00:00Z'),
    (git, d) => fileAt(git, d, `${P8}/13-y.md`, filedItem('13', '2026-11-21'), '2026-11-21T12:00:00Z'),
  ]);
  const shallow = mkdtempSync(path.join(tmpdir(), 'tracker-owed-shallow-'));
  t.after(() => rmSync(shallow, { recursive: true, force: true }));
  execFileSync('git', ['clone', '-q', '--depth', '1', pathToFileURL(dir).href, shallow], { env: gitEnv, stdio: 'pipe' });
  const msgs = await filedFindings(shallow, localToday());
  assert.deepEqual(msgs, [`${'docs/prds'}:0: the Filed-date check needs this repository's full git history: this clone is shallow (git fetch --unshallow)`]);
  // The corpora themselves still load there: index, sync and triage never read history.
  const mod = await import(`${pathToFileURL(path.join(shallow, 'tools/tracker/tracker.mjs')).href}?${Math.random()}`);
  const scratch = [];
  await mod.lintCorpora(scratch);
  assert.ok(!scratch.some((f) => /history/.test(f.msg)), scratch.map((f) => f.msg).join('\n'));

  const { dir: bare } = await lint(t, { files: { [`${P8}/14-z.md`]: filedItem('14', '2026-11-20') } });
  const none = await filedFindings(bare, localToday());
  assert.equal(none.length, 1, none.join('\n'));
  assert.match(none[0], /^docs\/prds:0: the Filed-date check needs this repository's full git history: /);
});

// rr-877-r1-triage-1: no commit is read before its parents (a rename committed under an older
// clock than its add still carries the add's date), a rename drops its source (a later add at
// the old path is a filing of its own), and a staged `git mv` is judged against the filing
// commit. git's default order does not promise the first: across a merge the walk can reach the
// add down the other parent before the rename, when the rename's clock is behind; --date-order
// (read reversed) does. Both sides touch docs/prds, so neither is dropped.
test('Filed: a rename committed under an older clock than its add keeps the add\'s date', async (t) => {
  const { run } = await filedRepo(t, [
    (git, dir) => fileAt(git, dir, `${P8}/15-skewed.md`, filedItem('15', '2026-11-18'), '2026-11-18T12:00:00Z'),
    (git) => {
      git(['checkout', '-q', '-b', 'slow-clock']);
      git(['mv', `${P8}/15-skewed.md`, `${P8}/16-skewed.md`]);
      git(['commit', '-q', '-m', 'renumber on a slow clock'], '2026-11-10T12:00:00Z');
      git(['checkout', '-q', 'main']);
    },
    (git, dir) => fileAt(git, dir, `${P8}/25-other.md`, filedItem('25', '2026-11-19'), '2026-11-19T12:00:00Z'),
    (git) => git(['merge', '-q', '--no-ff', '-m', 'merge', 'slow-clock'], '2026-11-20T12:00:00Z'),
  ]);
  assert.deepEqual(await run(), []);
});

test('Filed: an add at a renamed-away path is a filing of its own', async (t) => {
  const { run } = await filedRepo(t, [
    (git, dir) => fileAt(git, dir, `${P8}/17-first.md`, filedItem('17', '2026-11-18'), '2026-11-18T12:00:00Z'),
    (git) => {
      git(['mv', `${P8}/17-first.md`, `${P8}/18-first.md`]);
      git(['commit', '-q', '-m', 'renumber'], '2026-11-19T12:00:00Z');
    },
    (git, dir) => fileAt(git, dir, `${P8}/17-first.md`, filedItem('17', '2026-11-20').replace('The gap, its bounds', 'Another gap entirely, with its own bounds'), '2026-11-20T12:00:00Z'),
  ]);
  assert.deepEqual(await run(), []);
});

test('Filed: a staged git mv is judged against its filing commit, not today', async (t) => {
  const { run, git } = await filedRepo(t, [
    (g, dir) => {
      write(dir, `${P8}/19-right.md`, filedItem('19', '2026-11-18'));
      write(dir, `${P8}/20-wrong.md`, filedItem('20', '2026-11-17'));
      g(['add', '.']);
      g(['commit', '-q', '-m', 'file 19 and 20'], '2026-11-18T12:00:00Z');
    },
  ]);
  git(['mv', `${P8}/19-right.md`, `${P8}/23-right.md`]);
  git(['mv', `${P8}/20-wrong.md`, `${P8}/24-wrong.md`]);
  const filing = git(['rev-parse', 'HEAD']).slice(0, 12);
  const msgs = await run(undefined, '2026-11-25');
  assert.deepEqual(msgs.map((m) => m.replace(/:\d+: /, ': ')), [
    `${P8}/24-wrong.md: Filed 2026-11-17 is not the author date of the commit that files this item: ${filing} on 2026-11-18 (rr-filed-date-1: the oldest commit that added the file, renames followed, in the author's own offset)`,
  ]);
});

// What git prints for a content swap between two paths in one commit: two edits (M, M), not two
// renames, so each path keeps its own add's filing (a residual the tracker README states).
test('Filed: a content swap in one commit is two edits; each path keeps its own filing', async (t) => {
  const { run, dir, git } = await filedRepo(t, [
    (g, d) => fileAt(g, d, `${P8}/21-swap.md`, filedItem('21', '2026-11-18'), '2026-11-18T12:00:00Z'),
    (g, d) => fileAt(g, d, `${P8}/22-swap.md`, filedItem('22', '2026-11-19'), '2026-11-19T12:00:00Z'),
  ]);
  const a = readFileSync(path.join(dir, `${P8}/21-swap.md`), 'utf8');
  const b = readFileSync(path.join(dir, `${P8}/22-swap.md`), 'utf8');
  write(dir, `${P8}/21-swap.md`, b);
  write(dir, `${P8}/22-swap.md`, a);
  git(['add', '.']);
  git(['commit', '-q', '-m', 'swap'], '2026-11-20T12:00:00Z');
  assert.deepEqual(git(['log', '-1', '-M', '--name-status', '--format=']).split('\n').filter(Boolean), [`M\t${P8}/21-swap.md`, `M\t${P8}/22-swap.md`]);
  const msgs = await run();
  assert.equal(msgs.length, 2, msgs.join('\n'));
  assertFinding(msgs, /21-swap\.md:\d+: Filed 2026-11-19 is not the author date of the commit that files this item: [0-9a-f]{12} on 2026-11-18/);
  assertFinding(msgs, /22-swap\.md:\d+: Filed 2026-11-18 is not the author date of the commit that files this item: [0-9a-f]{12} on 2026-11-19/);
});

// rr-877-r2-triage-1: when both lines are walked (here each side also files an item of its own,
// so git's history simplification keeps both), the older-committed of two adds of one path is
// the filing, whichever side the merge takes first; and a second rename of a source already
// renamed away (the same renumber on another line) keeps the target's filing.
for (const into of ['main', 'early']) {
  test(`Filed: one path added on two lines, merged into ${into}: the older add is the filing`, async (t) => {
    const { run } = await filedRepo(t, [
      (git, dir) => {
        git(['checkout', '-q', '-b', 'early']);
        write(dir, `${P8}/26-twice.md`, filedItem('26', '2026-11-18'));
        write(dir, `${P8}/27-early-only.md`, filedItem('27', '2026-11-18'));
        git(['add', '.']);
        git(['commit', '-q', '-m', 'file 26 on the early line'], '2026-11-18T12:00:00Z');
        git(['checkout', '-q', 'main']);
        write(dir, `${P8}/26-twice.md`, filedItem('26', '2026-11-18'));
        write(dir, `${P8}/28-main-only.md`, filedItem('28', '2026-11-20'));
        git(['add', '.']);
        git(['commit', '-q', '-m', 'file 26 again on main'], '2026-11-20T12:00:00Z');
        if (into === 'early') git(['checkout', '-q', 'early']);
        git(['merge', '-q', '--no-ff', '-m', 'merge', into === 'main' ? 'early' : 'main'], '2026-11-21T12:00:00Z');
      },
    ]);
    assert.deepEqual(await run(), []);
  });
}

test('Filed: the same renumber on a second line of history keeps the item\'s filing', async (t) => {
  const { run } = await filedRepo(t, [
    (git, dir) => fileAt(git, dir, `${P8}/29-renumbered.md`, filedItem('29', '2026-11-18'), '2026-11-18T12:00:00Z'),
    (git, dir) => {
      git(['checkout', '-q', '-b', 'side']);
      git(['checkout', '-q', 'main']);
      git(['mv', `${P8}/29-renumbered.md`, `${P8}/30-renumbered.md`]);
      git(['commit', '-q', '-m', 'renumber'], '2026-11-19T12:00:00Z');
      const renumber = git(['rev-parse', 'HEAD']);
      fileAt(git, dir, `${P8}/31-main-only.md`, filedItem('31', '2026-11-20'), '2026-11-20T12:00:00Z');
      git(['checkout', '-q', 'side']);
      git(['cherry-pick', renumber]); // keeps its author date, 2026-11-19
      fileAt(git, dir, `${P8}/32-side-only.md`, filedItem('32', '2026-11-21'), '2026-11-21T12:00:00Z');
      git(['checkout', '-q', 'main']);
      git(['merge', '-q', '--no-ff', '-m', 'merge', 'side'], '2026-11-22T12:00:00Z');
    },
  ]);
  assert.deepEqual(await run(), []);
});

// The owed item form (tracker.mjs OWED_FORM_SINCE): an item filed from that date holds its body in the
// sections `## The gap`, `## Bounds`, `## Candidate fix`, in that order, the last two optional, each at most
// 12 nonblank lines. Items filed before it, and tombstones, keep their shape.
const FORM_DATE = '2026-12-06';
const GAP = '## The gap\n\nThe gap, said once.\n';
const formed = (body, filed = FORM_DATE) => ({ ...WORKED, [`${P8}/06-formed.md`]: item('06', 'Owed', '', { body, filed }) });

test('the owed form: The gap alone, or all three sections in order, lints clean', async (t) => {
  assert.deepEqual((await lint(t, { files: formed(GAP) })).msgs, []);
  const all = `${GAP}\n## Bounds\n\nOne bound.\n\n## Candidate fix\n\nOne fix.\n`;
  assert.deepEqual((await lint(t, { files: formed(all) })).msgs, []);
});

test('the owed form: an item with no The gap section is refused', async (t) => {
  const { msgs } = await lint(t, { files: formed('## Bounds\n\nOne bound.\n') });
  assertFinding(msgs, /06-formed\.md:\d+: the body's first section is `## The gap` \(got `## Bounds`\)/);
  assertFinding(msgs, /06-formed\.md:\d+: an item filed from 2026-12-06 has a `## The gap` section/);
});

test('the owed form: a heading other than the three sections is refused', async (t) => {
  assertFinding((await lint(t, { files: formed(`${GAP}\n## Notes\n\nA note.\n`) })).msgs,
    /06-formed\.md:\d+: an item filed from 2026-12-06 has no heading but its sections .* \(got `## Notes`\)/);
  assertFinding((await lint(t, { files: formed(`${GAP}\n### Detail\n\nMore.\n`) })).msgs, /\(got `### Detail`\)/);
});

test('the owed form: sections come once each, in order', async (t) => {
  assertFinding((await lint(t, { files: formed(`${GAP}\n## Candidate fix\n\nA fix.\n\n## Bounds\n\nA bound.\n`) })).msgs,
    /06-formed\.md:\d+: sections come once each, in the order .* \(`## Bounds` after `## Candidate fix`\)/);
  assertFinding((await lint(t, { files: formed(`${GAP}\n${GAP}`) })).msgs, /\(`## The gap` after `## The gap`\)/);
});

test('the owed form: no text before the first section', async (t) => {
  assertFinding((await lint(t, { files: formed(`An opening line.\n\n${GAP}`) })).msgs,
    /06-formed\.md:\d+: the body starts with `## The gap`: no text before the first section/);
});

test('the owed form: an empty section is refused', async (t) => {
  assertFinding((await lint(t, { files: formed(`${GAP}\n## Bounds\n\n`) })).msgs,
    /06-formed\.md:\d+: `## Bounds` is empty: write it, or delete an optional section you do not use/);
});

test('the owed form: a section holds at most 12 nonblank lines', async (t) => {
  const lines = (n) => Array.from({ length: n }, (_, i) => `Line ${i + 1}.`).join('\n');
  assert.deepEqual((await lint(t, { files: formed(`## The gap\n\n${lines(12)}\n`) })).msgs, []);
  assertFinding((await lint(t, { files: formed(`## The gap\n\n${lines(13)}\n`) })).msgs,
    /06-formed\.md:\d+: `## The gap` has 13 nonblank lines; a section holds at most 12/);
});

test('the owed form: a heading inside a code fence is not a section', async (t) => {
  assert.deepEqual((await lint(t, { files: formed(`${GAP}\`\`\`\n# a shell comment\n\`\`\`\n`) })).msgs, []);
});

test('the owed form: fences and headings are read as CommonMark reads them, so no shape hides a heading', async (t) => {
  const notes = /06-formed\.md:\d+: an item filed from 2026-12-06 has no heading but its sections .* \(got `## Notes`\)/;
  // a ``` line inside a ~~~ fence does not close it, so the heading after the fence is read
  assertFinding((await lint(t, { files: formed(`${GAP}~~~\n\`\`\`\n~~~\n## Notes\n\nA note.\n`) })).msgs, notes);
  // a line that opens with inline code is no fence (a ` fence's info string holds no `)
  assertFinding((await lint(t, { files: formed(`${GAP}\`\`\`x\`\`\` is the flag.\n## Notes\n\nA note.\n`) })).msgs, notes);
  // an ATX heading indented up to three spaces is a heading, and refused as an indented one
  assertFinding((await lint(t, { files: formed(`${GAP}   ## Notes\n\nA note.\n`) })).msgs, notes);
  // a setext heading is a heading
  assertFinding((await lint(t, { files: formed(`${GAP}\nNotes\n-----\n\nA note.\n`) })).msgs,
    /06-formed\.md:\d+: .*a line underlined with = or - is a setext heading \(got `Notes`\)/);
  // a fence never closed hides every heading after it
  assertFinding((await lint(t, { files: formed(`${GAP}\`\`\`\n## Notes\n`) })).msgs,
    /06-formed\.md:\d+: a code fence opened here is never closed/);
  // a fence closes only on a run at least as long as its opener; a list item over --- is no setext heading
  assert.deepEqual((await lint(t, { files: formed(`${GAP}\`\`\`\`\n\`\`\`\n# a comment\n\`\`\`\`\n- an item\n---\n`) })).msgs, []);
});

test('the owed form: a heading inside a block quote or a list item is a heading, never a section', async (t) => {
  for (const lead of ['> ', '- ', '1. ']) {
    assertFinding((await lint(t, { files: formed(`${GAP}${lead}## Notes\n`) })).msgs,
      new RegExp(`06-formed\\.md:\\d+: an item filed from 2026-12-06 has no heading but its sections .* \\(got \`${lead.replace('.', '\\.')}## Notes\`\\)`));
  }
});

// Where CommonMark's reading turns on a container, the form refuses the shape outright (rr-tf-r3-triage-1).
test('the owed form: a heading on a list item\'s line, or indented after a list, is refused', async (t) => {
  const indented = /06-formed\.md:\d+: .*each at column 0; an indented heading line may sit in a list item or be code \(got `## (Bounds|Notes|Other)`\)/;
  // on a list item's continuation line, where CommonMark reads it inside the item
  assertFinding((await lint(t, { files: formed('## The gap\ntext\n- a bullet\n  ## Bounds\n  more\n') })).msgs, indented);
  // indented after a list: four spaces past a blank line, and five under a `10.` item
  assertFinding((await lint(t, { files: formed(`${GAP}- a bullet\n\n    ## Notes\n    more\n`) })).msgs, indented);
  assertFinding((await lint(t, { files: formed(`${GAP}10. item\n     ## Other\n`) })).msgs, indented);
});

test('the owed form: a fence opened inside a list item or quote, or indented, is refused', async (t) => {
  const boxed = /06-formed\.md:\d+: a code fence in an item filed from 2026-12-06 opens at column 0, outside a list item or quote \(got `/;
  // the item's end would close it in CommonMark, so the `## Other` after it is a heading this lint would miss
  assertFinding((await lint(t, { files: formed(`${GAP}- item\n  \`\`\`\n## Other\nx\n\`\`\`\n`) })).msgs, boxed);
  assertFinding((await lint(t, { files: formed(`${GAP}- \`\`\`\n  x\n\`\`\`\n`) })).msgs, boxed);
  assertFinding((await lint(t, { files: formed(`${GAP}> \`\`\`\n> x\n\`\`\`\n`) })).msgs, boxed);
  assertFinding((await lint(t, { files: formed(`${GAP}  \`\`\`\n  x\n  \`\`\`\n`) })).msgs, boxed);
  // inline code opening a list item is no fence
  assert.deepEqual((await lint(t, { files: formed(`${GAP}- \`\`\`x\`\`\` is the flag\n`) })).msgs, []);
});

test('the owed form: raw HTML outside a fence is refused, so no HTML block hides a heading on any renderer', async (t) => {
  const esc = (x) => x.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
  const raw = (got) => new RegExp(`06-formed\\.md:\\d+: an item filed from 2026-12-06 holds no raw HTML, which can hide a heading or render as nothing: .* \\(got \`${esc(got)}\`\\)`);
  // every shape a renderer may open an HTML block on (any spec version), and inline tags at a line's start
  const lines = ['<pre-x>', '</pre>', '<pre/>', '<source src=x> clip', '<search>x', '<textarea>x', '<details>', '<pre>',
    '<span class="x">', '<em>Notes</em>', '<!-- a note -->', '<!--', '<!-->', '<?x ?>', '<![CDATA[x]]>', '<!X y>', '   <div>',
    '<https://example.com>'];
  for (const line of lines) {
    // under a paragraph line, after a blank line, and directly under a heading
    for (const body of [`${GAP}${line}\n## Bounds\n\nA bound.\n`, `${GAP}\n${line}\n---\n`, `## The gap\n${line}\n\nThe gap, said once.\n`]) {
      assertFinding((await lint(t, { files: formed(body) })).msgs, raw(line.trim()));
    }
  }
  // not raw HTML: `<` and a space, `<=`, a tag line inside a fence, and a tag behind a quote or list marker
  assert.deepEqual((await lint(t, { files: formed(`${GAP}< 5 ms is the bound.\n<= 3 retries.\n`) })).msgs, []);
  assert.deepEqual((await lint(t, { files: formed(`${GAP}\`\`\`\n<div>\n<!--\n\`\`\`\n`) })).msgs, []);
  assert.deepEqual((await lint(t, { files: formed(`${GAP}> <div>\n\n- <https://example.com>\n`) })).msgs, []);
});

test('the owed form: a line underlined inside a quote or list item is refused', async (t) => {
  const under = /06-formed\.md:\d+: .*a line underlined with = or - inside a quote or list item is a setext heading there \(got `(> |- )Notes`\)/;
  assertFinding((await lint(t, { files: formed(`${GAP}> Notes\n> ---\n`) })).msgs, under);
  assertFinding((await lint(t, { files: formed(`${GAP}- Notes\n  ---\n`) })).msgs, under);
  assertFinding((await lint(t, { files: formed(`${GAP}> Notes\n> ===\n`) })).msgs, under);
});

test('the owed form: the header holds fields only, so no heading or prose there escapes the form', async (t) => {
  const header = (extra, filed = FORM_DATE) => ({ ...WORKED, [`${P8}/06-formed.md`]: item('06', 'Owed', extra, { body: GAP, filed }) });
  const loose = (await lint(t, { files: header('>\n> ## Notes\n> A narrative the sections would cap.\n') })).msgs;
  assertFinding(loose, /06-formed\.md:\d+: the header of an item filed from 2026-12-06 holds its fields only: a heading or underline inside it renders as one \(got `> ## Notes`\)/);
  assertFinding(loose, /06-formed\.md:\d+: the header of an item filed from 2026-12-06 holds its fields only: move free-standing prose to a section \(got `> A narrative the sections would cap\.`\)/);
  // right after a field it is no wrapped value: CommonMark renders it as a heading
  assertFinding((await lint(t, { files: header('> ## Notes\n') })).msgs, /holds its fields only: a heading or underline inside it renders as one \(got `> ## Notes`\)/);
  assertFinding((await lint(t, { files: header('> Bounds\n> ---\n') })).msgs, /holds its fields only: a heading or underline inside it renders as one \(got `> ---`\)/);
  // an item filed before the form's date keeps its header as written
  assert.deepEqual((await lint(t, { files: header('>\n> ## Notes\n> A narrative the sections would cap.\n', '2026-12-05') })).msgs, []);
});

test('the owed form: a CRLF checkout reads as an LF one', async () => {
  const { owedFormFindings } = await import(pathToFileURL(trackerSource).href);
  const crlf = (s) => s.split('\n').map((l) => `${l}\r`);
  assert.deepEqual(owedFormFindings(crlf('## The gap\n\nThe gap, said once.\n```\n# a comment\n```'), 0), []);
  const msgs = owedFormFindings(crlf('## The gap\n\nThe gap, said once.\n\nNotes\n-----\n\nA note.'), 0).map((f) => f.msg);
  assertFinding(msgs, /a line underlined with = or - is a setext heading \(got `Notes`\)/);
});

test('the owed form binds items filed from its date, never one filed before, never a tombstone', async (t) => {
  assert.deepEqual((await lint(t, { files: formed('Free prose, the old shape.\n', '2026-12-05') })).msgs, []);
  assertFinding((await lint(t, { files: formed('Free prose, the old shape.\n') })).msgs, /the body starts with `## The gap`/);
  const tomb = { ...WORKED, [`${P8}/04-rate-limit.md`]: item('04', 'Promoted', '> **Promoted-to:** future/0002\n', { body: 'Promoted: the content lives in future/0002.\n', because: 'cost', filed: FORM_DATE }) };
  assert.deepEqual((await lint(t, { files: tomb })).msgs, []);
});

function owedNew(args) {
  return spawnSync('node', [trackerSource, 'owed', 'new', ...args], { encoding: 'utf8' });
}

test('owed new prints a filled header and the empty sections; filled, it lints clean', async (t) => {
  const r = owedNew(['gortyn/phase-8', '--title', 'A new gap', '--kind', 'defect', '--severity', 'minor',
    '--because', 'cost', '--source', 'the phase-8 round', '--nn', '06']);
  assert.equal(r.status, 0, r.stderr);
  assert.match(r.stderr, /^save as docs\/prds\/gortyn\/owed\/phase-8\/06-a-new-gap\.md;/);
  assert.match(r.stdout, /^# owed\/gortyn\/phase-8\/06 — A new gap\n\n> \*\*Status:\*\* Owed\n> \*\*Kind:\*\* defect\n> \*\*Severity:\*\* minor\n> \*\*Owed-because:\*\* cost\n> \*\*Filed:\*\* \d{4}-\d{2}-\d{2} — the phase-8 round\n\n## The gap\n\n\n## Bounds\n\n\n## Candidate fix\n\n$/);
  const rel = `${P8}/06-a-new-gap.md`;
  assertFinding((await lint(t, { files: { ...WORKED, [rel]: r.stdout } })).msgs, /`## The gap` is empty/);
  const filled = r.stdout.replace('## The gap\n\n', '## The gap\n\nThe gap, said once.\n').replace(/\n## Bounds[\s\S]*$/, '\n');
  assert.deepEqual((await lint(t, { files: { ...WORKED, [rel]: filled } })).msgs, []);
  const placeholder = owedNew(['release-readiness/t13', '--title', 'X', '--kind', 'design-input', '--because', 'later-phase', '--source', 's']);
  assert.equal(placeholder.status, 0, placeholder.stderr);
  assert.match(placeholder.stdout, /^# owed\/release-readiness\/t13\/NN — X\n/);
  assert.doesNotMatch(placeholder.stdout, /Severity/);
});

test('owed new refuses a bad target, a defect with no severity, a value off its enum, and a bad number', () => {
  const base = ['--title', 'T', '--kind', 'defect', '--severity', 'minor', '--because', 'cost', '--source', 's'];
  const cases = [
    [['gortyn/t8', ...base], /the target is <track>\/phase-N, or release-readiness\/tN/],
    [['gortyn/phase-8', '--title', 'T', '--kind', 'defect', '--because', 'cost', '--source', 's'], /--kind defect needs --severity/],
    [['gortyn/phase-8', ...base.slice(0, 6), '--because', 'review', '--source', 's'], /--because is one of/],
    [['gortyn/phase-8', ...base, '--nn', '7'], /--nn is \(NN\|NNN\)/],
    [['gortyn/phase-8', ...base.slice(0, 8)], /--source <the round, PR or builder> is required/],
    [['gortyn/phase-8', ...base.slice(0, 9), '--nn'], /usage: owed new/], // a flag is never a value
  ];
  for (const [args, re] of cases) {
    const r = owedNew(args);
    assert.equal(r.status, 1, `${args.join(' ')}: ${r.stdout}`);
    assert.match(r.stderr, re);
    assert.equal(r.stdout, '');
  }
});

// The close line of an item filed from OWED_FORM_SINCE (tracker.mjs CLOSE_LINE_SHAPE): the Fixed field's
// close-text line is fields, each resolved in the tree of the last commit that changed the item, or in the
// working tree while the item is modified or untracked (rr-text-forms-close-tree-1).
const RUN = '20261206-120000Z-1-000000';
const TREE = {
  'crates/demo/src/lib.rs': 'pub fn do_thing() {}\n/// #[test]\n/// fn documented_test() {}\nfn helper_test() {}\n#[cfg(test)]\nmod tests {\n'
    + '    #[test]\n    fn pinned_test() {}\n    #[tokio::test(flavor = "multi_thread")]\n    #[ignore] // slow\n    async fn async_pinned_test() {}\n'
    + '    #[test] fn one_line_test() {}\n    #[test] // why it is here\n    fn commented_test() {}\n}\n',
  'tools/demo/demo.test.mjs': "test('the demo case holds', () => {});\n",
  'docs/prds/release-readiness/results/evidence-registry.json': '{ "records": { "T99": {} } }\n',
  'docs/prds/release-readiness/results/transcripts/T99/evidence/verdicts.jsonl':
    `${JSON.stringify({ id: RUN, show: { verdict: { kind: 'met', counts: { tests: { passed: 1, failed: 1, run: 2 } } } } })}\n`,
};
const GOOD_CLOSE = `shipped crates/demo/src/lib.rs::do_thing; deviation none; pin demo::pinned_test; run ${RUN} MET 1/1; applies when always`;
const CLOSED = `${P8}/06-formed.md`;
const closedItem = (close, filed = FORM_DATE) => item('06', 'Fixed', `> **Fixed:** #900 (2026-12-06) — ${close}\n`, { body: GAP, filed });
const closed = (close, filed) => ({ ...WORKED, ...TREE, [CLOSED]: closedItem(close, filed) });

// Lays the files down, commits them, runs each step, then returns the schema findings with the copy's
// lintCloseLines findings. noGit: no repository at all.
async function closeRun(t, files, steps = [], { noGit = false } = {}) {
  const { dir } = await lint(t, { files });
  const git = gitIn(dir);
  if (!noGit) {
    git(['init', '-q', '-b', 'main']);
    git(['add', '.']);
    git(['commit', '-q', '-m', 'base'], '2026-12-06T12:00:00Z');
  }
  for (const step of steps) step(git, dir);
  const mod = await import(`${pathToFileURL(path.join(dir, 'tools/tracker/tracker.mjs')).href}?${Math.random()}`);
  const findings = [];
  const { owed } = await mod.lintCorpora(findings);
  mod.lintCloseLines(owed, findings, dir);
  return { dir, git, msgs: findings.map((f) => `${f.rel}:${f.line}: ${f.msg}`) };
}
const msgsOf = async (t, close, filed) => (await closeRun(t, closed(close, filed))).msgs;

test('the close line: well formed, with or without a record, lints clean', async (t) => {
  assert.deepEqual(await msgsOf(t, GOOD_CLOSE), []);
  assert.deepEqual(await msgsOf(t, GOOD_CLOSE.replace('; applies when', '; record T99; applies when')), []);
  const pathPin = GOOD_CLOSE.replace('pin demo::pinned_test', 'pin tools/demo/demo.test.mjs::the demo case holds')
    .replace('deviation none', 'deviation the cap is per sandbox, not per seat').replace('applies when always', 'applies when the mesh is on');
  assert.deepEqual(await msgsOf(t, pathPin), []);
  assert.deepEqual(await msgsOf(t, GOOD_CLOSE.replace('pinned_test', 'async_pinned_test')), []);
  // the attribute on the fn's line, or a comment after it, still marks a test
  assert.deepEqual(await msgsOf(t, GOOD_CLOSE.replace('pinned_test', 'one_line_test')), []);
  assert.deepEqual(await msgsOf(t, GOOD_CLOSE.replace('pinned_test', 'commented_test')), []);
  // a run that counted no tests is written without counts
  assert.deepEqual(await msgsOf(t, GOOD_CLOSE.replace(`run ${RUN} MET 1/1`, `run ${RUN} MET`)), []);
});

test('the close line: its fields come in order, none missing, none extra, none empty', async (t) => {
  assertFinding(await msgsOf(t, GOOD_CLOSE.replace('deviation none; ', '')),
    /06-formed\.md:\d+: the close line is `shipped .*`: expected `deviation …` \(got `pin demo::pinned_test`\)/);
  assertFinding(await msgsOf(t, GOOD_CLOSE.replace('; applies when always', '')), /missing `applies when …`/);
  assertFinding(await msgsOf(t, `${GOOD_CLOSE}; and more`), /the close line ends with `applies when …` \(then got `and more`\)/);
  assertFinding(await msgsOf(t, GOOD_CLOSE.replace('deviation none', 'deviation')), /the close line's `deviation` field is empty/);
  assertFinding(await msgsOf(t, 'the race closed; pinned by a test'), /expected `shipped …` \(got `the race closed`\)/);
});

test('the close line: shipped names a file that holds the symbol', async (t) => {
  assertFinding(await msgsOf(t, GOOD_CLOSE.replace('lib.rs::do_thing', 'gone.rs::do_thing')),
    /shipped names crates\/demo\/src\/gone\.rs, which is not a file in the tree of [0-9a-f]{12}/);
  assertFinding(await msgsOf(t, GOOD_CLOSE.replace('::do_thing', '::do_other_thing')),
    /shipped names `do_other_thing`, which crates\/demo\/src\/lib\.rs does not contain/);
  assertFinding(await msgsOf(t, GOOD_CLOSE.replace('::do_thing', '::do_thin')), /`do_thin`, which .* does not contain/);
  assertFinding(await msgsOf(t, GOOD_CLOSE.replace('lib.rs::do_thing', 'lib.rs')), /shipped is `<path>::<symbol>`/);
});

test('the close line: a pin that names a missing test fails', async (t) => {
  assertFinding(await msgsOf(t, GOOD_CLOSE.replace('pinned_test', 'no_such_test')),
    /pin names test `no_such_test`, which no `#\[test\] fn no_such_test` under crates\/demo\/ defines/);
  // a test is a fn under a test attribute: not a doc comment, not a plain fn, not the shipped fn itself
  for (const name of ['documented_test', 'helper_test', 'do_thing']) {
    assertFinding(await msgsOf(t, GOOD_CLOSE.replace('pinned_test', name)), new RegExp(`pin names test \`${name}\`, which no`));
  }
  assertFinding(await msgsOf(t, GOOD_CLOSE.replace('pin demo::', 'pin nocrate::')), /pin names crate nocrate, which has no crates\/nocrate\//);
  // `.` and `..` name no crate: in the working tree crates/.. is the whole tree (an untracked item reads there)
  for (const dots of ['.', '..']) {
    const { msgs } = await closeRun(t, { ...WORKED, ...TREE }, [(git, dir) => write(dir, CLOSED, closedItem(GOOD_CLOSE.replace('pin demo::', `pin ${dots}::`)))]);
    assertFinding(msgs, new RegExp(`pin names crate ${dots.replaceAll('.', '\\.')}, which is not a crate name`));
  }
  assertFinding(await msgsOf(t, GOOD_CLOSE.replace('pin demo::pinned_test', 'pin tools/demo/demo.test.mjs::a case nobody wrote')),
    /pin names `a case nobody wrote`, which tools\/demo\/demo\.test\.mjs does not contain/);
  // the file holds the test's name as a word: a prefix of a longer name is not it
  assertFinding(await msgsOf(t, GOOD_CLOSE.replace('pin demo::pinned_test', 'pin tools/demo/demo.test.mjs::the demo case hold')),
    /pin names `the demo case hold`, which tools\/demo\/demo\.test\.mjs does not contain/);
});

test('the close line: the path ends at the first ::, and a path-qualified name is refused as one', async (t) => {
  assertFinding(await msgsOf(t, GOOD_CLOSE.replace('lib.rs::do_thing', 'lib.rs::Demo::do_thing')),
    /06-formed\.md:\d+: shipped names `Demo::do_thing`, a path-qualified symbol, which is not supported/);
  assertFinding(await msgsOf(t, GOOD_CLOSE.replace('pin demo::pinned_test', 'pin demo::tests::pinned_test')),
    /06-formed\.md:\d+: pin names test `tests::pinned_test`, a path-qualified test, which is not supported/);
});

test('the close line: run is a panoptest run id, its verdict and its counts', async (t) => {
  for (const bad of ['run-1 MET 1/1', `${RUN} PASSED 1/1`, `${RUN} MET 1`]) {
    assertFinding(await msgsOf(t, GOOD_CLOSE.replace(`run ${RUN} MET 1/1`, `run ${bad}`)), /run is `<run id> <MET\|VIOLATED>\[ <passed>\/<failed>\]`/);
  }
});

// a fix no test can pin by design (a build setting): `pin none <reason>` with `run none` (rr-tracker-nopin-1)
const NO_PIN = 'pin none a build setting changes how long the tests take, not their verdict; run none';
const noPin = (close) => close.replace(`pin demo::pinned_test; run ${RUN} MET 1/1`, NO_PIN);

test('the close line: pin none with run none closes a fix no test can pin', async (t) => {
  assert.deepEqual(await msgsOf(t, noPin(GOOD_CLOSE)), []);
  // a setting in a file that is not Rust: shipped names the file and the word it holds, as for any symbol
  const files = {
    ...closed(noPin(GOOD_CLOSE).replace('crates/demo/src/lib.rs::do_thing', 'Cargo.toml::profile.dev.package.curve25519-dalek')),
    'Cargo.toml': '[profile.dev.package.curve25519-dalek]\nopt-level = 2\n',
  };
  assert.deepEqual((await closeRun(t, files)).msgs, []);
});

test('the close line: pin none takes a reason, and goes only with run none and no record', async (t) => {
  assertFinding(await msgsOf(t, noPin(GOOD_CLOSE).replace(/pin none [^;]*;/, 'pin none;')),
    /06-formed\.md:\d+: pin none takes the reason no test can pin the fix: `pin none <reason>`/);
  assertFinding(await msgsOf(t, noPin(GOOD_CLOSE).replace('run none', `run ${RUN} MET 1/1`)),
    /pin none goes only with `run none`: no run proves a pin that does not exist \(got `run 20261206-120000Z-1-000000 MET 1\/1`\)/);
  const pinnedNoRun = await msgsOf(t, GOOD_CLOSE.replace(`run ${RUN} MET 1/1`, 'run none'));
  assertFinding(pinnedNoRun, /run none goes only with `pin none <reason>`: a pinned fix cites the run that proved its pin \(got `pin demo::pinned_test`\)/);
  assert.equal(pinnedNoRun.length, 1, pinnedNoRun.join('\n'));
  assertFinding(await msgsOf(t, noPin(GOOD_CLOSE).replace('; applies when', '; record T99; applies when')),
    /record names the record that holds the run: with `run none` there is no run, so no record/);
});

test('the close line: a pin or run that only starts like none reads as it does today', async (t) => {
  // a crate named none is a crate pin
  assertFinding(await msgsOf(t, GOOD_CLOSE.replace('pin demo::', 'pin none::')), /pin names crate none, which has no crates\/none\//);
  assertFinding(await msgsOf(t, GOOD_CLOSE.replace('pin demo::pinned_test', 'pin None no test can pin it')), /pin is `<crate or path>::<test>`/);
  for (const bad of ['none MET 1/1', 'None']) {
    assertFinding(await msgsOf(t, GOOD_CLOSE.replace(`run ${RUN} MET 1/1`, `run ${bad}`)), /run is `<run id> <MET\|VIOLATED>\[ <passed>\/<failed>\]`/);
  }
});

test('the close line: a named record is registered and holds the run', async (t) => {
  assertFinding(await msgsOf(t, GOOD_CLOSE.replace('; applies when', '; record T98; applies when')), /record T98 is registered in no results directory/);
  const other = GOOD_CLOSE.replace(RUN, '20261206-120001Z-2-000000').replace('; applies when', '; record T99; applies when');
  assertFinding(await msgsOf(t, other),
    /run 20261206-120001Z-2-000000 is not in record T99's verdicts \(docs\/prds\/release-readiness\/results\/transcripts\/T99\/evidence\/verdicts\.jsonl\)/);
});

test('the close line: every path is in the repository, never absolute or through ..', async (t) => {
  for (const [from, to] of [['shipped crates/demo/src/lib.rs::', 'shipped ../demo/src/lib.rs::'], ['shipped crates/demo/src/lib.rs::', 'shipped /etc/hosts::'],
    ['pin demo::pinned_test', 'pin tools/../tools/demo/demo.test.mjs::the demo case holds']]) {
    // untracked, so it resolves in the working tree, where `..` would read outside the repository
    const { msgs } = await closeRun(t, { ...WORKED, ...TREE }, [(git, dir) => write(dir, CLOSED, closedItem(GOOD_CLOSE.replace(from, to)))]);
    assertFinding(msgs, /names \S+, which is absolute or goes through `\.\.`: a path in the repository/);
  }
});

test('the close line and the Filed check read this tree\'s own repository, never one git walks up to', async (t) => {
  const { dir } = await closeRun(t, closed(GOOD_CLOSE));
  const sub = path.join(dir, 'docs');
  const mod = await import(`${pathToFileURL(path.join(dir, 'tools/tracker/tracker.mjs')).href}?${Math.random()}`);
  const findings = [];
  const { owed } = await mod.lintCorpora([]);
  mod.lintCloseLines(owed, findings, sub);
  assertFinding(findings.map((f) => f.msg), /the close-line check needs this repository's full git history: git reads the repository at .*, not this tree's own/);
  assert.throws(() => mod.readFilings(sub), /git reads the repository at .*, not this tree's own/);
});

test('the close line: counts are the record\'s when it holds them, and absent when it holds none', async (t) => {
  const rec = GOOD_CLOSE.replace('; applies when', '; record T99; applies when');
  const ver = 'docs/prds/release-readiness/results/transcripts/T99/evidence/verdicts.jsonl';
  // the record holds counts: a close line without them is a finding
  assertFinding(await msgsOf(t, rec.replace('MET 1/1', 'MET')), /reads MET 1\/1 in record T99's verdicts .*, not MET$/);
  // the record holds none (a weak-evidence run's `"counts":{}`): written without counts it is clean, with any it is a finding
  const none = `${JSON.stringify({ id: RUN, show: { verdict: { kind: 'met', evidence: 'weak', counts: {} } } })}\n`;
  assert.deepEqual((await closeRun(t, { ...closed(rec.replace('MET 1/1', 'MET')), [ver]: none })).msgs, []);
  assertFinding((await closeRun(t, { ...closed(rec.replace('MET 1/1', 'MET 0/0')), [ver]: none })).msgs,
    /reads MET in record T99's verdicts .*, not MET 0\/0/);
});

test('the close line: a named record\'s verdict and counts are the run\'s', async (t) => {
  const rec = GOOD_CLOSE.replace('; applies when', '; record T99; applies when');
  assertFinding(await msgsOf(t, rec.replace('MET 1/1', 'VIOLATED 1/1')), new RegExp(`run ${RUN} reads MET 1/1 in record T99's verdicts .*, not VIOLATED 1/1`));
  assertFinding(await msgsOf(t, rec.replace('MET 1/1', 'MET 5/0')), /reads MET 1\/1 in record T99's verdicts .*, not MET 5\/0/);
});

test('the close line: a record\'s meta line is read as a show line is', async (t) => {
  const ver = 'docs/prds/release-readiness/results/transcripts/T99/evidence/verdicts.jsonl';
  const meta = `${JSON.stringify({ id: RUN, meta: { verdict: { kind: 'met', counts: { tests: { passed: 1, failed: 1, run: 2 } } } } })}\n`;
  const rec = GOOD_CLOSE.replace('; applies when', '; record T99; applies when');
  assert.deepEqual((await closeRun(t, { ...closed(rec), [ver]: meta })).msgs, []);
  assertFinding((await closeRun(t, { ...closed(rec.replace('MET 1/1', 'MET 2/0')), [ver]: meta })).msgs,
    /reads MET 1\/1 in record T99's verdicts .*, not MET 2\/0/);
});

test('the close line: a malformed registry or verdicts line is a finding, never a crash', async (t) => {
  const rec = GOOD_CLOSE.replace('; applies when', '; record T99; applies when');
  const reg = 'docs/prds/release-readiness/results/evidence-registry.json';
  const ver = 'docs/prds/release-readiness/results/transcripts/T99/evidence/verdicts.jsonl';
  assertFinding((await closeRun(t, { ...closed(rec), [reg]: '{ "records": \n' })).msgs,
    /06-formed\.md:\d+: docs\/prds\/release-readiness\/results\/evidence-registry\.json does not parse in the tree of [0-9a-f]{12}/);
  const { msgs } = await closeRun(t, { ...closed(rec), [ver]: `not json\n${TREE[ver]}` });
  assertFinding(msgs, /06-formed\.md:\d+: docs\/prds\/release-readiness\/results\/transcripts\/T99\/evidence\/verdicts\.jsonl does not parse/);
  assert.ok(!msgs.some((m) => /is not in record T99/.test(m)), msgs.join('\n'));
});

test('the close line: an unreadable file is a finding on its item, never a crash that hides the rest', { skip: process.platform === 'win32' && 'a mode-000 file is readable on Windows' }, async (t) => {
  // a read probe: where a mode-000 file still reads (root, or CAP_DAC_OVERRIDE in a container), no read can fail
  const probe = mkdtempSync(path.join(tmpdir(), 'tracker-close-probe-'));
  t.after(() => rmSync(probe, { recursive: true, force: true }));
  writeFileSync(path.join(probe, 'locked'), '');
  chmodSync(path.join(probe, 'locked'), 0o000);
  try {
    readFileSync(path.join(probe, 'locked'));
    t.skip('a mode-000 file is readable here (root, or CAP_DAC_OVERRIDE)');
    return;
  } catch {
    // unreadable, as the case needs
  }
  // a *.rs file no one may read, in the working tree: the pin's search reads it, and the read fails (a link is
  // never read, so the file is a plain one)
  const { msgs } = await closeRun(t, { ...WORKED, ...TREE }, [(git, dir) => {
    write(dir, 'crates/demo/src/locked.rs', '// no test here\n');
    chmodSync(path.join(dir, 'crates/demo/src/locked.rs'), 0o000);
    write(dir, CLOSED, closedItem(GOOD_CLOSE.replace('pinned_test', 'no_such_test')));
  }]);
  assertFinding(msgs, /06-formed\.md:\d+: the close line could not be checked: EACCES/);
});

test('the close line: a .rs name git would C-quote is read as it is', { skip: process.platform === 'win32' && 'a " is not a Windows file name' }, async (t) => {
  const odd = 'crates/demo/src/we"ird.rs';
  const files = { ...closed(GOOD_CLOSE.replace('pinned_test', 'oddly_named_test')), [odd]: '#[test]\nfn oddly_named_test() {}\n' };
  assert.deepEqual((await closeRun(t, files)).msgs, []);
});

test('the close line: a symlink, or a path through one, is not a file in either tree', { skip: process.platform === 'win32' && 'a symlink needs a privilege on Windows' }, async (t) => {
  // committed: a link's blob is its target text, here one that holds the symbol, and one that reads as a test
  const committed = await closeRun(t, { ...WORKED, ...TREE }, [(git, dir) => {
    symlinkSync('do_thing', path.join(dir, 'crates/demo/src/link.rs'));
    symlinkSync('#[test]\nfn link_test() {}', path.join(dir, 'crates/demo/src/odd.rs'));
    write(dir, CLOSED, closedItem(GOOD_CLOSE.replace('lib.rs::do_thing', 'link.rs::do_thing').replace('pinned_test', 'link_test')));
    git(['add', '.']);
    git(['commit', '-q', '-m', 'close 06'], '2026-12-07T12:00:00Z');
  }]);
  assertFinding(committed.msgs, /06-formed\.md:\d+: shipped names crates\/demo\/src\/link\.rs, which is not a file in the tree of [0-9a-f]{12}/);
  assertFinding(committed.msgs, /06-formed\.md:\d+: pin names test `link_test`, which no `#\[test\] fn link_test` under crates\/demo\/ defines in the tree of [0-9a-f]{12}/);
  // in the working tree: a link to a file outside that holds the symbol and the test, and a path through a dir link
  const outside = mkdtempSync(path.join(tmpdir(), 'tracker-close-outside-'));
  t.after(() => rmSync(outside, { recursive: true, force: true }));
  writeFileSync(path.join(outside, 'far.rs'), '#[test]\nfn far_test() {}\npub fn do_thing() {}\n');
  const linked = await closeRun(t, { ...WORKED, ...TREE }, [(git, dir) => {
    symlinkSync(path.join(outside, 'far.rs'), path.join(dir, 'crates/demo/src/far.rs'));
    symlinkSync(outside, path.join(dir, 'crates/demo/via'));
    write(dir, CLOSED, closedItem(GOOD_CLOSE.replace('lib.rs::do_thing', 'far.rs::do_thing').replace('pinned_test', 'far_test')));
  }]);
  assertFinding(linked.msgs, /06-formed\.md:\d+: shipped names crates\/demo\/src\/far\.rs, which is not a file in the working tree/);
  assertFinding(linked.msgs, /06-formed\.md:\d+: pin names test `far_test`, which no `#\[test\] fn far_test` under crates\/demo\/ defines in the working tree/);
  const through = await closeRun(t, { ...WORKED, ...TREE }, [(git, dir) => {
    symlinkSync(outside, path.join(dir, 'crates/demo/via'));
    write(dir, CLOSED, closedItem(GOOD_CLOSE.replace('src/lib.rs::do_thing', 'via/far.rs::do_thing')));
  }]);
  assertFinding(through.msgs, /06-formed\.md:\d+: shipped names crates\/demo\/via\/far\.rs, which is not a file in the working tree/);
  // a dangling link: a finding on the item, never a crash
  const dangling = await closeRun(t, { ...WORKED, ...TREE }, [(git, dir) => {
    symlinkSync(path.join(dir, 'no-such-target.rs'), path.join(dir, 'crates/demo/src/dangling.rs'));
    write(dir, CLOSED, closedItem(GOOD_CLOSE.replace('lib.rs::do_thing', 'dangling.rs::do_thing').replace('pinned_test', 'no_such_test')));
  }]);
  assertFinding(dangling.msgs, /06-formed\.md:\d+: shipped names crates\/demo\/src\/dangling\.rs, which is not a file in the working tree/);
  assertFinding(dangling.msgs, /06-formed\.md:\d+: pin names test `no_such_test`, which no `#\[test\] fn no_such_test` under crates\/demo\/ defines in the working tree/);
  assert.ok(!dangling.msgs.some((m) => /could not be checked/.test(m)), dangling.msgs.join('\n'));
});

test('the close line check takes no optional lock: its git status never rewrites the index', async (t) => {
  // an inherited GIT_OPTIONAL_LOCKS=0 would do the flag's work, and hide its absence
  delete process.env.GIT_OPTIONAL_LOCKS;
  let before;
  const { dir } = await closeRun(t, closed(GOOD_CLOSE), [(git, dir) => {
    // a stat-only change: the content is the commit's, so a status that may lock refreshes the entry and writes
    const past = new Date('2026-12-01T00:00:00Z');
    utimesSync(path.join(dir, CLOSED), past, past);
    before = readFileSync(path.join(dir, '.git/index'));
  }]);
  assert.ok(readFileSync(path.join(dir, '.git/index')).equals(before), 'the close-line check rewrote the index');
});

test('the close line: a failing test search is linear, so a long comment run cannot hang the lint', () => {
  // run in a child under a timeout, so a search that backtracks fails this test instead of hanging the suite
  const code = `import { closeLineFindings } from ${JSON.stringify(pathToFileURL(trackerSource).href)};
const run = (name) => {
  const src = 'mod tests {\\n    #[test]\\n' + '    // a note about the test\\n'.repeat(40) + '    fn ' + name + '() {}\\n}\\n';
  const tree = { label: 'mem', isFile: () => true, isDir: (r) => r === 'crates/demo', read: () => src, rsUnder: () => ['crates/demo/src/lib.rs'], rsHolding: () => ['crates/demo/src/lib.rs'] };
  return closeLineFindings('shipped crates/demo/src/lib.rs::tests; deviation none; pin demo::pinned_test; run ${RUN} MET; applies when always', tree);
};
console.log(JSON.stringify({ pinned: run('pinned_test'), other: run('other_test') }));`;
  const r = spawnSync(process.execPath, ['--input-type=module', '-e', code], { encoding: 'utf8', timeout: 10_000 });
  assert.equal(r.signal, null, `the search ran past 10 s and was killed (${r.signal})`);
  assert.equal(r.status, 0, r.stderr);
  const got = JSON.parse(r.stdout);
  assert.deepEqual(got.pinned, []);
  assert.deepEqual(got.other, ['pin names test `pinned_test`, which no `#[test] fn pinned_test` under crates/demo/ defines in mem']);
});

test('the close line: a log.showSignature config does not change the commit it resolves at', async (t) => {
  const key = path.join(mkdtempSync(path.join(tmpdir(), 'tracker-close-key-')), 'k');
  t.after(() => rmSync(path.dirname(key), { recursive: true, force: true }));
  execFileSync('ssh-keygen', ['-q', '-t', 'ed25519', '-N', '', '-f', key], { stdio: 'pipe' });
  const { msgs } = await closeRun(t, { ...WORKED, ...TREE }, [(git, dir) => {
    for (const [k, v] of [['gpg.format', 'ssh'], ['user.signingkey', key], ['log.showSignature', 'true']]) git(['config', k, v]);
    write(dir, CLOSED, closedItem(GOOD_CLOSE));
    git(['add', CLOSED]);
    git(['commit', '-q', '-S', '-m', 'close 06'], '2026-12-07T12:00:00Z');
    assert.match(git(['log', '-1', '--format=%H', '--', CLOSED]), /^(?![0-9a-f]{40}$)/, 'the config prints more than the hash');
  }]);
  assert.deepEqual(msgs.filter((m) => m.startsWith(CLOSED)), []);
});

test('the close line binds only items filed from the form date', async (t) => {
  assert.deepEqual(await msgsOf(t, 'the race closed; pinned by a test', '2026-12-05'), []);
});

const renameThing = (git, dir) => {
  write(dir, 'crates/demo/src/lib.rs', TREE['crates/demo/src/lib.rs'].replace('do_thing', 'done_thing'));
  git(['commit', '-q', '-am', 'rename do_thing'], '2026-12-07T12:00:00Z');
};

test('the close line resolves at the item\'s commit: a later rename leaves a closed item clean', async (t) => {
  assert.deepEqual((await closeRun(t, closed(GOOD_CLOSE), [renameThing])).msgs, []);
  // an item committed after the rename, naming the old symbol, is read at its own commit and fails
  const late = { ...WORKED, ...TREE };
  const { msgs } = await closeRun(t, late, [renameThing, (git, dir) => {
    write(dir, CLOSED, closedItem(GOOD_CLOSE));
    git(['add', CLOSED]);
    git(['commit', '-q', '-m', 'close 06'], '2026-12-08T12:00:00Z');
  }]);
  assertFinding(msgs, /shipped names `do_thing`, which crates\/demo\/src\/lib\.rs does not contain in the tree of [0-9a-f]{12}/);
});

test('the close line resolves in the working tree while the item is modified or untracked', async (t) => {
  const edited = await closeRun(t, closed(GOOD_CLOSE), [renameThing, (git, dir) => {
    write(dir, CLOSED, closedItem(GOOD_CLOSE.replace('applies when always', 'applies when the mesh is on')));
  }]);
  assertFinding(edited.msgs, /shipped names `do_thing`, which crates\/demo\/src\/lib\.rs does not contain in the working tree/);
  const untracked = await closeRun(t, { ...WORKED, ...TREE }, [(git, dir) => write(dir, CLOSED, closedItem(GOOD_CLOSE.replace('do_thing', 'not_yet_written')))]);
  assertFinding(untracked.msgs, /`not_yet_written`, which .* does not contain in the working tree/);
});

test('the close line needs the full history: a shallow clone or a tree without git is a finding', async (t) => {
  const bare = await closeRun(t, closed(GOOD_CLOSE), [], { noGit: true });
  assertFinding(bare.msgs, /the close-line check needs this repository's full git history/);
  const { dir } = await closeRun(t, closed(GOOD_CLOSE), [(git) => git(['commit', '-q', '--allow-empty', '-m', 'two'], '2026-12-07T12:00:00Z')]);
  const shallow = mkdtempSync(path.join(tmpdir(), 'tracker-close-shallow-'));
  t.after(() => rmSync(shallow, { recursive: true, force: true }));
  // hermetic: no inherited global config, hooks or template reach the fixture clone
  execFileSync('git', ['clone', '-q', '--template=', '--depth', '1', pathToFileURL(dir).href, shallow], { env: gitEnv, stdio: 'pipe' });
  const mod = await import(`${pathToFileURL(path.join(dir, 'tools/tracker/tracker.mjs')).href}?${Math.random()}`);
  const findings = [];
  const { owed } = await mod.lintCorpora([]);
  mod.lintCloseLines(owed, findings, shallow);
  assertFinding(findings.map((f) => f.msg), /full git history: this clone is shallow/);
});

test('the close line and the Filed check know this tree by identity, so another spelling of its path is still it', async (t) => {
  const { dir } = await closeRun(t, closed(GOOD_CLOSE));
  const base = path.basename(dir);
  const other = path.join(path.dirname(dir), base === base.toUpperCase() ? base.toLowerCase() : base.toUpperCase());
  if (other === dir || !existsSync(other)) return t.skip('a case-sensitive file system: the path has one spelling');
  const mod = await import(`${pathToFileURL(path.join(dir, 'tools/tracker/tracker.mjs')).href}?${Math.random()}`);
  const findings = [];
  const { owed } = await mod.lintCorpora([]);
  mod.lintCloseLines(owed, findings, other);
  assert.deepEqual(findings.map((f) => f.msg), []);
  assert.doesNotThrow(() => mod.readFilings(other));
});

test('the close line: a test under target or a dot-directory is read in neither tree', async (t) => {
  const hidden = {
    'crates/demo/.fixtures/t.rs': '#[test]\nfn dot_dir_test() {}\n',
    'crates/demo/target/t.rs': '#[test]\nfn target_dir_test() {}\n',
  };
  for (const name of ['dot_dir_test', 'target_dir_test']) {
    const missing = new RegExp(`pin names test \`${name}\`, which no \`#\\[test\\] fn ${name}\` under crates/demo/ defines in (the tree of [0-9a-f]{12}|the working tree)`);
    // committed and unchanged: read in the tree of its commit
    const committed = await closeRun(t, { ...closed(GOOD_CLOSE.replace('pinned_test', name)), ...hidden });
    assertFinding(committed.msgs, missing);
    assert.ok(committed.msgs.some((m) => /in the tree of/.test(m)), committed.msgs.join('\n'));
    // edited: read in the working tree, with the same result
    const edited = await closeRun(t, { ...closed(GOOD_CLOSE.replace('pinned_test', name)), ...hidden },
      [(git, dir) => write(dir, CLOSED, `${readFileSync(path.join(dir, CLOSED), 'utf8')}\n`)]);
    assertFinding(edited.msgs, missing);
    assert.ok(edited.msgs.some((m) => /in the working tree/.test(m)), edited.msgs.join('\n'));
  }
});

test('the close line: at a commit, the pin search reads only the .rs files that hold the test name', async (t) => {
  const others = Object.fromEntries(['a', 'b', 'c'].map((n) => [`crates/demo/src/${n}.rs`, 'fn other() {}\n']));
  const { dir, git } = await closeRun(t, { ...closed(GOOD_CLOSE), ...others });
  const mod = await import(`${pathToFileURL(path.join(dir, 'tools/tracker/tracker.mjs')).href}?${Math.random()}`);
  const sha = git(['rev-parse', 'HEAD']).trim();
  for (const [close, found] of [[GOOD_CLOSE, true], [GOOD_CLOSE.replace('pinned_test', 'no_such_test'), false]]) {
    const tree = mod.commitTree(sha, dir);
    const seen = new Set();
    const read = tree.read;
    tree.read = (rel) => {
      seen.add(rel);
      return read(rel);
    };
    const msgs = mod.closeLineFindings(close, tree);
    assert.equal(msgs.some((m) => /no `#\[test\] fn/.test(m)), !found, msgs.join('\n'));
    // lib.rs is read for shipped's symbol, and for the pin only where it holds the name; a.rs to c.rs never
    assert.deepEqual([...seen].filter((r) => r.endsWith('.rs')).sort(), ['crates/demo/src/lib.rs']);
  }
});

test('the close line reads the results directories from tools/evidence/scopes.mjs, the list evidence.mjs reads', async (t) => {
  const extra = 'docs/prds/extra/results';
  const files = {
    ...closed(GOOD_CLOSE.replace('; applies when', '; record T98; applies when')),
    'tools/evidence/scopes.mjs': `export const SCOPES = ['docs/prds/gortyn/results', 'docs/prds/release-readiness/results', '${extra}'];\n`,
    [`${extra}/evidence-registry.json`]: '{ "records": { "T98": {} } }\n',
    [`${extra}/transcripts/T98/evidence/verdicts.jsonl`]:
      `${JSON.stringify({ id: RUN, show: { verdict: { kind: 'met', counts: { tests: { passed: 1, failed: 1, run: 2 } } } } })}\n`,
  };
  assert.deepEqual((await closeRun(t, files)).msgs, []);
  // and evidence.mjs reads the same module: its validate names a directory listed only there
  const dir = mkdtempSync(path.join(tmpdir(), 'tracker-scopes-evidence-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  write(dir, 'tools/evidence/scopes.mjs', `export const SCOPES = ['${extra}'];\n`);
  copyFileSync(path.join(here, '..', 'evidence', 'evidence.mjs'), path.join(dir, 'tools/evidence/evidence.mjs'));
  write(dir, `${extra}/evidence-registry.json`, '{ "file": "x.md", "id_pattern": "x", "require_registered": "^T\\\\d+\\\\.jsonl$", "records": {} }\n');
  const git = gitIn(dir);
  git(['init', '-q', '-b', 'main']);
  git(['add', '.']);
  git(['commit', '-q', '-m', 'base'], '2026-12-06T12:00:00Z');
  const r = spawnSync(process.execPath, ['tools/evidence/evidence.mjs', 'validate'], { cwd: dir, env: gitEnv, encoding: 'utf8' });
  assert.equal(r.status, 0, r.stderr);
  assert.ok(r.stdout.includes(`every registered record under ${extra} agrees`), r.stdout);
});

test('the close line: each tree\'s rsHolding keeps the files holding the word, called detached as well', async (t) => {
  const others = Object.fromEntries(['a', 'b'].map((n) => [`crates/demo/src/${n}.rs`, 'fn other() {}\n']));
  const { dir, git } = await closeRun(t, { ...closed(GOOD_CLOSE), ...others });
  const mod = await import(`${pathToFileURL(path.join(dir, 'tools/tracker/tracker.mjs')).href}?${Math.random()}`);
  for (const tree of [mod.workingTree(dir), mod.commitTree(git(['rev-parse', 'HEAD']).trim(), dir)]) {
    const { rsHolding } = tree;
    assert.deepEqual(rsHolding('crates/demo', 'pinned_test'), ['crates/demo/src/lib.rs'], tree.label);
    assert.deepEqual(rsHolding('crates/demo', 'no_such_test'), [], tree.label);
  }
});

test('the own-repository check: on a file system with no inode numbers, it compares canonical paths', async (t) => {
  const { dir } = await closeRun(t, closed(GOOD_CLOSE));
  const mod = await import(`${pathToFileURL(path.join(dir, 'tools/tracker/tracker.mjs')).href}?${Math.random()}`);
  const noInodes = () => ({ dev: 1n, ino: 0n });
  const sub = path.join(dir, 'docs');
  // git names the outer tree while the lint runs in docs/: every stat reads ino 0, so identity cannot tell them apart
  assert.throws(() => mod.ownRepository(() => `${dir}\n`, sub, noInodes), /git reads the repository at .*, not this tree's own/);
  assert.doesNotThrow(() => mod.ownRepository(() => `${dir}\n`, dir, noInodes));
});

// The throwaway repos hold none of the fixture suites, so each suite that lint starts is a finding.
test('lint --no-fixtures skips the fixture suites and says so; another option is refused', async (t) => {
  const { dir } = await lint(t);
  const { dir: clean } = await lint(t, { files: {}, phase: null });
  for (const d of [dir, clean]) {
    for (const rel of ['CLAUDE.md', 'CHANGELOG.md', 'docs/decisions/rulings.md', 'changelog.d/README.md']) write(d, rel, '# A file lint reads\n');
    gitIn(d)(['init', '-q', '-b', 'main']);
  }
  write(clean, 'CLAUDE.md', '## Normative invariants (checklist)\n');
  write(clean, 'CHANGELOG.md', '## 0.29.0 — 2026-10-01\n');
  const cliIn = (cwd, ...args) => {
    // Without NODE_TEST_CONTEXT, which could make the suites' own `node --test` run nothing and pass.
    const env = { ...process.env, NODE_TEST_CONTEXT: undefined };
    const r = spawnSync('node', ['tools/tracker/tracker.mjs', 'lint', ...args], { cwd, encoding: 'utf8', env });
    return { ...r, failed: r.stderr.match(/fixtures failed/g)?.length ?? 0 };
  };
  const cli = (...args) => cliIn(dir, ...args);
  const full = cli();
  assert.equal(full.failed, 7);
  assert.doesNotMatch(full.stdout, /SKIPPED/);
  const quick = cli('--no-fixtures');
  assert.equal(quick.failed, 0);
  assert.match(quick.stderr, /tracker lint: \d+ finding/); // the documents were read
  assert.match(quick.stdout, /^tracker fixtures: SKIPPED \(--no-fixtures\)/m);
  // Only a run with no finding reaches the OK lines, so only there can the fixtures' one be missing.
  const green = cliIn(clean, '--no-fixtures');
  assert.equal(green.status, 0, green.stderr);
  assert.match(green.stdout, /^tracker lint: OK /m);
  assert.match(green.stdout, /\ntracker fixtures: SKIPPED \(--no-fixtures\).*\n$/); // the last line, where a full run says OK
  assert.doesNotMatch(green.stdout, /fixtures: OK/);
  const typo = cli('--no-fixture');
  assert.equal(typo.status, 1);
  assert.equal(typo.stdout, '');
  assert.equal(typo.stderr, 'tracker lint: unknown option --no-fixture (usage: lint [--no-fixtures])\n');
});
