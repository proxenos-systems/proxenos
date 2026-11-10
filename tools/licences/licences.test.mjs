// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Table tests for licences.mjs's pure rules (node --test tools/licences/).
// Each row is a package as the wrapper sees it after cargo-about: its own
// licence files, its metadata expression, and the texts the artifact would
// ship. The rows pin the cases rr-licence-texts-1 and -6 name.

import { test } from 'node:test';
import assert from 'node:assert/strict';
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { ARTIFACTS, packageCarries, staleCopyrightHashes, npmKeyName, unreadCopyrights, staleExceptions, scanPackage, isCopyrightFile, exceptionFindings, orGroups, unlistedDependencies, unsupportedExpression, exceptionKey, expressionIds, featureFindings, findings, suggestEntry, treeFailure, isLicenceFile, nameIds, render, sourceLocation } from './licences.mjs';

const APACHE = 'Apache License Version 2.0, January 2004 ... canonical';
const APACHE_LLVM = `${APACHE} --- LLVM Exceptions to the Apache 2.0 License ---`;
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
    want: ['undeclared-licence'],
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
    want: ['no-text', 'unshipped-file'],
  },
  {
    name: 'a mixed expression: the AND-required file left without text is unshipped, never "the unchosen half"',
    pkg: { expression: '(MIT OR Apache-2.0) AND BSD-3-Clause', files: [file('LICENSE-APACHE', APACHE), file('LICENSE-MIT', MIT_OWN), file('LICENSE-BSD3', BSD3_OWN)], emitted: [{ id: 'Apache-2.0', text: APACHE }] },
    want: ['no-text', 'unshipped-file'],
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
  assert.deepEqual(rules(pkg, { waive: { 'undeclared-licence': { 'LICENSE-BSD3': 'shipped; NOTICE carries it' } } }), []);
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
  // Parentheses around the whole expression hold no OR group.
  assert.deepEqual(orGroups('(MIT AND Zlib)'), [['MIT'], ['Zlib']]);
  assert.deepEqual(orGroups('(MIT OR Apache-2.0) AND (Unicode-3.0)'), [['MIT', 'Apache-2.0'], ['Unicode-3.0']]);
});

test('expression shapes the reader accepts and refuses', () => {
  for (const ok of ['MIT', 'MIT OR Apache-2.0', 'MIT/Apache-2.0', 'Apache-2.0 AND ISC', '(MIT OR Apache-2.0) AND Unicode-3.0',
    'Apache-2.0 WITH LLVM-exception OR MIT', '(Apache-2.0 OR MIT) AND Unicode-3.0', '(MIT AND Zlib)', '((MIT OR Apache-2.0) AND Unicode-3.0)', undefined]) assert.equal(unsupportedExpression(ok), false, ok);
  for (const bad of ['(MIT AND BSD-3-Clause) OR ISC', 'MIT AND BSD-3-Clause OR Apache-2.0', 'ISC OR (MIT AND Zlib)', 'MIT/Apache-2.0 AND Zlib'])
    assert.equal(unsupportedExpression(bad), true, bad);
});

test('the npm side refuses the same shapes (one shared rule)', () => {
  const pkg = { key: 'npm:x@1.0.0', expression: '(MIT AND BSD-3-Clause) OR ISC', files: [], emitted: [{ id: 'MIT', text: MIT_OWN }] };
  assert.ok(findings(pkg).some((f) => f.rule === 'unsupported-expression'));
});

test('a REUSE LICENSES/ file names its licence like LICENSE-<id> does', () => {
  assert.deepEqual(nameIds('Apache-2.0.txt'), ['Apache-2.0']);
  assert.deepEqual(nameIds('MIT.txt'), ['MIT']);
  assert.deepEqual(nameIds('BSD-3-Clause.txt'), ['BSD-3-Clause']);
});

test('a runtime dependency the bundle does not list fails unless named as not bundled (a CSS- or font-only package the hook missed)', () => {
  const deps = { svelte: '^5', 'some-font': '^1', marked: '^18' };
  assert.deepEqual(unlistedDependencies(deps, new Set(['svelte']), {}), ['marked', 'some-font']);
  assert.deepEqual(unlistedDependencies(deps, new Set(['svelte']), { marked: 'only the Critic pane imports it' }), ['some-font']);
  assert.deepEqual(unlistedDependencies(deps, new Set(['svelte', 'some-font', 'marked']), {}), []);
});

