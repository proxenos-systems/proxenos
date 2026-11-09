// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Table tests for licences.mjs's pure rules (node --test tools/licences/).
// Each row is a package as the wrapper sees it after cargo-about: its own
// licence files, its metadata expression, and the texts the artifact would
// ship. The rows pin the cases rr-licence-texts-1 and -6 name.

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { ARTIFACTS, exceptionFindings, orGroups, unsupportedExpression, exceptionKey, expressionIds, featureFindings, findings, suggestEntry, treeFailure, isLicenceFile, nameIds, render, sourceLocation } from './licences.mjs';

const APACHE = 'Apache License Version 2.0, January 2004 ... canonical';
const MIT_CANON = 'MIT License Copyright (c) <year> <copyright holders> Permission is hereby granted';
const MIT_OWN = 'MIT License Copyright (c) 2019 Real Author Permission is hereby granted';
const BSD3_OWN = 'Copyright (c) 2020 Tailscale Inc & AUTHORS. Redistribution and use ... Neither the name';
const file = (rel, text) => ({ rel, name: rel.split('/').pop(), text });
const rules = (pkg, ex) => findings({ key: 'k@1', ...pkg }, ex).map((f) => f.rule).sort();

const ROWS = [
  {
    name: 'a dual crate shipping its own Apache file, emitted: clean',
    pkg: { expression: 'MIT OR Apache-2.0', files: [file('LICENSE-APACHE', APACHE), file('LICENSE-MIT', MIT_OWN)], emitted: [{ id: 'Apache-2.0', text: APACHE }] },
    want: [],
  },
  {
    name: 'canonical Apache standing in for an Apache-named file cargo-about missed: accepted (rr-licence-texts-6)',
    pkg: { expression: 'MIT OR Apache-2.0', files: [file('LICENSE-APACHE', `${APACHE} (no appendix)`), file('LICENSE-MIT', MIT_OWN)], emitted: [{ id: 'Apache-2.0', text: APACHE }] },
    want: [],
  },
  {
    name: 'canonical Apache for a crate with no licence file: accepted',
    pkg: { expression: 'MIT OR Apache-2.0', files: [], emitted: [{ id: 'Apache-2.0', text: APACHE }] },
    want: [],
  },
  {
    name: 'canonical MIT for a crate with no licence file: the copyright line is lost',
    pkg: { expression: 'MIT', files: [], emitted: [{ id: 'MIT', text: MIT_CANON }] },
    want: ['canonical-text'],
  },
  {
    name: 'canonical MIT standing in for the crate own MIT file',
    pkg: { expression: 'MIT', files: [file('LICENSE-MIT', MIT_OWN)], emitted: [{ id: 'MIT', text: MIT_CANON }] },
    want: ['canonical-text', 'unshipped-file'],
  },
  {
    name: 'the iroh 1.4.1 trap: only LICENSE-BSD3 beside "MIT OR Apache-2.0"',
    pkg: { expression: 'MIT OR Apache-2.0', files: [file('LICENSE-BSD3', BSD3_OWN)], emitted: [{ id: 'Apache-2.0', text: APACHE }] },
    want: ['canonical-text', 'undeclared-licence'],
  },
  {
    name: 'an extra licence file beside a full set (iroh with MIT and Apache files added)',
    pkg: { expression: 'MIT OR Apache-2.0', files: [file('LICENSE-APACHE', APACHE), file('LICENSE-MIT', MIT_OWN), file('LICENSE-BSD3', BSD3_OWN)], emitted: [{ id: 'Apache-2.0', text: APACHE }] },
    want: ['undeclared-licence'],
  },
  {
    name: 'a component-named file left unshipped (crossbeam-channel LICENSE-THIRD-PARTY)',
    pkg: { expression: 'MIT OR Apache-2.0', files: [file('LICENSE-APACHE', APACHE), file('LICENSE-THIRD-PARTY', 'Creative Commons Legal Code Attribution 3.0')], emitted: [{ id: 'Apache-2.0', text: APACHE }] },
    want: ['unshipped-file'],
  },
  {
    name: 'the unchosen half of an OR is rightly unshipped',
    pkg: { expression: 'MIT OR Apache-2.0', files: [file('LICENSE-APACHE', APACHE), file('LICENSE-MIT', MIT_OWN)], emitted: [{ id: 'Apache-2.0', text: APACHE }] },
    want: [],
  },
  {
    name: 'a file for a licence an AND requires, left without text, is unshipped (no OR to be the unchosen half of)',
    pkg: { expression: 'MIT AND BSD-3-Clause', files: [file('LICENSE-MIT', MIT_OWN), file('LICENSE-BSD3', BSD3_OWN)], emitted: [{ id: 'MIT', text: MIT_OWN }] },
    want: ['unshipped-file'],
  },
  {
    name: 'a mixed expression: the AND-required file left without text is unshipped, never "the unchosen half"',
    pkg: { expression: '(MIT OR Apache-2.0) AND BSD-3-Clause', files: [file('LICENSE-APACHE', APACHE), file('LICENSE-MIT', MIT_OWN), file('LICENSE-BSD3', BSD3_OWN)], emitted: [{ id: 'Apache-2.0', text: APACHE }] },
    want: ['unshipped-file'],
  },
  {
    name: 'a mixed expression: the unchosen OR member stays exempt when the AND part ships',
    pkg: { expression: '(MIT OR Apache-2.0) AND BSD-3-Clause', files: [file('LICENSE-APACHE', APACHE), file('LICENSE-MIT', MIT_OWN), file('LICENSE-BSD3', BSD3_OWN)], emitted: [{ id: 'Apache-2.0', text: APACHE }, { id: 'BSD-3-Clause', text: BSD3_OWN }] },
    want: [],
  },
  {
    name: 'a bare LICENSE-BSD that is the unchosen half of a three-way OR (zerocopy)',
    pkg: { expression: 'BSD-2-Clause OR Apache-2.0 OR MIT', files: [file('LICENSE-APACHE', APACHE), file('LICENSE-BSD', 'Redistribution and use ... BSD 2'), file('LICENSE-MIT', MIT_OWN)], emitted: [{ id: 'Apache-2.0', text: APACHE }] },
    want: [],
  },
  {
    name: 'an AND inside an OR group is refused (Rust side: the unchosen-half test cannot read it)',
    pkg: { expression: '(MIT AND BSD-3-Clause) OR ISC', files: [file('LICENSE-MIT', MIT_OWN), file('LICENSE-BSD3', BSD3_OWN)], emitted: [{ id: 'MIT', text: MIT_OWN }] },
    want: ['unsupported-expression'],
  },
  {
    name: 'AND and OR side by side without parentheses is refused',
    pkg: { expression: 'MIT AND BSD-3-Clause OR Apache-2.0', files: [], emitted: [{ id: 'Apache-2.0', text: APACHE }] },
    want: ['unsupported-expression'],
  },
  {
    name: 'a NOTICE file is never emitted by cargo-about',
    pkg: { expression: 'Apache-2.0', files: [file('LICENSE', APACHE), file('NOTICE', 'Foo Project Copyright 2024 Foo Corp')], emitted: [{ id: 'Apache-2.0', text: APACHE }] },
    want: ['notice-not-carried'],
  },
  {
    name: 'nothing to ship at all',
    pkg: { expression: 'MIT', files: [], emitted: [] },
    want: ['no-text'],
  },
  {
    name: 'a nested licence file is judged too (ring once_cell polyfill)',
    pkg: { expression: 'Apache-2.0 AND ISC', files: [file('LICENSE-BoringSSL', APACHE), file('LICENSE-other-bits', 'ISC own'), file('src/polyfill/once_cell/LICENSE-MIT', MIT_OWN)], emitted: [{ id: 'Apache-2.0', text: APACHE }, { id: 'ISC', text: 'ISC own' }] },
    want: ['undeclared-licence'],
  },
];

