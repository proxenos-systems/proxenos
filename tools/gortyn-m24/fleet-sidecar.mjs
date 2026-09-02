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
//                     [--note TEXT]...
//   fleet-sidecar.mjs --self-test
//
// Tests inject a canned probe through the exported build function; there is no
// collection-time CLI seam that can replace a real seat observation. Targets
// never reach the sidecar — a seat records only whether it was probed in place
// or over ssh.

import assert from "node:assert/strict";
import { chmodSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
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

const TOP_LEVEL_FIELDS = ["leg", "started", "ended", "tools", "seats", "evidence_files", "notes"];
const TOOL_FIELDS = ["head", "tree_clean", "dirty"];
const SEAT_FIELDS = ["os", "probed", "kernel", "ssh", "proxd_current", "node"];
const PROBE_FIELDS = ["kernel", "ssh", "proxd_current", "node"];

function assertExactFields(value, fields, label) {
  if (value == null || typeof value !== "object" || Array.isArray(value)) {
    throw new Error(`${label} must be an object`);
  }
  const actual = Object.keys(value).sort();
  const expected = [...fields].sort();
  if (actual.length !== expected.length || actual.some((field, i) => field !== expected[i])) {
    throw new Error(`${label} fields must be exactly ${expected.join(", ")} (got ${actual.join(", ")})`);
  }
}

// `Date.parse` rounds longer fractions to milliseconds. Compare the validated
// UTC text at seconds precision and then right-pad its fraction so a reversed
// sub-millisecond collection window cannot be recorded as an apparent tie.
export function compareIso(left, right) {
  const leftSeconds = left.slice(0, 19);
  const rightSeconds = right.slice(0, 19);
  if (leftSeconds !== rightSeconds) return leftSeconds < rightSeconds ? -1 : 1;
  const leftFraction = /\.(\d+)Z$/.exec(left)?.[1] ?? "";
  const rightFraction = /\.(\d+)Z$/.exec(right)?.[1] ?? "";
  const width = Math.max(leftFraction.length, rightFraction.length);
  const normalizedLeft = leftFraction.padEnd(width, "0");
  const normalizedRight = rightFraction.padEnd(width, "0");
  return normalizedLeft === normalizedRight ? 0 : normalizedLeft < normalizedRight ? -1 : 1;
}

/** The probes, each a one-line answer; `none` is an honest absence, verbatim. */
export const PROBES = {
  kernel: "uname -sr",
  ssh: "ssh -V 2>&1",
  // Missing is an honest answer; a regular file where `current` must be a
  // symlink, or a readlink failure, is inconclusive and must fail the sidecar.
  proxd_current:
    'current="$HOME/.proxenos/selfhost/bin/current"; if [ -L "$current" ]; then readlink "$current"; elif [ -e "$current" ]; then echo "current exists but is not a symlink" >&2; exit 1; else echo NONE; fi',
  // `command -v` distinguishes an absent runtime from an executable that was
  // found but failed. `node --version || echo none` laundered the latter.
  node: "if command -v node >/dev/null 2>&1; then node --version; else echo none; fi",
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
  return validateEvidenceFiles(names, "--evidence-files");
}

function validateEvidenceFiles(names, label) {
  if (!Array.isArray(names) || names.length === 0) throw new Error(`${label} must name at least one file`);
  const seen = new Set();
  for (const name of names) {
    if (typeof name !== "string" || !/^M2\.4-[A-Za-z0-9][A-Za-z0-9._-]*$/.test(name)) {
      throw new Error(`evidence file name ${JSON.stringify(name)} must be a safe M2.4 basename`);
    }
    // Session sidecars describe payloads; claiming another sidecar would make
    // provenance recursive and leave the claimed file with no independent run.
    if (/^M2\.4-s[0-9]+-run\.json$/.test(name)) {
      throw new Error(`evidence file ${JSON.stringify(name)} is a session sidecar, not evidence payload`);
    }
    if (seen.has(name)) throw new Error(`evidence file ${JSON.stringify(name)} is listed twice`);
    seen.add(name);
  }
  return names;
}

export function validateTreeIdentity(value) {
  assertExactFields(value, TOOL_FIELDS, "tree identity");
  if (
    !/^[0-9a-f]{40}$/.test(value.head) ||
    !(typeof value.tree_clean === "boolean" || value.tree_clean === "unknown") ||
    !Array.isArray(value.dirty) ||
    !value.dirty.every((path) => typeof path === "string")
  ) {
    throw new Error("tree identity has the wrong shape (want write-run-sidecar.mjs --capture-tree output)");
  }
  if (typeof value.tree_clean === "boolean" && value.tree_clean !== (value.dirty.length === 0)) {
    throw new Error("tree identity tree_clean contradicts its dirty paths");
  }
  return { head: value.head, tree_clean: value.tree_clean, dirty: value.dirty };
}

export function validateSidecar(value) {
  assertExactFields(value, TOP_LEVEL_FIELDS, "sidecar");
  const leg = oneLine(value.leg, "sidecar.leg");
  if (leg !== value.leg || !/^[A-Za-z0-9._-]+$/.test(leg)) {
    throw new Error("sidecar.leg must match [A-Za-z0-9._-]+");
  }
  const started = assertIso(value.started, "sidecar.started");
  const ended = assertIso(value.ended, "sidecar.ended");
  if (compareIso(ended, started) < 0) throw new Error("sidecar.ended precedes sidecar.started");
  validateTreeIdentity(value.tools);
  if (value.seats == null || typeof value.seats !== "object" || Array.isArray(value.seats)) {
    throw new Error("sidecar.seats must be an object");
  }
  const seats = Object.entries(value.seats);
  if (seats.length === 0) throw new Error("sidecar.seats must name at least one seat");
  for (const [name, seat] of seats) {
    if (!/^[A-Za-z0-9._-]+$/.test(name)) throw new Error(`sidecar seat name ${JSON.stringify(name)} is invalid`);
    assertExactFields(seat, SEAT_FIELDS, `sidecar.seats.${name}`);
    if (!["linux", "macos", "windows"].includes(seat.os)) {
      throw new Error(`sidecar.seats.${name}.os must be linux|macos|windows`);
    }
    if (!["local", "ssh"].includes(seat.probed)) {
      throw new Error(`sidecar.seats.${name}.probed must be local|ssh`);
    }
    for (const probe of PROBE_FIELDS) {
      if (oneLine(seat[probe], `sidecar.seats.${name}.${probe}`) !== seat[probe]) {
        throw new Error(`sidecar.seats.${name}.${probe} is not canonical one-line text`);
      }
    }
  }
  validateEvidenceFiles(value.evidence_files, "sidecar.evidence_files");
  if (!Array.isArray(value.notes)) throw new Error("sidecar.notes must be an array");
  for (const [i, note] of value.notes.entries()) {
    if (oneLine(note, `sidecar.notes[${i}]`) !== note) {
      throw new Error(`sidecar.notes[${i}] is not canonical one-line text`);
    }
  }
  return value;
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
    ["note"],
  );
  const leg = oneLine(options.leg, "--leg");
  if (!/^[A-Za-z0-9._-]+$/.test(leg)) throw new Error("--leg must match [A-Za-z0-9._-]+");
  const started = assertIso(options.started, "--started");
  const ended = assertIso(options.ended, "--ended");
  if (compareIso(ended, started) < 0) throw new Error("--ended precedes --started");
  const seats = {};
  for (const spec of options.seat) {
    const seat = parseSeat(spec);
    if (Object.hasOwn(seats, seat.name)) throw new Error(`seat ${seat.name} is listed twice`);
    seats[seat.name] = {
      os: seat.os,
      probed: seat.target == null ? "local" : "ssh",
      ...probeSeat(seat, probeCmd),
    };
  }
  const sidecar = {
    leg,
    started,
    ended,
    tools: validateTreeIdentity(readJson(options["tree-identity"])),
    seats,
    evidence_files: parseEvidenceFiles(options["evidence-files"]),
    notes: (options.note ?? []).map((n, i) => oneLine(n, `--note #${i + 1}`)),
  };
  return validateSidecar(sidecar);
}

