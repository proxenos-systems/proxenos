// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
// The phase-owed corpus (tools/tracker/README.md "Phase-owed items"): each case
// builds a throwaway repo holding a copy of tracker.mjs, regenerates the
// indexes with the real `index` command, then imports that copy's
// `lintCorpora` (REPO_ROOT follows the file) and checks the findings. The
// worked example walks one item through each fate, the promotion included.
// TRACKER_SOURCE can point at a spliced tracker.mjs for discrimination.
import { execFileSync, spawnSync } from 'node:child_process';
import { copyFileSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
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

function item(nn, status, fate = '', { body = 'The gap, its bounds, and the candidate fixes.\n', because = 'second-opinion', title = `Item ${nn}` } = {}) {
  return `# owed/gortyn/phase-8/${nn} — ${title}\n\n> **Status:** ${status}\n> **Kind:** defect\n> **Severity:** minor\n` +
    `> **Owed-because:** ${because}\n> **Filed:** 2026-10-17 — the phase-8 security round, finding F3\n${fate}\n${body}`;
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

test('names: 2-digit IDs only, the H1 matches the filename and the dir', async (t) => {
  const files = {
    [`${P8}/100-big.md`]: item('100', 'Owed'),
    [`${P8}/07-x.md`]: item('08', 'Owed'),
    [`${P8}/09-y.md`]: item('09', 'Owed').replace('owed/gortyn/phase-8/09', 'owed/gortyn/phase-7/09'),
    'docs/prds/gortyn/owed/Phase_9/README.md': '# x\n',
    'docs/prds/gortyn/owed/phase-8-capstone/README.md': '# x\n',
    'docs/prds/release-readiness/owed/phase-1/README.md': '# x\n',
    'docs/prds/byzantion/owed/t8/README.md': '# x\n',
  };
  const { msgs } = await lint(t, { files });
  assertFinding(msgs, /100-big\.md:0: filename must match NN-<lower-kebab-slug>\.md \(2-digit/);
  assertFinding(msgs, /07-x\.md:1: H1 number 08 does not match filename number 07/);
  assertFinding(msgs, /09-y\.md:1: first content line must be `# owed\/gortyn\/phase-8\/NN — Title`/);
  for (const dir of ['gortyn/owed/Phase_9', 'gortyn/owed/phase-8-capstone', 'release-readiness/owed/phase-1', 'byzantion/owed/t8']) {
    assertFinding(msgs, new RegExp(`${dir}:0: an owed dir is docs/prds/<track>/owed/phase-N/, or docs/prds/release-readiness/owed/tN/`));
  }
});

test('the index ceiling clamps at 99', async (t) => {
  const { dir, msgs } = await lint(t, { files: { [`${P8}/95-late.md`]: item('95', 'Owed') } });
  assert.deepEqual(msgs, []);
  const idx = readFileSync(path.join(dir, P8, 'README.md'), 'utf8');
  assert.match(idx, /phase-8\/99: unfiled -->\n\n<!-- tracker:index:end -->/);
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