for (const row of ROWS) {
  test(row.name, () => assert.deepEqual(rules(row.pkg), row.want));
}

test('a waive clears exactly the named rule', () => {
  const pkg = ROWS.find((r) => r.name.startsWith('the iroh')).pkg;
  assert.deepEqual(rules(pkg, { waive: { 'undeclared-licence': { 'LICENSE-BSD3': 'shipped; NOTICE carries it' } } }), ['canonical-text']);
});

test('a waiver never covers a file it does not name', () => {
  const pkg = ROWS.find((r) => r.name.startsWith('a component-named')).pkg;
  const ex = { waive: { 'unshipped-file': { 'LICENSE-OTHER': 'a different file' } } };
  assert.deepEqual(rules(pkg, ex), ['unshipped-file']);
});

test('a checked-in text satisfies canonical-text for its id', () => {
  const pkg = { expression: 'MIT', files: [], emitted: [{ id: 'MIT', text: MIT_OWN, checkedIn: true }] };
  assert.deepEqual(rules(pkg), []);
});

test('licence file names', () => {
  for (const n of ['LICENSE', 'LICENSE-MIT', 'license', 'COPYING', 'UNLICENSE', 'NOTICE', 'LICENSE.txt', 'LICENSE-THIRD-PARTY', 'LICENSE_A2LLVM'])
    assert.ok(isLicenceFile(n), n);
  for (const n of ['LICENSE.spdx', 'copying.rs', 'license.yml', 'README.md', 'licensing.h'])
    assert.ok(!isLicenceFile(n), n);
});

