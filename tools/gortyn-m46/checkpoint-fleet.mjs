#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/4.6 P4-59 — the Checkpoint driver: a SCHEDULED N of forwarded sign
// operations across BOTH dialing tiers (the door proved exercised by
// deliberate work and nothing else, so the Checkpoint schedules its N rather
// than waiting for one to accumulate). One tier per invocation:
//
//   --tier avf        mac-dev → K = odin-dev, the control (uncounted) key,
//                     an AVF (`separate-kernel`) sandbox reaching frigg's LAN
//                     sshd through egress CONNECT.
//   --tier container  odin-dev → K′ = mac-dev, the Bitwarden key, a container
//                     sandbox.
//
// It registers a forwarding recipe (`--agent-brokering --agent-forward <K>
// --ssh <frigg-lan>`), launches it once with N identical `--exec 'ssh …
// core@<frigg-lan> true'` steps (the m34 ExecDriver record shape,
// `main.rs:3404-3500`), and records every step's report. `validate-m46-
// evidence.mjs` re-derives the served forwarded signs from the seat harvests
// (the tier's K rows carry `peer_attested_sandbox_id ≠ ""`, the host door's
// empty) and the KEEP/SCALE ruling is the PRD's, never gated.
//
//   checkpoint-fleet.mjs --tier avf|container --test-client PATH
//                        --state-dir DIR --forward-seat UUID
//                        --frigg-lan HOST --workspace DIR --exec-key NAME
//                        [--frigg-user core] [--frigg-port 22] [--n 20]
//                        [--recipe-name NAME] --out-dir DIR
//   checkpoint-fleet.mjs --self-test

import assert from "node:assert/strict";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

import { nowIso, parseOptions, positiveInteger, requireOptions, runArgv, runMain } from "../gortyn-m24/common.mjs";
import { SEAT_UUIDS } from "./m46-common.mjs";

const NAME = "checkpoint-fleet";
const TIERS = { avf: "separate-kernel", container: "container" };
const UUID_RE = /^[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}$/;

export function parseConfig(argv) {
  const options = parseOptions(argv, {});
  requireOptions(
    options,
    ["tier", "test-client", "state-dir", "forward-seat", "frigg-lan", "workspace", "exec-key", "out-dir"],
    ["frigg-user", "frigg-port", "n", "recipe-name"],
  );
  assert(options.tier === "avf" || options.tier === "container", "--tier must be avf or container");
  if (!UUID_RE.test(options["forward-seat"])) throw new Error("--forward-seat must be a canonical uuid");
  const friggPort = positiveInteger(options["frigg-port"] ?? "22", 1, "--frigg-port");
  return {
    tier: options.tier,
    kindRequested: TIERS[options.tier],
    testClient: options["test-client"],
    stateDir: options["state-dir"],
    forwardSeat: options["forward-seat"],
    friggLan: options["frigg-lan"],
    friggUser: options["frigg-user"] ?? "core",
    friggPort,
    workspace: options.workspace,
    execKey: options["exec-key"],
    n: positiveInteger(options.n ?? "20", 1, "--n"),
    recipeName: options["recipe-name"] ?? `m46-checkpoint-${options.tier}`,
    outDir: options["out-dir"],
  };
}

export function registerArgv(cfg) {
  return [
    cfg.testClient, "--state-dir", cfg.stateDir, "recipe", "register",
    "--name", cfg.recipeName,
    "--tier", cfg.kindRequested,
    "--agent-brokering",
    "--agent-forward", cfg.forwardSeat,
    "--ssh", `${cfg.friggLan}:${cfg.friggPort}`,
  ];
}

/// The one exec step, repeated N times inside a single launch: a pubkey-only
/// ssh to frigg's LAN sshd, the private half held on the forwarding seat's
/// agent (only the `.pub` is in the sandbox workspace). `IdentitiesOnly` +
/// the literal `-i /workspace/<key>` so the door's key wins.
export function execStep(cfg) {
  return `ssh -o IdentitiesOnly=yes -i /workspace/${cfg.execKey} -o BatchMode=yes -o ConnectTimeout=20 ${cfg.friggUser}@${cfg.friggLan} true`;
}

export function launchArgv(cfg) {
  const argv = [
    cfg.testClient, "--state-dir", cfg.stateDir, "recipe", "launch", cfg.recipeName,
    "--workspace", cfg.workspace,
  ];
  const step = execStep(cfg);
  for (let i = 0; i < cfg.n; i++) argv.push("--exec", step);
  argv.push("--exec-wall-ms", "60000");
  return argv;
}

