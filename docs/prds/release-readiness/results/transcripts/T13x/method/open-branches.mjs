// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
// Measurement only: main's touched vs the built touched on each open PR branch.
const repo = process.argv[2], oldPath = process.argv[3];
const built = (await import(`${repo}/tools/evidence/evidence.mjs`)).touched;
const old = (await import(oldPath)).touched;
for (const b of process.argv.slice(4)) {
  const head = `origin/${b}`;
  const o = old({ repo, base: "origin/main", head }), n = built({ repo, base: "origin/main", head });
  const f = (t) => t.hits.filter((h) => !h.cover);
  console.log(`${b}: hits ${n.hits.length}; uncovered main-rule ${f(o).length}, built-rule ${f(n).length}`);
  for (const h of f(n).filter((h) => !f(o).some((x) => x.record === h.record && x.pin === h.pin))) console.log(`  NEW  ${h.record} ${h.pin} — ${h.why}`);
}
