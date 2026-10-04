// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
// The `changelog` half of `tracker.mjs lint`, against fixture trees.
// CHANGELOG_TOOL can point at a spliced copy for discrimination.
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import path from 'node:path';
import { pathToFileURL } from 'node:url';
import assert from 'node:assert/strict';
import test from 'node:test';

const { lintChangelog } = await import(process.env.CHANGELOG_TOOL
  ? pathToFileURL(process.env.CHANGELOG_TOOL).href
  : new URL('../release/changelog.mjs', import.meta.url).href);

const CARGO = '[workspace]\nmembers = []\n\n[workspace.package]\n# comment\nversion = "0.2.0"\nedition = "2024"\n\n[workspace.dependencies]\nversion = "9.9.9"\n';
const CHANGELOG = '# Changelog\n\nAdd an entry under Unreleased? No: changelog.d/.\n\n## 0.2.0 — 2026-10-05\n\n### Fixed\n\n- **Old.**\n';
const GOOD = 'section: Fixed\n\n- **A fix.** More.\n  Second line.\n';

function lint(t, { changelog = CHANGELOG, cargo = CARGO, fragments = {} } = {}) {
  const dir = mkdtempSync(path.join(tmpdir(), 'changelog-lint-'));
  t.after(() => rmSync(dir, { recursive: true, force: true }));
  writeFileSync(path.join(dir, 'CHANGELOG.md'), changelog);
  writeFileSync(path.join(dir, 'Cargo.toml'), cargo);
  if (fragments !== null) {
    mkdirSync(path.join(dir, 'changelog.d'));
    for (const [name, text] of Object.entries({ 'README.md': 'not a fragment\n', ...fragments })) {
      writeFileSync(path.join(dir, 'changelog.d', name), text);
    }
  }
  const findings = [];
  lintChangelog(dir, findings);
  return findings;
}

const GREEN = [
  ['a clean tree', {}],
  ['no changelog.d at all', { fragments: null }],
  ['well-formed fragments', { fragments: {
    'a.md': GOOD,
    'b-2.fix_x.md': 'section: Security\n- **One line.**\n',
    'crlf.md': GOOD.replaceAll('\n', '\r\n'),
    'linked.md': 'section: Added\n\n- **Migrated.**\n  ([#493](https://github.com/proxenos-systems/proxenos/pull/493))\n',
    'wrapped-bold.md': 'section: Fixed\n\n- **A wrapped\n  lead.** With `code`.\n',
    'trailing-spaces.md': GOOD.replaceAll('\n', '  \n').replace('section: Fixed  ', 'section: Fixed'),
  } }],
  ['a deeper Unreleased heading is not the collision point', { changelog: CHANGELOG + '\n### Unreleased notes\n' }],
  ['a CRLF Cargo.toml', { cargo: CARGO.replaceAll('\n', '\r\n') }],
  ['spaces after the package header', { cargo: CARGO.replace('[workspace.package]', '[workspace.package]  ') }],
  ['a comment after the package header', { cargo: CARGO.replace('[workspace.package]', '[workspace.package] # shared') }],
  ['an indented package version', { cargo: CARGO.replace('version = "0.2.0"', '  version = "0.2.0"') }],
  ['a literal-string package version', { cargo: CARGO.replace('"0.2.0"', "'0.2.0'") }],
  ['a package version at EOF', { cargo: '[workspace.package]\nversion = "0.2.0"' }],
  ['fenced heading examples', { changelog: '```md\n## Unreleased\n```\n\n' + CHANGELOG }],
  ['commented heading examples', { changelog: '<!--\n## Unreleased\n-->\n\n<!-- one line -->\n' + CHANGELOG }],
  ['tilde and longer fences', { changelog: '  ~~~~md\n## Unreleased\n~~~\n## Unreleased\n~~~~\n\n' + CHANGELOG }],
  ['an indented version heading', { changelog: CHANGELOG.replace('## 0.2.0', '  ## 0.2.0') }],
];

for (const [name, opts] of GREEN) {
  test(`green: ${name}`, (t) => assert.deepEqual(lint(t, opts), []));
}