function run(cfg, { deps = {} } = {}) {
  const runFn = deps.run ?? runArgv;
  mkdirSync(cfg.outDir, { recursive: true });
  const started = nowIso();

  const reg = runFn(registerArgv(cfg));
  assert(reg.status === 0, `recipe register failed (status ${reg.status}): ${String(reg.stderr).trim()}`);
  const recipe = JSON.parse(reg.stdout);
  const recipeId = recipe.id ?? recipe.recipe_id;
  assert(recipeId, `recipe register printed no id: ${reg.stdout}`);

  const launch = runFn(launchArgv(cfg), { timeoutMs: (cfg.n * 30 + 120) * 1000 });
  // A nonzero exit is a report (a step may fail); the record is still parsed.
  const record = JSON.parse(launch.stdout);
  assert(Array.isArray(record.steps), `the launch record has no steps[]: ${launch.stdout.slice(0, 200)}`);
  const servedSteps = record.steps.filter((s) => s.exit_code === 0).length;

  const ended = nowIso();
  const driver = {
    leg: "checkpoint",
    tier: cfg.tier,
    kind_requested: cfg.kindRequested,
    dialer_seat: cfg.tier === "avf" ? "mac-dev" : "odin-dev",
    forward_seat: cfg.forwardSeat,
    frigg_destination: `${cfg.friggUser}@${cfg.friggLan}:${cfg.friggPort}`,
    recipe_id: recipeId,
    recipe_name: cfg.recipeName,
    n_scheduled: cfg.n,
    steps_exit_zero: servedSteps,
    sandbox_id: record.launch?.sandbox_id ?? null,
    started,
    ended,
    launch_record: record,
  };
  writeFileSync(join(cfg.outDir, `M4.6-checkpoint-${cfg.tier}-driver.json`), `${JSON.stringify(driver, null, 2)}\n`);
  process.stderr.write(`${NAME}: tier ${cfg.tier}, ${servedSteps}/${cfg.n} steps exit 0 → ${cfg.outDir}/M4.6-checkpoint-${cfg.tier}-driver.json\n`);
  return driver;
}

// --- self-test ---------------------------------------------------------------

function selfTest() {
  let checks = 0;
  const K = SEAT_UUIDS["odin-dev"];
  const base = ["--tier", "avf", "--test-client", "tc", "--state-dir", "sd", "--forward-seat", K,
    "--frigg-lan", "192.168.1.21", "--workspace", "/ws", "--exec-key", "agent-fwd-control-2026-09.pub", "--out-dir", "o"];

  const cfg = parseConfig([...base, "--n", "3"]);
  assert.equal(cfg.kindRequested, "separate-kernel"); checks++;
  assert.equal(parseConfig([...base.slice(0, 1), "container", ...base.slice(2)]).kindRequested, "container"); checks++;

  // registerArgv: the forwarding recipe flags.
  const ra = registerArgv(cfg);
  assert(ra.includes("--agent-brokering") && ra.includes("--agent-forward")); checks++;
  assert(ra[ra.indexOf("--agent-forward") + 1] === K); checks++;
  assert(ra[ra.indexOf("--ssh") + 1] === "192.168.1.21:22"); checks++;

  // launchArgv: N repeated exec steps, the tier, the workspace.
  const la = launchArgv(cfg);
  assert.equal(la.filter((a) => a === "--exec").length, 3); checks++;
  assert(la.includes("--workspace") && la[la.indexOf("--workspace") + 1] === "/ws"); checks++;
  assert(execStep(cfg).includes("/workspace/agent-fwd-control-2026-09.pub")); checks++;
  assert(execStep(cfg).includes("core@192.168.1.21")); checks++;

  // A bad forward-seat.
  assert.throws(() => parseConfig(["--tier", "avf", "--test-client", "tc", "--state-dir", "sd", "--forward-seat", "nope",
    "--frigg-lan", "x", "--workspace", "/ws", "--exec-key", "k", "--out-dir", "o"]), /canonical uuid/); checks++;

  // A hermetic run: register prints an id, launch prints a steps[] record.
  {
    const root = mkdtempSync(join(tmpdir(), "checkpoint-"));
    const rcfg = { ...cfg, outDir: root, n: 3 };
    const runShim = (a) => {
      if (a.includes("register")) return { status: 0, stdout: JSON.stringify({ id: "rcp-1", name: rcfg.recipeName }), stderr: "" };
      if (a.includes("launch")) return { status: 0, stdout: JSON.stringify({ launch: { sandbox_id: "sb-9" }, steps: [{ exit_code: 0 }, { exit_code: 0 }, { exit_code: 0 }], all_steps_ok: true }), stderr: "" };
      return { status: 0, stdout: "{}", stderr: "" };
    };
    const driver = run(rcfg, { deps: { run: runShim } });
    assert.equal(driver.recipe_id, "rcp-1"); checks++;
    assert.equal(driver.steps_exit_zero, 3); checks++;
    assert.equal(driver.sandbox_id, "sb-9"); checks++;
    assert(existsSync(join(root, "M4.6-checkpoint-avf-driver.json"))); checks++;
    // A register with no id refuses.
    assert.throws(() => run(rcfg, { deps: { run: (a) => (a.includes("register") ? { status: 0, stdout: "{}", stderr: "" } : { status: 0, stdout: "{}", stderr: "" }) } }), /no id/); checks++;
    rmSync(root, { recursive: true, force: true });
  }

  console.log(`${NAME} self-test: ${checks} checks, OK`);
}

const isMain = process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1];
if (isMain) {
  if (process.argv.includes("--self-test")) {
    try { selfTest(); } catch (e) { console.error(`${NAME} self-test FAILED: ${e.message}`); process.exit(1); }
  } else {
    runMain(NAME, () => { run(parseConfig(process.argv.slice(2))); return 0; });
  }
}
