#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// Build docs/prds/gortyn/results/M4.3.jsonl from the PRD's own close texts.
//
// The record's `criteria[]` is SCRAPED from the committed close-text block
// rather than retyped, so the evidence cannot drift from the document it
// cites: if a close text is edited after collection, re-running this produces
// a different record and the difference is visible in git. The splice run ids
// in `derivation.splices` are scraped from the same text for the same reason.
//
//   node tools/gortyn-evidence/build-m43-record.mjs \
//     --ci-run "<id + verdict prose>" --host "<host prose>" --pin "<pin prose>" \
//     --gates "<local gate prose>" --tests "<test prose>" --verdict "<verdict>" \
//     --notes "<notes>" > docs/prds/gortyn/results/M4.3.jsonl
//
// Every field is passed in deliberately: this script derives what is
// MECHANICAL (the criteria, the splice ids, their counts) and refuses to
// invent what is a judgement (the verdict, what the gates did).

import { readFileSync } from "node:fs";

const PRD = "docs/prds/gortyn/phase-4-mesh-agent-forwarding.md";
const BLOCK_ANCHOR = "*Close texts (2026-09-19, gortyn/4.3";

function arg(name) {
  const i = process.argv.indexOf(`--${name}`);
  if (i === -1 || i + 1 >= process.argv.length) {
    throw new Error(`missing --${name}`);
  }
  return process.argv[i + 1];
}

const prd = readFileSync(PRD, "utf8");
const start = prd.indexOf(BLOCK_ANCHOR);
if (start === -1) throw new Error(`the 4.3 close-text block moved: ${BLOCK_ANCHOR}`);
// The block runs to the next top-level heading.
const rest = prd.slice(start);
const end = rest.search(/\n## /);
const block = end === -1 ? rest : rest.slice(0, end);

// One criterion per `- **P4-NNx — headline.** body` item.
//
// Split by INDEX rather than with a terminator lookahead. The first attempt
// used `(?=^- \*\*|\Z)` — and JavaScript has no `\Z`, so that reads as "the
// next item, OR the literal character Z". Every splice run id contains one
// (`20260918-223817Z-...`), so 37 of the 43 bodies were silently truncated
// mid-id while the record still claimed to be a verbatim copy of the PRD.
// Index splitting has no end-of-input escape to get wrong: each item runs
// from its own start to the next one's, and the last runs to the block end.
const criteria = [];
const bodies = [];
// 1-based line on which the close-text block starts in the PRD.
const blockStartLine = prd.slice(0, start).split("\n").length;
const starts = [];
const startRe = /^- \*\*(P4-\d+[a-z]?) — /gm;
for (const m of block.matchAll(startRe)) {
  starts.push({ id: m[1], at: m.index, headerLen: m[0].length });
}
for (let i = 0; i < starts.length; i += 1) {
  const from = starts[i].at;
  // The LAST item stops at the next italic section (`*The light review …*`),
  // not at the block end — the block carries prose after the items, and
  // without this the final criterion silently absorbs it.
  let to = i + 1 < starts.length ? starts[i + 1].at : block.length;
  if (i + 1 === starts.length) {
    const tail = /\n\n\*[A-Z]/.exec(block.slice(from));
    if (tail) to = from + tail.index;
  }
  const chunk = block.slice(from, to);
  // `- **<id> — <headline>.** <body>`: the headline ends at the closing `**`,
  // which is `[\s\S]` because these docs are HARD-WRAPPED and a bold headline
  // routinely spans two lines (a `.`-based match lost five items outright).
  const m = /^- \*\*P4-\d+[a-z]? — ([\s\S]+?)\*\*\s*([\s\S]*)$/.exec(chunk);
  if (!m) throw new Error(`could not split item ${starts[i].id} — the item shape moved`);
  bodies.push({ id: starts[i].id, text: m[2] });
  // The close text is REFERENCED, not copied. Duplicating it made 80% of the
  // record verbatim PRD prose about things the gate already checks, while the
  // part that earns the file — the tree pin, the CI run, the measured numbers
  // — was 7 KB. The line is 1-based in `criteria_source.file` AS OF
  // `criteria_source.rev`, which is this record's own pin: a bare line number
  // would drift the moment the next milestone appends its block, but one
  // qualified by a sha resolves forever via `git show <rev>:<file>`.
  const line = block.slice(0, from).split("\n").length + blockStartLine - 1;
  criteria.push({
    id: starts[i].id,
    expected: m[1].replace(/\s+/g, " ").replace(/\.$/, "").trim(),
    close_text_line: line,
    // Every item in a close-text block is a CLOSED item by construction: the
    // block only exists for items that shipped. A criterion that did not hold
    // would not have a close text, it would have an open question.
    pass: true,
    status: "evaluated",
  });
}

// Truncation canary. Run ids and symbols are backticked, so a body cut
// mid-token leaves an ODD number of backticks — which is exactly what the
// `\Z` bug produced, and what a silent re-break would produce again.
const ragged = bodies.filter((b) => (b.text.match(/`/g) || []).length % 2 !== 0);
if (ragged.length > 0) {
  throw new Error(
    `${ragged.length} close texts have unbalanced backticks (${ragged
      .map((b) => b.id)
      .join(", ")}) — the parse is truncating; fix it, do not record it`,
  );
}

// A scrape is only trustworthy if it finds everything the document lists.
const listed = [...block.matchAll(/^- \*\*(P4-\d+[a-z]?)/gm)].map((m) => m[1]);
const scraped = criteria.map((c) => c.id);
const lost = listed.filter((id) => !scraped.includes(id));
if (lost.length > 0) {
  throw new Error(
    `the scrape lost ${lost.length} of ${listed.length} items (${lost.join(", ")}) — ` +
      "the item shape moved; fix the pattern rather than recording a short record",
  );
}
if (criteria.length === 0) throw new Error("scraped zero criteria — the item shape moved");

// Splice run ids, scraped from the same prose.
const splices = [...new Set([...block.matchAll(/`(\d{8}-\d{6}Z-\d+-\d{6})`/g)].map((m) => m[1]))];

const record = {
  hypothesis: "M4.3",
  run_id: arg("run-id"),
  ci_run: arg("ci-run"),
  host: arg("host"),
  pin: arg("pin"),
  criteria_source: {
    file: PRD,
    rev: arg("rev"),
    note:
      "`criteria[].close_text_line` is 1-based in `file` AS OF `rev` — resolve with `git show <rev>:<file>`, not against the working tree, which moves every milestone. The close text is the authority; this record indexes it and pins the tree it was true on.",
  },
  derivation: {
    gates_local: arg("gates"),
    tests: arg("tests"),
    splices: {
      instrument: "panoptest `discriminate` / `discriminate-package`; a zero-selected filterset is an instrument_error, never a green",
      run_ids_in_close_texts: splices,
      count_in_close_texts: splices.length,
      note:
        "The close texts cite far more discriminating splices than appear here as ids: S4a's and S4b's were recorded in the session scratch as they ran and are summarised per item, while the ids scraped mechanically are those written into the committed PRD text. The count is of the latter, deliberately — this field reports what the DOCUMENT can be checked against.",
    },
  },
  criteria,
  criteria_count: criteria.length,
  verdict: arg("verdict"),
  notes: arg("notes"),
};

process.stdout.write(JSON.stringify(record) + "\n");
