#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// JSON-safe tree-identity capture and run-sidecar assembly for
// run-baselines.sh. Kept zero-dependency so the same Node/bun prerequisite
// as rtt-probe.mjs is sufficient on both collection seats.

import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { readFileSync, writeFileSync } from "node:fs";

const LEG_NAMES = [
  "g5",
  "g4-delivery",
  "g4-run-a-install-wake",
  "g4-run-b-tick-backstop",
  "g6-local",
];

function parseOptions(argv) {
  const options = {};
  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--self-test") {
      options.selfTest = true;
      continue;
    }
    if (!arg.startsWith("--") || i + 1 >= argv.length) {
      throw new Error(`invalid or valueless argument: ${arg}`);
    }
    const name = arg.slice(2);
    if (Object.hasOwn(options, name)) throw new Error(`duplicate option: ${arg}`);
    options[name] = argv[++i];
  }
  return options;
}

function requireOptions(options, names) {
  const allowed = new Set(names);
  for (const name of names) {
    if (!Object.hasOwn(options, name)) throw new Error(`--${name} is required`);
  }
  for (const name of Object.keys(options)) {
    if (!allowed.has(name)) throw new Error(`unknown option: --${name}`);
  }
}

function parseTreeClean(value) {
  if (value === "true") return true;
  if (value === "false") return false;
  if (value === "unknown") return "unknown";
  throw new Error(`tree-clean must be true, false, or unknown (got ${value})`);
}

function parseDirty(value) {
  let parsed;
  try {
    parsed = JSON.parse(value);
  } catch (error) {
    throw new Error(`fallback dirty metadata is not JSON: ${error.message}`);
  }
  if (!Array.isArray(parsed) || !parsed.every((path) => typeof path === "string")) {
    throw new Error("fallback dirty metadata must be a JSON array of paths");
  }
  return parsed;
}

function parsePorcelain(buffer) {
  const records = buffer.toString("utf8").split("\0");
  const paths = [];
  for (let i = 0; i < records.length; i++) {
    const record = records[i];
    if (record === "") continue;
    if (record.length < 4 || record[2] !== " ") {
      throw new Error(`malformed git porcelain record: ${JSON.stringify(record)}`);
    }
    const status = record.slice(0, 2);
    paths.push(record.slice(3));
    if (/[RC]/.test(status)) {
      const source = records[++i];
      if (source == null || source === "") throw new Error("rename/copy record has no source path");
      paths.push(source);
    }
  }
  return [...new Set(paths)];
}

function runGit(args) {
  return spawnSync("git", args, { encoding: null, maxBuffer: 16 * 1024 * 1024 });
}

function captureTreeIdentity(fallbackHead, fallbackTreeClean, fallbackDirty) {
  const inside = runGit(["rev-parse", "--is-inside-work-tree"]);
  if (inside.status === 0 && inside.stdout.toString("utf8").trim() === "true") {
    const head = runGit(["rev-parse", "HEAD"]);
    const status = runGit(["status", "--porcelain=v1", "-z"]);
    if (head.status !== 0 || status.status !== 0) {
      throw new Error("git tree identity became unreadable during capture");
    }
    const dirty = parsePorcelain(status.stdout);
    return {
      head: head.stdout.toString("utf8").trim(),
      tree_clean: dirty.length === 0,
      dirty,
    };
  }
  return {
    head: fallbackHead,
    tree_clean: parseTreeClean(fallbackTreeClean),
    dirty: parseDirty(fallbackDirty),
  };
}

function validateTreeIdentity(value) {
  if (
    value == null ||
    typeof value !== "object" ||
    typeof value.head !== "string" ||
    !(typeof value.tree_clean === "boolean" || value.tree_clean === "unknown") ||
    !Array.isArray(value.dirty) ||
    !value.dirty.every((path) => typeof path === "string")
  ) {
    throw new Error("tree identity has the wrong shape");
  }
  return value;
}