test('the ids a file name points at', () => {
  const table = {
    'LICENSE-APACHE': ['Apache-2.0'],
    'LICENSE-APACHE-2.0': ['Apache-2.0'],
    LICENSE_A2: ['Apache-2.0'],
    LICENSE_A2LLVM: ['Apache-2.0 WITH LLVM-exception'],
    'LICENSE-MIT': ['MIT'],
    LICENSE_MIT: ['MIT'],
    'LICENSE-MIT0': ['MIT-0'],
    'LICENSE-BSD3': ['BSD-3-Clause'],
    'LICENSE-BSD': ['BSD-*'],
    'LICENSE-0BSD': ['0BSD'],
    'LICENSE-ZLIB': ['Zlib'],
    'LICENSE-BOOST': ['BSL-1.0'],
    'LICENSE-UNICODE': ['Unicode-3.0'],
    UNLICENSE: ['Unlicense'],
    LICENSE: [],
    COPYING: [],
    'LICENSE.template': [],
    'license-sample.txt': [],
    'LICENSE-MPL2': ['MPL-2.0'],
    'LICENSE-BSL': ['BSL-1.0'],
    'LICENSE-THIRD-PARTY': [],
  };
  for (const [n, want] of Object.entries(table)) assert.deepEqual(nameIds(n), want, n);
});

test('expression ids', () => {
  assert.deepEqual(expressionIds('MIT OR Apache-2.0'), ['MIT', 'Apache-2.0']);
  assert.deepEqual(expressionIds('MIT/Apache-2.0'), ['MIT', 'Apache-2.0']);
  assert.deepEqual(expressionIds('(MIT OR Apache-2.0) AND Unicode-3.0'), ['MIT', 'Apache-2.0', 'Unicode-3.0']);
  assert.deepEqual(expressionIds('Apache-2.0 WITH LLVM-exception OR MIT'), ['Apache-2.0 WITH LLVM-exception', 'MIT']);
  assert.deepEqual(expressionIds(undefined), []);
});

test('an MPL-2.0 package gets a "Source for" line at its exact version; others do not', () => {
  const pkgs = new Map([
    ['attohttpc@0.30.1', { key: 'attohttpc@0.30.1', label: 'attohttpc 0.30.1', name: 'attohttpc', version: '0.30.1', registry: 'crates.io', emitted: [{ id: 'MPL-2.0', text: 'Mozilla Public License Version 2.0' }] }],
    ['serde@1.0.0', { key: 'serde@1.0.0', label: 'serde 1.0.0', name: 'serde', version: '1.0.0', registry: 'crates.io', emitted: [{ id: 'Apache-2.0', text: APACHE }] }],
  ]);
  const out = render('proxd-linux', pkgs);
  assert.match(out, /^Source for attohttpc 0\.30\.1: https:\/\/crates\.io\/crates\/attohttpc\/0\.30\.1$/m);
  assert.doesNotMatch(out, /Source for serde/);
});

