#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
//
// drive.mjs — submit one job to the spike's LaunchAgent parent and wait for
// its result (gortyn/6.0). The request bytes mimic P6-2's shape — a domain
// label, the operation kind, a fresh 32-byte nonce, a digest — without
// claiming its final encoding (6.1's).
//
//   node drive.mjs --spool <dir> --id <id> --helper <path> --cmd sign|probe|enroll
//        --key <enrollment-file> [--flags a,b] [--reason <text>] [--delay <ms>]
//        [--signal-after <ms> --signal TERM|KILL] [--deadline <ms>] [--out <dir>]
//
// Prints a one-line-per-event timeline; with --out, also keeps the full
// result JSON as <out>/<id>.result.json.

import { createHash, randomBytes } from "node:crypto";
import { copyFileSync, existsSync, readFileSync, renameSync, writeFileSync } from "node:fs";

const argv = process.argv.slice(2);
const opt = {};
for (let i = 0; i < argv.length; i += 2) opt[argv[i].replace(/^--/, "")] = argv[i + 1];
for (const k of ["spool", "id", "helper", "cmd", "key"]) {
  if (!opt[k]) {
    console.error(`drive.mjs: --${k} is required`);
    process.exit(64);
  }
}

const nonce = randomBytes(32);
const digest = createHash("sha256").update(`spike ${opt.id} ${Date.now()}`).digest();
const request = Buffer.concat([Buffer.from("proxenos-approval-v1\0ssh-sign\0"), nonce, digest]);
let pub = null;
if (opt.cmd !== "enroll" && existsSync(opt.key)) {
  pub = JSON.parse(readFileSync(opt.key, "utf8")).public_key_x963_hex;
}
const job = {
  id: opt.id,
  helper: opt.helper,
  args: [opt.cmd, opt.key, ...(opt.flags ? opt.flags.split(",") : [])],
  delay_ms: Number(opt.delay ?? 0),
  after_ready: opt.cmd === "sign" ? [request.toString("hex"), opt.reason ?? "sign in to github.com (spike)"] : [],
  deadline_ms: Number(opt.deadline ?? 180000),
  verify_pubkey_hex: pub,
  request_hex: request.toString("hex"),
};
if (opt["signal-after"]) {
  job.signal_after_ms = Number(opt["signal-after"]);
  job.signal = opt.signal ?? "TERM";
}
const tmp = `${opt.spool}/.${opt.id}.job.tmp`;
writeFileSync(tmp, JSON.stringify(job));
renameSync(tmp, `${opt.spool}/${opt.id}.job.json`);
const submitted = Date.now();

const resultPath = `${opt.spool}/${opt.id}.result.json`;
while (!existsSync(resultPath)) await new Promise((r) => setTimeout(r, 50));
await new Promise((r) => setTimeout(r, 50));
const result = JSON.parse(readFileSync(resultPath, "utf8"));
if (opt.out) copyFileSync(resultPath, `${opt.out}/${opt.id}.result.json`);

console.log(`# ${opt.id}  submitted ${new Date(submitted).toISOString()}  spawn_epoch_ms ${result.spawn_epoch_ms}`);
for (const e of result.events ?? []) {
  const t = e.t_ms.toFixed(1).padStart(9);
  if (e.line !== undefined && e.stream === "stderr") {
    let d;
    try {
      d = JSON.parse(e.line);
    } catch {
      console.log(`${t}  stderr ${e.line}`);
      continue;
    }
    const { event, t_ms, epoch_ms, ...rest } = d;
    const brief = JSON.stringify(rest);
    console.log(`${t}  helper:${event} ${brief.length > 2 ? brief.slice(0, 400) : ""}`);
  } else if (e.line !== undefined) {
    const line = e.line.startsWith("ok ") ? `ok <${(e.line.length - 3) / 2} bytes>` : e.line;
    console.log(`${t}  stdout ${line}`);
  } else {
    const { t_ms, epoch_ms, ...rest } = e;
    console.log(`${t}  ${JSON.stringify(rest)}`);
  }
}
if (result.spawn_error) console.log(`spawn_error ${result.spawn_error}`);
