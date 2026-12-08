#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// owed/release-readiness/t9/75: the census's changed_uncovered rows, grouped
// by cause so their dispositions can be decided by group. It presents the
// census for that decision. Reads census.jsonl and closes.jsonl beside it
// (census-summary.md says how each was made) and git; prints one JSON line
// per row to stdout and the counts to stderr.
//
//   node docs/prds/release-readiness/results/t9-75-census/group.mjs <head>
//   node docs/prds/release-readiness/results/t9-75-census/group.mjs --self-test
//
// The groups, routed on the census's own fields, first match wins:
//   moved-renamed-or-deleted          a pin's file, or its test fn, is gone at <head>
//   unchanged-since-a-later-citation  the doc wrote the name again later, and
//                                     no pin changed since (`since_last` null)
//   unknown-close                     closes.jsonl derives no close for the doc
//   same-phase-before-close           the citation is before the doc's close and
//                                     no pin changed from the close to <head>
//   changed-after-close               everything else
// Every pin left at the fourth test exists at <head>, so `spanChange` cannot
// read a test absent at both ends as unchanged there. A release-readiness
// close text's close is its own citing commit, so its rows are never
// same-phase.

import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { census, spanChange } from "../../../../../tools/evidence/evidence.mjs";

export const GROUPS = ["moved-renamed-or-deleted", "unchanged-since-a-later-citation", "unknown-close", "same-phase-before-close", "changed-after-close"];

export function group({ repo, head, rows, closes }) {
  const byDoc = new Map(closes.map((c) => [c.doc, c]));
  const isAncestor = (a, b) => spawnSync("git", ["-C", repo, "merge-base", "--is-ancestor", a, b]).status === 0;
  return rows.filter((r) => r.class === "changed_uncovered").map((row) => {
    const open = row.pins.filter((p) => p.why && !p.cover);
    const c = byDoc.get(row.doc);
    if (!c) throw new Error(`${row.doc}: no row in closes.jsonl`);
    const close = c.rule === "citing-commit" ? row.cited_at : c.close;
    let g;
    if (open.some((p) => p.why === "its file is deleted" || p.why.startsWith("its test fn is gone at "))) g = GROUPS[0];
    else if (row.last_cited_at !== row.cited_at && open.every((p) => p.since_last === null)) g = GROUPS[1];
    else if (c.rule === "unknown") g = GROUPS[2];
    else if (close !== row.cited_at && isAncestor(row.cited_at, close) && open.every((p) => spanChange(repo, close, head, p.file, row.name) === null)) g = GROUPS[3];
    else g = GROUPS[4];
    return { doc: row.doc, name: row.name, group: g, cited_at: row.cited_at, close: c.rule === "unknown" ? null : close, close_rule: c.rule, files: open.map((p) => p.file) };
  });
}