function positiveInteger(value, minimum, name) {
  if (!/^[0-9]+$/.test(value)) throw new Error(`${name} must be a decimal integer`);
  const parsed = Number(value);
  if (!Number.isSafeInteger(parsed) || parsed < minimum) {
    throw new Error(`${name} must be a safe integer >= ${minimum}`);
  }
  return parsed;
}

function buildRun(options, treeIdentity) {
  return {
    leg: "run",
    host: options.host,
    os: options.os,
    kernel: options.kernel,
    head: treeIdentity.head,
    tree_clean: treeIdentity.tree_clean,
    dirty: treeIdentity.dirty,
    rustc: options.rustc,
    cargo_nextest: options["cargo-nextest"],
    ssh: options.ssh,
    js_runtime: options["js-runtime"],
    started: options.started,
    ended: options.ended,
    knobs: {
      PROXENOS_BASELINE_SAMPLES: positiveInteger(options.samples, 2, "samples"),
      PROXENOS_BASELINE_BOOTS: positiveInteger(options.boots, 1, "boots"),
      PROXENOS_LIVE_SSH_TESTS: "1",
      nextest: "--no-capture --no-fail-fast (one test at a time)",
    },
    nextest_summary: options["nextest-summary"],
    legs: LEG_NAMES,
  };
}

function serializeSidecar(value) {
  return `${JSON.stringify(value, null, 2)}\n`;
}

function runSelfTest() {
  let checks = 0;
  const odd = 'quote " newline\n slash \\ tab\t';
  const tree = {
    head: odd,
    tree_clean: false,
    dirty: ['a"b', "line\npath", "back\\slash"],
  };
  const options = {
    host: odd,
    os: "test",
    kernel: odd,
    rustc: odd,
    "cargo-nextest": odd,
    ssh: odd,
    "js-runtime": odd,
    started: odd,
    ended: odd,
    samples: "30",
    boots: "5",
    "nextest-summary": odd,
  };
  const decoded = JSON.parse(serializeSidecar(buildRun(options, tree)));
  assert.equal(decoded.host, odd);
  assert.deepEqual(decoded.dirty, tree.dirty);
  assert.equal(decoded.knobs.PROXENOS_BASELINE_SAMPLES, 30);
  checks++;

  assert.throws(() => positiveInteger("0", 1, "test"));
  assert.throws(() => positiveInteger('3"', 1, "test"));
  checks++;
  assert.throws(() => parseDirty('{"not":"an array"}'));
  checks++;
  assert.deepEqual(parsePorcelain(Buffer.from(' M a"b\0?? line\npath\0')), ['a"b', "line\npath"]);
  checks++;
  process.stdout.write(`write-run-sidecar self-test: ${checks} checks, OK\n`);
}

function main() {
  const options = parseOptions(process.argv.slice(2));
  if (options.selfTest) {
    requireOptions(options, ["selfTest"]);
    runSelfTest();
    return;
  }
  if (Object.hasOwn(options, "capture-tree")) {
    requireOptions(options, [
      "capture-tree",
      "fallback-head",
      "fallback-tree-clean",
      "fallback-dirty",
    ]);
    const identity = captureTreeIdentity(
      options["fallback-head"],
      options["fallback-tree-clean"],
      options["fallback-dirty"],
    );
    writeFileSync(options["capture-tree"], serializeSidecar(identity));
    return;
  }

  const names = [
    "out",
    "tree-identity",
    "host",
    "os",
    "kernel",
    "rustc",
    "cargo-nextest",
    "ssh",
    "js-runtime",
    "started",
    "ended",
    "samples",
    "boots",
    "nextest-summary",
  ];
  requireOptions(options, names);
  const tree = validateTreeIdentity(JSON.parse(readFileSync(options["tree-identity"], "utf8")));
  writeFileSync(options.out, serializeSidecar(buildRun(options, tree)));
}

try {
  main();
} catch (error) {
  process.stderr.write(`write-run-sidecar: ${error.message}\n`);
  process.exitCode = 2;
}