test('source locations: crates.io and npm at the exact version, none for a path crate', () => {
  assert.equal(sourceLocation({ registry: 'crates.io', name: 'selectors', version: '0.38.0' }), 'https://crates.io/crates/selectors/0.38.0');
  assert.equal(sourceLocation({ registry: 'npm', name: 'dompurify', version: '3.4.17' }), 'https://www.npmjs.com/package/dompurify/v/3.4.17');
  assert.equal(sourceLocation({ registry: null, name: 'p9', version: '0.3.2' }), null);
});

test('a feature-guarded exception fails once a named feature is on', () => {
  const ex = { features_off: ['sqlcipher', 'bundled-sqlcipher'] };
  assert.deepEqual(featureFindings('libsqlite3-sys@0.30.1', ex, new Set(['bundled', 'cc'])), []);
  assert.deepEqual(
    featureFindings('libsqlite3-sys@0.30.1', ex, new Set(['bundled', 'bundled-sqlcipher'])).map((f) => [f.rule, f.subject]),
    [['feature-on', 'bundled-sqlcipher']],
  );
});

test('a failed cargo tree is a skip only when the crate is outside the graph', () => {
  assert.equal(treeFailure('error: package ID specification `libdbus-sys@0.2.7` did not match any packages'), 'skip');
  assert.equal(treeFailure('error: failed to download `libdbus-sys v0.2.7`\nCaused by: attempting to make an HTTP request, but --offline was specified'), 'fail');
  assert.equal(treeFailure(''), 'fail');
});

const pinned = (sha) => ({ waive: { 'unshipped-file': { COPYING: { why: 'a pointer, no licence text', sha256: sha } } } });
const pointerPkg = (sha) => ({
  key: 'memchr@2.9.0', name: 'memchr', version: '2.9.0', registry: 'crates.io', expression: 'Unlicense OR MIT',
  files: [{ rel: 'COPYING', name: 'COPYING', text: 'see LICENSE-MIT', sha }, { rel: 'LICENSE-MIT', name: 'LICENSE-MIT', text: MIT_OWN, sha: 'm' }],
  emitted: [{ id: 'MIT', text: MIT_OWN }],
});

test('a file waiver survives a version bump while the file is byte-identical, and fails once it changes', () => {
  assert.deepEqual(rules(pointerPkg('aaa'), pinned('aaa')), []);
  assert.deepEqual(rules(pointerPkg('bbb'), pinned('aaa')), ['unshipped-file']);
  const ex = exceptionFindings('memchr@2.9.0', pinned('aaa'), '/nonexistent', pointerPkg('bbb'));
  assert.deepEqual(ex.map((f) => f.subject), ['COPYING']);
});

test('a file waiver must carry its sha256', () => {
  const ex = { waive: { 'unshipped-file': { COPYING: 'a pointer' } } };
  assert.equal(exceptionFindings('memchr@2.9.0', ex, '/nonexistent', pointerPkg('aaa')).length, 1);
});

test('a checked-in text is tied to its exact version', () => {
  const ex = { version: '1.0.0', texts: [] };
  ex.texts.push({ id: 'MIT', path: 'tools/licences/texts/prctl-1.0.0/LICENSE', sha256: 'x' });
  const atBump = exceptionFindings('prctl@1.0.1', ex, '/nonexistent', { version: '1.0.1' });
  assert.ok(atBump.some((f) => f.subject === 'version'));
  const atPin = exceptionFindings('prctl@1.0.0', ex, '/nonexistent', { version: '1.0.0' });
  assert.ok(!atPin.some((f) => f.subject === 'version'));
});