// rr-licence-texts-17: a COPYRIGHT file ships as a notice, and one naming terms
// outside the expression is flagged for review, never passed.
const PROCFS_COPYRIGHT = 'Permission is granted to copy, distribute and/or modify this document under the terms of the GNU Free Documentation License, Version 1.2 ... the GNU General Public License';
const GTK_COPYRIGHT = 'The gtk-rs Project Developers. Linking GNOME libraries may be subject to terms of the GNU LGPL';
const withCopyright = (expression, text, sha = 'c1') => ({
  key: 'procfs@0.17.0', name: 'procfs', version: '0.17.0', registry: 'crates.io', expression,
  files: [{ ...file('LICENSE-MIT', MIT_OWN), sha: 'm' }],
  copyrights: [{ rel: 'COPYRIGHT.txt', name: 'COPYRIGHT.txt', text, sha }],
  emitted: [{ id: 'MIT', text: MIT_OWN }, { id: 'notice', text, copyright: true }],
});

test('a COPYRIGHT naming a licence outside the expression is foreign-terms (procfs: GFDL, GPL; gtk-rs: LGPL)', () => {
  assert.deepEqual(rules(withCopyright('MIT OR Apache-2.0', PROCFS_COPYRIGHT)), ['foreign-terms']);
  assert.deepEqual(rules(withCopyright('MIT', GTK_COPYRIGHT)), ['foreign-terms']);
});

test('a COPYRIGHT naming only licences inside the expression, or granting nothing, is clean', () => {
  assert.deepEqual(rules(withCopyright('MIT OR Apache-2.0', 'Copyright 2020 A. Licensed under the MIT license or the Apache License')), []);
  assert.deepEqual(rules(withCopyright('MIT', 'Copyright 2020 The Authors')), []);
});

test('a COPYRIGHT granting terms under no licence this tool can name is foreign-terms', () => {
  assert.deepEqual(rules(withCopyright('MIT', 'Copyright 2020 A. Permission is hereby granted to use this file only on Tuesdays')), ['foreign-terms']);
});

test('a foreign-terms waiver is pinned to the COPYRIGHT file\'s bytes, and the suggested entry lists that file', () => {
  const ex = { waive: { 'foreign-terms': { 'COPYRIGHT.txt': { why: 'the GFDL and GPL notices concern documentation', sha256: 'c1' } } } };
  assert.deepEqual(rules(withCopyright('MIT OR Apache-2.0', PROCFS_COPYRIGHT, 'c1'), ex), []);
  assert.deepEqual(rules(withCopyright('MIT OR Apache-2.0', PROCFS_COPYRIGHT, 'c2'), ex), ['foreign-terms']);
  const changed = exceptionFindings('procfs@0.17.0', ex, '/nonexistent', withCopyright('MIT OR Apache-2.0', PROCFS_COPYRIGHT, 'c2'));
  assert.match(changed[0].detail, /bytes changed/);
  const unpinned = { waive: { 'foreign-terms': { 'COPYRIGHT.txt': 'documentation terms' } } };
  assert.match(exceptionFindings('procfs@0.17.0', unpinned, '/nonexistent', withCopyright('MIT', PROCFS_COPYRIGHT))[0].detail, /needs \{"why", "sha256"\}/);
  const entry = JSON.parse(`{${suggestEntry(withCopyright('MIT', PROCFS_COPYRIGHT, 'c2'), ex, 'procfs')}}`).procfs;
  assert.deepEqual(entry.files_now, { 'COPYRIGHT.txt': 'c2', 'LICENSE-MIT': 'm' });
});

test('a COPYRIGHT dedicating parts to the public domain or CC0 is foreign-terms (utf8_iter 1.0.4)', () => {
  const UTF8_ITER = 'Licensed under the Apache License (Version 2.0), or the MIT license. Test code is dedicated to the Public Domain when so designated (see the individual files for PD/CC0-dedicated sections).';
  assert.deepEqual(rules(withCopyright('Apache-2.0 OR MIT', UTF8_ITER)), ['foreign-terms']);
  assert.deepEqual(rules(withCopyright('MIT OR CC0-1.0', 'Licensed under MIT or CC0')), []);
});

