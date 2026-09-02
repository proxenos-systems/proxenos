#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/2.4 — the provenance sidecar of one real-fleet evidence leg.
//
// Where 2.3's run sidecar described ONE host's in-process collection, a
// 2.4 leg spans seats: each seat's kernel, OpenSSH, the `proxd` build the
// selfhost points `current` at, and its node runtime are PROBED (never
// typed) — locally on the operator's box, over `ssh <target>` elsewhere —
// and every probe must answer exactly one non-empty line, the
// write-run-sidecar rule: a probe that failed or wrapped is refused, not
// recorded. The tools' own tree identity comes from
// `write-run-sidecar.mjs --capture-tree`, so one script owns that answer.
//
//   fleet-sidecar.mjs --leg NAME --out FILE --tree-identity FILE
//                     --started ISO --ended ISO --evidence-files 'a b'
//                     --seat 'name os target|local' [--seat ...]
//                     [--note TEXT]... [--probe-cmd CMD]
//   fleet-sidecar.mjs --self-test
//
// `--probe-cmd CMD` is the self-test seam: `/bin/sh -c CMD -- name os probe`
// answers instead of the real probe. Targets never reach the sidecar —
// a seat records only whether it was probed in place or over ssh.

import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import {
  assertIso,
  oneLine,
  parseOptions,
  readJson,
  requireOptions,
  runArgv,
  runMain,
  runShell,
  shellWord,
  writeJson,
} from "./common.mjs";

const NAME = "fleet-sidecar";

/** The probes, each a one-line answer; `none` is an honest absence, verbatim. */
export const PROBES = {
  kernel: "uname -sr",
  ssh: "ssh -V 2>&1",
  proxd_current: "readlink ~/.proxenos/selfhost/bin/current 2>/dev/null || echo NONE",
  node: "node --version 2>/dev/null || echo none",
};

export function parseSeat(spec) {
  const words = spec.trim().split(/\s+/);
  if (words.length !== 3) throw new Error(`seat spec ${JSON.stringify(spec)}: want 'name os target|local'`);
  const [name, os, target] = words;
  if (!/^[A-Za-z0-9._-]+$/.test(name)) throw new Error(`seat name ${JSON.stringify(name)} must match [A-Za-z0-9._-]+`);
  if (!["linux", "macos", "windows"].includes(os)) throw new Error(`seat ${name}: os must be linux|macos|windows`);
  return { name, os, target: target === "local" ? null : shellWord(target, `seat ${name} target`) };
}

export function parseEvidenceFiles(value) {
  const names = (value ?? "").split(/\s+/).filter((name) => name !== "");
  if (names.length === 0) throw new Error("--evidence-files must name at least one file");
  for (const name of names) {
    if (!/^[A-Za-z0-9._-]+$/.test(name)) throw new Error(`evidence file name ${JSON.stringify(name)} must match [A-Za-z0-9._-]+`);
  }
  return names;
}

export function validateTreeIdentity(value) {
  if (
    value == null ||
    typeof value !== "object" ||
    typeof value.head !== "string" ||
    !(typeof value.tree_clean === "boolean" || value.tree_clean === "unknown") ||
    !Array.isArray(value.dirty) ||
    !value.dirty.every((path) => typeof path === "string")
  ) {
    throw new Error("tree identity has the wrong shape (want write-run-sidecar.mjs --capture-tree output)");
  }
  return { head: value.head, tree_clean: value.tree_clean, dirty: value.dirty };
}

function probeSeat(seat, probeCmd) {
  const answers = {};
  for (const [probe, cmd] of Object.entries(PROBES)) {
    let result;
    if (probeCmd != null) {
      result = runArgv(["/bin/sh", "-c", probeCmd, "--", seat.name, seat.os, probe]);
    } else if (seat.target == null) {
      result = runShell(cmd);
    } else {
      result = runArgv(["ssh", "-o", "BatchMode=yes", seat.target, cmd]);
    }
    if (result.status !== 0) {
      throw new Error(`seat ${seat.name}: probe ${probe} failed (status ${result.status}): ${result.stderr.trim()}`);
    }
    answers[probe] = oneLine(result.stdout, `seat ${seat.name} ${probe}`);
  }
  return answers;
}

export function buildSidecar(options, { probeCmd = null } = {}) {
  requireOptions(
    options,
    ["leg", "out", "tree-identity", "started", "ended", "evidence-files", "seat"],
    ["note", "probe-cmd"],
  );
  const leg = oneLine(options.leg, "--leg");
  if (!/^[A-Za-z0-9._-]+$/.test(leg)) throw new Error("--leg must match [A-Za-z0-9._-]+");
  const started = assertIso(options.started, "--started");
  const ended = assertIso(options.ended, "--ended");
  if (Date.parse(ended) < Date.parse(started)) throw new Error("--ended precedes --started");
  const seats = {};
  for (const spec of options.seat) {
    const seat = parseSeat(spec);
    if (Object.hasOwn(seats, seat.name)) throw new Error(`seat ${seat.name} is listed twice`);
    seats[seat.name] = {
      os: seat.os,
      probed: seat.target == null ? "local" : "ssh",
      ...probeSeat(seat, probeCmd ?? options["probe-cmd"] ?? null),
    };
  }
  return {
    leg,
    started,
    ended,
    tools: validateTreeIdentity(readJson(options["tree-identity"])),
    seats,
    evidence_files: parseEvidenceFiles(options["evidence-files"]),
    notes: (options.note ?? []).map((n, i) => oneLine(n, `--note #${i + 1}`)),
  };
}