test('an exact name@version key overrides the name key', () => {
  const ex = { 'curve25519-dalek': {}, 'curve25519-dalek@4.1.3': {}, 'npm:svelte': {} };
  assert.equal(exceptionKey(ex, { name: 'curve25519-dalek', version: '4.1.3', registry: 'crates.io' }), 'curve25519-dalek@4.1.3');
  assert.equal(exceptionKey(ex, { name: 'curve25519-dalek', version: '5.0.0', registry: 'crates.io' }), 'curve25519-dalek');
  assert.equal(exceptionKey(ex, { name: 'svelte', version: '5.55.5', registry: 'npm' }), 'npm:svelte');
  assert.equal(exceptionKey(ex, { name: 'serde', version: '1.0.0', registry: 'crates.io' }), null);
});

test('a failure suggests the entry with every licence file\'s current sha256', () => {
  const hint = suggestEntry(pointerPkg('bbb'), pinned('aaa'), 'memchr');
  const entry = JSON.parse(`{${hint}}`).memchr;
  assert.equal(entry.waive['unshipped-file'].COPYING.sha256, 'bbb');
  assert.deepEqual(entry.files_now, { COPYING: 'bbb', 'LICENSE-MIT': 'm' });
});

test('a file waiver without its sha256, or for a file this version lacks, is named for what it is', () => {
  const noSha = { waive: { 'unshipped-file': { COPYING: { why: 'a pointer' } } } };
  assert.match(exceptionFindings('memchr@2.9.0', noSha, '/nonexistent', pointerPkg('aaa'))[0].detail, /no sha256/);
  const gone = { waive: { 'unshipped-file': { 'COPYING.old': { why: 'a pointer', sha256: 'aaa' } } } };
  assert.match(exceptionFindings('memchr@2.9.0', gone, '/nonexistent', pointerPkg('aaa'))[0].detail, /ships no such file/);
});

test('a bundle\'s licence file names the executables it covers', () => {
  const out = render('proxd-linux', new Map(), ARTIFACTS['proxd-linux'].binaries);
  assert.match(out, /^Covers: proxd proxenos-test-client proxenos-ssh proxenos-factor$/m);
  for (const n of ['proxd-linux', 'proxd-macos', 'proxd-windows']) assert.ok(ARTIFACTS[n].binaries.includes('proxd'), n);
});

test('an expression\'s AND conjuncts and OR groups', () => {
  assert.deepEqual(orGroups('(MIT OR Apache-2.0) AND Unicode-3.0'), [['MIT', 'Apache-2.0'], ['Unicode-3.0']]);
  assert.deepEqual(orGroups('MIT OR Apache-2.0'), [['MIT', 'Apache-2.0']]);
  assert.deepEqual(orGroups('MIT/Apache-2.0'), [['MIT', 'Apache-2.0']]);
  assert.deepEqual(orGroups('Apache-2.0 AND ISC'), [['Apache-2.0'], ['ISC']]);
  assert.deepEqual(orGroups('Apache-2.0 WITH LLVM-exception OR MIT'), [['Apache-2.0 WITH LLVM-exception', 'MIT']]);
  assert.deepEqual(orGroups(undefined), []);
});

test('expression shapes the reader accepts and refuses', () => {
  for (const ok of ['MIT', 'MIT OR Apache-2.0', 'MIT/Apache-2.0', 'Apache-2.0 AND ISC', '(MIT OR Apache-2.0) AND Unicode-3.0',
    'Apache-2.0 WITH LLVM-exception OR MIT', '(Apache-2.0 OR MIT) AND Unicode-3.0', undefined]) assert.equal(unsupportedExpression(ok), false, ok);
  for (const bad of ['(MIT AND BSD-3-Clause) OR ISC', 'MIT AND BSD-3-Clause OR Apache-2.0', 'ISC OR (MIT AND Zlib)', 'MIT/Apache-2.0 AND Zlib'])
    assert.equal(unsupportedExpression(bad), true, bad);
});

test('the npm side refuses the same shapes (one shared rule)', () => {
  const pkg = { key: 'npm:x@1.0.0', expression: '(MIT AND BSD-3-Clause) OR ISC', files: [], emitted: [{ id: 'MIT', text: MIT_OWN }] };
  assert.ok(findings(pkg).some((f) => f.rule === 'unsupported-expression'));
});