test('a COPYRIGHT naming a licence by its SPDX id is read like its full name (caps\'s Debian stanza)', () => {
  const stanza = (lic) => `Files: *\nCopyright: 2017-2019, Project contributors\nLicense: ${lic}`;
  assert.deepEqual(rules(withCopyright('MIT OR Apache-2.0', stanza('MIT or Apache-2.0'))), []);
  for (const id of ['Apache-2.0', '0BSD', 'Zlib', 'BSL-1.0', 'CDLA-Permissive-2.0', 'CC-BY-4.0', 'GPL-2.0-only', 'LGPL-2.1', 'MPL-2.0']) {
    assert.deepEqual(rules(withCopyright('MIT', stanza(`MIT and ${id}`))), ['foreign-terms'], id);
  }
});

test('a COPYRIGHT file in a vendored subfolder is read like a root one; target/ and dot folders are not', () => {
  const dir = mkdtempSync(join(tmpdir(), 'licences-scan-'));
  mkdirSync(join(dir, 'vendor', 'x'), { recursive: true });
  mkdirSync(join(dir, 'target'));
  writeFileSync(join(dir, 'LICENSE-MIT'), MIT_OWN);
  writeFileSync(join(dir, 'COPYRIGHT'), 'Copyright 2020 A. MIT');
  writeFileSync(join(dir, 'vendor', 'x', 'COPYRIGHT'), 'Portions under the GNU General Public License');
  writeFileSync(join(dir, 'target', 'COPYRIGHT'), 'build output');
  try {
    const scan = scanPackage(dir);
    assert.deepEqual(scan.copyrights.map((c) => c.rel), ['COPYRIGHT', join('vendor', 'x', 'COPYRIGHT')]);
    assert.deepEqual(scan.files.map((f) => f.rel), ['LICENSE-MIT']);
  } finally {
    rmSync(dir, { recursive: true });
  }
});

test('the LGPL\'s old name, "GNU Library General Public License", is read as the LGPL', () => {
  assert.deepEqual(rules(withCopyright('MIT', 'Licensed under MIT. Portions under the GNU Library General Public License')), ['foreign-terms']);
  assert.deepEqual(rules(withCopyright('MIT OR LGPL-2.0-or-later', 'MIT, or the GNU Library General Public License')), []);
});

// rr-licence-texts-22: every AND conjunct needs a text.
test('an AND conjunct with no text is no-text, on any expression shape (the npm side drops it otherwise)', () => {
  const npm = (expression, files, emitted) => rules({ expression, files, emitted });
  assert.deepEqual(npm('MIT AND Zlib', [file('LICENSE-MIT', MIT_OWN)], [{ id: 'MIT', text: MIT_OWN }]), ['no-text']);
  assert.deepEqual(npm('(MIT OR Apache-2.0) AND BSD-3-Clause', [file('LICENSE-MIT', MIT_OWN), file('LICENSE-APACHE', APACHE)], [{ id: 'MIT', text: MIT_OWN }]), ['no-text']);
  assert.deepEqual(npm('MIT OR Apache-2.0', [file('LICENSE-MIT', MIT_OWN)], [{ id: 'MIT', text: MIT_OWN }]), []);
  assert.deepEqual(npm('Apache-2.0 WITH LLVM-exception OR MIT', [file('LICENSE-MIT', MIT_OWN)], [{ id: 'MIT', text: MIT_OWN }]), []);
  assert.deepEqual(npm('Apache-2.0 WITH LLVM-exception', [file('LICENSE-APACHE', APACHE_LLVM)], [{ id: 'Apache-2.0 WITH LLVM-exception', text: APACHE_LLVM }]), []);
  assert.deepEqual(npm('Unknown', [file('LICENSE', MIT_OWN)], [{ id: 'MIT', text: MIT_OWN }]), []);
});

test('a reviewed file that replaces an id covers that conjunct (the netlink crates\' MITNFA for MIT)', () => {
  const pkg = { expression: 'MIT', files: [file('LICENSE', 'MITNFA text')], emitted: [{ id: 'MITNFA', text: 'MITNFA text' }] };
  assert.deepEqual(rules(pkg), ['no-text']);
  assert.deepEqual(rules(pkg, { ship: [{ id: 'MITNFA', path: 'LICENSE', sha256: 'x', replaces: 'MIT' }] }), []);
});

