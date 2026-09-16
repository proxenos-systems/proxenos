// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
// Execute the actual lint with an in-memory CLAUDE.md. TRACKER_SOURCE can
// point at the pre-fix source for discrimination without editing the tree.
import { readFileSync } from 'node:fs';
import vm from 'node:vm';
import assert from 'node:assert/strict';
import test from 'node:test';
const source = readFileSync(process.env.TRACKER_SOURCE || new URL('./tracker.mjs', import.meta.url), 'utf8');
const start = source.indexOf('async function lintClaudeMdShape(');
const code = source.match(/const CLAUDE_MD_CHECKLIST_H3 = .*\nconst CLAUDE_MD_BULLET_MAX_LINES = [^;]+;/)[0]
  + '\n' + source.slice(start, source.indexOf('// --- commands', start));
const prefix = '## Normative invariants (checklist)\n### Audit & identity\n';
const cases = [
  ['four lines', '- a\n  b\n  c\n  d\n', 0],
  ['five lines', '- a\n  b\n  c\n  d\n  e\n', 1],
  ['lazy continuation', '- a\nb\nc\nd\ne\n', 1],
  ['continued paragraph', '- a\n  b\n\n  c\n  d\n  e\n', 1],
  ['nested content', '- a\n  - b\n    c\n    d\n    e\n', 1],
  ['separate paragraph', '- a\n\nparagraph\n', 0],
  ['unknown H3', '### Widgets\n', 1],
  ['outside checklist', '## Outside\n### Widgets\n', 0],
  ['fenced heading', '```md\n### Widgets\n```\n', 0],
  ['fenced H2 cannot end checklist', '```md\n## Example\n```\n### Widgets\n', 1],
  ['different fence cannot close', '````md\n```\n### Widgets\n````\n', 0],
  ['star bullet', '* a\n  b\n  c\n  d\n  e\n', 1],
  ['plus bullet', '+ a\n  b\n  c\n  d\n  e\n', 1],
];
for (const [name, body, count] of cases) {
  test(name, async () => {
    const context = vm.createContext({ readFile: async () => prefix + body, path: { join: () => '' }, REPO_ROOT: '', findings: [] });
    await vm.runInContext(code + '\nlintClaudeMdShape(findings)', context);
    assert.equal(context.findings.length, count);
  });
}
for (const [name, text] of [['CRLF', prefix.replaceAll('\n', '\r\n')], ['fenced fake checklist', '```\n' + prefix + '```\n' + prefix]]) {
  test(name, async () => {
    const context = vm.createContext({ readFile: async () => text, path: { join: () => '' }, REPO_ROOT: '', findings: [] });
    await vm.runInContext(code + '\nlintClaudeMdShape(findings)', context);
    assert.equal(context.findings.length, 0);
  });
}
