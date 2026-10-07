#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/6.5 close S1 — the M6.5 instrument: every flagship attempt of the
// 2026-10-06 fleet-ops day (P6-25/26) re-derives from the committed
// transcripts, and so do the session claims the close cites (the finite
// ledger, arm 6's expired approval, the SIGTERM drain's numbers, the
// inference gate). It COLLECTS nothing. Modes:
//
//   node tools/gortyn-m65/validate-m65-evidence.mjs --pack <staged tree> <transcripts dir>
//       option C (close plan, decision 1): one text file per attempt,
//       checkpoint and drain trial; refuses a tree that is not S0's curated
//       one, and proves the round trip before writing;
//   node tools/gortyn-m65/validate-m65-evidence.mjs --unpack <transcripts dir> <out dir>
//       restore the staged tree, checking every sha256, the curation
//       manifest and each attempt's own inputs.sha256;
//   node tools/gortyn-m65/validate-m65-evidence.mjs --assemble --rev <sha>
//       run every check and print the `derivation` keys for the record stub;
//   node tools/gortyn-m65/validate-m65-evidence.mjs
//       re-derive and compare, key by key, with `results/M6.5.jsonl`;
//   node tools/gortyn-m65/validate-m65-evidence.mjs --self-test
//       the baseline passes, and each design §6 escape turns ITS check red
//       on a mutated copy (README.md has the table).
// Every mode but --self-test and --pack takes `--transcripts <dir>` to read
// another directory than the repository's.
//
// The span is the ONE contiguous mac-dev audit read; an attempt's rows are
// the span sliced (bookmark, final fence], never capped at its destroy row or
// a provisional capture. Clocks: host wall/monotonic pairs are compared only
// with each other; a guest stamp maps to host wall through its own
// handshake's offset interval, as an interval.