test('a COPYRIGHT notice is named COPYRIGHT, with a text extension or none; a source or markup file is not one', () => {
  for (const n of ['COPYRIGHT', 'COPYRIGHT.txt', 'copyright.md', 'COPYRIGHT-RUST.txt', 'COPYRIGHT_NOTICE']) assert.ok(isCopyrightFile(n), n);
  for (const n of ['copyright.mjs', 'copyright.cjs', 'copyright.html', 'copyright.css', 'copyright.svelte', 'copyright.rs', 'copyrights.json']) assert.ok(!isCopyrightFile(n), n);
});

test('a WITH conjunct needs its WITH text: a plain base text does not cover it, while a WITH text covers its base', () => {
  const pkg = (expression, id) => ({ expression, files: [file('LICENSE-APACHE', APACHE_LLVM), file('LICENSE-MIT', MIT_OWN)], emitted: [{ id: 'MIT', text: MIT_OWN }, { id, text: APACHE_LLVM }] });
  assert.deepEqual(rules(pkg('MIT AND Apache-2.0 WITH LLVM-exception', 'Apache-2.0')), ['no-text']);
  assert.deepEqual(rules(pkg('MIT AND Apache-2.0', 'Apache-2.0 WITH LLVM-exception')), []);
});

test('an exception no checked graph uses is stale, unless its npm package ships only in some builds', () => {
  const keys = ['serde', 'npm:dompurify', 'npm:dompurify@3.4.17', 'npm:svelte', 'memchr'];
  const notBundled = { dompurify: 'only the Critic pane imports it' };
  assert.deepEqual(staleExceptions(keys, new Set(['memchr']), notBundled), ['serde', 'npm:svelte']);
  assert.deepEqual(staleExceptions(keys, new Set(['memchr']), {}), ['serde', 'npm:dompurify', 'npm:dompurify@3.4.17', 'npm:svelte']);
});

test('a COPYRIGHT file whose sha256 nobody has listed is copyright-unread; a listed one passes at any version (the -17 re-ask)', () => {
  const pkg = (sha, version = '0.17.0') => ({ ...withCopyright('MIT', 'Copyright 2020 A.', sha), key: `procfs@${version}`, label: `procfs ${version}` });
  assert.deepEqual(unreadCopyrights(pkg('c1'), { c1: 'procfs@0.17.0 COPYRIGHT.txt' }), []);
  assert.deepEqual(unreadCopyrights(pkg('c1', '0.18.0'), { c1: 'procfs@0.17.0 COPYRIGHT.txt' }), []);
  const unread = unreadCopyrights(pkg('c2'), { c1: 'procfs@0.17.0 COPYRIGHT.txt' });
  assert.deepEqual(unread.map((f) => [f.rule, f.subject]), [['copyright-unread', 'COPYRIGHT.txt']]);
  assert.match(unread[0].detail, /"c2": "procfs@0\.17\.0 COPYRIGHT\.txt"/);
});

// The narrow delta (rr-licence-texts-23's review of a54ddafc).
test('a file at any depth whose name contains "copyright" is a notice the tool reads, or fails closed as copyright-unclassified (rr-licence-texts-31)', () => {
  const dir = mkdtempSync(join(tmpdir(), 'licences-unclassified-'));
  for (const d of ['dist', 'vendor/zlib', 'third_party/foo']) mkdirSync(join(dir, d), { recursive: true });
  writeFileSync(join(dir, 'COPYRIGHTS'), 'Copyright 2020 A.');
  writeFileSync(join(dir, 'Copyright.html'), '<p>Copyright 2020 A.</p>');
  writeFileSync(join(dir, 'copyright-header.js'), '// tool');
  writeFileSync(join(dir, 'dist', 'copyright.mjs'), 'export {}');
  writeFileSync(join(dir, 'vendor', 'zlib', 'COPYRIGHT-1.2.txt'), 'Copyright 1995 J. Gailly');
  writeFileSync(join(dir, 'third_party', 'foo', 'Copyright.html'), '<p>Copyright B.</p>');
  writeFileSync(join(dir, 'third_party', 'foo', 'COPYRIGHT.BSD'), 'Copyright C.');
  try {
    const scan = scanPackage(dir);
    assert.deepEqual(scan.copyrights.map((c) => c.rel), ['COPYRIGHTS']);
    const want = ['Copyright.html', 'copyright-header.js', 'dist/copyright.mjs', 'vendor/zlib/COPYRIGHT-1.2.txt', 'third_party/foo/Copyright.html', 'third_party/foo/COPYRIGHT.BSD'];
    assert.deepEqual(scan.unclassified.map((c) => c.rel).sort(), want.sort());
    const pkg = { expression: 'MIT', files: [file('LICENSE-MIT', MIT_OWN)], emitted: [{ id: 'MIT', text: MIT_OWN }], unclassified: scan.unclassified };
    assert.equal(rules(pkg).filter((r) => r === 'copyright-unclassified').length, 6);
    // Shipping one through a ship entry clears it (R3).
    const shipped = rules(pkg, { ship: [{ id: 'notice', path: 'vendor/zlib/COPYRIGHT-1.2.txt', sha256: 'x' }] });
    assert.equal(shipped.filter((r) => r === 'copyright-unclassified').length, 5);
  } finally {
    rmSync(dir, { recursive: true });
  }
  for (const n of ['COPYRIGHT-gen.rs', 'copyright_check.py', 'copyright-header.js']) assert.ok(!isCopyrightFile(n), n);
  for (const n of ['COPYRIGHTS', 'COPYRIGHT.markdown', 'COPYRIGHT.adoc', 'COPYRIGHT-RUST.txt']) assert.ok(isCopyrightFile(n), n);
});