function runSelfTest() {
  const dir = mkdtempSync(join(tmpdir(), "fleet-sidecar-self-test."));
  let checks = 0;
  try {
    const tree = join(dir, "tree.json");
    writeFileSync(tree, JSON.stringify({ head: "a".repeat(40), tree_clean: false, dirty: ["a b"] }));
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
    assert.deepEqual(sidecar.tools, { head: "a".repeat(40), tree_clean: false, dirty: ["a b"] });
    assert.deepEqual(Object.keys(sidecar).sort(), [...TOP_LEVEL_FIELDS].sort());
    assert.deepEqual(Object.keys(sidecar.tools).sort(), [...TOOL_FIELDS].sort());
    assert.deepEqual(Object.keys(sidecar.seats.thor).sort(), [...SEAT_FIELDS].sort());
    assert.equal(sidecar.seats.thor.kernel, "Darwin 25.6.0");
    assert.equal(sidecar.seats.thor.probed, "local");
    assert.equal(sidecar.seats.odin.kernel, "Linux 7.1.7-200.fc44.x86_64");
    assert.equal(sidecar.seats.odin.probed, "ssh");
    assert.equal(sidecar.seats.odin.proxd_current, "/home/x/.proxenos/selfhost/bin/proxd-96b618f-20260827");
    assert.deepEqual(sidecar.evidence_files, ["M2.4-thor-g5.json", "M2.4-thor-g5-rows.jsonl"]);
    assert.deepEqual(sidecar.notes, ["posture off everywhere"]);
    assert.equal(JSON.stringify(sidecar).includes("dustin@odin"), false, "targets never reach the sidecar");
    checks++;

    // A collection has no public canned-probe option. The injectable
    // argument above is an in-process test affordance, not parsed CLI state.
    // On the pre-fix code this builds a completely fabricated sidecar.
    assert.throws(
      () => buildSidecar({ ...base, "probe-cmd": canned }),
      /unknown option: --probe-cmd/,
    );
    checks++;

    // `none`/`NONE` means the program or symlink is genuinely absent. A
    // present executable that fails, or a non-symlink `current`, is a failed
    // probe and must not be normalized into absence.
    const failBin = join(dir, "fail-bin");
    const fakeHome = join(dir, "fake-home");
    const currentDir = join(fakeHome, ".proxenos", "selfhost", "bin");
    mkdirSync(failBin, { recursive: true });
    mkdirSync(currentDir, { recursive: true });
    const failedNode = join(failBin, "node");
    writeFileSync(failedNode, "#!/bin/sh\nexit 7\n");
    chmodSync(failedNode, 0o755);
    writeFileSync(join(currentDir, "current"), "not a symlink\n");
    const probeEnv = { ...process.env, HOME: fakeHome, PATH: `${failBin}:/usr/bin:/bin` };
    assert.equal(runShell(PROBES.node, { env: probeEnv }).status, 7);
    assert.equal(runShell(PROBES.proxd_current, { env: probeEnv }).status, 1);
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
    assert.throws(() => buildSidecar({ ...base, ended: "2026-08-27T09:00:00Z" }, { probeCmd: "exit 99" }), /precedes/);
    assert.throws(
      () =>
        buildSidecar(
          { ...base, started: "2026-08-27T10:00:00.0002Z", ended: "2026-08-27T10:00:00.0001Z" },
          { probeCmd: "exit 99" },
        ),
      /precedes/,
    );
    assert.throws(() => buildSidecar({ ...base, started: "2026-02-29T10:00:00Z" }, { probeCmd: canned }), /not a real timestamp/);
    assert.throws(() => buildSidecar({ ...base, ended: "2026-08-27T24:00:00Z" }, { probeCmd: canned }), /not a real timestamp/);
    assert.throws(() => buildSidecar({ ...base, "evidence-files": "../x" }, { probeCmd: canned }), /safe M2\.4 basename/);
    assert.throws(() => buildSidecar({ ...base, "evidence-files": "other.json" }, { probeCmd: canned }), /safe M2\.4 basename/);
    assert.throws(
      () => buildSidecar({ ...base, "evidence-files": "M2.4-thor-g5.json M2.4-thor-g5.json" }, { probeCmd: canned }),
      /listed twice/,
    );
    assert.throws(() => buildSidecar({ ...base, "evidence-files": "M2.4-s3-run.json" }, { probeCmd: canned }), /session sidecar/);
    writeFileSync(tree, JSON.stringify({ head: "ABCDEF0123456789ABCDEF0123456789ABCDEF01", tree_clean: false, dirty: ["a b"] }));
    assert.throws(() => buildSidecar(base, { probeCmd: canned }), /wrong shape/);
    writeFileSync(tree, JSON.stringify({ head: "abc123", tree_clean: false, dirty: ["a b"] }));
    assert.throws(() => buildSidecar(base, { probeCmd: canned }), /wrong shape/);
    writeFileSync(tree, JSON.stringify({ head: "a".repeat(40), tree_clean: true, dirty: ["a b"] }));
    assert.throws(() => buildSidecar(base, { probeCmd: canned }), /tree_clean contradicts/);
    checks++;

    // Closed output: extra/missing fields and invented enum/probe values do
    // not become provenance simply because they are valid JSON.
    writeFileSync(tree, JSON.stringify({ head: "a".repeat(40), tree_clean: false, dirty: ["a b"] }));
    const withExtraTop = structuredClone(sidecar);
    withExtraTop.operator = "typed";
    assert.throws(() => validateSidecar(withExtraTop), /sidecar fields must be exactly/);
    const paddedLeg = structuredClone(sidecar);
    paddedLeg.leg = " g5-direct ";
    assert.throws(() => validateSidecar(paddedLeg), /sidecar\.leg must match/);
    const withExtraTool = structuredClone(sidecar);
    withExtraTool.tools.branch = "main";
    assert.throws(() => validateSidecar(withExtraTool), /tree identity fields must be exactly/);
    const withExtraSeat = structuredClone(sidecar);
    withExtraSeat.seats.thor.target = "remote";
    assert.throws(() => validateSidecar(withExtraSeat), /sidecar\.seats\.thor fields must be exactly/);
    const withoutSeats = structuredClone(sidecar);
    withoutSeats.seats = {};
    assert.throws(() => validateSidecar(withoutSeats), /must name at least one seat/);
    const typedProbe = structuredClone(sidecar);
    typedProbe.seats.thor.probed = "typed";
    assert.throws(() => validateSidecar(typedProbe), /probed must be local\|ssh/);
    const typedOs = structuredClone(sidecar);
    typedOs.seats.thor.os = "bsd";
    assert.throws(() => validateSidecar(typedOs), /os must be linux\|macos\|windows/);
    const emptyProbe = structuredClone(sidecar);
    emptyProbe.seats.thor.kernel = "";
    assert.throws(() => validateSidecar(emptyProbe), /must be exactly one non-empty line/);
    const wrappedNote = structuredClone(sidecar);
    wrappedNote.notes = ["line one\nline two"];
    assert.throws(() => validateSidecar(wrappedNote), /must be exactly one non-empty line/);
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