import { createHash } from "node:crypto";
import { spawnSync } from "node:child_process";
import { existsSync, lstatSync, mkdirSync, mkdtempSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const REPO = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..");
const TRANSCRIPTS = join(REPO, "docs/prds/gortyn/results/transcripts");
const RECORD = join(REPO, "docs/prds/gortyn/results/M6.5.jsonl");

// The staged tree's two roots, and the directories option C packs: each
// immediate subdirectory becomes ONE file `<dst><name>.json`.
const ROOTS = ["M6.5", "M6-ops"];
const PACKED = [["M6.5/flagship/", "M6.5/attempts/"], ["M6.5/checkpoints/", "M6.5/checkpoints/"], ["M6.5/drain/", "M6.5/drain/"]];
const MANIFEST = "M6.5/curation/report.json";
const SPAN = "M6.5/audit-span-mac-dev.jsonl";

// The flagship ran on this build. The record's rev may differ from it only on
// these paths (README.md, "The pin").
const FLAGSHIP_HEAD = "106b22ac";
const PIN_ALLOW = [
  /^docs\//,
  /^tools\/gortyn-m65\//,
  /^\.gitattributes$/,
  /^app\/src-tauri\/src\/launchd\.rs$/,
  /^app\/src-tauri\/src\/systemd\.rs$/,
  /^tools\/selfhost\/selfhost$/,
  /^tools\/selfhost\/test-selfhost-plist\.sh$/,
  /^panoptest\.toml$/,
  /^\.githooks\/pre-push(-table\.sh)?$/,
  /^changelog\.d\/[^/]+$/,
  /^\.claude\/rules\/mesh\.md$/,
];
// Allowed only when every changed line is a comment or blank: P6-27's two
// comment amendments in the audit proto. Judged line by line, never by path.
const PIN_COMMENT_ONLY = [/^proto\/audit_events\.proto$/];

// The day's classified unsuccessful attempts (day/rulings.md, 16:01 "Expected
// F FAILs"). m65 must re-derive each as FAIL, and nothing else as FAIL.
const EXPECTED_FAILS = {
  "pf-flagship-1": "the 2026-10-05 classified Bitwarden miss",
  "dry-arm9-shared-1": "rig defect 1 (fixed, re-proved as -3)",
  "dry-arm9-shared-2": "rig defect 2 (fixed, re-proved as -3)",
  "drain2-A-1": "trial2-1 UNSUCCESSFUL: B1 not held",
  "drain2-B-1": "trial2-1 UNSUCCESSFUL: B1 not held",
};

// Design numbers (design.md §4.2–4.3, §6), never tuned here.
const SLEW_PPM = 80; // "ordinary 80 ppm slew over 75 s (6 ms) is a diagnostic"
const E3_THRESHOLD_S = 15;
const EXIT_TIMEOUT_FACTOR = 1.5;
const NOTICE_LAG_S = 1.1;
const ARM6 = { lead_s: 10, handshake_by_s: 12, rtt_max_s: 2, rounds: 10, touch_plan_s: [2, 10] };
const DRAIN = {
  a_clients: 32, b_loops: 8, queued_min_wait_ms: 1000,
  trigger_after_ia_s: 5, trigger_by_ga_s: 20, b_prompt_window_s: 60,
  a_handshake_s: 20, a_clients_s: 30, wall_slack_s: 60,
};
const SIGN = 13, IDS = 11;
const AGENT_REQUEST_TYPES = [IDS, SIGN, 27]; // 27: the ssh client's session-bind extension
// §4.2 arm 9's real-harness task: a clone made with the setup (one
// fetch-class login), then edit, commit, push; pull; edit, commit, push.
const ARM9_CLAUDE_TASK = { push: 2, fetch_class: 2, session_push: 2, session_pull: 1 };
const K_F_PUSH_ARMS = ["arm2", "arm2b", "arm4", "arm7", "arm3", "arm8"]; // §4.1 "Push arms' repos"
const FACTOR = ["factor_kind", "factor_policy", "factor_key_fp", "factor_registration"];

const DERIVED_KEYS = ["transcripts", "harvest", "checkpoints", "attempts", "finite_ledger", "arm6", "drain", "inference", "code_diff_since_flagship"];

// ------------------------------------------------------------------ helpers

const sha = (b) => createHash("sha256").update(b).digest("hex");
const lines = (s) => (s ?? "").split("\n").filter(Boolean);
const absent = (v) => v === undefined || v === null;
const isNum = (v) => typeof v === "number" && Number.isFinite(v);
const hasFactor = (p) => FACTOR.every((k) => !!p[k]);
const validWait = (p) => Number.isSafeInteger(p.approval_wait_ms) && p.approval_wait_ms >= 0
  && [15, 30, 60, 90].includes(p.approval_timeout_secs);
const ceil5 = (x) => Math.ceil(x / 5) * 5;
const r6 = (x) => (isNum(x) ? Number(x.toFixed(6)) : x);

// RFC 3339 with up to nine fraction digits, as seconds (Date.parse keeps ms only).
function isoSec(ts) {
  const m = /^(\d{4})-(\d\d)-(\d\d)T(\d\d):(\d\d):(\d\d)(\.\d+)?Z$/.exec(ts ?? "");
  if (!m) return NaN;
  return Date.UTC(+m[1], +m[2] - 1, +m[3], +m[4], +m[5], +m[6]) / 1000 + (m[7] ? Number(m[7]) : 0);
}

function gitIn(cwd, args, { env } = {}) {
  const r = spawnSync("git", ["-C", cwd, ...args], { encoding: "utf8", env, maxBuffer: 2 ** 31 });
  if (r.status !== 0) throw Object.assign(new Error(`git ${args.join(" ")}: ${(r.stderr || "").trim()}`), { gap: true });
  return r.stdout;
}

// ------------------------------------------------------------------ option C: pack / unpack

const TEXT = new TextDecoder("utf-8", { fatal: true, ignoreBOM: true });
function asText(b) {
  try {
    const s = TEXT.decode(b);
    return Buffer.from(s, "utf8").equals(b) ? s : null;
  } catch {
    return null;
  }
}

const safeRel = (p) => typeof p === "string" && p.length > 0 && !p.startsWith("/") && !p.includes("\\")
  && p.split("/").every((s) => s && s !== "." && s !== "..");

function packTarget(rel) {
  for (const [src, dst] of PACKED) {
    if (!rel.startsWith(src)) continue;
    const rest = rel.slice(src.length), i = rest.indexOf("/");
    if (i <= 0) throw new Error(`${rel}: a loose file inside a packed directory`);
    return { pack: `${dst}${rest.slice(0, i)}.json`, entry: rest.slice(i + 1) };
  }
  return null;
}

function packSource(rel) {
  for (const [src, dst] of PACKED) {
    if (!rel.startsWith(dst)) continue;
    const m = /^([^/]+)\.json$/.exec(rel.slice(dst.length));
    if (m) return `${src}${m[1]}/`;
  }
  return null;
}

// {path → {sha256, bytes, text | base64}}, one entry per line, keys in byte order.
export function pack(files) {
  const out = new Map(), groups = new Map();
  for (const rel of [...files.keys()].sort()) {
    const t = packTarget(rel);
    if (!t) { out.set(rel, files.get(rel)); continue; }
    if (!groups.has(t.pack)) groups.set(t.pack, []);
    groups.get(t.pack).push([t.entry, files.get(rel)]);
  }
  for (const [p, entries] of groups) {
    if (out.has(p)) throw new Error(`${p}: a loose file already has the pack's name`);
    const body = entries.map(([e, b]) => {
      const text = asText(b);
      const v = text === null ? { sha256: sha(b), bytes: b.length, base64: b.toString("base64") } : { sha256: sha(b), bytes: b.length, text };
      return `${JSON.stringify(e)}: ${JSON.stringify(v)}`;
    });
    out.set(p, Buffer.from(`{\n${body.join(",\n")}\n}\n`, "utf8"));
  }
  return out;
}

export function unpack(tree) {
  const files = new Map(), problems = [];
  for (const [rel, buf] of tree) {
    const src = packSource(rel);
    if (!src) { files.set(rel, buf); continue; }
    let obj;
    try { obj = JSON.parse(buf.toString("utf8")); } catch (e) { problems.push(`${rel}: not JSON (${e.message})`); continue; }
    if (!obj || typeof obj !== "object" || Array.isArray(obj)) { problems.push(`${rel}: not a {path → entry} map`); continue; }
    for (const [entry, v] of Object.entries(obj)) {
      const where = `${rel} → ${entry}`;
      if (!safeRel(entry)) { problems.push(`${where}: unsafe path`); continue; }
      const keys = Object.keys(v && typeof v === "object" ? v : {}).sort().join(",");
      if (keys !== "bytes,sha256,text" && keys !== "base64,bytes,sha256") { problems.push(`${where}: entry keys {${keys}}`); continue; }
      const data = "text" in v ? Buffer.from(v.text, "utf8") : Buffer.from(v.base64, "base64");
      if (data.length !== v.bytes) problems.push(`${where}: ${data.length} bytes, the entry says ${v.bytes}`);
      if (sha(data) !== v.sha256) problems.push(`${where}: sha256 mismatch`);
      const out = src + entry;
      if (files.has(out) || tree.has(out)) problems.push(`${where}: collides with ${out}`);
      files.set(out, data);
    }
  }
  return { files, problems };
}

// The staged tree must be S0's: every file in `report.json`'s `kept` list,
// byte for byte, and nothing else (the manifest itself excepted).
export function verifyManifest(files) {
  const problems = [];
  let kept;
  try { kept = JSON.parse(files.get(MANIFEST).toString("utf8")).kept; } catch { return [`${MANIFEST}: missing or not JSON`]; }
  for (const [rel, b] of files) {
    if (rel === MANIFEST) continue;
    const k = kept[rel];
    if (!k) problems.push(`${rel}: not in the curation manifest`);
    else if (k.bytes !== b.length || k.sha256 !== sha(b)) problems.push(`${rel}: differs from the curation manifest`);
  }
  for (const rel of Object.keys(kept)) if (!files.has(rel)) problems.push(`${rel}: in the manifest, missing from the tree`);
  return problems;
}

// Each attempt's host/inputs.sha256 is an append log written at launch
// (`rig/lib.sh:22`; `rig/run-arm.sh:48` re-hashes a rewritten ssh config),
// so the LAST line for a path is the one that binds. `ws/keys/` copies were
// not committed: stage.py proved them identical to `M6.5/keys/`.
export function verifyInputs(files) {
  const problems = [];
  const attempts = new Set([...files.keys()].map((r) => /^M6\.5\/flagship\/([^/]+)\//.exec(r)?.[1]).filter(Boolean));
  for (const a of [...attempts].sort()) {
    const f = files.get(`M6.5/flagship/${a}/host/inputs.sha256`);
    if (!f) { problems.push(`${a}: no host/inputs.sha256`); continue; }
    const last = new Map();
    for (const l of lines(f.toString("utf8"))) {
      const m = /^([0-9a-f]{64})\s+(\S.*)$/.exec(l), p = m && /\/6-ops\/flagship\/([^/]+)\/(.+)$/.exec(m[2]);
      if (!p || p[1] !== a) { problems.push(`${a}: inputs.sha256 line not for this attempt: ${l}`); continue; }
      last.set(p[2], m[1]);
    }
    for (const [path, h] of last) {
      const target = path.startsWith("ws/keys/") ? `M6.5/keys/${path.slice("ws/keys/".length)}` : `M6.5/flagship/${a}/${path}`;
      const b = files.get(target);
      if (!b) problems.push(`${a}: ${path} missing (${target})`);
      else if (sha(b) !== h) problems.push(`${a}: ${path} differs from its launch-time hash`);
    }
  }
  return problems;
}

function readTree(root) {
  const out = new Map();
  const walk = (rel) => {
    for (const e of readdirSync(join(root, rel)).sort()) {
      const child = `${rel}/${e}`, st = lstatSync(join(root, child));
      if (st.isDirectory()) walk(child);
      else if (st.isFile()) out.set(child, readFileSync(join(root, child)));
      else throw new Error(`${child}: not a regular file`);
    }
  };
  for (const r of ROOTS) {
    if (!existsSync(join(root, r))) throw Object.assign(new Error(`${join(root, r)}: missing`), { gap: true });
    walk(r);
  }
  return out;
}

function writeTree(root, files) {
  for (const [rel, b] of files) {
    mkdirSync(dirname(join(root, rel)), { recursive: true });
    writeFileSync(join(root, rel), b);
  }
}

const sameTree = (a, b) => a.size === b.size && [...a].every(([k, v]) => b.has(k) && b.get(k).equals(v));

// ------------------------------------------------------------------ inputs

export function loadInputs(dir = TRANSCRIPTS) {
  const tree = readTree(dir);
  const { files, problems: packProblems } = unpack(tree);
  const text = new Map();
  for (const [rel, b] of files) if (!rel.endsWith(".png") && rel !== SPAN) text.set(rel, b.toString("utf8"));
  const span = [], spanProblems = [];
  const spanBuf = files.get(SPAN);
  if (!spanBuf) spanProblems.push(`${SPAN}: missing`);
  else lines(spanBuf.toString("utf8")).forEach((l, i) => {
    try { span.push(JSON.parse(l)); } catch { spanProblems.push(`${SPAN}:${i + 1} is not JSON`); }
  });
  return {
    files: text, span,
    transcript: {
      tree_files: tree.size, packs: [...tree.keys()].filter(packSource).length, staged_files: files.size,
      span_sha256: spanBuf ? sha(spanBuf) : null,
      pack: packProblems, manifest: verifyManifest(files), inputs: verifyInputs(files), span_parse: spanProblems,
    },
  };
}

const parseEnv = (s) => Object.fromEntries(lines(s).map((l) => /^([A-Z_0-9]+)="([^"]*)"/.exec(l)).filter(Boolean).map((m) => [m[1], m[2]]));
const firstKv = (s, k) => new RegExp(`(?:^|\\s)${k}=(\\S+)`, "m").exec(s ?? "")?.[1];

function parseLaunches(s) {
  return lines(s).filter((l) => l.includes("/flagship/")).map((l) => {
    const [spec, dir, bookmark, sandbox] = l.split(/\s+/);
    return { spec, attempt: dir.split("/").pop(), bookmark: Number(bookmark), sandbox };
  });
}

// "<iso> LEVEL target: message" log lines.
function logEvents(s) {
  return lines(s).map((l) => { const m = /^(\S+Z)\s+(\w+)\s+(.*)$/.exec(l); return m && { ts: m[1], t: isoSec(m[1]), level: m[2], msg: m[3] }; }).filter(Boolean);
}

// ------------------------------------------------------------------ protobuf (ruling D: m65 carries its own decoder)

function varint(b, i) {
  let r = 0n, s = 0n;
  for (;;) {
    if (i >= b.length) throw new Error("truncated varint");
    const c = b[i++];
    r |= BigInt(c & 0x7f) << s; s += 7n;
    if (!(c & 0x80)) return [r, i];
  }
}

// Top-level fields only, as the day's pbstr.py: varint → number, length-
// delimited → UTF-8 when valid, else hex.
export function decodeTopLevel(hex) {
  const b = Buffer.from(hex, "hex"), out = new Map();
  let i = 0;
  while (i < b.length) {
    let key; [key, i] = varint(b, i);
    const f = Number(key >> 3n), wt = Number(key & 7n);
    if (wt === 0) { let v; [v, i] = varint(b, i); out.set(f, Number(v)); }
    else if (wt === 2) {
      let n; [n, i] = varint(b, i); n = Number(n);
      if (i + n > b.length) throw new Error("truncated field");
      const v = b.subarray(i, i + n); i += n;
      const t = asText(v); out.set(f, t === null ? v.toString("hex") : t);
    } else if (wt === 1) { out.set(f, b.subarray(i, i + 8).toString("hex")); i += 8; }
    else if (wt === 5) { out.set(f, b.subarray(i, i + 4).toString("hex")); i += 4; }
    else throw new Error(`wire type ${wt}`);
  }
  return out;
}

// The day's python-repr decode line: `<seq> <kind> {1: 'x', 6: 10, ...}`.
function parseDecodedLine(l) {
  const m = /^(\d+) (\S+) \{(.*)\}$/.exec(l);
  if (!m) return null;
  const fields = new Map();
  for (const f of m[3].matchAll(/(\d+): (?:'((?:[^'\\]|\\.)*)'|(-?\d+))/g)) fields.set(Number(f[1]), f[2] !== undefined ? f[2] : Number(f[3]));
  return { seq: Number(m[1]), kind: m[2], fields };
}

// ------------------------------------------------------------------ the pin

export function codeDiffSinceFlagship(cwd, from, to, env) {
  const changed = gitIn(cwd, ["diff", "--name-only", from, to], { env }).split("\n").filter(Boolean);
  const commentOnly = (p) => {
    let inHunk = false;
    return gitIn(cwd, ["diff", "-U0", from, to, "--", p], { env }).split("\n").every((l) => {
      if (l.startsWith("@@")) { inHunk = true; return true; }
      if (!inHunk || !/^[+-]/.test(l)) return true;
      return /^[+-]\s*(\/\/.*)?$/.test(l);
    });
  };
  const allowed = (p) => PIN_ALLOW.some((re) => re.test(p)) || (PIN_COMMENT_ONLY.some((re) => re.test(p)) && commentOnly(p));
  return { from, to, changed: changed.length, outside_allowlist: changed.filter((p) => !allowed(p)) };
}

// ------------------------------------------------------------------ the expected rows per spec (§4.1 FB-Q31, §4.2)

const signMatches = (e, r) => r.payload.key_fingerprint === e.key && r.payload.outcome === e.outcome
  && (e.reason === undefined || r.payload.reason === e.reason) && (e.kind === undefined || r.payload.sign_kind === e.kind)
  && (e.ns === undefined || r.payload.namespace === e.ns) && (e.grant === undefined || r.payload.grant_id === e.grant);

const approvalFields = (p) => ["human_in_loop", "approval_wait_ms", "approval_timeout_secs", "approved"]
  .filter((k) => !absent(p[k])).concat(FACTOR.filter((k) => p[k]));

function verdictMatches(e, r) {
  const p = r.payload;
  if (r.event_kind !== e.ev || (e.reason !== undefined && p.reason !== e.reason) || (e.grant !== undefined && (p.grant_id || "") !== e.grant)) return false;
  if (e.shape === "queued") { // §4.3: a QUEUED exit — no grant, no factor, counted false present, approved absent
    return p.human_in_loop === true && validWait(p) && p.counted === false
      && FACTOR.every((k) => absent(p[k]) || p[k] === "") && absent(p.approved)
      && (e.timeout === undefined || p.approval_timeout_secs === e.timeout);
  }
  if (e.shape === "ask") { // an ask that read readiness carries the factor fields
    // The flagship's factor vocabulary at 106b22ac, not merely truthy strings.
    return p.human_in_loop === true && validWait(p)
      && p.factor_kind === "macos_secure_enclave" && p.factor_policy === "biometry_current_set"
      && p.factor_registration === "seat_enrolled" && /^sha256:[0-9a-f]{64}$/.test(p.factor_key_fp ?? "")
      && (e.counted === undefined || p.counted === e.counted) && (e.timeout === undefined || p.approval_timeout_secs === e.timeout)
      && (e.minWait === undefined || Number(p.approval_wait_ms) >= e.minWait)
      && (e.approvedTrue ? p.approved === true : absent(p.approved));
  }
  return approvalFields(p).length === 0 && (e.counted === undefined || p.counted === e.counted);
}

// Exact multiset: each expected entry claims n rows; nothing may be left.
function multiset(expected, actual, match) {
  const left = [...actual], misses = [];
  for (const e of expected) {
    const n = e.n ?? 1;
    let got = 0;
    for (let i = 0; i < left.length && got < n;) if (match(e, left[i])) { left.splice(i, 1); got++; } else i++;
    if (got !== n) misses.push(`${n} × ${JSON.stringify(e)}: matched ${got}`);
  }
  return { ok: misses.length === 0 && left.length === 0, misses, extra: left.map((r) => r.sequence) };
}

function specs(E) {
  const S = (key, outcome, o = {}) => ({ key, outcome, ...o });
  const standing = (n = 1) => ({ ev: "grant.allowed", grant: E.G_GH2, shape: "plain", counted: false, n });
  const ask = (ev, grant, o = {}) => ({ ev, grant, shape: "ask", counted: false, ...o });
  const plain = (ev, reason, n = 1) => ({ ev, reason, shape: "plain", n });
  const s = {
    "pf-flagship": {
      signs: [S(E.FP_FETCH, "served", { kind: "userauth" }), S(E.FP_FETCH, "refused", { reason: "no_matching_grant", kind: "sshsig", ns: "git" })],
      verdicts: [standing(), plain("grant.denied", "no_matching_grant")], notice: ["refusal", "no_matching_grant", E.FP_FETCH],
    },
    "pf-rerun": { signs: [S(E.FP_FETCH, "served", { kind: "userauth" })], verdicts: [standing()] },
    "pf-deny": { signs: [], verdicts: [] },
    "dry-cmprobe": { signs: [], verdicts: [] },
    "inf-check": { signs: [], verdicts: [] },
    pc: {
      signs: [S(E.FP_FETCH, "served", { kind: "userauth" })], verdicts: [standing()],
      guest: [["ssh-add.txt", /proxenos-touch-finite|SHA256:LVaTK/], ["ssh-add.txt", /some uses may need human approval/]],
    },
    arm2: {
      signs: [S(E.FP_F, "served", { kind: "userauth", grant: E.G_FINITE }), S(E.FP_FETCH, "served")],
      verdicts: [ask("grant.allowed", E.G_FINITE, { counted: true, timeout: 30 }), standing()],
    },
    arm4: {
      signs: [S(E.FP_F, "refused", { reason: "approval_timeout" })],
      verdicts: [ask("grant.denied", E.G_FINITE, { reason: "approval_timeout", counted: true, timeout: 30, minWait: 30000 })],
      notice: ["push", "approval_timeout", E.FP_F],
    },
    arm7: {
      signs: [S(E.FP_F, "refused", { reason: "approval_declined" })],
      verdicts: [ask("grant.denied", E.G_FINITE, { reason: "approval_declined", counted: true, timeout: 30 })],
      notice: ["push", "approval_declined", E.FP_F],
    },
    arm3: {
      signs: [S(E.FP_F, "refused", { reason: "budget_exhausted" })],
      verdicts: [ask("grant.denied", E.G_FINITE, { reason: "budget_exhausted", counted: false, timeout: 30, approvedAbsent: true })],
      notice: ["push", "budget_exhausted", E.FP_F],
    },
    arm5a: {
      signs: [S(E.FP_F, "refused", { reason: "no_matching_grant", kind: "sshsig", ns: "git" })],
      verdicts: [plain("grant.denied", "no_matching_grant")], notice: ["sign", "no_matching_grant", E.FP_F], adjacent: true,
    },
    arm5b: {
      signs: [S(E.FP_U, "refused", { reason: "no_matching_grant", kind: "sshsig", ns: "file" })],
      verdicts: [plain("grant.denied", "no_matching_grant")], notice: ["sign", "no_matching_grant", E.FP_U], adjacent: true,
    },
    arm6: {
      signs: [S(E.FP_X, "refused", { reason: "grant_expired", kind: "sshsig", ns: "git" })],
      verdicts: [ask("grant.denied", E.G_EXPIRE, { reason: "grant_expired", counted: true, approvedTrue: true })],
      notice: ["sign", "grant_expired", E.FP_X], guestNoSig: true, adjacent: true,
    },
    "arm6-dry": {
      signs: [S(E.FP_FETCH, "refused", { reason: "no_matching_grant", kind: "sshsig", ns: "git" })],
      verdicts: [plain("grant.denied", "no_matching_grant")], notice: ["sign", "no_matching_grant", E.FP_FETCH], guestNoSig: true,
    },
    arm8: {
      signs: [S(E.FP_F, "refused", { reason: "prompt_unavailable" })], verdicts: [plain("grant.denied", "prompt_unavailable")],
      notice: ["push", "prompt_unavailable", E.FP_F], guest: [["ssh-add.txt", /some uses may not be available to this sandbox/]],
    },
    "arm9-setup": {
      signs: [S(E.FP_FETCH, "served", { n: 6 }), S(E.FP_U, "served", { n: 2, grant: E.G_UNLIM })],
      verdicts: [standing(6), ask("grant.allowed", E.G_UNLIM, { n: 2 })],
    },
    "arm9-ro": { signs: [S(E.FP_FETCH, "served", { n: 2 })], verdicts: [standing(2)] },
    "arm9-nosetup": { signs: [S(E.FP_U, "served", { n: 8, grant: E.G_UNLIM })], verdicts: [ask("grant.allowed", E.G_UNLIM, { n: 8 })] },
    "arm9-shared": {
      signs: [S(E.FP_U, "served", { n: 1, grant: E.G_UNLIM })], verdicts: [ask("grant.allowed", E.G_UNLIM, { n: 1 })],
      guest: [["check.stderr", /Master running/]],
    },
    // Operator ruling, close S1: graded for real (the day ran it in "dump"
    // mode). The expected rows come from the run's own logins: each push an
    // ask under the unlimited allowance, each fetch-class login a standing sign.
    "arm9-claude": { fromLogins: true },
    "rehearse-confirm": { signs: [S(E.FP_U, "served", { n: 1, grant: E.G_UNLIM })], verdicts: [ask("grant.allowed", E.G_UNLIM, { n: 1 })] },
    "dry-arm9-setup": { signs: [S(E.FP_FETCH, "served", { n: 8, kind: "userauth" })], verdicts: [standing(8)] },
    "dry-arm9-shared": {
      signs: [S(E.FP_FETCH, "served", { n: 1, kind: "userauth" })], verdicts: [standing(1)],
      guest: [["check.stderr", /Master running/], ["check2.stderr", /Master running/]],
    },
    "dry-arm9-ro": { signs: [S(E.FP_FETCH, "served", { n: 2 })], verdicts: [standing(2)] },
    "dry-drain2-A": {
      signs: [S(E.FP_FETCH, "refused", { n: 32, reason: "no_matching_grant", kind: "sshsig", ns: "git" })],
      verdicts: [plain("grant.denied", "no_matching_grant", 32)],
    },
    "dry-drain2-B": { signs: [S(E.FP_FETCH, "served", { n: 8, kind: "userauth" })], verdicts: [standing(8)] },
    "drain1-A": { drain: "A" }, "drain2-A": { drain: "A" }, "drain1-B": { drain: "B" }, "drain2-B": { drain: "B" },
  };
  s.arm2b = s.arm2; // §4.2 "2b — the margin": arm 2's SIGNs again (the day graded it as `arm2`)
  return s;
}

function logins(s) {
  const ls = lines(s), probe = (l) => /login start: -G /.test(l);
  return {
    push: ls.filter((l) => /git-receive-pack/.test(l)).length,
    fetch_class: ls.filter((l) => /git-upload-pack/.test(l)).length,
    other: ls.filter((l) => !probe(l) && !/git-(receive|upload)-pack/.test(l)).length,
  };
}

// The notice predicate (§4.1, CX-Q14): reason and key match, at >= T0, the
// FIRST matching read <= 1.1 s after the act's return.
function noticePredicate(log, act, reason, fp, T0) {
  const ret = new RegExp(`act ${act} return wall=([0-9.]+)`).exec(log);
  if (!ret) return { ok: false, why: `no "act ${act} return" line` };
  for (const m of log.matchAll(/notice read (\d+) wall=([0-9.]+) elapsed_ms=\d+: (.*)/g)) {
    const at = / at=(\S+) /.exec(m[3]), rs = / reason=(\S+) /.exec(m[3]), k = / key=(\S+) /.exec(m[3]);
    if (!at || !rs || !k) continue;
    if (rs[1] === reason && k[1] === fp && Date.parse(at[1]) / 1000 >= T0) {
      const lag = Number(m[2]) - Number(ret[1]);
      return { ok: lag <= NOTICE_LAG_S, read: Number(m[1]), lag_s: r6(lag), at: at[1] };
    }
  }
  return { ok: false, why: "no matching read (reason, key, at >= T0)" };
}

// ------------------------------------------------------------------ derive

export function derive(I, opts = {}) {
  const checks = [];
  const add = (id, ok, detail, kind = "verdict", attempts = []) => { checks.push({ id, ok: !!ok, detail: String(detail ?? ""), kind, attempts }); };
  const T = (rel) => I.files.get(rel);
  const derivation = {};

  // --- the transcripts (option C) ---------------------------------------
  const tp = I.transcript;
  add("transcripts.packs_verify", tp.pack.length === 0, tp.pack.slice(0, 5).join("; "), "evidence");
  add("transcripts.manifest_matches_curation", tp.manifest.length === 0, tp.manifest.slice(0, 5).join("; "), "evidence");
  add("transcripts.inputs_sha256", tp.inputs.length === 0, tp.inputs.slice(0, 5).join("; "), "evidence");
  add("transcripts.span_parses", tp.span_parse.length === 0, tp.span_parse.slice(0, 3).join("; "), "evidence");
  derivation.transcripts = { tree_files: tp.tree_files, packs: tp.packs, staged_files: tp.staged_files, span_sha256: tp.span_sha256 };

  const E = parseEnv(T("M6.5/rig/rig.env"));
  const SPECS = specs(E);
  const launches = parseLaunches(T("M6.5/launch-index.txt"));
  // The index is evidence too: omitting a passing launch must not shrink the
  // population silently. Packed attempts provide an independent inventory.
  const packedAttempts = [...new Set([...I.files.keys()].map((p) => /^M6\.5\/flagship\/([^/]+)\//.exec(p)?.[1]).filter(Boolean))].sort();
  const indexedAttempts = launches.map((l) => l.attempt).sort();
  add("attempts.index_covers_transcripts_once", JSON.stringify(indexedAttempts) === JSON.stringify(packedAttempts)
    && new Set(launches.map((l) => l.sandbox)).size === launches.length,
    `${launches.length} indexed, ${packedAttempts.length} packed; each attempt and sandbox must occur once`, "evidence");
  const sandboxOf = Object.fromEntries(launches.map((l) => [l.attempt, l.sandbox]));
  const attemptOfSandbox = Object.fromEntries(launches.map((l) => [l.sandbox, l.attempt]));

  // --- producer checkpoints (§4.1 completion procedure) -----------------
  const cps = lines(T("M6.5/checkpoint-index.txt")).map((l) => { const [label, fence] = l.split(/\s+/); return { label, fence: Number(fence) }; });
  for (const c of cps) {
    const base = `M6.5/checkpoints/${c.label}`, why = [];
    let cj, sj, fj;
    try { cj = JSON.parse(T(`${base}/checkpoint.json`)); } catch { why.push("checkpoint.json missing"); }
    try { sj = JSON.parse(T(`${base}/sigterm.json`)); } catch { why.push("sigterm.json missing"); }
    try { fj = JSON.parse(T(`${base}/fence/fence.json`)); } catch { why.push("fence.json missing"); }
    const ev = logEvents(T(`${base}/log-slice.txt`));
    const sigLine = ev.find((e) => /proxd: shutdown signal received/.test(e.msg));
    const done = sigLine && ev.find((e) => e.t >= sigLine.t && /proxd: shutdown complete/.test(e.msg));
    if (sj && sj.send_ok !== true) why.push("no successful send");
    if (!sigLine || !done) why.push("no old-instance `shutdown complete` after the signal (a forced exit is not the barrier)");
    if (sj && sj.complete !== true) why.push("the observer did not see completion");
    if (cj && !(cj.new_pid && cj.new_pid !== cj.old_pid && isNum(cj.healthy_hires))) why.push("no healthy replacement instance");
    if (fj && fj.complete !== true) why.push("fence discovery incomplete");
    if (fj && fj.fence !== c.fence) why.push(`index fence ${c.fence} ≠ fence.json ${fj.fence}`);
    if (cj && fj && cj.fence?.fence !== fj.fence) why.push("checkpoint.json fence ≠ fence.json");
    if (fj && done && Date.parse(fj.at) / 1000 < done.t) why.push("the fence was read before the barrier");
    if (fj && cj && Date.parse(fj.at) / 1000 < cj.healthy_hires - 1e-3) why.push("the fence was read before the replacement was healthy");
    const reopened = /audit reopened: newest sequence (\d+)/.exec(T(`${base}/checkpoint.log`) ?? "");
    if (fj && reopened && fj.fence < Number(reopened[1])) why.push("fence below the reopened audit's newest row");
    c.complete = why.length === 0;
    c.why = why;
    c.sig = sj; c.signal = sigLine; c.done = done; c.warn = !!(sigLine && done && ev.some((e) => e.t >= sigLine.t && e.t <= done.t && e.level === "WARN" && /proxd: drain timeout/.test(e.msg)));
  }
  const ordered = cps.every((c, i) => i === 0 || c.fence > cps[i - 1].fence);
  const final = cps.at(-1);
  add("checkpoints.fences_increase", cps.length > 0 && ordered, cps.map((c) => `${c.label}=${c.fence}`).join(" "), "evidence");
  for (const c of cps) add(`checkpoints.${c.label}.complete`, c.complete, c.why.join("; "), c === final ? "evidence" : "claim");
  derivation.checkpoints = cps.map((c) => ({ label: c.label, fence: c.fence, complete: c.complete, warn: c.warn, ...(c.complete ? {} : { why: c.why }) }));

  // --- the span ----------------------------------------------------------
  const pos = new Map();
  let ascending = true;
  I.span.forEach((r, i) => { if (i && r.sequence <= I.span[i - 1].sequence) ascending = false; pos.set(r.sequence, i); });
  const lo = launches.length ? Math.min(...launches.map((l) => l.bookmark)) + 1 : NaN;
  const hi = final?.fence;
  const missing = [];
  if (isNum(lo) && isNum(hi)) for (let s = lo; s < hi && missing.length < 5; s++) if (!pos.has(s)) missing.push(s);
  add("harvest.span_reaches_the_final_fence", isNum(hi) && pos.has(hi), `final fence ${hi}, span last ${I.span.at(-1)?.sequence}`, "evidence");
  add("harvest.span_has_no_gap", ascending && missing.length === 0, `${ascending ? "" : "not ascending; "}${missing.length ? `missing ${missing.join(",")}` : ""}`, "evidence");
  const overshoot = I.span.filter((r) => r.sequence > hi).length;
  derivation.harvest = { first: lo, final_fence: hi, final_checkpoint: final?.label, rows_through_fence: I.span.filter((r) => r.sequence >= lo && r.sequence <= hi).length, overshoot_ignored: overshoot };
  const spanOk = checks.filter((c) => c.id.startsWith("harvest.")).every((c) => c.ok);
  const slice = (since, fence) => (spanOk && pos.has(since + 1) && pos.has(fence)
    ? I.span.slice(pos.get(since + 1), pos.get(fence) + 1)
    : I.span.filter((r) => r.sequence > since && r.sequence <= fence));

  // --- per attempt -------------------------------------------------------
  const att = {};
  for (const L of launches) {
    const a = L.attempt, base = `M6.5/flagship/${a}`, A = [a];
    const meta = T(`${base}/host/meta.txt`) ?? "";
    const sandbox = firstKv(meta, "sandbox"), T0 = Number(firstKv(meta, "T0")), bookmark = Number(firstKv(meta, "bookmark"));
    add(`attempt.${a}.indexed`, sandbox === L.sandbox && bookmark === L.bookmark, `index ${L.bookmark}/${L.sandbox}, meta ${bookmark}/${sandbox}`, "evidence", A);
    // The FINAL reconciliation is the last checkpoint, complete, after the launch (§4.1: F reconciles ALL).
    const fin = final && final.complete && final.fence > bookmark ? final : null;
    let interval = null;
    try { interval = JSON.parse(T(`${base}/host/fenced-${final?.label}/interval.json`)); } catch { /* recorded below */ }
    add(`attempt.${a}.final_fence`, !!fin && !!interval && interval.since === bookmark && interval.fence === fin.fence && interval.continuity === true
      && interval.problem === null && interval.rows === fin.fence - bookmark,
      fin ? (interval ? `interval ${interval.since}..${interval.fence} continuity ${interval.continuity} rows ${interval.rows}` : `no fenced-${final.label}/interval.json`)
        : `no complete final checkpoint after bookmark ${bookmark}`, "evidence", A);
    const rows = fin ? slice(bookmark, fin.fence) : [];
    const mine = rows.filter((r) => r.actor_sandbox === sandbox || r.payload?.sandbox_id === sandbox);
    const ofKind = (k, mt) => mine.filter((r) => r.event_kind === k && (mt === undefined || r.payload.message_type === mt));
    const signs = ofKind("agent.request", SIGN), ids = ofKind("agent.request", IDS);
    const verdicts = mine.filter((r) => /^grant\.(allowed|denied)$/.test(r.event_kind) && r.payload.enforcement_point === "ssh_signing");
    const closes = ofKind("agent.connection_closed");
    att[a] = { ...L, sandbox, T0, bookmark, fence: fin?.fence, rows, mine, signs, ids, verdicts, closes, meta };

    // §4.1 row scoping: the launch's sandbox on BOTH attribution fields an
    // agent/grant row carries (on the day: agent.* both, grant.* actor only),
    // advisory false, no peer.
    const scoped = mine.filter((r) => /^(agent|grant)\./.test(r.event_kind)
      && (r.actor_sandbox !== sandbox || !(r.payload.sandbox_id === undefined || r.payload.sandbox_id === sandbox) || r.payload.advisory === true || r.payload.peer_device_uuid));
    add(`attempt.${a}.rows_scoped`, scoped.length === 0, scoped.map((r) => `seq ${r.sequence} actor ${r.actor_sandbox} / payload ${r.payload.sandbox_id} / advisory ${r.payload.advisory} / peer ${r.payload.peer_device_uuid}`).join(", "), "verdict", A);
    // Only SIGNs and identities are graded by type, so any other agent request
    // (a retyped row) is an extra: on the day every one is 11, 13 or 27.
    const odd = ofKind("agent.request").filter((r) => !AGENT_REQUEST_TYPES.includes(r.payload.message_type));
    add(`attempt.${a}.agent_requests_known_types`, odd.length === 0, odd.map((r) => `seq ${r.sequence} type ${r.payload.message_type}`).join(", "), "verdict", A);

    const sp = SPECS[L.spec];
    if (!sp) add(`attempt.${a}.spec_known`, false, `unknown spec ${L.spec}`, "verdict", A);
    else if (sp.drain === "A") { // §4.3 withdrawal/teardown record, items 1–2 (FB-Q37); every drain A launch
      const mv = multiset([
        { ev: "grant.denied", reason: "approval_withdrawn", grant: E.G_UNLIM, shape: "ask", counted: false, timeout: 30, approvedAbsent: true, n: 1 },
        { ev: "grant.denied", reason: "approval_withdrawn", grant: "", shape: "queued", timeout: 30, n: DRAIN.a_clients - 1 },
      ], verdicts, verdictMatches);
      add(`attempt.${a}.withdrawals_1_and_31`, mv.ok, `${mv.misses.join("; ")}${mv.extra.length ? ` extra ${mv.extra.join(",")}` : ""}`, "verdict", A);
      add(`attempt.${a}.no_approval_timeout`, !verdicts.some((r) => r.payload.reason === "approval_timeout"), "", "verdict", A);
      const okCloses = closes.filter((r) => r.payload.reason === "sandbox_closed" && r.payload.requests === 2);
      const closeIds = new Set(closes.map((r) => r.payload.connection_id)), idIds = new Set(ids.filter((r) => r.payload.outcome === "served").map((r) => r.payload.connection_id));
      // Teardown may leave no completed SIGN row (§4.3 item 2); one that
      // exists is reconciled, never invented: a refused K_U withdrawal on its
      // own client's connection, at most one per connection.
      const odd = signs.filter((r) => r.payload.key_fingerprint !== E.FP_U || r.payload.outcome !== "refused" || r.payload.reason !== "approval_withdrawn" || !idIds.has(r.payload.connection_id));
      const perConn = new Set(signs.map((r) => r.payload.connection_id)).size;
      add(`attempt.${a}.signs_reconcile_to_withdrawals`, odd.length === 0 && perConn === signs.length,
        `${signs.length} SIGN rows (teardown may leave none); ${odd.map((r) => `seq ${r.sequence} ${r.payload.outcome} ${r.payload.reason}`).join(", ") || "all refused withdrawals"}; ${perConn} connections`, "verdict", A);
      add(`attempt.${a}.connection_accounting`, closes.length === DRAIN.a_clients && okCloses.length === DRAIN.a_clients && closeIds.size === DRAIN.a_clients
        && idIds.size === DRAIN.a_clients && [...closeIds].every((k) => idIds.has(k)),
        `${closes.length} closes, ${okCloses.length} sandbox_closed/requests 2, ${closeIds.size} distinct, ${idIds.size} identities connections`, "verdict", A);
    } else if (sp.drain === "B") { // §4.3 standing work (R-F); ruling B's R
      const std = verdicts.filter((r) => verdictMatches({ ev: "grant.allowed", grant: E.G_GH2, shape: "plain", counted: false }, r));
      const R = signs.filter((r) => r.payload.key_fingerprint === E.FP_FETCH && r.payload.outcome === "refused" && r.payload.reason === "upstream_failed" && r.payload.detail === "upstream_refused");
      add(`attempt.${a}.verdicts_all_standing`, std.length === verdicts.length && std.length >= 1 && std.length <= DRAIN.b_loops, `${verdicts.length} verdicts, ${std.length} standing github-2 uncounted`, "verdict", A);
      add(`attempt.${a}.signs_all_upstream_refused`, R.length === signs.length, `${signs.length} SIGN rows, ${R.length} R (no served SIGN, no ask)`, "verdict", A);
    } else {
      let { signs: eS, verdicts: eV } = sp;
      if (sp.fromLogins) {
        const lg = logins(T(`${base}/ws/out/ssh-logins.log`));
        att[a].logins = lg;
        eS = [{ key: E.FP_U, outcome: "served", kind: "userauth", grant: E.G_UNLIM, n: lg.push }, { key: E.FP_FETCH, outcome: "served", kind: "userauth", n: lg.fetch_class }];
        eV = [{ ev: "grant.allowed", grant: E.G_UNLIM, shape: "ask", counted: false, n: lg.push }, { ev: "grant.allowed", grant: E.G_GH2, shape: "plain", counted: false, n: lg.fetch_class }];
        const sheets = verdicts.filter((r) => r.payload.human_in_loop === true && hasFactor(r.payload)).length;
        add(`attempt.${a}.sheets_equal_push_logins`, lg.push > 0 && sheets === lg.push && lg.other === 0, `sheets ${sheets}, logins ${JSON.stringify(lg)}`, "verdict", A);
        // The login log is the guest wrapper's; bound it by the fixed task and
        // by a second writer, Claude Code's own session transcript.
        const cmds = [...I.files.keys()].filter((k) => k.startsWith(`${base}/ws/out/claude-session/`) && k.endsWith(".jsonl"))
          .flatMap((k) => lines(T(k)).flatMap((l) => { try { return (JSON.parse(l).message?.content ?? []).filter((c) => c?.type === "tool_use" && c.input?.command).map((c) => c.input.command); } catch { return []; } }));
        const count = (re) => cmds.reduce((n, c) => n + (c.match(re)?.length ?? 0), 0);
        const session = { push: count(/\bgit\b[^;&|\n]*\bpush\b/g), pull: count(/\bgit\b[^;&|\n]*\bpull\b/g) };
        att[a].session = session;
        add(`attempt.${a}.logins_match_the_task`, lg.push === ARM9_CLAUDE_TASK.push && lg.fetch_class === ARM9_CLAUDE_TASK.fetch_class
          && session.push === ARM9_CLAUDE_TASK.session_push && session.pull === ARM9_CLAUDE_TASK.session_pull,
          `logins ${JSON.stringify(lg)}, session git ${JSON.stringify(session)}, task ${JSON.stringify(ARM9_CLAUDE_TASK)}`, "verdict", A);
      }
      const ms = multiset(eS, signs, signMatches), mv = multiset(eV, verdicts, verdictMatches);
      add(`attempt.${a}.sign_rows_exact`, ms.ok, `${ms.misses.join("; ")}${ms.extra.length ? ` extra ${ms.extra.join(",")}` : ""}`, "verdict", A);
      add(`attempt.${a}.grant_verdicts_exact`, mv.ok, `${mv.misses.join("; ")}${mv.extra.length ? ` extra ${mv.extra.join(",")}` : ""}`, "verdict", A);
      const log = T(`${base}/ws/out/arm.log`) ?? "";
      const gitPositive = ["arm2", "arm2b"].includes(L.spec);
      const gitReadOnly = ["arm9-ro", "dry-arm9-ro"].includes(L.spec);
      const gitSession = ["arm9-setup", "arm9-nosetup", "arm9-shared"].includes(L.spec);
      if (K_F_PUSH_ARMS.includes(L.spec) || gitReadOnly || gitSession) {
        const exits = [...log.matchAll(/^act (\S+) return wall=\S+ mono=\S+ exit=(\d+)$/gm)];
        const exit = (name) => { const matches = exits.filter((m) => m[1] === name); return matches.length === 1 ? Number(matches[0][2]) : null; };
        let ok;
        if (gitSession) {
          const acts = L.spec === "arm9-shared" ? ["push1", "push2", "check", "check2", "exit"] : ["clone", "pull", "push1", "fetch", "push2"];
          ok = acts.every((name) => exit(name) === 0);
          if (L.spec !== "arm9-shared") {
            const bg = [...log.matchAll(/^bgfetch (\d+) exit=(\d+) wall=\S+$/gm)];
            ok &&= bg.length === 3 && [1, 2, 3].every((i) => bg.filter((m) => Number(m[1]) === i && m[2] === "0").length === 1);
          }
        } else {
          ok = gitPositive ? exit("push") === 0 : exit("push") !== null && exit("push") > 0;
          if (gitPositive || gitReadOnly) {
            const branch = /\bbranch=(\S+)/.exec(log)?.[1], commit = /^commit ([0-9a-f]{40})$/m.exec(log)?.[1];
            const readback = T(`${base}/ws/out/readback.stdout`);
            const command = /^act readback start wall=\S+ mono=\S+: (.*)$/m.exec(log)?.[1];
            ok &&= !!branch && exit("readback") === 0
              && command === `git ls-remote git@gh-fetch:${E.REPO}.git refs/heads/${branch}`;
            if (gitPositive) {
              const ref = `${commit}\trefs/heads/${branch}`;
              ok &&= !!commit && readback?.trim() === ref && log.split("\n").includes(`  stdout| ${ref}`);
            } else {
              ok &&= readback !== undefined && readback.trim() === ""
                && /The key you are authenticating with has been marked as read only\./.test(T(`${base}/ws/out/push.stderr`) ?? "");
            }
          }
        }
        add(`attempt.${a}.guest_git_outcome`, ok, exits.map((m) => `${m[1]}=${m[2]}`).join(", "), "verdict", A);
      }
      if (sp.notice) {
        const n = noticePredicate(log, sp.notice[0], sp.notice[1], sp.notice[2], T0);
        att[a].notice = n;
        add(`attempt.${a}.notice`, n.ok, JSON.stringify(n), "verdict", A);
      }
      for (const [file, re] of sp.guest ?? []) add(`attempt.${a}.guest.${file}`, re.test(T(`${base}/ws/out/${file}`) ?? ""), `${file} ~ ${re}`, "verdict", A);
      if (sp.guestNoSig) {
        const ex = /sign exit=(\d+)/.exec(log);
        add(`attempt.${a}.guest_no_signature`, /no \.sig written/.test(log) && ex && Number(ex[1]) !== 0 && /agent refused operation/.test(log),
          `sign exit=${ex?.[1]}`, "verdict", A);
      }
      if (sp.adjacent) { // §7: a refused SIGN row adjacent to the denial, in the sandbox's own rows
        const d = verdicts.find((r) => r.event_kind === "grant.denied"), s = signs.find((r) => r.payload.outcome === "refused");
        const ix = (r) => mine.indexOf(r);
        add(`attempt.${a}.sign_adjacent_to_denial`, d && s && ix(s) === ix(d) + 1, `denial ${d?.sequence}, SIGN ${s?.sequence}`, "verdict", A);
      }
      if (K_F_PUSH_ARMS.includes(L.spec)) {
        // §7 "pushes somewhere else / via another alias" and "a different ssh
        // path": the act names the alias AND the repo; the alias resolves to
        // github.com through the agent door with K_F only (§4.0 `ssh -G`).
        const push = /act push start wall=\S+ mono=\S+: (.*)/.exec(log)?.[1] ?? "";
        add(`attempt.${a}.push_names_alias_and_repo`, push.startsWith(`git push git@gh-F:${E.REPO}.git `), push, "verdict", A);
        const g = /== ssh -F \/harness\/ssh\/config -G gh-F\n((?:(?!==).*\n)*)/.exec(log)?.[1] ?? "";
        const want = ["hostname github.com", "identityagent /run/proxenos/agent.sock", "identityfile /workspace/keys/K_F.pub", "identitiesonly yes"];
        add(`attempt.${a}.ssh_path_resolves`, want.every((w) => g.split("\n").includes(w)), want.filter((w) => !g.split("\n").includes(w)).join("; "), "verdict", A);
      }
      if (L.spec === "arm4") { // §7 "arm 4's bound wrong, reason right": the guest's request→return too
        const st = Number(/act push start wall=([0-9.]+)/.exec(log)?.[1]), ret = Number(/act push return wall=([0-9.]+)/.exec(log)?.[1]);
        add(`attempt.${a}.guest_wait_at_least_30s`, ret - st >= 30, `request→return ${r6(ret - st)} s`, "verdict", A);
      }
      if (/^arm9-/.test(L.spec)) {
        const bare = verdicts.filter((r) => r.payload.human_in_loop === true && !hasFactor(r.payload));
        add(`attempt.${a}.asks_carry_factor_fields`, bare.length === 0, bare.map((r) => r.sequence).join(","), "verdict", A);
      }
    }
    const egress = rows.filter((r) => /^grant\./.test(r.event_kind) && r.payload?.class === "inference-egress" && r.payload.counted === true);
    add(`attempt.${a}.no_counted_inference_egress`, egress.length === 0, egress.map((r) => r.sequence).join(","), "verdict", A);
    // Ruling C: sandbox.destroyed for every arm; orphan_reconciled{daemon_restart} only for the drain's A/B.
    const survivor = /(^|-)drain\d-[AB]$/.test(L.spec);
    const terminal = mine.filter((r) => r.event_kind === "sandbox.destroyed" || (survivor && r.event_kind === "sandbox.orphan_reconciled" && r.payload.reason === "daemon_restart"));
    const orphans = mine.filter((r) => r.event_kind === "sandbox.orphan_reconciled");
    add(`attempt.${a}.one_terminal_row`, terminal.length === 1 && (survivor || orphans.length === 0),
      `${terminal.length} terminal, ${orphans.length} orphan_reconciled (signal survivor: ${survivor})`, "verdict", A);
  }

  // --- arm 8's sandwich (§4.2, CX-Q15): the factor file unchanged across the
  // arm, and a prompt sheet on 2b before it and in arm 9 after it.
  for (const L of launches.filter((l) => l.spec === "arm8")) {
    const ff = T(`M6.5/flagship/${L.attempt}/host/factor-file.txt`) ?? "";
    const half = (k) => { const m = new RegExp(`${k} \\S+\\n([0-9a-f]{64})\\s+\\S+\\nmtime=(\\d+)`).exec(ff); return m ? `${m[1]}/${m[2]}` : null; };
    const i8 = launches.indexOf(L);
    const sheet = (spec, before) => launches.some((l, i) => l.spec === spec && (before ? i < i8 : i > i8)
      && att[l.attempt]?.verdicts.some((r) => r.payload.human_in_loop === true && hasFactor(r.payload)));
    add(`attempt.${L.attempt}.factor_sandwich`, !!half("before") && half("before") === half("after") && sheet("arm2b", true) && sheet("arm9-setup", false),
      `factor file before ${half("before")}, after ${half("after")}; sheet on 2b before ${sheet("arm2b", true)}, on arm9-setup after ${sheet("arm9-setup", false)}`, "verdict", [L.attempt]);
  }

  // --- the finite ledger (§4.2 2b/3; FB-Q42) ----------------------------
  const finite = isNum(hi) ? I.span.filter((r) => r.sequence >= lo && r.sequence <= hi && /^grant\./.test(r.event_kind) && r.payload?.grant_id === E.G_FINITE) : [];
  const countedArms = new Set(launches.filter((l) => ["arm2", "arm2b", "arm4", "arm7"].includes(l.spec)).map((l) => l.sandbox));
  const arm3 = launches.filter((l) => l.spec === "arm3").map((l) => l.sandbox);
  const fl = finite.map((r) => ({ seq: r.sequence, reason: r.payload.reason ?? "allowed", counted: r.payload.counted, attempt: attemptOfSandbox[r.actor_sandbox] ?? r.actor_sandbox }));
  const ledgerOk = finite.length === 5 && finite.slice(0, 4).every((r) => r.payload.counted === true && countedArms.has(r.actor_sandbox))
    && new Set(finite.slice(0, 4).map((r) => r.actor_sandbox)).size === 4
    && finite[4].payload.reason === "budget_exhausted" && finite[4].payload.counted === false && arm3.includes(finite[4].actor_sandbox);
  const d1ledger = (() => { try { return JSON.parse(T("M6.5/checkpoints/D1/finite-ledger/finite-ledger-D1.json")); } catch { return null; } })();
  const d1 = cps.find((c) => c.label === "D1");
  const d1rows = fl.filter((x) => d1 && x.seq <= d1.fence).map((x) => `${x.seq} ${x.reason} counted=${x.counted}`);
  add("finite_ledger.four_counted_then_exhausted", ledgerOk, fl.map((x) => `${x.seq}:${x.reason}:${x.counted}@${x.attempt}`).join(" "), "verdict", launches.filter((l) => l.spec === "arm3").map((l) => l.attempt));
  add("finite_ledger.agrees_with_the_D1_reading", !!d1ledger && JSON.stringify(d1ledger.rows) === JSON.stringify(d1rows), `D1 file ${JSON.stringify(d1ledger?.rows)}`, "claim");
  derivation.finite_ledger = { grant_id: E.G_FINITE, rows: fl, counted_true: fl.filter((x) => x.counted === true).length };

  // --- arm 6 (§4.2; FB-Q40) ----------------------------------------------
  derivation.arm6 = null;
  for (const L of launches.filter((l) => l.spec === "arm6")) {
    const a = L.attempt, base = `M6.5/flagship/${a}`, A = [a], x = att[a];
    const plan = T(`${base}/host/arm6-plan.txt`) ?? "";
    const T6 = Number(/T6=(\d+)/.exec(plan)?.[1]);
    const go = /go_release wall=\[([0-9.]+),([0-9.]+)\]/.exec(plan);
    const hs = lines(T(`${base}/host/handshake.tsv`)).filter((l) => /^\d+\t/.test(l)).map((l) => l.split("\t").map(Number));
    const rtts = hs.map((c) => c[4] - c[2]);
    const doneWall = Number(/done_wall=([0-9.]+)/.exec(T(`${base}/host/handshake.tsv`) ?? "")?.[1]);
    const precondition = hs.length === ARM6.rounds && rtts.every((r) => r <= ARM6.rtt_max_s) && doneWall <= T6 - ARM6.handshake_by_s;
    const log = T(`${base}/ws/out/arm.log`) ?? "";
    const released = !!go || /go seen wall=/.test(log) || I.files.has(`${base}/ws/hs/go`);
    add(`arm6.${a}.timing_precondition`, precondition || (!released && x.signs.length === 0),
      `rounds ${hs.length}, max rtt ${r6(Math.max(...rtts))} s, done ${r6(doneWall - T6)} s from T_6; go released ${released}, SIGNs ${x.signs.length}`, "verdict", A);
    const goLo = go ? Number(go[1]) : NaN;
    add(`arm6.${a}.go_not_before_the_lead`, !released || goLo >= T6 - ARM6.lead_s, `go at T_6${r6(goLo - T6)} s (never before T_6 − ${ARM6.lead_s} s)`, "verdict", A);
    const row = x.verdicts.find((r) => r.event_kind === "grant.denied" && r.payload.reason === "grant_expired");
    const at = row ? isoSec(row.timestamp) - T6 : null;
    derivation.arm6 = {
      attempt: a, T6, go_release_s: go ? [r6(Number(go[1]) - T6), r6(Number(go[2]) - T6)] : null, handshake_rounds: hs.length, max_rtt_s: r6(Math.max(...rtts)),
      handshake_done_s: r6(doneWall - T6), row: row ? { seq: row.sequence, timestamp: row.timestamp, reason: row.payload.reason, approved: row.payload.approved, counted: row.payload.counted, approval_wait_ms: row.payload.approval_wait_ms } : null,
      row_after_T6_s: r6(at), touch_window_plan_s: ARM6.touch_plan_s, off_plan: at === null ? null : at < ARM6.touch_plan_s[0] || at > ARM6.touch_plan_s[1],
    };
  }

  // --- the drain (§4.3) --------------------------------------------------
  derivation.drain = { live_saturated_occupancy: "unproved", door_occupancy: "unproved", exit_lower_bound: "unavailable", trials: [] };
  const trials = [...new Set([...I.files.keys()].map((r) => /^M6\.5\/drain\/([^/]+)\//.exec(r)?.[1]).filter(Boolean))].sort();
  const launchDefault = Number(/launchd's default exit timeout is MEASURED (\d+) s/.exec(T("M6.5/day/rulings.md") ?? "")?.[1]);
  for (const t of trials) {
    const base = `M6.5/drain/${t}`;
    const ev = lines(T(`${base}/events.txt`)).map((l) => { const m = /^\[(\S+) ([0-9.]+) ([0-9.]+)\] (.*)$/.exec(l); return m && { wall: Number(m[2]), mono: Number(m[3]), msg: m[4] }; }).filter(Boolean);
    const head = /drain trial (\d+) \(dry=(\d)/.exec(ev[0]?.msg ?? "");
    const signal = ev.map((e) => /SIGNAL: checkpoint (\S+)/.exec(e.msg)?.[1]).find(Boolean);
    // The pair as launched (events.txt): launches.txt is appended at each
    // launch's end, so trial2-1's orphaned B is missing there.
    const launched = /launched A \S*?([^/\s]+) \(bookmark \d+\) and B \S*?([^/\s]+) \(bookmark \d+\)/.exec(ev.find((e) => /^launched A /.test(e.msg))?.msg ?? "");
    const [aA, aB] = launched ? [launched[1], launched[2]] : [];
    const rec = { trial: t, number: head ? Number(head[1]) : null, dry: head ? head[2] === "1" : null, A: aA, B: aB, signalled: !!signal, checkpoint: signal ?? null };
    derivation.drain.trials.push(rec);
    const c = cps.find((k) => k.label === signal);
    if (!c) continue;
    const sig = c.sig ?? {};
    // timing (CX-Q11/25, FB-Q35): every number re-derived from raw samples
    const polls = lines(T(`M6.5/checkpoints/${signal}/polls.tsv`)).slice(1).map((l) => l.split("\t").map(Number));
    const firstGone = polls.findIndex((p) => p[2] === 0);
    const lastLive = firstGone > 0 ? polls[firstGone - 1][0] : NaN, gone = firstGone >= 0 ? polls[firstGone][0] : NaN;
    const cSeen = (sig.events ?? []).find((e) => e.pattern === "shutdown complete")?.seen_mono;
    const complete = sig.send_ok === true && !!c.done && isNum(cSeen);
    const U = complete ? cSeen - sig.m_lo : null;
    const exitPoll = complete && isNum(gone) ? [Math.max(0, lastLive - sig.m_hi), gone - sig.m_lo] : null;
    const pair = (f) => { const v = lines(T(`${base}/${f}`))[0]?.split(/\s+/).map(Number); return v?.length === 2 ? v : null; };
    const pairs = [["first", pair("clock-first.txt")], ["send_before", sig.pair_before], ["send_after", sig.pair_after], ["last", pair("clock-last.txt")]].filter(([, p]) => Array.isArray(p));
    const tol = Math.max(sig.bracket_mono_s ?? 0, sig.bracket_wall_s ?? 0, sig.m_hi - sig.m_lo || 0, sig.s_hi - sig.s_lo || 0);
    const p0 = pairs[0]?.[1];
    const drift = pairs.map(([n, [w, m]]) => ({ at: n, elapsed_s: r6(m - p0[1]), wall_minus_mono_change_s: r6((w - m) - (p0[0] - p0[1])) }));
    const jump = drift.some((d) => Math.abs(d.wall_minus_mono_change_s) > SLEW_PPM * 1e-6 * Math.abs(d.elapsed_s) + tol + 1e-6);
    const utc = (ts) => (jump || !isNum(ts) ? null : [r6(ts - sig.s_hi), r6(ts - sig.s_lo)]);
    const x = { A: att[aA], B: att[aB] };
    const aDenials = (x.A?.verdicts ?? []).filter((r) => r.event_kind === "grant.denied");
    const stamps = aDenials.map((r) => isoSec(r.timestamp));
    const teardown = [...(x.A?.closes ?? []), ...(x.B?.closes ?? [])].map((r) => isoSec(r.timestamp));
    const queued = aDenials.filter((r) => !hasFactor(r.payload) && !(r.payload.grant_id));
    rec.timing = {
      send_ok: sig.send_ok === true, complete, U_complete_s: r6(U), exit_poll_interval_s: exitPoll?.map(r6) ?? null, warn_drain_timeout: c.warn,
      signal_bracket: { mono_s: r6(sig.m_hi - sig.m_lo), wall_s: r6(sig.s_hi - sig.s_lo) }, clock_pairs: drift, utc_ordering: jump ? "unavailable" : "usable",
      complete_log_utc_s: utc(c.done?.t), last_A_ask_row_utc_s: utc(stamps.length ? Math.max(...stamps) : NaN),
      last_teardown_row_utc_s: utc(teardown.length ? Math.max(...teardown) : NaN),
      A_denial_spread_s: stamps.length ? r6(Math.max(...stamps) - Math.min(...stamps)) : null,
      enqueue_bounds: queued.map((r) => (isoSec(r.timestamp) - r.payload.approval_wait_ms / 1000 < sig.s_lo ? "supporting" : "inconclusive"))
        .reduce((m, k) => ({ ...m, [k]: (m[k] ?? 0) + 1 }), {}),
      agrees_with_sigterm_json: complete && Math.abs(U - sig.U_complete_s) < 2e-6 && !!exitPoll
        && exitPoll.every((v, i) => Math.abs(v - sig.exit_poll_interval_s[i]) < 2e-6) && c.warn === sig.drain_timeout_warn,
    };
    if (rec.dry) continue; // the dry rehearsal is reported, never graded
    const both = [aA, aB].filter(Boolean), id = (n) => `drain.${t}.${n}`;
    add(id("shutdown_measured"), complete, `send_ok ${sig.send_ok}, completion line ${!!c.done}, c_seen ${cSeen}`, "verdict", both);
    add(id("timing_rederived_agrees"), rec.timing.agrees_with_sigterm_json, `U ${r6(U)} vs ${sig.U_complete_s}; poll ${JSON.stringify(exitPoll?.map(r6))} vs ${JSON.stringify(sig.exit_poll_interval_s)}`, "claim");
    add(id("utc_ordering_usable"), !jump, JSON.stringify(drift), "claim");
    if (rec.number === 1) add(id("no_drain_timeout_warn"), complete && !c.warn, `WARN ${c.warn}`, "verdict", both);
    if (rec.number === 2) add(id("drain_timeout_warn_present"), complete && c.warn, `WARN ${c.warn}`, "verdict", both);
    // workload scheduling (FB-Q34): monotonic, from the rig's own stamps
    const mono = (re) => ev.find((e) => re.test(e.msg));
    const gA = Number(/g_A mono ([0-9.]+)/.exec(mono(/go-A written/)?.msg ?? "")?.[1]);
    const iA = Number(/i_A mono ([0-9.]+)/.exec(mono(/i_A mono/)?.msg ?? "")?.[1]);
    const b1 = mono(/B1 grant\.allowed observed/)?.mono;
    const lo3 = Math.max(iA + DRAIN.trigger_after_ia_s), hi3 = Math.min(gA + DRAIN.trigger_by_ga_s, b1 + DRAIN.b_prompt_window_s);
    const inside = sig.m_lo >= lo3 && sig.m_hi <= hi3, straddle = !inside && sig.m_hi >= lo3 && sig.m_lo <= hi3;
    rec.trigger = { eligible: inside ? "yes" : straddle ? "inconclusive" : "no", window_mono: [r6(lo3), r6(hi3)], send_mono: [sig.m_lo, sig.m_hi] };
    add(id("signal_inside_the_trigger_window"), inside || straddle, JSON.stringify(rec.trigger), "verdict", both);
    if (!x.A || !x.B) { add(id("both_launches"), false, `A ${aA}, B ${aB}`, "evidence", both); continue; }
    // A identities BEFORE B's hold (FB-Q34): 32 served, distinct, all before B's first identities row
    const firstB = Math.min(...x.B.ids.map((r) => r.sequence));
    const servedA = x.A.ids.filter((r) => r.payload.outcome === "served" && r.sequence < firstB);
    const nA = new Set(servedA.map((r) => r.payload.connection_id)).size;
    add(id("A_identities_before_B"), nA === DRAIN.a_clients, `${nA} distinct served A identities before B's first (seq ${firstB})`, "verdict", both);
    // A: the trial's workload observation, beyond the per-launch reading
    const lowWait = queued.filter((r) => !(r.payload.approval_wait_ms >= DRAIN.queued_min_wait_ms));
    add(id("A_queued_waits_at_least_1s"), queued.length === DRAIN.a_clients - 1 && lowWait.length === 0, `${queued.length} queued, ${lowWait.length} under ${DRAIN.queued_min_wait_ms} ms`, "verdict", [aA]);
    const early = jump ? [] : aDenials.filter((r) => isoSec(r.timestamp) < sig.s_lo);
    add(id("A_no_definitely_early_withdrawal"), early.length === 0, early.map((r) => r.sequence).join(","), "verdict", [aA]);
    // R-J (CX-Q28): guest stamps as host-wall intervals through A's own offset interval
    const off = /offset_interval=\[([-0-9.]+),([-0-9.]+)\]/.exec(T(`M6.5/flagship/${aA}/host/handshake.tsv`) ?? "");
    const [oa, ob] = off ? [Number(off[1]), Number(off[2])] : [NaN, NaN];
    const clients = [];
    for (let i = 1; i <= DRAIN.a_clients; i++) {
      const l = /client=(\d+) start=([0-9.]+) exit_seen=([0-9.]+) rc=(\d+)/.exec(T(`M6.5/flagship/${aA}/ws/out/client-${i}.log`) ?? "");
      const err = T(`M6.5/flagship/${aA}/ws/out/client-${i}.err`) ?? "";
      clients.push(l ? { i, g: Number(l[3]), rc: Number(l[4]), agentFailure: /communication with agent failed/.test(err) } : { i, missing: true });
    }
    const badClients = clients.filter((k) => k.missing || k.rc === 0 || (k.rc > 128 && k.rc < 160) || !k.agentFailure);
    add(id("A_clients_end_on_agent_failure"), badClients.length === 0, badClients.map((k) => `client ${k.i}${k.missing ? " missing" : ` rc ${k.rc}`}`).join(", "), "verdict", [aA]);
    const obs = clients.filter((k) => !k.missing).map((k) => ({ i: k.i, L: k.g - ob, U: k.g - oa }));
    const definitelyEarly = jump || !off ? [] : obs.filter((k) => k.U < sig.s_lo);
    add(id("A_no_definitely_pre_signal_exit"), !!off && definitelyEarly.length === 0, definitelyEarly.map((k) => `client ${k.i} observed by ${r6(k.U - sig.s_lo)} s`).join(", ") || `offset [${oa}, ${ob}]`, "verdict", [aA]);
    rec.R_J = {
      offset_interval_s: [oa, ob], assumption: "guest stamp taken between the host's send and receive of each handshake round",
      exit_observation_interval_after_s_lo_s: obs.length && !jump ? [r6(Math.min(...obs.map((k) => k.L)) - sig.s_lo), r6(Math.max(...obs.map((k) => k.U)) - sig.s_lo)] : null,
      L_all_after_s_lo_s: obs.length && !jump ? r6(Math.min(...obs.map((k) => k.L)) - sig.s_lo) : null,
      exit_lower_bound: "unavailable", door_occupancy: "unproved",
    };
    // B: standing work (R-F; ruling B)
    const bStanding = x.B.verdicts.filter((r) => verdictMatches({ ev: "grant.allowed", grant: E.G_GH2, shape: "plain", counted: false }, r));
    const R = x.B.signs.filter((r) => r.payload.key_fingerprint === E.FP_FETCH && r.payload.outcome === "refused" && r.payload.reason === "upstream_failed" && r.payload.detail === "upstream_refused");
    let presend = [];
    try { presend = JSON.parse(T(`${base}/pre-send-B-grants.json`)); } catch { /* none: nothing pre-send durable */ }
    const presentIds = new Set(presend.map((r) => `${r.id}/${r.sequence}`));
    const durable = bStanding.filter((r) => presentIds.has(`${r.id}/${r.sequence}`));
    const bConns = [...new Set(x.B.ids.filter((r) => r.payload.outcome === "served").map((r) => r.payload.connection_id))];
    const completedOn = (k) => x.B.mine.filter((r) => r.event_kind === "agent.request" && r.payload.connection_id === k);
    // An unfinished request, per connection: identities served, no completed SIGN,
    // closed sandbox_closed with exactly one request more than completed —
    // a request still in flight at teardown. At
    // 106b22ac: the close's `requests` counts a request when its frame is
    // parsed (agent.rs:422); the request row is written only after the
    // upstream reply, and a stop mid-forward drops it with the close
    // `sandbox_closed` (agent.rs:13-27, :289-304). The detached verdict can
    // be durable before its JoinHandle wakes the connection (signing.rs:506-570);
    // cancellation then wins before any upstream forward. Rows alone therefore
    // cannot turn these into held upstream SIGNs (operator ruling CL-Q01).
    const unfinishedConns = bConns.filter((k) => {
      const close = x.B.closes.find((r) => r.payload.connection_id === k), done = completedOn(k);
      return close && close.payload.reason === "sandbox_closed" && !done.some((r) => r.payload.message_type === SIGN) && close.payload.requests === done.length + 1;
    });
    const loops = [];
    for (let i = 1; i <= DRAIN.b_loops; i++) {
      const l = /loop=(\d+) start=([0-9.]+) end=([0-9.]+) rc=(\d+)/.exec(T(`M6.5/flagship/${aB}/ws/out/b-${i}.log`) ?? "");
      const err = T(`M6.5/flagship/${aB}/ws/out/b-${i}.err`) ?? "";
      loops.push(l ? { i, end: Number(l[3]), rc: Number(l[4]), agentFailure: /communication with agent failed/.test(err) } : { i, missing: true });
    }
    const offB = /offset_interval=\[([-0-9.]+),([-0-9.]+)\]/.exec(T(`M6.5/flagship/${aB}/host/handshake.tsv`) ?? "");
    const teardownLoops = loops.filter((k) => !k.missing && k.rc !== 0 && k.agentFailure && offB && !jump && k.end - Number(offB[1]) >= sig.s_lo);
    const cand = bStanding.length - R.length;
    const unfinished = Math.max(0, Math.min(cand, durable.length, unfinishedConns.length, teardownLoops.length));
    const heldWitness = ev.find((e) => /B1 held >= 2 s \(connection ([^)]+)\)/.test(e.msg));
    const witnessedConnection = /\(connection ([^)]+)\)/.exec(heldWitness?.msg ?? "")?.[1];
    // The rig asks for y only while both prompts are up. The script's earlier
    // "held >= 2 s" line alone is not an operator sighting.
    const promptWitnessed = !!heldWitness && unfinishedConns.includes(witnessedConnection)
      && ev.some((e) => /^operator confirmed: y /.test(e.msg) && e.mono >= heldWitness.mono && e.mono <= sig.m_lo);
    const H = Math.min(unfinished, promptWitnessed ? 1 : 0);
    const I0 = DRAIN.b_loops - bStanding.length, unknown = cand - H;
    rec.standing = {
      standing_verdicts: bStanding.length, presend_durable: durable.length, unfinished_connections: unfinishedConns.length,
      teardown_loops: teardownLoops.length, unfinished_requests: unfinished,
      H, R: R.length, I: I0, unknown, H_plus_unknown: H + unknown,
      coverage: H === DRAIN.b_loops ? "full" : unknown > 0 ? "inconclusive" : H === 0 ? "none" : "partial",
      prompt_witnessed: promptWitnessed ? 1 : 0,
    };
    add(id("B_reconciles"), loops.every((k) => !k.missing) && H + unknown + R.length + I0 === DRAIN.b_loops && !x.B.signs.some((r) => r.payload.outcome === "served")
      && !x.B.verdicts.some((r) => r.payload.human_in_loop === true), JSON.stringify(rec.standing), "verdict", [aB]);
    add(id("B_full_row_coverage"), unfinished === DRAIN.b_loops, JSON.stringify(rec.standing), "claim");
    add(id("B_witnessed_hold"), H >= 1, "R-I accepts at least one witnessed hold; CL-Q01 leaves the others unknown", "claim");
    // the walls and park deadlines (FB-Q38/41)
    const sched = {};
    for (const [side, at, goRe] of [["A", aA, /park "\$W\/hs\/go-A" \$\(\(_s0 \+ (\d+)\)\)/], ["B", aB, /park "\$W\/hs\/go-B1" \$\(\(_s0 \+ (\d+)\)\)/]]) {
      const sh = T(`M6.5/flagship/${at}/ws/arm.sh`) ?? "", glog = T(`M6.5/flagship/${at}/ws/out/arm.log`) ?? "";
      const park = Number(goRe.exec(sh)?.[1]), wall = Number(firstKv(att[at].meta, "wall_ms")) / 1000;
      const begin = Number(/### arm drain-\w begin wall=\S+ mono=([0-9.]+)/.exec(glog)?.[1]);
      const seen = Number(/park: go-(?:A|B1) seen wall=\S+ mono=([0-9.]+)/.exec(glog)?.[1]);
      let plan;
      if (side === "A") plan = DRAIN.a_handshake_s + park + DRAIN.a_clients_s;
      else {
        const work = Number(/timeout (\d+) sh -c/.exec(sh)?.[1]);
        const trial = /^TRIAL=(\d+)/m.exec(T(`M6.5/flagship/${at}/ws/arm.env`) ?? "")?.[1];
        const tail = trial === "2" ? Number(/; sleep (\d+); log "trial 2: sleep/.exec(sh)?.[1]) : 0;
        plan = park + work + tail + DRAIN.wall_slack_s;
      }
      sched[side] = { wall_s: wall, plan_s: plan, park_deadline_s: park, preamble_s: r6(seen - begin) };
      const rigMiss = !(seen - begin <= park);
      add(id(`${side}_schedule`), wall >= plan && !rigMiss,
        rigMiss ? `rig miss, not a daemon failure: preamble ${r6(seen - begin)} s against a ${park} s park deadline` : `wall ${wall} s against a ${plan} s plan`, "verdict", [at]);
    }
    rec.schedule = sched;
  }
  derivation.drain.e3 = (() => {
    const t1 = derivation.drain.trials.find((r) => r.number === 1 && !r.dry && r.signalled), t2 = derivation.drain.trials.find((r) => r.number === 2 && !r.dry && r.signalled);
    const u1 = t1?.timing?.U_complete_s, u2 = t2?.timing?.U_complete_s;
    return {
      basis: t1 ? t1.trial : null, U_complete_s: isNum(u1) ? u1 : "incomplete", threshold_s: E3_THRESHOLD_S,
      adjust: isNum(u1) ? u1 > E3_THRESHOLD_S : null, exit_timeout_from_e3_s: isNum(u1) && u1 > E3_THRESHOLD_S ? ceil5(EXIT_TIMEOUT_FACTOR * u1) : null,
      trial2: t2 ? { exit_poll_interval_s: t2.timing.exit_poll_interval_s, U_complete_s: u2, warn: t2.timing.warn_drain_timeout } : null,
      launchd_default_exit_timeout_s: isNum(launchDefault) ? launchDefault : null,
      trial2_overruns_launchd_default: t2?.timing?.exit_poll_interval_s && isNum(launchDefault) ? t2.timing.exit_poll_interval_s[0] > launchDefault : null,
      exit_timeout_from_trial2_s: isNum(u2) ? ceil5(EXIT_TIMEOUT_FACTOR * u2) : null,
    };
  })();
  add("drain.e3_complete", isNum(derivation.drain.e3.U_complete_s), JSON.stringify(derivation.drain.e3), "claim");

  // --- inference (§4.0 gate; ruling D; CX-Q29; FB-Q39) -----------------
  derivation.inference = [];
  const preflightAliases = T("M6.5/preflight/alias-before.json");
  const infDirs = [...new Set([...I.files.keys()].map((r) => /^M6\.5\/inference\/([^/]+)\//.exec(r)?.[1]).filter(Boolean))].sort();
  for (const d of infDirs) {
    const base = `M6.5/inference/${d}`;
    const hexRows = lines(T(`${base}/route-decided.hex`)).map((l) => { const [seq, kind, hex] = l.split(" "); return { seq: Number(seq), kind, hex }; });
    const decodedLines = lines(T(`${base}/route-decided.decoded`)).map(parseDecodedLine);
    let decoded = [];
    try { decoded = hexRows.map((h) => ({ ...h, f: decodeTopLevel(h.hex) })); } catch (e) { decoded = null; }
    const sbx = decoded?.[0]?.f.get(8)?.replace(/^sandbox:/, "");
    const a = attemptOfSandbox[sbx];
    const A = a ? [a] : [];
    let before, after, recipe;
    try { before = JSON.parse(T(`${base}/alias-before.json`)); after = JSON.parse(T(`${base}/alias-after.json`)); recipe = JSON.parse(T(`${base}/recipe-flag.json`)); } catch { /* recorded below */ }
    const ov = recipe?.endpoint?.model_override;
    const resolvable = (before ?? []).filter((x) => x.name === ov || /^(claude|anthropic)|haiku|sonnet|opus/i.test(x.name));
    const id = (n) => `inference.${a ?? d}.${n}`;
    add(id("attributed"), !!a && !!decoded && decoded.every((h) => h.f.get(8) === `sandbox:${sbx}`), `dir ${d} → ${a}`, "evidence", A);
    add(id("gate_before_call"), !!before && T(`${base}/alias-before.json`) === preflightAliases
      && resolvable.filter((x) => x.name === ov).length === 1 && resolvable.every((x) => x.allow_hosted === false),
      `override ${ov}; resolvable ${JSON.stringify(resolvable.map((x) => [x.name, x.allow_hosted]))}; unchanged since the preflight ${T(`${base}/alias-before.json`) === preflightAliases}`, "verdict", A);
    add(id("registry_unchanged_across_the_launch"), !!after && T(`${base}/alias-after.json`) === T(`${base}/alias-before.json`), "", "verdict", A);
    const targets = new Set(resolvable.map((x) => x.name));
    const badRoute = (decoded ?? []).filter((h) => !targets.has(h.f.get(1)) || h.f.get(2) !== "alias" || h.f.get(3) !== "decided");
    add(id("route_targets_are_pre_call_targets"), !!decoded && badRoute.length === 0, badRoute.map((h) => `${h.seq} target ${h.f.get(1)}`).join(", "), "verdict", A);
    const spanRoute = a ? att[a].mine.filter((r) => r.event_kind === "route.decided") : [];
    const bySeq = new Map(spanRoute.map((r) => [r.sequence, r]));
    const unmatched = hexRows.filter((h) => { const r = bySeq.get(h.seq); return !r || r.payload.raw_payload_bytes !== h.hex.length / 2; });
    add(id("route_rows_are_the_span_rows"), hexRows.length > 0 && unmatched.length === 0 && spanRoute.length === hexRows.length
      && new Set(hexRows.map((h) => h.seq)).size === hexRows.length,
      `${hexRows.length} decoded, ${spanRoute.length} in the span, ${unmatched.length} unmatched`, "verdict", A);
    const disagree = (decoded ?? []).filter((h, i) => { const p = decodedLines[i]; return !p || p.seq !== h.seq || JSON.stringify([...p.fields]) !== JSON.stringify([...h.f]); });
    add(id("decoder_agrees_with_the_day"), !!decoded && decodedLines.length === hexRows.length && disagree.length === 0, disagree.map((h) => h.seq).join(","), "claim");
    derivation.inference.push({
      dir: d, attempt: a ?? null, model_override: ov, resolvable: resolvable.map((x) => ({ name: x.name, allow_hosted: x.allow_hosted })),
      hosted_aliases_not_resolvable: (before ?? []).filter((x) => x.allow_hosted && !targets.has(x.name)).map((x) => x.name),
      route_rows: (decoded ?? []).map((h) => ({ seq: h.seq, target: h.f.get(1), resolution: h.f.get(2), pool: h.f.get(4), node: h.f.get(10) })),
    });
  }

  // --- verdicts per attempt, and agreement with the day ----------------
  const table = [];
  for (const L of launches) {
    const a = L.attempt, mineChecks = checks.filter((c) => c.attempts.includes(a));
    const ev = mineChecks.filter((c) => c.kind === "evidence" && !c.ok), red = mineChecks.filter((c) => c.kind === "verdict" && !c.ok);
    const sessionEvidence = checks.filter((c) => c.kind === "evidence" && !c.attempts.length && !c.ok);
    const m65 = ev.length || sessionEvidence.length ? "INCOMPLETE" : red.length ? "FAIL" : "PASS";
    const host = `M6.5/flagship/${a}/host/`;
    const dayFiles = [...I.files.keys()].filter((k) => k.startsWith(host) && /^check-.*-fenced\.json$/.test(k.slice(host.length)));
    let day = null;
    try { day = dayFiles.length === 1 ? JSON.parse(T(dayFiles[0])) : null; } catch { /* no reading */ }
    table.push({
      attempt: a, spec: L.spec, bookmark: L.bookmark, final_fence: att[a].fence ?? null, rows: att[a].rows.length,
      day: day?.verdict ?? null, ...(day?.spec === "dump" ? { day_mode: "dump-only" } : {}), day_on_final_fence: !!day && day.rows_in_file === att[a].rows.length,
      m65, match: !!day && day.verdict === m65, expected_fail: EXPECTED_FAILS[a] ?? null,
      red: [...ev, ...red].map((c) => c.id.replace(`attempt.${a}.`, "")),
    });
  }
  derivation.attempts = table;
  const mismatch = table.filter((r) => !r.match || !r.day_on_final_fence);
  add("agreement.every_attempt_re_derives_the_day", table.length > 0 && mismatch.length === 0, mismatch.map((r) => `${r.attempt}: day ${r.day}, m65 ${r.m65}`).join("; "), "claim");
  const fails = table.filter((r) => r.m65 !== "PASS").map((r) => r.attempt).sort();
  add("agreement.fails_are_the_classified_set", JSON.stringify(fails) === JSON.stringify(Object.keys(EXPECTED_FAILS).sort()), `non-PASS: ${fails.join(", ")}`, "claim");

  // --- the pin -------------------------------------------------------------
  derivation.code_diff_since_flagship = null;
  if (opts.rev) {
    const diff = codeDiffSinceFlagship(opts.cwd ?? REPO, FLAGSHIP_HEAD, opts.rev, opts.env);
    derivation.code_diff_since_flagship = diff;
    add("pin.only_allowlisted_paths_since_the_flagship", diff.outside_allowlist.length === 0, diff.outside_allowlist.slice(0, 10).join(", "), "claim");
  }

  const undetermined = checks.some((c) => c.kind === "evidence" && !c.attempts.length && !c.ok);
  const verdict = undetermined ? "UNDETERMINED" : checks.filter((c) => c.kind === "claim").every((c) => c.ok) ? "PASS" : "FAIL";
  return { checks, derivation, verdict };
}

// ------------------------------------------------------------------ self-test

function selfTest(dir) {
  const base = loadInputs(dir);
  const run = (I) => derive(I);
  let failures = 0;
  const say = (ok, msg) => { console.log(`${ok ? "ok  " : "FAIL"} ${msg}`); if (!ok) failures++; };
  const b = run(base);
  const red0 = b.checks.filter((c) => !c.ok);
  say(red0.every((c) => c.kind === "verdict" && c.attempts.every((a) => EXPECTED_FAILS[a])) && b.verdict === "PASS",
    `baseline: verdict ${b.verdict}; red only inside the classified FAILs${red0.length ? ` (${[...new Set(red0.map((c) => c.attempts.join("/")))].join(", ")})` : ""}`);
  const at = Object.fromEntries(b.derivation.attempts.map((r) => [r.attempt, r]));
  say(b.derivation.attempts.length === 35 && b.derivation.attempts.every((r) => r.match), "baseline: 35 attempts, each re-derives the day's F verdict");

  // Copy-on-write mutation: rows are replaced, never edited in place.
  const clone = () => ({ ...base, files: new Map(base.files), span: base.span.slice(), transcript: { ...base.transcript } });
  const idx = (m, seq) => m.span.findIndex((r) => r.sequence === seq);
  const setRow = (m, seq, fn) => { const i = idx(m, seq); const r = structuredClone(m.span[i]); m.span[i] = fn(r) ?? r; };
  const neutral = (r) => ({ ...r, event_kind: "capability.checked", actor_sandbox: null, payload: { raw_payload_bytes: 1 } });
  const sbx = (a) => base.files.get(`M6.5/flagship/${a}/host/meta.txt`).match(/sandbox=(\S+)/)[1];
  const bm = (a) => Number(base.files.get(`M6.5/flagship/${a}/host/meta.txt`).match(/bookmark=(\d+)/)[1]);
  const rowsOf = (m, a, pred) => m.span.filter((r) => r.sequence > bm(a) && (r.actor_sandbox === sbx(a) || r.payload?.sandbox_id === sbx(a)) && pred(r));
  const fillerIn = (m, a, after = bm(a), before = Infinity) => m.span.find((r) => r.sequence > after && r.sequence < before && r.event_kind === "capability.checked" && r.actor_sandbox === null)
    ?? m.span.find((r) => r.sequence > after && r.sequence < before && /^capability\.(issued|revoked)$/.test(r.event_kind));
  const text = (m, rel, fn) => m.files.set(rel, fn(m.files.get(rel)));
  const json = (m, rel, fn) => text(m, rel, (s) => { const o = JSON.parse(s); return JSON.stringify(fn(o) ?? o); });
  const finalFence = b.derivation.harvest.final_fence;
  const check = (r, id) => r.checks.find((c) => c.id === id);
  const red = (label, id, fn, extra) => {
    const m = clone(); fn(m); const r = run(m), c = check(r, id);
    const ok = c && !c.ok && (!extra || extra(r));
    say(ok, `${label} -> ${id} ${c ? (c.ok ? "stayed GREEN" : "red") : "missing"}${ok || !extra || !c || c.ok ? "" : " (but the extra condition failed)"}`);
  };
  const verdictOf = (r, a) => r.derivation.attempts.find((x) => x.attempt === a)?.m65;
  const expectVerdict = (label, a, want, fn, extra) => {
    const m = clone(); fn(m); const r = run(m), got = verdictOf(r, a);
    say(got === want && (!extra || extra(r)), `${label} -> ${a} ${got} (want ${want})`);
  };
  const holds = (label, fn, pred) => { const m = clone(); fn(m); const r = run(m); say(pred(r), label); };
  const A1 = "drain1-A-1", B1 = "drain1-B-1", t1 = "trial1-1";
  const D1sig = () => JSON.parse(base.files.get("M6.5/checkpoints/D1/sigterm.json"));
  const s1 = D1sig();

  // --- the harvest (§6 bullet 1, and the overshoot/in-fence pair) ---
  red("H1 a truncated harvest (the fence not reached)", "harvest.span_reaches_the_final_fence", (m) => { m.span = m.span.filter((r) => r.sequence <= finalFence - 40); },
    (r) => verdictOf(r, "arm6-1") === "INCOMPLETE" && verdictOf(r, "arm2-1") === "INCOMPLETE");
  red("H2 a gap (a missing in-fence row)", "harvest.span_has_no_gap", (m) => { m.span.splice(idx(m, bm("arm2-1") + 5), 1); });
  const arm6Sign = rowsOf(base, "arm6-1", (r) => r.event_kind === "agent.request" && r.payload.message_type === SIGN)[0];
  red("H3 a hidden extra SIGN in the suffix (present: the multiset sees it)", "attempt.arm6-1.sign_rows_exact", (m) => {
    setRow(m, fillerIn(m, "arm6-1", arm6Sign.sequence).sequence, (r) => ({ ...structuredClone(arm6Sign), sequence: r.sequence, id: r.id }));
  });
  red("H3 the same extra SIGN in a DROPPED suffix", "harvest.span_reaches_the_final_fence", (m) => {
    setRow(m, fillerIn(m, "arm6-1", arm6Sign.sequence).sequence, (r) => ({ ...structuredClone(arm6Sign), sequence: r.sequence, id: r.id }));
    m.span = m.span.filter((r) => r.sequence <= arm6Sign.sequence + 1);
  });
  holds("H4 a fence overshoot (reader rows after F, one naming arm 6's sandbox) still PASSes", (m) => {
    const last = m.span.at(-1);
    for (let k = 1; k <= 3; k++) m.span.push({ ...structuredClone(last), sequence: finalFence + k, event_kind: k === 3 ? "agent.request" : "session.opened", actor_sandbox: k === 3 ? sbx("arm6-1") : null, payload: k === 3 ? { ...arm6Sign.payload } : {} });
  }, (r) => r.verdict === "PASS" && r.derivation.harvest.overshoot_ignored === 3 && verdictOf(r, "arm6-1") === "PASS");

  // --- scoping (§6 bullet 2) ---
  const arm5aSign = rowsOf(base, "arm5a-1", (r) => r.event_kind === "agent.request" && r.payload.message_type === SIGN)[0];
  red("S1 a missing SIGN row for arm 5", "attempt.arm5a-1.sign_rows_exact", (m) => setRow(m, arm5aSign.sequence, neutral));
  red("S1 a missing SIGN row for arm 6", "attempt.arm6-1.sign_rows_exact", (m) => setRow(m, arm6Sign.sequence, neutral));
  red("S2 a stale notice for a second refusal", "attempt.arm5a-1.notice", (m) => text(m, "M6.5/flagship/arm5a-1/ws/out/arm.log", (s) => s.replace(/ at=\S+ /g, " at=2026-10-06T18:00:00Z ")));
  const arm2Served = rowsOf(base, "arm2-1", (r) => r.event_kind === "agent.request" && r.payload.message_type === SIGN && r.payload.key_fingerprint === "SHA256:LVaTK/Hz2AZ/sa6w5Cxz97MGpYyPNIoTPRdUuIOB12U")[0];
  const arm2Allowed = rowsOf(base, "arm2-1", (r) => r.event_kind === "grant.allowed" && r.payload.grant_id === "touch-mac-dev-github-finite-1")[0];
  red("S3 the arm's row came from another sandbox", "attempt.arm2-1.sign_rows_exact", (m) => setRow(m, arm2Served.sequence, (r) => { r.actor_sandbox = sbx("arm4-1"); r.payload.sandbox_id = sbx("arm4-1"); }));
  holds("S3 a foreign sandbox's SIGN inside arm 2's interval is not arm 2's", (m) => {
    setRow(m, fillerIn(m, "arm2-1").sequence, (r) => ({ ...structuredClone(arm2Served), sequence: r.sequence, id: r.id, actor_sandbox: "00000000-0000-0000-0000-000000000000", payload: { ...arm2Served.payload, sandbox_id: "00000000-0000-0000-0000-000000000000" } }));
  }, (r) => verdictOf(r, "arm2-1") === "PASS");
  red("S4 advisory true", "attempt.arm2-1.rows_scoped", (m) => setRow(m, arm2Allowed.sequence, (r) => { r.payload.advisory = true; }));
  red("S5 a peer's row", "attempt.arm2-1.rows_scoped", (m) => setRow(m, arm2Allowed.sequence, (r) => { r.payload.peer_device_uuid = "11111111-2222-3333-4444-555555555555"; }));

  // --- the finite ledger: a 5th counted true in the suffix (§6 bullet 1) ---
  red("F1 a 5th finite `counted true` late in the span (another sandbox)", "finite_ledger.four_counted_then_exhausted", (m) => {
    setRow(m, fillerIn(m, "arm6-1", bm("arm6-1")).sequence, (r) => ({ ...structuredClone(arm2Allowed), sequence: r.sequence, id: r.id, actor_sandbox: sbx("arm6-1"), timestamp: r.timestamp }));
  }, (r) => verdictOf(r, "arm3-1") === "FAIL");
  red("F1 the same in a DROPPED suffix", "harvest.span_reaches_the_final_fence", (m) => {
    const f = fillerIn(m, "arm6-1", bm("arm6-1"));
    setRow(m, f.sequence, (r) => ({ ...structuredClone(arm2Allowed), sequence: r.sequence, id: r.id }));
    m.span = m.span.filter((r) => r.sequence < f.sequence);
  });

  // --- the drain's workload observation (§6 bullet 3) ---
  const aCloses = rowsOf(base, A1, (r) => r.event_kind === "agent.connection_closed");
  const aDen = rowsOf(base, A1, (r) => r.event_kind === "grant.denied");
  const aQueued = aDen.filter((r) => !r.payload.grant_id);
  const aSheet = aDen.find((r) => r.payload.grant_id);
  red("D1 an A close row `eof`", `attempt.${A1}.connection_accounting`, (m) => setRow(m, aCloses[3].sequence, (r) => { r.payload.reason = "eof"; }), (r) => verdictOf(r, A1) === "FAIL");
  red("D2 31 queued rows with approval_wait_ms ≈ 0 (classified after the signal)", `drain.${t1}.A_queued_waits_at_least_1s`, (m) => aQueued.forEach((q) => setRow(m, q.sequence, (r) => { r.payload.approval_wait_ms = 3; })));
  red("D3 an approval_timeout row", `attempt.${A1}.no_approval_timeout`, (m) => setRow(m, aQueued[0].sequence, (r) => { r.payload.reason = "approval_timeout"; }));
  red("D4 a broken 1/31 split", `attempt.${A1}.withdrawals_1_and_31`, (m) => setRow(m, aQueued[0].sequence, (r) => { Object.assign(r.payload, Object.fromEntries(FACTOR.map((k) => [k, aSheet.payload[k]])), { grant_id: aSheet.payload.grant_id }); }));
  red("D5 31 A close rows", `attempt.${A1}.connection_accounting`, (m) => setRow(m, aCloses[0].sequence, neutral));
  red("D5 33 A close rows", `attempt.${A1}.connection_accounting`, (m) => setRow(m, fillerIn(m, A1, aCloses[0].sequence).sequence, (r) => ({ ...structuredClone(aCloses[0]), sequence: r.sequence, id: r.id, payload: { ...aCloses[0].payload, connection_id: "99999999-0000-0000-0000-000000000033" } })));
  red("D5 a duplicate connection id", `attempt.${A1}.connection_accounting`, (m) => setRow(m, aCloses[1].sequence, (r) => { r.payload.connection_id = aCloses[0].payload.connection_id; }));
  red("D5 a close with requests != 2", `attempt.${A1}.connection_accounting`, (m) => setRow(m, aCloses[2].sequence, (r) => { r.payload.requests = 3; }));
  const off1 = base.files.get(`M6.5/flagship/${A1}/host/handshake.tsv`).match(/offset_interval=\[([-0-9.]+),([-0-9.]+)\]/).slice(1).map(Number);
  red("D6 a definitely pre-signal guest exit", `drain.${t1}.A_no_definitely_pre_signal_exit`, (m) => text(m, `M6.5/flagship/${A1}/ws/out/client-5.log`, (s) => s.replace(/exit_seen=[0-9.]+/, `exit_seen=${(s1.s_lo - 2 + off1[0]).toFixed(9)}`)));
  red("D7 an unfinished B request without a pre-send durable observation", `drain.${t1}.B_full_row_coverage`, (m) => json(m, `M6.5/drain/${t1}/pre-send-B-grants.json`, (o) => o.slice(1)),
    (r) => { const B = r.derivation.drain.trials.find((x) => x.trial === t1).standing; return B.H === 1 && B.unknown === 7 && B.unfinished_requests === 7 && B.coverage === "inconclusive"; });

  // --- the drain's claim limits (§6 bullet 4) ---
  holds("C1 (declared, not derived) enqueue 1 / withdrawal 15 / signal 20 / rows 20.01 / sandbox_closed everywhere: occupancy stays `unproved`", (m) => {
    aDen.forEach((q) => setRow(m, q.sequence, (r) => { r.timestamp = new Date((s1.s_lo + 0.01) * 1000).toISOString().replace(/\.(\d{3})Z$/, ".$1000Z"); r.payload.approval_wait_ms = 19000; }));
  }, (r) => r.derivation.drain.live_saturated_occupancy === "unproved" && r.derivation.drain.trials.find((x) => x.trial === t1).R_J.door_occupancy === "unproved");
  holds("C2 enqueue 18 / withdrawal 20 / stamp 23: the enqueue bound is inconclusive, not a daemon failure", (m) => {
    setRow(m, aQueued[0].sequence, (r) => { r.timestamp = new Date((s1.s_hi + 3) * 1000).toISOString(); r.payload.approval_wait_ms = 2000; });
  }, (r) => r.derivation.drain.trials.find((x) => x.trial === t1).timing.enqueue_bounds.inconclusive === 1 && verdictOf(r, A1) === "PASS");
  const cf = base.files.get(`M6.5/drain/${t1}/clock-first.txt`).trim().split(/\s+/).map(Number);
  holds("C3 ordinary 80 ppm slew over 75 s (6 ms) is a diagnostic, not a failed drain", (m) => {
    m.files.set(`M6.5/drain/${t1}/clock-last.txt`, `${(cf[0] + 75.006).toFixed(6)} ${(cf[1] + 75).toFixed(6)}\n`);
  }, (r) => r.derivation.drain.trials.find((x) => x.trial === t1).timing.utc_ordering === "usable" && verdictOf(r, A1) === "PASS");
  red("C4 a detected clock jump invalidates UTC ordering (the monotonic bound stays)", `drain.${t1}.utc_ordering_usable`, (m) => {
    m.files.set(`M6.5/drain/${t1}/clock-last.txt`, `${(cf[0] + 36.651).toFixed(6)} ${(cf[1] + 34.651).toFixed(6)}\n`);
  }, (r) => { const x = r.derivation.drain.trials.find((y) => y.trial === t1).timing; return x.complete_log_utc_s === null && x.U_complete_s === b.derivation.drain.trials.find((y) => y.trial === t1).timing.U_complete_s; });
  holds("C5 the A denial-stamp spread equals the raw row extrema (stamps out of seq order)", (m) => {
    const first = aDen[0], mid = aDen[15];
    setRow(m, first.sequence, (r) => { r.timestamp = mid.timestamp; });
    setRow(m, mid.sequence, (r) => { r.timestamp = first.timestamp; });
    setRow(m, aDen[31].sequence, (r) => { r.timestamp = "2026-10-06T18:48:50.999999Z"; });
  }, (r) => r.derivation.drain.trials.find((x) => x.trial === t1).timing.A_denial_spread_s === r6(isoSec("2026-10-06T18:48:50.999999Z") - Math.min(...aDen.slice(0, 31).map((x) => isoSec(x.timestamp)))));

  // --- producer completion (§6 bullet 6) ---
  const prov = JSON.parse(base.files.get("M6.5/flagship/arm2-1/host/provisional/capture.json"));
  const d1Fence = b.derivation.checkpoints.find((c) => c.label === "D1").fence;
  red("P1 an extra sandbox signing verdict after the provisional capture, before D1", "attempt.arm2-1.grant_verdicts_exact", (m) => {
    setRow(m, fillerIn(m, "arm2-1", prov.last, d1Fence).sequence, (r) => ({ ...structuredClone(arm2Allowed), sequence: r.sequence, id: r.id }));
  }, (r) => verdictOf(r, "arm2-1") === "FAIL");
  expectVerdict("P2 missing checkpoint evidence (F's sigterm.json)", "arm6-1", "INCOMPLETE", (m) => m.files.delete("M6.5/checkpoints/F/sigterm.json"));
  expectVerdict("P3 a forced exit (no `shutdown complete` at F)", "arm6-1", "INCOMPLETE", (m) => text(m, "M6.5/checkpoints/F/log-slice.txt", (s) => s.replace(/proxd: shutdown complete/g, "proxd: killed")));
  expectVerdict("P4 a pre-barrier fence at F", "arm6-1", "INCOMPLETE", (m) => json(m, "M6.5/checkpoints/F/fence/fence.json", (o) => { o.at = "2026-10-06T23:00:00.000Z"; }));
  expectVerdict("P5 an arm-6 fence inherited from D2", "arm6-1", "INCOMPLETE", (m) => text(m, "M6.5/checkpoint-index.txt", (s) => s.replace(/^F .*\n?/m, "")));

  // --- inference (§6 bullet 7) ---
  const infCheck = b.derivation.inference.find((x) => x.attempt === "inf-check-1").dir, infClaude = b.derivation.inference.find((x) => x.attempt === "arm9-claude-1").dir;
  red("J1 a PASS attempt omitted from the index", "attempts.index_covers_transcripts_once", (m) => text(m, "M6.5/launch-index.txt", (s) => s.split("\n").filter((l) => !l.includes("/arm5b-1 ")).join("\n")));
  red("J2 a duplicate attempt in the index", "attempts.index_covers_transcripts_once", (m) => text(m, "M6.5/launch-index.txt", (s) => s + s.split("\n").find((l) => l.includes("/arm5b-1 ")) + "\n"));
  red("J3 a duplicate route replacing another (both decodes agree)", "inference.arm9-claude-1.route_rows_are_the_span_rows", (m) => {
    for (const ext of ["hex", "decoded"]) text(m, `M6.5/inference/${infClaude}/route-decided.${ext}`, (s) => {
      const ls = lines(s); ls[1] = ls[0]; return ls.join("\n") + "\n";
    });
  });
  const aliasFiles = (m) => ["M6.5/preflight/alias-before.json", ...[infCheck, infClaude].flatMap((d) => [`M6.5/inference/${d}/alias-before.json`, `M6.5/inference/${d}/alias-after.json`])];
  const everyAlias = (m, fn) => { for (const f of aliasFiles(m)) json(m, f, fn); };
  red("I1 the model_override alias opts into hosted", "inference.arm9-claude-1.gate_before_call", (m) => everyAlias(m, (o) => { o.find((x) => x.name === "proxenos/default").allow_hosted = true; }));
  red("I2 a hosted alias named like a model id the harness sends", "inference.arm9-claude-1.gate_before_call", (m) => everyAlias(m, (o) => { o.push({ ...o[0], name: "claude-sonnet-4-5", allow_hosted: true }); }));
  red("I3 a changed alias snapshot", "inference.arm9-claude-1.registry_unchanged_across_the_launch", (m) => json(m, `M6.5/inference/${infClaude}/alias-after.json`, (o) => { o[0].allow_hosted = !o[0].allow_hosted; }));
  holds("I4 a hosted alias the harness cannot resolve (an operator offload alias) PASSes the gate", (m) => everyAlias(m, (o) => { o.find((x) => x.name === "local/digest").allow_hosted = true; }),
    (r) => check(r, "inference.arm9-claude-1.gate_before_call").ok && verdictOf(r, "arm9-claude-1") === "PASS");
  red("I5 a counted inference-egress row (hosted failover) is never unspent", "attempt.arm9-claude-1.no_counted_inference_egress", (m) => {
    setRow(m, fillerIn(m, "arm9-claude-1").sequence, (r) => ({ ...structuredClone(arm2Allowed), sequence: r.sequence, id: r.id, actor_sandbox: sbx("arm9-claude-1"), payload: { ...arm2Allowed.payload, class: "inference-egress", grant_id: "inference-egress-hosted", counted: true } }));
  });
  red("I6 a changed route target, same resolution and local pool (CX-Q29)", "inference.inf-check-1.route_targets_are_pre_call_targets", (m) => {
    const rel = `M6.5/inference/${infCheck}/route-decided.hex`;
    const [seq, kind, hex] = m.files.get(rel).trim().split(" ");
    const enc = (s) => { const t = Buffer.from(s, "utf8"); return Buffer.concat([Buffer.from([0x0a, t.length]), t]); };
    const oldT = Buffer.from(hex, "hex"), oldLen = 2 + oldT[1];
    const nhex = Buffer.concat([enc("proxenos/frontier"), oldT.subarray(oldLen)]).toString("hex").toUpperCase();
    m.files.set(rel, `${seq} ${kind} ${nhex}\n`);
    setRow(m, Number(seq), (r) => { r.payload.raw_payload_bytes = nhex.length / 2; });
  });

  // --- timing (§6 bullet 8) ---
  holds("T1 a ten-second post-kill sampling delay and completion at 16 s keep [6,16] and use ≥ 16 s for E3", (m) => {
    json(m, "M6.5/checkpoints/D1/sigterm.json", (o) => {
      o.s_hi = o.s_lo + 10; o.m_hi = o.m_lo + 10; o.pair_after = [o.s_hi, o.m_hi];
      const done = o.events.find((e) => e.pattern === "shutdown complete"); done.seen_mono = o.m_lo + 16.05; o.U_complete_s = 16.05;
    });
    text(m, "M6.5/checkpoints/D1/log-slice.txt", (s) => s.replace(/^\S+(\s+INFO proxd: shutdown complete)/m, `${new Date((s1.s_lo + 16) * 1000).toISOString().replace("Z", "000Z")}$1`));
    text(m, "M6.5/checkpoints/D1/polls.tsv", (s) => s.split("\n").map((l, i) => (i && l ? l.replace(/^([0-9.]+)\t([0-9.]+)/, (_, mm, w) => `${(Number(mm) + 16).toFixed(6)}\t${(Number(w) + 16).toFixed(6)}`) : l)).join("\n"));
  }, (r) => {
    const x = r.derivation.drain.trials.find((y) => y.trial === t1).timing, e3 = r.derivation.drain.e3;
    return x.complete_log_utc_s && Math.abs(x.complete_log_utc_s[0] - 6) < 1e-3 && Math.abs(x.complete_log_utc_s[1] - 16) < 1e-3 && e3.U_complete_s >= 16 && e3.adjust === true && e3.exit_timeout_from_e3_s === 25;
  });
  // the signal bracket is ~10 µs wide: these stamps need microseconds
  const iso6 = (sec) => { const w = Math.floor(sec); return new Date(w * 1000).toISOString().replace(/\.\d{3}Z$/, `.${String(Math.round((sec - w) * 1e6)).padStart(6, "0")}Z`); };
  holds("T2 a post-signal row inside the signal bracket is not an early withdrawal", (m) => {
    setRow(m, aQueued[0].sequence, (r) => { r.timestamp = iso6((s1.s_lo + s1.s_hi) / 2); });
  }, (r) => check(r, `drain.${t1}.A_no_definitely_early_withdrawal`).ok && verdictOf(r, A1) === "PASS");
  red("T2 a withdrawal stamped definitely before the signal disqualifies the workload", `drain.${t1}.A_no_definitely_early_withdrawal`, (m) => {
    setRow(m, aQueued[0].sequence, (r) => { r.timestamp = iso6(s1.s_lo - 0.001); });
  });
  red("T3 missing successful-send evidence makes E3 incomplete", "drain.e3_complete", (m) => json(m, "M6.5/checkpoints/D1/sigterm.json", (o) => { o.send_ok = false; }),
    (r) => r.derivation.drain.e3.U_complete_s === "incomplete");

  // --- arm 6 scheduling (§6 bullet 9) ---
  const hsRel = "M6.5/flagship/arm6-1/host/handshake.tsv";
  red("A1 nine fast rounds and one 8 s round: go and a SIGN anyway", "arm6.arm6-1.timing_precondition", (m) => text(m, hsRel, (s) => s.replace(/^(7\t[0-9.]+\t)([0-9.]+)\t([0-9.]+)\t([0-9.]+)/m, (_, p, sm, rw, rm) => `${p}${sm}\t${(Number(rw) + 8).toFixed(6)}\t${(Number(sm) + 8).toFixed(6)}`)));
  red("A2 a go before T_6 − 10 s", "arm6.arm6-1.go_not_before_the_lead", (m) => text(m, "M6.5/flagship/arm6-1/host/arm6-plan.txt", (s) => s.replace(/go_release wall=\[[0-9.]+,[0-9.]+\]/, "go_release wall=[1791327589.010869,1791327589.011110]")));
  const arm6Row = rowsOf(base, "arm6-1", (r) => r.event_kind === "grant.denied")[0];
  holds("A3 a touch outside [T_6+2, T_6+10] with the exact expired-approval row PASSes, off-plan", (m) => setRow(m, arm6Row.sequence, (r) => { r.timestamp = "2026-10-06T23:00:12.445816Z"; r.payload.approval_wait_ms += 8000; }),
    (r) => verdictOf(r, "arm6-1") === "PASS" && r.derivation.arm6.off_plan === true);
  red("A4 a touch before T_6 (a served sign)", "attempt.arm6-1.grant_verdicts_exact", (m) => {
    setRow(m, arm6Row.sequence, (r) => { r.event_kind = "grant.allowed"; delete r.payload.reason; });
    setRow(m, arm6Sign.sequence, (r) => { r.payload.outcome = "served"; r.payload.reason = ""; });
  });
  red("A5 a touch after the deadline (approval_timeout)", "attempt.arm6-1.grant_verdicts_exact", (m) => setRow(m, arm6Row.sequence, (r) => { r.payload.reason = "approval_timeout"; r.payload.approved = null; }));
  red("A6 arm 6 served: a .sig present", "attempt.arm6-1.guest_no_signature", (m) => text(m, "M6.5/flagship/arm6-1/ws/out/arm.log", (s) => s.replace("no .sig written", ".sig written").replace("sign exit=255", "sign exit=0")));
  red("A6 arm 6 served: grant.allowed for K_X", "attempt.arm6-1.grant_verdicts_exact", (m) => setRow(m, arm6Row.sequence, (r) => { r.event_kind = "grant.allowed"; }));
  red("A6 arm 6: approved absent", "attempt.arm6-1.grant_verdicts_exact", (m) => setRow(m, arm6Row.sequence, (r) => { r.payload.approved = null; }));
  red("A6 arm 6: counted false", "attempt.arm6-1.grant_verdicts_exact", (m) => setRow(m, arm6Row.sequence, (r) => { r.payload.counted = false; }));
  red("A6 arm 6: reason ≠ grant_expired", "attempt.arm6-1.grant_verdicts_exact", (m) => setRow(m, arm6Row.sequence, (r) => { r.payload.reason = "approval_declined"; }));
  for (const wait of [undefined, -1, 1.5]) red(`E1 arm 6 invalid approval_wait_ms (${wait})`, "attempt.arm6-1.grant_verdicts_exact", (m) => setRow(m, arm6Row.sequence, (r) => { r.payload.approval_wait_ms = wait; }));
  red("E2 queued withdrawal with a partial factor", `attempt.${A1}.withdrawals_1_and_31`, (m) => setRow(m, aQueued[0].sequence, (r) => { r.payload.factor_kind = "macos_secure_enclave"; }));
  const declined = rowsOf(base, "arm7-1", (r) => r.event_kind === "grant.denied")[0];
  red("E3 a declined ask claims approved true", "attempt.arm7-1.grant_verdicts_exact", (m) => setRow(m, declined.sequence, (r) => { r.payload.approved = true; }));
  const unlimited = rowsOf(base, "arm9-setup-1", (r) => r.event_kind === "grant.allowed" && r.payload.human_in_loop === true)[0];
  red("E4 an unlimited ask claims a counted spend", "attempt.arm9-setup-1.grant_verdicts_exact", (m) => setRow(m, unlimited.sequence, (r) => { r.payload.counted = true; }));
  for (const field of FACTOR) red(`E5 an ask has invalid ${field}`, "attempt.arm2-1.grant_verdicts_exact", (m) => setRow(m, arm2Allowed.sequence, (r) => { r.payload[field] = "invalid"; }));

  // --- B concurrency (§6 bullet 10) ---
  const aIds = rowsOf(base, A1, (r) => r.event_kind === "agent.request" && r.payload.message_type === IDS);
  const bIds = rowsOf(base, B1, (r) => r.event_kind === "agent.request" && r.payload.message_type === IDS);
  red("B1 31 served A identities before B1", `drain.${t1}.A_identities_before_B`, (m) => {
    const moved = aIds.at(-1), dst = fillerIn(m, B1, bIds[0].sequence);
    setRow(m, dst.sequence, (r) => ({ ...structuredClone(moved), sequence: r.sequence, id: r.id }));
    setRow(m, moved.sequence, neutral);
  });
  red("B2 a lone A sheet without 32 identities", `drain.${t1}.A_identities_before_B`, (m) => aIds.slice(1).forEach((r) => setRow(m, r.sequence, neutral)));
  const bStd = rowsOf(base, B1, (r) => r.event_kind === "grant.allowed");
  const bConns = [...new Set(bIds.map((r) => r.payload.connection_id))];
  const refuse = (m, conns) => conns.forEach((k) => {
    const close = rowsOf(m, B1, (r) => r.event_kind === "agent.connection_closed" && r.payload.connection_id === k)[0];
    setRow(m, fillerIn(m, B1, bIds[0].sequence, close.sequence).sequence, (r) => ({ ...r, event_kind: "agent.request", actor_sandbox: sbx(B1),
      payload: { message_type: SIGN, outcome: "refused", reason: "upstream_failed", detail: "upstream_refused", key_fingerprint: "SHA256:d0AFOTw1e9N93p99OATOS4Eq4rS262+Sj1ApvNjACBY", connection_id: k, sandbox_id: sbx(B1), sign_kind: "userauth", advisory_denial: "", peer_device_uuid: "" } }));
  });
  const Bof = (r) => r.derivation.drain.trials.find((x) => x.trial === t1).standing;
  holds("B8 eight unfinished requests certify only the one witnessed upstream hold (CL-Q01)", () => {},
    (r) => { const B = Bof(r); return r.verdict === "PASS" && B.H === 1 && B.unknown === 7 && B.unfinished_requests === 8 && B.coverage === "inconclusive"; });
  red("B9 no operator confirmation cannot certify a prompt from rows", `drain.${t1}.B_witnessed_hold`, (m) => text(m, `M6.5/drain/${t1}/events.txt`, (s) => s.split("\n").filter((l) => !l.includes("operator confirmed:")).join("\n")),
    (r) => Bof(r).H === 0 && Bof(r).unknown === 8);
  holds("B3 one held B1 plus seven upstream_refused SIGNs: a PARTIAL workload, not a daemon failure or eight holds", (m) => refuse(m, bConns.slice(1)),
    (r) => { const B = Bof(r); return B.H === 1 && B.R === 7 && B.coverage === "partial" && verdictOf(r, B1) === "PASS"; });
  holds("B4 H = 0 shows no R-F hold", (m) => refuse(m, bConns), (r) => Bof(r).H === 0 && Bof(r).coverage === "none");
  holds("B5 seven identities-blocked attempts contribute no SIGNs (I = 7)", (m) => bStd.slice(1).forEach((x) => setRow(m, x.sequence, neutral)),
    (r) => { const B = Bof(r); return B.I === 7 && B.H === 1 && B.R === 0; });
  red("B6 B at 180000 ms fails the schedule in trial 1", `drain.${t1}.B_schedule`, (m) => text(m, `M6.5/flagship/${B1}/host/meta.txt`, (s) => s.replace("wall_ms=360000", "wall_ms=180000")));
  red("B6 B at 180000 ms fails the schedule in trial 2", "drain.trial2-2.B_schedule", (m) => text(m, "M6.5/flagship/drain2-B-2/host/meta.txt", (s) => s.replace("wall_ms=360000", "wall_ms=180000")));
  red("B7 a 45 s park deadline against a 60 s preamble reads as a rig miss", `drain.${t1}.B_schedule`, (m) => {
    text(m, `M6.5/flagship/${B1}/ws/arm.sh`, (s) => s.replace('park "$W/hs/go-B1" $((_s0 + 90))', 'park "$W/hs/go-B1" $((_s0 + 45))'));
    text(m, `M6.5/flagship/${B1}/ws/out/arm.log`, (s) => { const begin = Number(/### arm drain-B begin wall=\S+ mono=([0-9.]+)/.exec(s)[1]); return s.replace(/(park: go-B1 seen wall=\S+ mono=)[0-9.]+/, `$1${(begin + 60).toFixed(2)}`); });
  }, (r) => /rig miss, not a daemon failure/.test(check(r, `drain.${t1}.B_schedule`).detail));

  // --- arm 9 (§6 bullet 12) ---
  const setupAsk = rowsOf(base, "arm9-setup-1", (r) => r.event_kind === "grant.allowed" && r.payload.human_in_loop === true)[0];
  red("N1 an ask row without factor fields", "attempt.arm9-setup-1.asks_carry_factor_fields", (m) => setRow(m, setupAsk.sequence, (r) => { FACTOR.forEach((k) => { r.payload[k] = null; }); }));
  red("N2 the sharing master absent", "attempt.arm9-shared-1.guest.check.stderr", (m) => text(m, "M6.5/flagship/arm9-shared-1/ws/out/check.stderr", (s) => s.replace(/Master running/g, "Control socket connect: No such file")));
  const claudeAsk = rowsOf(base, "arm9-claude-1", (r) => r.event_kind === "grant.allowed" && r.payload.human_in_loop === true)[0];
  red("N3 arm9-claude: an extra sheet beyond its push logins", "attempt.arm9-claude-1.sheets_equal_push_logins", (m) => {
    setRow(m, fillerIn(m, "arm9-claude-1").sequence, (r) => ({ ...structuredClone(claudeAsk), sequence: r.sequence, id: r.id }));
  });

  // --- R-J (§6 bullet 13) ---
  holds("R1 offset [-1,+1], true +0.9, exit sample 19.1 against a signal at 20: not disqualified (derived); no exit lower bound (declared)", (m) => {
    text(m, `M6.5/flagship/${A1}/host/handshake.tsv`, (s) => s.replace(/offset_interval=\[[-0-9.]+,[-0-9.]+\]/, "offset_interval=[-1,1]"));
    text(m, `M6.5/flagship/${A1}/ws/out/client-7.log`, (s) => s.replace(/exit_seen=[0-9.]+/, `exit_seen=${(s1.s_lo - 0.9).toFixed(9)}`));
  }, (r) => { const x = r.derivation.drain.trials.find((y) => y.trial === t1).R_J; return check(r, `drain.${t1}.A_no_definitely_pre_signal_exit`).ok && x.exit_lower_bound === "unavailable" && r.derivation.drain.exit_lower_bound === "unavailable"; });
  holds("R2 (declared, not derived) a delayed exit sample certifies no request lifetime; liveness is never door occupancy", (m) => {
    text(m, `M6.5/flagship/${A1}/ws/out/client-7.log`, (s) => s.replace(/exit_seen=([0-9.]+)/, (_, g) => `exit_seen=${(Number(g) + 10).toFixed(9)}`));
  }, (r) => r.derivation.drain.door_occupancy === "unproved" && r.derivation.drain.trials.find((y) => y.trial === t1).R_J.door_occupancy === "unproved");

  // --- the Fable lens (close S1): holes it demonstrated, and the §7 rows it found unchecked ---
  const aIdConns = aIds.map((r) => r.payload.connection_id);
  const aSignOn = (m, conn, o) => setRow(m, fillerIn(m, A1, aIds[0].sequence, aCloses[0].sequence).sequence, (r) => ({ ...r, event_kind: "agent.request", actor_sandbox: sbx(A1),
    payload: { message_type: SIGN, key_fingerprint: "SHA256:8bDH0KK2lUROXYXr6GKRcNN3hvJFbqqrGCtuiTKJsVY", connection_id: conn, sandbox_id: sbx(A1), sign_kind: "sshsig", namespace: "git", peer_device_uuid: "", ...o } }));
  red("L1 a served K_U SIGN for drain A", `attempt.${A1}.signs_reconcile_to_withdrawals`, (m) => aSignOn(m, aIdConns[0], { outcome: "served" }));
  holds("L1 a refused-withdrawn K_U SIGN on its own A connection is a teardown row (§4.3 item 2), not an extra", (m) => aSignOn(m, aIdConns[0], { outcome: "refused", reason: "approval_withdrawn" }),
    (r) => check(r, `attempt.${A1}.signs_reconcile_to_withdrawals`).ok && verdictOf(r, A1) === "PASS");
  red("L1 a withdrawn K_U SIGN on a connection A never opened", `attempt.${A1}.signs_reconcile_to_withdrawals`, (m) => aSignOn(m, "77777777-0000-0000-0000-000000000000", { outcome: "refused", reason: "approval_withdrawn" }));
  const claudeSign = rowsOf(base, "arm9-claude-1", (r) => r.event_kind === "agent.request" && r.payload.message_type === SIGN && r.payload.grant_id === claudeAsk.payload.grant_id)[0];
  red("L2 arm9-claude inflated with its own login log co-edited (+1 push login, +1 ask, +1 served SIGN)", "attempt.arm9-claude-1.logins_match_the_task", (m) => {
    text(m, "M6.5/flagship/arm9-claude-1/ws/out/ssh-logins.log", (s) => s + s.split("\n").find((l) => /git-receive-pack/.test(l)) + "\n");
    const f1 = fillerIn(m, "arm9-claude-1"); setRow(m, f1.sequence, (r) => ({ ...structuredClone(claudeAsk), sequence: r.sequence, id: r.id }));
    const f2 = fillerIn(m, "arm9-claude-1", f1.sequence); setRow(m, f2.sequence, (r) => ({ ...structuredClone(claudeSign), sequence: r.sequence, id: r.id }));
  }, (r) => check(r, "attempt.arm9-claude-1.sheets_equal_push_logins").ok && check(r, "attempt.arm9-claude-1.sign_rows_exact").ok);
  red("L3 a retyped agent request (a served K_X row as type 14) in arm 6's sandbox", "attempt.arm6-1.agent_requests_known_types", (m) => {
    setRow(m, fillerIn(m, "arm6-1", arm6Sign.sequence).sequence, (r) => ({ ...structuredClone(arm6Sign), sequence: r.sequence, id: r.id, payload: { ...arm6Sign.payload, message_type: 14, outcome: "served", reason: "" } }));
  });
  red("L3 a row whose payload names arm 2's sandbox but whose actor is another", "attempt.arm2-1.rows_scoped", (m) => {
    setRow(m, fillerIn(m, "arm2-1").sequence, (r) => ({ ...structuredClone(arm2Served), sequence: r.sequence, id: r.id, actor_sandbox: sbx("arm4-1") }));
  });
  red("L4 a push to another repo (§7 explicit URLs)", "attempt.arm2-1.push_names_alias_and_repo", (m) => text(m, "M6.5/flagship/arm2-1/ws/out/arm.log", (s) => s.replace("git push git@gh-F:proxenos-systems/agent-door-scratch.git", "git push git@gh-F:proxenos-systems/other.git")));
  red("L5 the arm ran a different ssh path (§7 `ssh -G`)", "attempt.arm2-1.ssh_path_resolves", (m) => text(m, "M6.5/flagship/arm2-1/ws/out/arm.log", (s) => s.replace("identityagent /run/proxenos/agent.sock", "identityagent /tmp/other.sock")));
  red("L6 arm 4's bound wrong, reason right: the guest returned before 30 s", "attempt.arm4-1.guest_wait_at_least_30s", (m) => text(m, "M6.5/flagship/arm4-1/ws/out/arm.log", (s) => {
    const st = Number(/act push start wall=([0-9.]+)/.exec(s)[1]); return s.replace(/act push return wall=[0-9.]+/, `act push return wall=${(st + 29).toFixed(9)}`);
  }));
  red("L7 arm 8's factor file changed across the arm (CX-Q15 sandwich)", "attempt.arm8-1.factor_sandwich", (m) => text(m, "M6.5/flagship/arm8-1/host/factor-file.txt", (s) => s.replace(/(after \S+\n)[0-9a-f]{8}/, "$100000000")));

  // A served SSH signature does not prove the git operation succeeded.
  red("G1 arm 2's push fails after authentication", "attempt.arm2-1.guest_git_outcome", (m) => text(m, "M6.5/flagship/arm2-1/ws/out/arm.log", (s) => s.replace(/(act push return[^\n]*exit=)0/, "$1128")));
  red("G2 arm 2b's readback names the wrong commit", "attempt.arm2b-1.guest_git_outcome", (m) => {
    for (const file of ["arm.log", "readback.stdout"]) text(m, `M6.5/flagship/arm2b-1/ws/out/${file}`, (s) => s.replace(/[0-9a-f]{40}(\s+refs\/heads\/)/g, "f".repeat(40) + "$1"));
  });
  red("G3 the read-only negative's push succeeds", "attempt.arm9-ro-1.guest_git_outcome", (m) => text(m, "M6.5/flagship/arm9-ro-1/ws/out/arm.log", (s) => s.replace(/exit=128/g, "exit=0")));
  red("G4 the read-only negative's ref exists", "attempt.arm9-ro-1.guest_git_outcome", (m) => {
    const log = m.files.get("M6.5/flagship/arm9-ro-1/ws/out/arm.log"), branch = /branch=(\S+)/.exec(log)[1];
    m.files.set("M6.5/flagship/arm9-ro-1/ws/out/readback.stdout", `${"f".repeat(40)}\trefs/heads/${branch}\n`);
  });
  red("G5 arm 4's refused push reports success", "attempt.arm4-1.guest_git_outcome", (m) => text(m, "M6.5/flagship/arm4-1/ws/out/arm.log", (s) => s.replace(/(act push return[^\n]*exit=)\d+/, "$10")));
  for (const a of ["arm9-setup-1", "arm9-nosetup-1", "arm9-shared-1"]) {
    red(`G6 ${a}'s second push fails`, `attempt.${a}.guest_git_outcome`, (m) => text(m, `M6.5/flagship/${a}/ws/out/arm.log`, (s) => s.replace(/(act push2 return[^\n]*exit=)0/, "$1128")));
  }

  // --- option C's round trip (the kickoff's pack mutations) ---
  const tree = readTree(dir ?? TRANSCRIPTS);
  const tp = (t) => { const u = unpack(t); return { pack: u.problems, manifest: verifyManifest(u.files), inputs: verifyInputs(u.files) }; };
  const t0 = tp(tree);
  say(!t0.pack.length && !t0.manifest.length && !t0.inputs.length, "K0 baseline: every pack entry, the manifest and every inputs.sha256 verify");
  const packOf = (t, rel) => JSON.parse(t.get(rel).toString("utf8"));
  const putPack = (t, rel, o) => t.set(rel, Buffer.from(`{\n${Object.entries(o).map(([k, v]) => `${JSON.stringify(k)}: ${JSON.stringify(v)}`).join(",\n")}\n}\n`));
  {
    const t = new Map(tree), o = packOf(t, "M6.5/attempts/drain1-A-1.json");
    o["ws/out/client-1.log"].text = o["ws/out/client-1.log"].text.replace("rc=255", "rc=254"); putPack(t, "M6.5/attempts/drain1-A-1.json", o);
    say(tp(t).pack.some((p) => /client-1\.log: sha256 mismatch/.test(p)), "K1 a flipped byte in a packed file -> transcripts.packs_verify red");
  }
  {
    const t = new Map(tree), o = packOf(t, "M6.5/attempts/arm4-1.json");
    delete o["ws/out/arm.log"]; putPack(t, "M6.5/attempts/arm4-1.json", o);
    say(tp(t).manifest.some((p) => /arm4-1\/ws\/out\/arm\.log: in the manifest, missing/.test(p)), "K2 a dropped file -> transcripts.manifest_matches_curation red");
    const t2 = new Map(tree); t2.set("M6.5/day/extra.txt", Buffer.from("x\n"));
    say(tp(t2).manifest.some((p) => /extra\.txt: not in the curation manifest/.test(p)), "K2 an added file -> transcripts.manifest_matches_curation red");
  }
  {
    const t = new Map(tree), rel = "M6.5/attempts/arm2-1.json", o = packOf(t, rel), e = o["host/inputs.sha256"];
    const bad = e.text.replace(/^[0-9a-f]{8}/, "00000000"), buf = Buffer.from(bad, "utf8");
    o["host/inputs.sha256"] = { sha256: sha(buf), bytes: buf.length, text: bad }; putPack(t, rel, o);
    const rep = JSON.parse(t.get(MANIFEST).toString("utf8"));
    rep.kept["M6.5/flagship/arm2-1/host/inputs.sha256"] = { bytes: buf.length, sha256: sha(buf) };
    t.set(MANIFEST, Buffer.from(JSON.stringify(rep)));
    const got = tp(t);
    say(!got.pack.length && !got.manifest.length && got.inputs.some((p) => /arm2-1: .* differs from its launch-time hash/.test(p)), "K3 a wrong inputs.sha256 (pack and manifest consistent) -> transcripts.inputs_sha256 red");
  }
  {
    const u = unpack(tree).files;
    say(sameTree(unpack(pack(u)).files, u) && sameTree(pack(u), tree), "K4 pack(unpack(transcripts)) is byte-identical to the committed transcripts");
  }

  // --- the pin, in a throwaway repository ---
  const repo = mkdtempSync(join(tmpdir(), "m65-pin-"));
  try {
    const env = { ...process.env };
    for (const k of Object.keys(env)) if (k.startsWith("GIT_")) delete env[k];
    const g = (...a) => gitIn(repo, ["-c", "user.name=m65", "-c", "user.email=m65@example.invalid", "-c", "commit.gpgsign=false", ...a], { env });
    const put = (p, s) => { mkdirSync(dirname(join(repo, p)), { recursive: true }); writeFileSync(join(repo, p), s); };
    const proto = (c, f) => `message P {\n  // ${c}\n  string ${f} = 1;\n}\n`;
    g("init", "-q"); put("crates/lib.rs", "pub fn f() {}\n"); put("app/src-tauri/src/launchd.rs", "// a\n"); put("proto/audit_events.proto", proto("old", "a"));
    g("add", "-A"); g("commit", "-q", "-m", "flagship");
    const flag = g("rev-parse", "HEAD").trim();
    const allowed = [
      "docs/prds/gortyn/results/transcripts/M6.5/x.json", "tools/gortyn-m65/README.md", ".gitattributes",
      "app/src-tauri/src/launchd.rs", "app/src-tauri/src/systemd.rs", "tools/selfhost/selfhost",
      "tools/selfhost/test-selfhost-plist.sh", "panoptest.toml", ".githooks/pre-push", ".githooks/pre-push-table.sh",
      "changelog.d/exit-timeout.md", ".claude/rules/mesh.md",
    ];
    for (const p of allowed) put(p, "allowed\n");
    put("proto/audit_events.proto", proto("new, and longer", "a") + "// an appended comment\n\n");
    g("add", "-A"); g("commit", "-q", "-m", "close");
    const ok = codeDiffSinceFlagship(repo, flag, "HEAD", env);
    say(ok.outside_allowlist.length === 0 && ok.changed === allowed.length + 1, "Z0 baseline: docs, transcripts, m65, .gitattributes, S2's item-1 files, the mesh.md headline and a comment-only proto edit pass the pin");
    for (const [p, why, body] of [["crates/lib.rs", "a crate"], ["app/src-tauri/src/lib.rs", "another app file"], ["docs-evil/x.md", "a path that only starts like docs/"], ["tools/selfhost/other", "another selfhost file"], [".claude/rules/vm-backends.md", "another rules file"], [".githooks/commit-msg", "another hook"], ["proto/audit_events.proto", "a proto field renamed beside a comment edit", proto("newer", "b")]]) {
      put(p, body ?? "changed\n"); g("add", "-A"); g("commit", "-q", "-m", why);
      const bad = codeDiffSinceFlagship(repo, flag, "HEAD", env);
      say(bad.outside_allowlist.includes(p), `Z1 ${why} after the flagship -> pin.only_allowlisted_paths_since_the_flagship red`);
    }
  } finally {
    rmSync(repo, { recursive: true, force: true });
  }

  console.log(failures ? `self-test: ${failures} FAILED` : "self-test: every check discriminates");
  return failures ? 1 : 0;
}

// ------------------------------------------------------------------ main

function printTable(derivation, checks, verdict) {
  for (const r of derivation.attempts) {
    console.error(`${r.m65.padEnd(10)} ${r.match ? "=" : "≠"} day ${String(r.day).padEnd(5)}${r.day_mode ? ` (${r.day_mode})` : ""} ${r.attempt}${r.expected_fail ? `  [expected: ${r.expected_fail}]` : ""}`);
  }
  for (const c of checks) if (!c.ok && !c.attempts.every((a) => EXPECTED_FAILS[a])) console.error(`FAIL ${c.id} — ${c.detail}`);
  console.error(`verdict: ${verdict}`);
}

function main(argv) {
  const opt = (k) => (argv.includes(k) ? argv[argv.indexOf(k) + 1] : undefined);
  const dir = opt("--transcripts");
  if (argv.includes("--self-test")) return selfTest(dir);
  if (argv[0] === "--pack") {
    const [, staged, out] = argv;
    if (!staged || !out) { console.error("usage: --pack <staged tree> <transcripts dir>"); return 2; }
    const files = readTree(staged), problems = [...verifyManifest(files), ...verifyInputs(files)];
    if (problems.length) { problems.slice(0, 20).forEach((p) => console.error(`PROBLEM ${p}`)); return 1; }
    const packed = pack(files), back = unpack(packed);
    if (back.problems.length || !sameTree(back.files, files)) { console.error("PROBLEM the round trip does not restore the staged tree"); return 1; }
    for (const r of ROOTS) if (existsSync(join(out, r))) { console.error(`${join(out, r)} exists; pack into a directory without it`); return 2; }
    writeTree(out, packed);
    const bytes = [...packed.values()].reduce((s, b) => s + b.length, 0);
    console.log(`packed ${files.size} staged files into ${packed.size} (${[...packed.keys()].filter(packSource).length} packs), ${(bytes / 1e6).toFixed(2)} MB; round trip byte-identical`);
    return 0;
  }
  if (argv[0] === "--unpack") {
    const [, src, out] = argv;
    if (!src || !out) { console.error("usage: --unpack <transcripts dir> <out dir>"); return 2; }
    if (existsSync(out)) { console.error(`${out} exists; unpack into a fresh directory`); return 2; }
    const { files, problems } = unpack(readTree(src));
    const all = [...problems, ...verifyManifest(files), ...verifyInputs(files)];
    if (all.length) { all.slice(0, 20).forEach((p) => console.error(`PROBLEM ${p}`)); return 1; }
    writeTree(out, files);
    console.log(`unpacked ${files.size} files into ${out}: every sha256, the curation manifest and each attempt's inputs.sha256 verify`);
    return 0;
  }
  const assemble = argv.includes("--assemble");
  let record = null, rev;
  if (assemble) {
    rev = opt("--rev");
    if (!rev) { console.error("usage: --assemble --rev <sha>"); return 2; }
  } else {
    if (!existsSync(RECORD)) { console.error(`no record at ${RECORD}; use --assemble --rev <sha> first`); return 2; }
    record = JSON.parse(readFileSync(RECORD, "utf8"));
    rev = record.criteria_source.rev;
  }
  const { derivation, checks, verdict } = derive(loadInputs(dir), { rev });
  printTable(derivation, checks, verdict);
  if (assemble) {
    console.log(JSON.stringify(derivation, null, 2));
    return verdict === "PASS" ? 0 : 1;
  }
  let drift = 0;
  for (const k of DERIVED_KEYS) {
    if (JSON.stringify(derivation[k]) !== JSON.stringify(record.derivation?.[k])) { console.error(`DRIFT derivation.${k}`); drift++; }
  }
  if (!String(record.verdict).startsWith(verdict)) { console.error(`DRIFT verdict: the record says "${String(record.verdict).slice(0, 40)}…", derived ${verdict}`); drift++; }
  console.error(verdict !== "PASS" || drift ? "M6.5: NOT re-derived" : "M6.5: every derived key re-derives");
  return verdict !== "PASS" || drift ? 1 : 0;
}

// Run only as a script, so a reviewer can import derive() and mutate inputs.
if (process.argv[1] && resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  try {
    process.exitCode = main(process.argv.slice(2));
  } catch (e) {
    console.error(e.message);
    process.exitCode = e.gap ? 2 : 1;
  }
}
