// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// The dirty-evidence boundary shared by assemble-m23-record.mjs and
// validate-m23-evidence.mjs. `--allow-dirty` relaxes the clean-tree
// requirement for a scratch collection, so every path it reads or writes
// must lie outside ANY git work tree — not merely outside this checkout: a
// string-prefix test against the script's own `../..` accepted a case-flipped
// root on a case-insensitive filesystem and the main checkout beside a linked
// worktree, both of which hold the committed record. git answers from the
// deepest existing directory on the path, after symlinks resolve; without
// git the question has no trustworthy answer and dirty mode is refused.
//
// Zero-dependency; node >= 18.

import { spawnSync } from "node:child_process";
import { existsSync, realpathSync, statSync } from "node:fs";
import { dirname, resolve } from "node:path";

/** The deepest existing DIRECTORY on `path`, symlinks resolved. */
export function deepestExistingDirectory(path) {
  let candidate = resolve(path);
  while (!existsSync(candidate)) {
    const parent = dirname(candidate);
    if (parent === candidate) break; // the filesystem root always exists
    candidate = parent;
  }
  const real = realpathSync(candidate);
  return statSync(real).isDirectory() ? real : dirname(real);
}

/** Whether `path` (existing or not) lies inside some git work tree. */
export function insideWorkTree(path) {
  const dir = deepestExistingDirectory(path);
  const probe = spawnSync("git", ["-C", dir, "rev-parse", "--is-inside-work-tree"], { encoding: "utf8" });
  if (probe.error != null) {
    throw new Error(`git is required to place ${path} against the work-tree boundary: ${probe.error.message}`);
  }
  if (probe.status === 0) return probe.stdout.trim() === "true";
  // git's answer for a directory outside every repository; any other
  // failure is refused rather than guessed at.
  if (/not a git repository/i.test(probe.stderr)) return false;
  throw new Error(`git rev-parse failed for ${dir}: ${probe.stderr.trim()}`);
}

/** The `[flag, path]` pairs whose path lies inside a work tree. */
export function workTreePaths(pairs) {
  return pairs.filter(([, path]) => insideWorkTree(path)).map(([flag]) => flag);
}