function runSelfTest() {
  const dir = mkdtempSync(join(tmpdir(), "fleet-sidecar-self-test."));
  let checks = 0;
  try {
    const tree = join(dir, "tree.json");
    writeFileSync(tree, JSON.stringify({ head: "abc123", tree_clean: false, dirty: ["a b"] }));
    // The canned seam answers by probe name; `kernel` differs per os so the
    // per-seat routing is visible in the output.
    const canned = `case "$3" in kernel) [ "$2" = macos ] && echo 'Darwin 25.6.0' || echo 'Linux 7.1.7-200.fc44.x86_64' ;; ssh) echo 'OpenSSH_10.2p1, LibreSSL 3.3.6' ;; proxd_current) echo "/home/x/.proxenos/selfhost/bin/proxd-96b618f-20260827" ;; node) echo v22.23.2 ;; esac`;
    const base = {
      leg: "g5-direct",
      out: join(dir, "out.json"),
      "tree-identity": tree,
      started: "2026-08-27T10:00:00Z",
      ended: "2026-08-27T10:20:00Z",
      "evidence-files": "M2.4-thor-g5.json M2.4-thor-g5-rows.jsonl",
      seat: ["thor macos local", "odin linux dustin@odin"],
      note: ["posture off everywhere"],
    };
    const sidecar = buildSidecar(base, { probeCmd: canned });
    assert.equal(sidecar.leg, "g5-direct");
    assert.deepEqual(sidecar.tools, { head: "abc123", tree_clean: false, dirty: ["a b"] });
    assert.equal(sidecar.seats.thor.kernel, "Darwin 25.6.0");
    assert.equal(sidecar.seats.thor.probed, "local");
    assert.equal(sidecar.seats.odin.kernel, "Linux 7.1.7-200.fc44.x86_64");
    assert.equal(sidecar.seats.odin.probed, "ssh");
    assert.equal(sidecar.seats.odin.proxd_current, "/home/x/.proxenos/selfhost/bin/proxd-96b618f-20260827");
    assert.deepEqual(sidecar.evidence_files, ["M2.4-thor-g5.json", "M2.4-thor-g5-rows.jsonl"]);
    assert.deepEqual(sidecar.notes, ["posture off everywhere"]);
    assert.equal(JSON.stringify(sidecar).includes("dustin@odin"), false, "targets never reach the sidecar");
    checks++;

    // A probe that fails, wraps, or answers nothing is refused, never recorded.
    assert.throws(() => buildSidecar(base, { probeCmd: `[ "$3" = ssh ] && exit 3; ${canned}` }), /probe ssh failed \(status 3\)/);
    assert.throws(() => buildSidecar(base, { probeCmd: `[ "$3" = kernel ] && printf 'a\\nb\\n' && exit 0; ${canned}` }), /kernel must be exactly one/);
    assert.throws(() => buildSidecar(base, { probeCmd: `[ "$3" = node ] && exit 0; ${canned}` }), /node must be exactly one/);
    checks++;

    // Inputs: the seat grammar, the ISO window, the evidence names, the tree shape.
    assert.throws(() => buildSidecar({ ...base, seat: ["thor macos"] }, { probeCmd: canned }), /want 'name os target\|local'/);
    assert.throws(() => buildSidecar({ ...base, seat: ["thor bsd local"] }, { probeCmd: canned }), /os must be/);
    assert.throws(() => buildSidecar({ ...base, seat: ["thor macos local", "thor macos local"] }, { probeCmd: canned }), /listed twice/);
    assert.throws(() => buildSidecar({ ...base, seat: ["odin linux 'a b'"] }, { probeCmd: canned }), /want 'name os target\|local'|must match/);
    assert.throws(() => buildSidecar({ ...base, ended: "2026-08-27T09:00:00Z" }, { probeCmd: canned }), /precedes/);
    assert.throws(() => buildSidecar({ ...base, started: "2026-02-29T10:00:00Z" }, { probeCmd: canned }), /not a real timestamp/);
    assert.throws(() => buildSidecar({ ...base, ended: "2026-08-27T24:00:00Z" }, { probeCmd: canned }), /not a real timestamp/);
    assert.throws(() => buildSidecar({ ...base, "evidence-files": "../x" }, { probeCmd: canned }), /must match/);
    writeFileSync(tree, JSON.stringify({ head: 1 }));
    assert.throws(() => buildSidecar(base, { probeCmd: canned }), /wrong shape/);
    checks++;

    process.stdout.write(`${NAME} self-test: ${checks} checks, OK\n`);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

function main() {
  const options = parseOptions(process.argv.slice(2), { repeatable: ["seat", "note"] });
  if (options["self-test"]) {
    requireOptions(options, ["self-test"]);
    runSelfTest();
    return;
  }
  const sidecar = buildSidecar(options);
  writeJson(options.out, sidecar);
  process.stdout.write(`${NAME}: ${Object.keys(sidecar.seats).length} seat(s) probed -> ${options.out}\n`);
}

if (process.argv[1] != null && fileURLToPath(import.meta.url) === process.argv[1]) {
  runMain(NAME, main);
}
