// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
// Measurement only (P-a9): the built touched over main's merged PRs since 2026-10-15.
import { spawnSync } from "node:child_process";
const repo = process.argv[2];
const { touched } = await import(`${repo}/tools/evidence/evidence.mjs`);
const g = (a) => spawnSync("git", ["-C", repo, ...a], { encoding: "utf8", maxBuffer: 1 << 28 }).stdout;
const merges = g(["log", "--first-parent", "--merges", "--format=%H %s", "6926b8cf1d282b901def4f10eb2d4ed16cdd2011", "--since=2026-10-15"]).trim().split("\n");
let n = 0, late = 0, covered = 0;
for (const line of merges) {
  const [m, ...s] = line.split(" ");
  const [p1, p2] = g(["log", "-1", "--format=%P", m]).trim().split(" ");
  if (!p2) continue;
  let t; try { t = touched({ repo, base: p1, head: p2 }); } catch (e) { console.log(`ERR ${m.slice(0, 9)} ${e.message.slice(0, 80)}`); continue; }
  n += 1; covered += t.hits.filter((h) => h.cover).length;
  for (const h of t.hits.filter((h) => !h.cover && h.why.startsWith("changed after"))) { late += 1; console.log(`LATE ${m.slice(0, 9)} ${s.join(" ").slice(0, 60)} | ${h.record} ${h.pin} | ${h.why}`); }
}
console.log(`SUMMARY merges=${n} covered=${covered} newly-failing=${late}`);