test('for a single-licence npm package, only a root-level generic file stands for its licence', () => {
  const nested = { ...file('vendor/x/LICENSE', BSD3_OWN), rel: 'vendor/x/LICENSE' };
  const pkg = { expression: 'MIT', files: [file('LICENSE', MIT_OWN), nested], emitted: [{ id: 'MIT', text: MIT_OWN }] };
  assert.deepEqual(rules(pkg), ['unshipped-file']);
});

test('the npm package name in an exception key, scoped names included', () => {
  assert.equal(npmKeyName('npm:@fontsource/inter'), '@fontsource/inter');
  assert.equal(npmKeyName('npm:@fontsource/inter@5.1.0'), '@fontsource/inter');
  assert.equal(npmKeyName('npm:dompurify@3.4.17'), 'dompurify');
  assert.equal(npmKeyName('serde'), null);
});

test('an npm_not_bundled exemption holds only while no checked build bundles the package', () => {
  const nb = { dompurify: 'Critic pane only', '@fontsource/inter': 'fonts' };
  const keys = ['npm:dompurify@3.4.17', 'npm:@fontsource/inter'];
  assert.deepEqual(staleExceptions(keys, new Set(), nb, new Set()), []);
  assert.deepEqual(staleExceptions(keys, new Set(), nb, new Set(['dompurify'])), ['npm:dompurify@3.4.17']);
  const reviewed = { h1: 'npm:dompurify@3.4.17 COPYRIGHT', h2: 'rand@0.8.6 COPYRIGHT' };
  assert.deepEqual(staleCopyrightHashes(reviewed, new Set(), nb, new Set()), ['h2']);
  assert.deepEqual(staleCopyrightHashes(reviewed, new Set(), nb, new Set(['dompurify'])), ['h1', 'h2']);
});

test('a WITH conjunct is covered only by a text that carries the exception: a checked-in text, or a stand-in, never a plain X text', () => {
  const base = { expression: 'MIT AND Apache-2.0 WITH LLVM-exception', files: [file('LICENSE-MIT', MIT_OWN)] };
  // Control: cargo-about's plain Apache-2.0 text alone does not cover it.
  assert.deepEqual(rules({ ...base, emitted: [{ id: 'MIT', text: MIT_OWN }, { id: 'Apache-2.0', text: APACHE }] }), ['no-text']);
  // A checked-in text under the full WITH id that carries the exception does.
  const checked = { ...base, emitted: [{ id: 'MIT', text: MIT_OWN }, { id: 'Apache-2.0 WITH LLVM-exception', text: APACHE_LLVM, checkedIn: true }] };
  assert.deepEqual(rules(checked, { texts: [{ id: 'Apache-2.0 WITH LLVM-exception', path: 'x', sha256: 'y' }] }), []);
  // The same id over a plain Apache text (the npm side's label, R9) does not.
  assert.deepEqual(rules({ ...base, emitted: [{ id: 'MIT', text: MIT_OWN }, { id: 'Apache-2.0 WITH LLVM-exception', text: APACHE, checkedIn: true }] }), ['no-text']);
  // A ship whose replaces names the WITH id covers it only if the file carries the exception.
  const ship = (text) => ({ ...base, files: [...base.files, file('LICENSE-A2LLVM', text)], emitted: [{ id: 'MIT', text: MIT_OWN }, { id: 'Apache-2.0', text }] });
  const ex = { ship: [{ id: 'Apache-2.0', path: 'LICENSE-A2LLVM', sha256: 'z', replaces: 'Apache-2.0 WITH LLVM-exception' }] };
  assert.deepEqual(rules(ship(APACHE_LLVM), ex), []);
  assert.deepEqual(rules(ship(APACHE), ex), ['no-text']);
});