// End to end in a throwaway repo: the census, then the grouping; one row per group.
function selfTest() {
  const root = mkdtempSync(join(tmpdir(), "t975-group-"));
  const env = { ...process.env, GIT_CONFIG_GLOBAL: "/dev/null", GIT_CONFIG_SYSTEM: "/dev/null" };
  for (const k of ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_OBJECT_DIRECTORY", "GIT_COMMON_DIR"]) delete env[k];
  const g = (...args) => {
    const r = spawnSync("git", ["-C", root, "-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", ...args], { encoding: "utf8", env });
    if (r.status !== 0) throw new Error(`self-test: git ${args.join(" ")}: ${r.stderr}`);
    return r.stdout.trim();
  };
  const w = (p, s) => { mkdirSync(dirname(join(root, p)), { recursive: true }); writeFileSync(join(root, p), s); };
  const edit = (p, from, to) => {
    const before = readFileSync(join(root, p), "utf8");
    if (!before.includes(from)) throw new Error(`self-test: fixture: ${p} lacks ${JSON.stringify(from)}`);
    w(p, before.replace(from, to));
  };
  // d_case has its own attribute line, so git cannot slide c_case's removal into it.
  const test = (n) => `${n === "d_case" ? "#[tokio::test]" : "#[test]"}\nfn ${n}() {\n    assert!(true);\n}\n`;
  const commit = (m) => { g("add", "-A"); g("commit", "-q", "--allow-empty", "-m", m); return g("rev-parse", "HEAD"); };
  try {
    g("init", "-q", "-b", "main");
    w("src/t.rs", ["a_case", "b_case", "c_case", "d_case", "e_case"].map(test).join("\n"));
    w("docs/phase.md", "# Phase\n\n`a_case`, `b_case`, `c_case`, `d_case` and `e_case`.\n");
    w("docs/unk.md", "# Unknown\n\n`a_case`.\n");
    commit("the citations");
    edit("src/t.rs", "fn a_case() {\n    assert!(true);", "fn a_case() {\n    assert!(1 == 1);");
    edit("src/t.rs", "fn d_case() {\n    assert!(true);", "fn d_case() {\n    assert!(2 == 2);");
    edit("docs/phase.md", "`e_case`.\n", "`e_case`.\n\n`d_case` again, after its edit.\n");
    // Present at the citation and at the head, absent at the close: the
    // close-to-head reading's one-side case.
    edit("src/t.rs", `\n${test("e_case")}`, "");
    commit("edits before the close");
    const close = commit("the close");
    edit("src/t.rs", "fn b_case() {\n    assert!(true);", "fn b_case() {\n    assert!(3 == 3);");
    edit("src/t.rs", `${test("c_case")}\n`, "");
    // The trailing comment keeps git from trimming the shared last `}` into d_case's span.
    w("src/t.rs", `${readFileSync(join(root, "src/t.rs"), "utf8")}\n#[test]\nfn e_case() {\n    assert!(4 == 4);\n}\n// e_case is back\n`);
    const head = commit("edits after the close");
    const docs = [{ file: "docs/phase.md" }, { file: "docs/unk.md" }];
    const closes = [{ doc: "docs/phase.md", close, rule: "minor-bump" }, { doc: "docs/unk.md", close: null, rule: "unknown" }];
    const got = group({ repo: root, head, rows: census({ repo: root, head, docs }).rows, closes });
    const want = {
      "docs/phase.md a_case": "same-phase-before-close",
      "docs/phase.md b_case": "changed-after-close",
      "docs/phase.md c_case": "moved-renamed-or-deleted",
      "docs/phase.md d_case": "unchanged-since-a-later-citation",
      "docs/phase.md e_case": "changed-after-close",
      "docs/unk.md a_case": "unknown-close",
    };
    const seen = Object.fromEntries(got.map((r) => [`${r.doc} ${r.name}`, r.group]));
    for (const [k, v] of Object.entries(want)) if (seen[k] !== v) throw new Error(`self-test: group reads ${k} as ${JSON.stringify(seen[k])}, not ${v}`);
    if (got.length !== Object.keys(want).length) throw new Error(`self-test: group read ${JSON.stringify(Object.keys(seen))}`);
    console.log(`self-test: group decides ${got.length} rows across the ${GROUPS.length} groups`);
  } finally { rmSync(root, { recursive: true, force: true }); }
}

const here = dirname(fileURLToPath(import.meta.url));
if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  if (process.argv[2] === "--self-test" && process.argv.length === 3) selfTest();
  else if (process.argv.length === 3) {
    const lines = (f) => readFileSync(join(here, f), "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l));
    const out = group({ repo: join(here, "..", "..", "..", "..", ".."), head: process.argv[2], rows: lines("census.jsonl"), closes: lines("closes.jsonl") });
    for (const r of out) console.log(JSON.stringify(r));
    console.error(`group: ${GROUPS.map((x) => `${x} ${out.filter((r) => r.group === x).length}`).join(", ")}`);
  } else { console.error("usage: group.mjs <head> | --self-test"); process.exit(2); }
}
