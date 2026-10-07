#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// summarize.mjs — G5's numbers from the spike's raw records. Joins each
// ask's parent timeline (<id>.result.json, times since spawn plus epoch ms)
// with the window probe's JSONL (when the sheet's window appeared and
// vanished, epoch ms) and prints per-ask rows plus N / p50 / p95 / max.
// Percentiles are nearest-rank over the asks that reached the stage; nothing
// is interpolated.
//
//   node summarize.mjs --owner <sheet window owner> --windows <probe.jsonl> <result.json>...

import { readFileSync } from "node:fs";

const argv = process.argv.slice(2);
let owner = null, windowsLog = null;
const files = [];
for (let i = 0; i < argv.length; i++) {
  if (argv[i] === "--owner") owner = argv[++i];
  else if (argv[i] === "--windows") windowsLog = argv[++i];
  else files.push(argv[i]);
}
const windows = windowsLog
  ? readFileSync(windowsLog, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l))
  : [];
const sheetEvents = windows.filter((w) => (w.event === "appeared" || w.event === "vanished") && (!owner || w.owner === owner));

const rows = [];
for (const f of files) {
  const r = JSON.parse(readFileSync(f, "utf8"));
  const ev = r.events ?? [];
  const at = (pred) => ev.find(pred);
  const spawnEpoch = r.spawn_epoch_ms;
  const ready = at((e) => e.line === "ready");
  const written = at((e) => e.event === "request_written");
  const answer = at((e) => e.stream === "stdout" && /^(ok |declined|failed)/.test(e.line ?? "") && e !== ready);
  const verified = at((e) => e.event === "verified");
  const exit = at((e) => e.event === "exit");
  const endEpoch = (exit ?? answer)?.epoch_ms ?? spawnEpoch + 600000;
  const appeared = sheetEvents.find((w) => w.event === "appeared" && w.epoch_ms >= spawnEpoch && w.epoch_ms <= endEpoch + 2000);
  const vanished = appeared && sheetEvents.find((w) => w.event === "vanished" && w.window === appeared.window && w.epoch_ms >= appeared.epoch_ms);
  rows.push({
    id: r.id,
    outcome: answer?.line?.split(" ")[0] ?? "none",
    spawn_to_ready: ready?.t_ms,
    written_to_sheet: appeared && written ? appeared.epoch_ms - written.epoch_ms : undefined,
    sheet_to_vanish: appeared && vanished ? vanished.epoch_ms - appeared.epoch_ms : undefined,
    vanish_to_answer: vanished && answer ? answer.epoch_ms - vanished.epoch_ms : undefined,
    answer_to_verified: verified && answer ? verified.t_ms - answer.t_ms : undefined,
    spawn_to_answer: answer?.t_ms,
    machine_overhead:
      appeared && vanished && answer && written
        ? appeared.epoch_ms - spawnEpoch + (answer.epoch_ms - vanished.epoch_ms)
        : undefined,
    sheet_display: appeared?.display,
    verified: verified?.valid,
  });
}

const fmt = (v) => (v === undefined ? "-" : typeof v === "number" ? v.toFixed(1) : String(v));
const cols = Object.keys(rows[0] ?? {});
console.log(cols.join("\t"));
for (const r of rows) console.log(cols.map((c) => fmt(r[c])).join("\t"));

const rank = (sorted, p) => sorted[Math.max(0, Math.ceil((p / 100) * sorted.length) - 1)];
console.log("\nstage\tN\tp50\tp95\tmax");
for (const c of cols.filter((c) => typeof rows.find((r) => r[c] !== undefined)?.[c] === "number")) {
  const v = rows.map((r) => r[c]).filter((x) => typeof x === "number").sort((a, b) => a - b);
  console.log(`${c}\t${v.length}\t${fmt(rank(v, 50))}\t${fmt(rank(v, 95))}\t${fmt(v[v.length - 1])}`);
}