test('the tool supplies a generic text only for Apache-2.0 and MPL-2.0; any other id fails canonical-text, and no waiver clears it (rr-licence-texts-31)', () => {
  const pkg = (id, text) => ({ expression: id, files: [], emitted: [{ id, text }] });
  assert.deepEqual(rules(pkg('Apache-2.0', APACHE)), []);
  assert.deepEqual(rules(pkg('MPL-2.0', 'Mozilla Public License Version 2.0')), []);
  assert.deepEqual(rules(pkg('MIT', MIT_CANON)), ['canonical-text']);
  assert.deepEqual(rules(pkg('ISC', 'ISC License')), ['canonical-text']);
  assert.deepEqual(rules(pkg('MIT', MIT_CANON), { waive: { 'canonical-text': { MIT: 'a reason' } } }), ['canonical-text']);
  assert.match(exceptionFindings('x@1', { waive: { 'canonical-text': { MIT: 'a reason' } } }, '/nonexistent', {})[0].detail, /not waivable/);
  // The package's own file under its own id is not a tool-supplied text.
  assert.deepEqual(rules({ expression: 'MIT', files: [file('LICENSE', MIT_OWN)], emitted: [{ id: 'MIT', text: MIT_OWN }] }), []);
});

test('the copyright-unread paste line names npm packages as npm:<name>@<version>, the form the stale rule reads', () => {
  const pkg = { key: 'npm:dompurify@3.4.17', label: 'dompurify 3.4.17 (npm)', name: 'dompurify', version: '3.4.17', registry: 'npm', copyrights: [{ rel: 'COPYRIGHT', sha: 'h9' }] };
  const line = /"h9": "([^"]+)"/.exec(unreadCopyrights(pkg, {})[0].detail)[1];
  assert.equal(line, 'npm:dompurify@3.4.17 COPYRIGHT');
  assert.deepEqual(staleCopyrightHashes({ h9: line }, new Set(), { dompurify: 'Critic pane only' }, new Set()), []);
});

test('a generator text the package carries verbatim in any of its files is its own, whatever its id (rr-licence-texts-34, S)', () => {
  const dir = mkdtempSync(join(tmpdir(), 'licences-carries-'));
  const header = '// Copyright 2016 A. Smith.\n//\n// Permission to use, copy, modify, and/or distribute this software for any';
  mkdirSync(join(dir, 'src'));
  writeFileSync(join(dir, 'src', 'a.rs'), `${header}\n// purpose...\nfn main() {}\n`);
  try {
    const pkg = (text) => ({ expression: 'ISC', dir, files: [], emitted: [{ id: 'ISC', text: `\n${text}\n` }] });
    assert.ok(packageCarries(dir, header));
    assert.deepEqual(rules(pkg(header)), []);
    // Control: a text the package does not carry is still a tool-supplied text, refused.
    assert.deepEqual(rules(pkg('// Copyright 2099 Nobody.\n// Permission to use')), ['canonical-text']);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test('a ship of a file that is not a licence file is allowed only as a notice, which replaces nothing (rr-licence-texts-34, lens 2)', () => {
  const ex = (id) => ({ ship: [{ id, path: 'Copyright.html', sha256: 'x' }] });
  assert.match(exceptionFindings('a@1', ex('Apache-2.0'), '/nonexistent', {}).map((f) => f.detail).join(' '), /not a licence file/);
  assert.ok(!exceptionFindings('a@1', ex('notice'), '/nonexistent', {}).some((f) => /not a licence file/.test(f.detail)));
  assert.ok(!exceptionFindings('a@1', { ship: [{ id: 'Apache-2.0', path: 'LICENSE-APACHE', sha256: 'x' }] }, '/nonexistent', {}).some((f) => /not a licence file/.test(f.detail)));
});
