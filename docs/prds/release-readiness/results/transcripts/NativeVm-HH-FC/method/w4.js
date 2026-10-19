// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC
// W4 session I/O in HOME, in-process (no fork/exec in the timed loops).
const fs = require("fs"), path = require("path");
const [D, arm, rep] = process.argv.slice(2);
const now = () => process.hrtime.bigint();
const out = (w, t0, extra = "") =>
  console.log(`HH arm=${arm} rep=${rep} w=${w} ms=${Number((now() - t0) / 1000000n)} rc=0 ${extra}`);
fs.mkdirSync(D, { recursive: true });
const cfg = path.join(D, "cfg.json");
const body = JSON.stringify({ k: "x".repeat(16000) });
let t = now();
for (let i = 0; i < 200; i++) { const tmp = `${cfg}.${process.pid}.${i}.tmp`; fs.writeFileSync(tmp, body); fs.renameSync(tmp, cfg); }
out("w4a_atomic200", t);
t = now();
for (let i = 0; i < 50; i++) { const tmp = `${cfg}.${process.pid}.f${i}.tmp`; const fd = fs.openSync(tmp, "w"); fs.writeSync(fd, body); fs.fsyncSync(fd); fs.closeSync(fd); fs.renameSync(tmp, cfg); }
out("w4a_atomic_fsync50", t);
const tr = path.join(D, `t.${rep}.jsonl`);
t = now();
for (let i = 0; i < 1000; i++) fs.appendFileSync(tr, JSON.stringify({ i, role: "assistant", text: "y".repeat(200) }) + "\n");
out("w4b_append1000", t);
const lk = path.join(D, "x.lock");
t = now();
for (let i = 0; i < 200; i++) { fs.mkdirSync(lk); fs.statSync(lk); fs.rmdirSync(lk); }
out("w4c_mkdirlock200", t);
t = now();
for (let i = 0; i < 200; i++) { const l = path.join(D, `ln${i}`); fs.symlinkSync("cfg.json", l); fs.readlinkSync(l); fs.realpathSync(l); fs.unlinkSync(l); }
out("w4d_symlink200", t);
let n = 0;
const walk = (p) => { for (const e of fs.readdirSync(p, { withFileTypes: true })) { const q = path.join(p, e.name); fs.lstatSync(q); n++; if (e.isDirectory()) walk(q); } };
t = now(); walk(process.env.HOME); out("w4e_statwalk", t, `entries=${n}`);