const RED = [
  ['## Unreleased', { changelog: CHANGELOG.replace('## 0.2.0', '## Unreleased\n\n## 0.2.0') }, 'CHANGELOG.md', 5, /no `## Unreleased` section/],
  ['an indented Unreleased heading', { changelog: CHANGELOG.replace('## 0.2.0', '  ## Unreleased\n\n## 0.2.0') }, 'CHANGELOG.md', 5, /no `## Unreleased` section/],
  ['a fenced version is not a release section', { changelog: '```md\n' + CHANGELOG + '```\n' }, 'CHANGELOG.md', 0, /no `## 0\.2\.0 — <date>`/],
  ['a commented version is not a release section', { changelog: '<!--\n' + CHANGELOG + '-->\n' }, 'CHANGELOG.md', 0, /no `## 0\.2\.0 — <date>`/],
  ['## unreleased, any case', { changelog: CHANGELOG.replace('## 0.2.0', '##  unreleased\n\n## 0.2.0') }, 'CHANGELOG.md', 5, /no `## Unreleased`/],
  ['an Unreleased heading under CRLF', { changelog: CHANGELOG.replace('## 0.2.0', '## Unreleased\n\n## 0.2.0').replaceAll('\n', '\r\n') }, 'CHANGELOG.md', 5, /Unreleased/],
  ['the workspace version has no section', { cargo: CARGO.replace('0.2.0', '0.2.1') }, 'CHANGELOG.md', 0, /no `## 0\.2\.1 — <date>` section .* assemble 0\.2\.1/],
  ['a version prefix is not the section', { cargo: CARGO.replace('0.2.0', '0.2.0') , changelog: CHANGELOG.replace('## 0.2.0 —', '## 0.2.01 —') }, 'CHANGELOG.md', 0, /no `## 0\.2\.0 — <date>`/],
  ['no [workspace.package] version', { cargo: '[workspace]\nmembers = []\n' }, 'Cargo.toml', 0, /no `\[workspace\.package\]` version/],
  ['a dependency version cannot mask a workspace bump', { cargo: '[workspace.package]\nversion = \'0.2.1\'\n  [workspace.dependencies]\nversion = "0.2.0"\n' }, 'CHANGELOG.md', 0, /no `## 0\.2\.1 — <date>`/],
  ['an indented dependency table cannot supply the package version', { cargo: '[workspace.package]\nedition = "2024"\n  [workspace.dependencies]\nversion = "0.2.0"\n' }, 'Cargo.toml', 0, /no `\[workspace\.package\]` version/],
  ['a commented-out version', { cargo: '[workspace.package]\n# version = "0.2.0"\n' }, 'Cargo.toml', 0, /no `\[workspace\.package\]` version/],
  ['an inherited version is not a package version', { cargo: '[workspace.package]\nversion.workspace = true\n' }, 'Cargo.toml', 0, /no `\[workspace\.package\]` version/],
  ['a package header at EOF has no version', { cargo: '[workspace.package]' }, 'Cargo.toml', 0, /no `\[workspace\.package\]` version/],
  ['no section line', { fragments: { 'x.md': '- **X.**\n' } }, 'changelog.d/x.md', 1, /first line must be `section: <name>`/],
  ['an unknown section', { fragments: { 'x.md': 'section: Removed\n\n- **X.**\n' } }, 'changelog.d/x.md', 1, /unknown section `Removed`/],
  ['a lowercase section', { fragments: { 'x.md': 'section: fixed\n\n- **X.**\n' } }, 'changelog.d/x.md', 1, /unknown section `fixed`/],
  ['no entry', { fragments: { 'x.md': 'section: Fixed\n\n' } }, 'changelog.d/x.md', 1, /no entry text/],
  ['no bold lead', { fragments: { 'x.md': 'section: Fixed\n\n- X.\n' } }, 'changelog.d/x.md', 3, /bold lead/],
  ['an unclosed bold lead', { fragments: { 'x.md': 'section: Fixed\n\n- **Unclosed.\n' } }, 'changelog.d/x.md', 3, /bold lead/],
  ['a nested bullet', { fragments: { 'x.md': GOOD + '  - Another entry.\n' } }, 'changelog.d/x.md', 5, /continuation lines/],
  ['an ordered nested bullet', { fragments: { 'x.md': GOOD + '  1. Another entry.\n' } }, 'changelog.d/x.md', 5, /continuation lines/],
  ['a fenced block', { fragments: { 'x.md': GOOD + '  ```\n  hidden\n' } }, 'changelog.d/x.md', 5, /continuation lines/],
  ['a tilde fence', { fragments: { 'x.md': GOOD + '  ~~~md\n  hidden\n' } }, 'changelog.d/x.md', 5, /continuation lines/],
  ['a mid-entry PR link', { fragments: { 'x.md': GOOD + '  ([#7](https://github.com/proxenos-systems/proxenos/pull/7))\n  More.\n' } }, 'changelog.d/x.md', 5, /PR link.*last line/],
  ['two bullets', { fragments: { 'x.md': GOOD + '- **Y.**\n' } }, 'changelog.d/x.md', 5, /continuation lines/],
  ['a blank line inside', { fragments: { 'x.md': 'section: Fixed\n\n- **X.**\n\n  more\n' } }, 'changelog.d/x.md', 4, /continuation lines/],
  ['an unindented continuation', { fragments: { 'x.md': 'section: Fixed\n\n- **X.**\nmore\n' } }, 'changelog.d/x.md', 4, /continuation lines/],
  ['a mismatched link', { fragments: { 'x.md': GOOD + '  ([#7](https://github.com/proxenos-systems/proxenos/pull/8))\n' } }, 'changelog.d/x.md', 5, /PR link must read \(\[#7\]/],
  ['a malformed link', { fragments: { 'x.md': GOOD + '  ([#7] https://example.com)\n' } }, 'changelog.d/x.md', 5, /PR link must read/],
  ['a link alone', { fragments: { 'x.md': 'section: Fixed\n\n  ([#7](https://github.com/proxenos-systems/proxenos/pull/7))\n' } }, 'changelog.d/x.md', 3, /bold lead/],
  ['an uppercase slug', { fragments: { 'Fix.md': GOOD } }, 'changelog.d/Fix.md', 0, /<slug>\.md/],
  ['not markdown', { fragments: { 'fix.txt': GOOD } }, 'changelog.d/fix.txt', 0, /<slug>\.md/],
];

for (const [name, opts, rel, line, msg] of RED) {
  test(`red: ${name}`, (t) => {
    const findings = lint(t, opts);
    assert.equal(findings.length, 1, JSON.stringify(findings));
    assert.equal(findings[0].rel, rel);
    assert.equal(findings[0].line, line);
    assert.match(findings[0].msg, msg);
  });
}
