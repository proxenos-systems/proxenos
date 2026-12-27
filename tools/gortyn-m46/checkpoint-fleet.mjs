#!/usr/bin/env node
// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// gortyn/4.6 P4-59 — the Checkpoint driver: a SCHEDULED N of forwarded sign
// operations across BOTH dialing tiers (the door proved exercised by
// deliberate work and nothing else, so the Checkpoint schedules its N — ≥ 30
// forwarded signs across the two tiers inside 4.6's window, PRD §Checkpoint —
// rather than waiting for one to accumulate). One tier per invocation, run on
// that tier's DIALING seat.
//
// 2026-12-27 (ADR 0039): neither leg can run any more. The Linux container
// tier is gone, and `recipe register` no longer takes `--tier`. The recorded
// evidence, its validator and `--self-test` stand.
//
//   --tier avf        on mac-dev → K = odin-dev, the control (uncounted)
//                     key, an AVF (`virtualized`) sandbox reaching
//                     frigg's LAN sshd through egress CONNECT.
//   --tier container  on odin-dev → K′ = mac-dev, the Bitwarden key, a
//                     container sandbox.
//
// Before anything is registered it checks H1's preconditions: frigg's LAN
// sshd (reopened by the flip's `revert`) must present EXACTLY the three host
// keys every seq-5 record binds as its destination (`ssh-keyscan` →
// `ssh-keygen -l`), and the trust the sandbox will derive must hold at
// least one of them for this destination and no other key. proxd derives
// the sandbox's `known_hosts` from the DAEMON user's `~/.ssh/known_hosts`
// and `/etc/ssh/ssh_known_hosts` (`operator_known_hosts_sources`), and the
// sandbox's ssh runs `StrictHostKeyChecking yes`, so either gap turns N
// scheduled signs into N host-key failures. The driver reads its OWN
// `$HOME` — run it as the daemon's user. `--ssh-opt K=V` (repeatable) adds
// `-o K=V` to every exec step: H1's fallback is
// `--ssh-opt UserKnownHostsFile=/workspace/known_hosts`, and such a
// `/workspace/` file is checked at its host path under `--workspace`.
//
// It registers a forwarding recipe (`--tier <kind> --agent-brokering
// --agent-forward <K> --ssh <frigg-lan>:<port>`), checks the REALIZED
// descriptor (the tier's `kind_requested`, brokering on, the forward target =
// K) before spending anything, launches it BY THE ID the daemon assigned
// (`recipe launch` takes the server-side UUID, never the name) with N
// identical `--exec 'ssh … core@<frigg-lan> true'` steps (the m34 ExecDriver
// record shape, `main.rs:3426-3560`), and records the launch record — every
// step's report and host-side bracket. It counts NOTHING as a forwarded sign:
// `validate-m46-evidence.mjs` counts the key-holding seat's served forwarded
// signs whose `peer_attested_sandbox_id` is THIS launch's sandbox (a step's
// exit 0 alone cannot tell a forwarded sign from any other success).
//
//   checkpoint-fleet.mjs --tier avf|container --test-client PATH
//                        --state-dir DIR --forward-seat UUID
//                        --frigg-lan HOST --workspace DIR --harness DIR
//                        --exec-key NAME
//                        [--frigg-user core] [--frigg-port 22] [--n 20]
//                        [--recipe-name NAME] [--ssh-opt K=V ...] --out-dir DIR
//   checkpoint-fleet.mjs --self-test
//
// `--harness` is the host path bound at the recipe's `harness` role: `recipe
// register` builds the claude-code harness recipe, which declares one, and
// `recipe launch` refuses `bad_request` ("no host path supplied for a mount
// role the recipe uses") without it on both tiers here (only a Linux
// VM-floor recipe refuses a supplied one). The exec steps never read it, so
// an empty scratch directory serves (S7b's H1 pilot found the gap).
//
// Writes `M4.6-checkpoint-<tier>-driver.json` (stamps on the dialing seat's
// clock, µs; the host-key read; the launch record). A launch that fails to
// run (a timeout) is recorded too — steps may already have spent signs.

import assert from "node:assert/strict";
import { existsSync, mkdirSync, mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { homedir, tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

import { parseOptions, positiveInteger, requireOptions, runArgv, runMain } from "../gortyn-m24/common.mjs";
import { SEAT_UUIDS, UUID_RE, isMain, loadFleetFacts, nowIsoUs, trapSignals } from "./m46-common.mjs";

const NAME = "checkpoint-fleet";
const TRANSCRIPTS = resolve(dirname(fileURLToPath(import.meta.url)), "..", "..", "docs/prds/gortyn/results/transcripts");
/// An exec step is a shell string inside the sandbox: an `-o` value is one
/// word with no quoting, spacing or expansion.
const SSH_OPT_RE = /^[A-Za-z][A-Za-z0-9]*=[A-Za-z0-9._/:@,+-]+$/;
/// Per tier: the `--tier` word `recipe register` takes, the
/// `kind_requested` its descriptor renders back, the dialing seat, and the
/// key-holding seat the recipe must forward to.
export const TIERS = {
  avf: { register: "virtualized", kindRequested: "native_vm", dialer: "mac-dev", keyHolder: "odin-dev" },
  container: { register: "container", kindRequested: "native", dialer: "odin-dev", keyHolder: "mac-dev" },
};

export function parseConfig(argv) {
  const options = parseOptions(argv, { repeatable: ["ssh-opt"] });
  requireOptions(
    options,
    ["tier", "test-client", "state-dir", "forward-seat", "frigg-lan", "workspace", "harness", "exec-key", "out-dir"],
    ["frigg-user", "frigg-port", "n", "recipe-name", "ssh-opt"],
  );
  const sshOpts = options["ssh-opt"] ?? [];
  for (const o of sshOpts) assert(SSH_OPT_RE.test(o), `--ssh-opt ${JSON.stringify(o)} is not one KEY=VALUE word (it is spliced into a shell string)`);
  assert(Object.hasOwn(TIERS, options.tier), "--tier must be avf or container");
  if (!UUID_RE.test(options["forward-seat"])) throw new Error("--forward-seat must be a canonical uuid");
  const tier = TIERS[options.tier];
  assert.equal(options["forward-seat"], SEAT_UUIDS[tier.keyHolder], `--forward-seat for the ${options.tier} tier must be ${tier.keyHolder} (${SEAT_UUIDS[tier.keyHolder]})`);
  return {
    tier: options.tier,
    ...tier,
    testClient: options["test-client"],
    stateDir: options["state-dir"],
    forwardSeat: options["forward-seat"],
    friggLan: options["frigg-lan"],
    friggUser: options["frigg-user"] ?? "core",
    friggPort: positiveInteger(options["frigg-port"] ?? "22", 1, "--frigg-port"),
    workspace: options.workspace,
    harness: options.harness,
    execKey: options["exec-key"],
    n: positiveInteger(options.n ?? "20", 1, "--n"),
    recipeName: options["recipe-name"] ?? `m46-checkpoint-${options.tier}`,
    sshOpts,
    outDir: options["out-dir"],
  };
}

/// The token OpenSSH looks a destination up by: the bare host on port 22,
/// `[host]:port` otherwise.
export function hostToken(host, port) {
  return port === 22 ? host : `[${host}]:${port}`;
}

export function fingerprintsIn(text) {
  return [...new Set([...String(text).matchAll(/SHA256:[A-Za-z0-9+/]{43}/g)].map((m) => m[0]))].sort();
}

/// The files the sandbox's ssh will trust the destination from: the two
/// sources proxd derives its `known_hosts` from, plus a
/// `UserKnownHostsFile=/workspace/…` override at its host path.
export function trustSources(cfg, home = homedir()) {
  const sources = [join(home, ".ssh", "known_hosts"), "/etc/ssh/ssh_known_hosts"];
  for (const o of cfg.sshOpts) {
    const m = /^UserKnownHostsFile=\/workspace\/(.+)$/i.exec(o);
    if (m) sources.push(join(cfg.workspace, m[1]));
  }
  return sources;
}

/// H1's host-key precheck (see the header): what frigg's LAN sshd presents
/// must be exactly the recorded destination keys, and the derived trust
/// must hold at least one of them and nothing else for this destination.
export function checkHostKeys({ token, scanned, trusted, expected }) {
  const want = [...expected].sort();
  assert(scanned.length > 0, `ssh-keyscan of ${token} returned no host keys — is frigg's flip reverted (sshd answering on the LAN)?`);
  assert.deepEqual(scanned, want, `${token} presents ${scanned.join(", ")}, not frigg's three recorded host keys ${want.join(", ")} — the wrong address, or frigg's host keys changed (every seq-5 record would refuse the destination)`);
  assert(trusted.length > 0, `no trust source the sandbox derives from holds ${token} — ssh-keyscan it into the daemon user's ~/.ssh/known_hosts (plan §Checkpoint)`);
  const stray = trusted.filter((f) => !want.includes(f));
  assert.equal(stray.length, 0, `the trust for ${token} holds key(s) that are not frigg's (${stray.join(", ")}) — a stale entry fails StrictHostKeyChecking`);
}

export function registerArgv(cfg) {
  return [
    cfg.testClient, "--state-dir", cfg.stateDir, "recipe", "register",
    "--name", cfg.recipeName,
    "--tier", cfg.register,
    "--agent-brokering",
    "--agent-forward", cfg.forwardSeat,
    "--ssh", `${cfg.friggLan}:${cfg.friggPort}`,
  ];
}

/// The realized descriptor must be the recipe the leg asked for — a
/// silently different tier or forward target would spend the window on the
/// wrong door.
export function checkDescriptor(recipe, cfg) {
  assert(UUID_RE.test(recipe?.id ?? ""), `recipe register printed no server-side id: ${JSON.stringify(recipe).slice(0, 200)}`);
  assert.equal(recipe.kind_requested, cfg.kindRequested, `the registered recipe requests "${recipe.kind_requested}", not the ${cfg.tier} tier's "${cfg.kindRequested}"`);
  assert.equal(recipe.agent_brokering, true, "the registered recipe does not broker the agent");
  assert.equal(recipe.agent_forward_target, cfg.forwardSeat, `the registered recipe forwards to ${recipe.agent_forward_target}, not ${cfg.forwardSeat}`);
}

/// The one exec step, repeated N times inside a single launch: a pubkey-only
/// ssh to frigg's LAN sshd, the private half held on the forwarding seat's
/// agent (only the `.pub` is in the sandbox workspace, mounted at
/// `/workspace`). `IdentitiesOnly` + the literal `-i /workspace/<key>` so the
/// forwarded key is the one offered.
export function execStep(cfg) {
  const extra = cfg.sshOpts.map((o) => `-o ${o} `).join("");
  return `ssh -o IdentitiesOnly=yes -i /workspace/${cfg.execKey} -o BatchMode=yes -o ConnectTimeout=20 ${extra}-p ${cfg.friggPort} ${cfg.friggUser}@${cfg.friggLan} true`;
}

export function launchArgv(cfg, recipeId) {
  const argv = [cfg.testClient, "--state-dir", cfg.stateDir, "recipe", "launch", recipeId, "--workspace", cfg.workspace, "--harness", cfg.harness];
  const step = execStep(cfg);
  for (let i = 0; i < cfg.n; i++) argv.push("--exec", step);
  argv.push("--exec-wall-ms", "60000");
  return argv;
}

function readHostKeys(cfg, runFn, { home, expected }) {
  const token = hostToken(cfg.friggLan, cfg.friggPort);
  const scan = runFn(["ssh-keyscan", "-T", "5", "-p", String(cfg.friggPort), cfg.friggLan], { timeoutMs: 30_000 });
  const scanned = String(scan.stdout).trim() === "" ? [] : fingerprintsIn(runFn(["ssh-keygen", "-l", "-f", "-"], { input: scan.stdout }).stdout);
  const sources = trustSources(cfg, home);
  const trusted = [];
  for (const file of sources) {
    if (!existsSync(file)) continue;
    const r = runFn(["ssh-keygen", "-l", "-F", token, "-f", file]);
    if (r.status === 0) trusted.push(...fingerprintsIn(r.stdout));
  }
  const read = { token, scanned, trusted: [...new Set(trusted)].sort(), trust_sources: sources, expected: [...expected].sort() };
  checkHostKeys(read);
  return read;
}

function run(cfg, { deps = {} } = {}) {
  const runFn = deps.run ?? runArgv;
  const now = deps.now ?? nowIsoUs;
  mkdirSync(cfg.outDir, { recursive: true });
  const started = now();

  const hostKeys = readHostKeys(cfg, runFn, { home: deps.home, expected: deps.friggHostKeys ?? loadFleetFacts(TRANSCRIPTS).friggHostKeys });
  const reg = runFn(registerArgv(cfg));
  assert.equal(reg.status, 0, `recipe register failed (status ${reg.status}): ${String(reg.stderr).trim()}`);
  const recipe = JSON.parse(reg.stdout);
  checkDescriptor(recipe, cfg);

  // A nonzero exit is a REPORT (a step may fail); the record is still
  // parsed. A launch that fails to RUN (runArgv throws on a timeout) is
  // recorded before it is reported: its steps may already have signed. The
  // record is on disk BEFORE the launch (marked unfinished), and the signal
  // trap keeps node alive through a ^C, which kills the launch (same process
  // group) — recorded as `launch_signal`.
  const recordPath = join(cfg.outDir, `M4.6-checkpoint-${cfg.tier}-driver.json`);
  const base = {
    leg: "checkpoint", tier: cfg.tier, kind_requested: recipe.kind_requested, dialer_seat: cfg.dialer, key_holder_seat: cfg.keyHolder,
    forward_seat: cfg.forwardSeat, frigg_destination: `${cfg.friggUser}@${cfg.friggLan}:${cfg.friggPort}`, host_keys: hostKeys,
    ssh_opts: cfg.sshOpts, harness: cfg.harness, recipe_id: recipe.id, recipe_name: cfg.recipeName, n_scheduled: cfg.n, started,
  };
  writeFileSync(recordPath, `${JSON.stringify({ ...base, launch_error: "in progress — the launch did not return" }, null, 2)}\n`);
  const trap = deps.trap ?? trapSignals();
  let launch = null;
  let launchError = null;
  try { launch = runFn(launchArgv(cfg, recipe.id), { timeoutMs: (cfg.n * 70 + 180) * 1000 }); } catch (e) { launchError = String(e.message); }
  trap.dispose?.();
  let record = null;
  if (launch) { try { record = JSON.parse(launch.stdout); } catch { record = null; } }
  const ended = now();
  const driver = {
    ...base,
    steps_exit_zero: Array.isArray(record?.steps) ? record.steps.filter((s) => s.exit_code === 0).length : 0,
    sandbox_id: record?.launch?.sandbox_id ?? null,
    launch_exit: launch?.status ?? null,
    launch_signal: launch?.signal ?? null,
    ...(launchError != null ? { launch_error: launchError } : {}),
    ...(launch && record == null ? { launch_stderr: String(launch.stderr).trim().slice(0, 2000) } : {}),
    ended,
    launch_record: record,
  };
  writeFileSync(recordPath, `${JSON.stringify(driver, null, 2)}\n`);
  assert.equal(launchError, null, `recipe launch failed to run (${launchError}) — the record is written; steps may have signed, so read the key holder's rows before any re-run`);
  assert(record != null, `recipe launch printed no record (status ${launch.status}${launch.signal ? `, killed by ${launch.signal}` : ""}): ${String(launch.stderr).trim().slice(0, 400)}`);
  assert(Array.isArray(record.steps) && record.steps.length === cfg.n, `the launch record carries ${record.steps?.length} steps, not ${cfg.n}`);
  process.stderr.write(`${NAME}: tier ${cfg.tier}, ${driver.steps_exit_zero}/${cfg.n} steps exit 0 (sandbox ${driver.sandbox_id}) → ${cfg.outDir}/M4.6-checkpoint-${cfg.tier}-driver.json\n`);
  return driver;
}

// --- self-test ---------------------------------------------------------------

function selfTest() {
  let checks = 0;
  const K = SEAT_UUIDS["odin-dev"];
  const base = ["--tier", "avf", "--test-client", "tc", "--state-dir", "sd", "--forward-seat", K,
    "--frigg-lan", "192.0.2.21", "--workspace", "/ws", "--harness", "/hs", "--exec-key", "agent-fwd-control-2026-09.pub", "--out-dir", "o"];

  const cfg = parseConfig([...base, "--n", "3"]);
  assert.equal(cfg.register, "virtualized"); checks++;
  assert.throws(() => parseConfig(["--tier", "container", ...base.slice(2)]), /must be mac-dev/, "the container tier forwards to mac-dev, not odin-dev"); checks++;
  assert.throws(() => parseConfig([...base.slice(0, 7), "nope", ...base.slice(8)]), /canonical uuid/); checks++;
  assert.throws(() => parseConfig(base.filter((a, i) => a !== "--harness" && base[i - 1] !== "--harness")), /--harness is required/); checks++;

  // registerArgv: the forwarding recipe flags, the tier word on REGISTER.
  const ra = registerArgv(cfg);
  assert.deepEqual(ra.slice(ra.indexOf("--tier"), ra.indexOf("--tier") + 2), ["--tier", "virtualized"]); checks++;
  assert.equal(ra[ra.indexOf("--agent-forward") + 1], K); checks++;
  assert.equal(ra[ra.indexOf("--ssh") + 1], "192.0.2.21:22"); checks++;

  // checkDescriptor: a wrong tier / no brokering / wrong target / no id refuse.
  const ID = "3b0b8f1e-6d1a-4c3e-9a57-0d7e2f6b9c11";
  const good = { id: ID, name: cfg.recipeName, kind_requested: "native_vm", agent_brokering: true, agent_forward_target: K };
  checkDescriptor(good, cfg); checks++;
  assert.throws(() => checkDescriptor({ ...good, kind_requested: "native" }, cfg), /requests "native"/); checks++;
  assert.throws(() => checkDescriptor({ ...good, agent_brokering: false }, cfg), /does not broker/); checks++;
  assert.throws(() => checkDescriptor({ ...good, agent_forward_target: null }, cfg), /forwards to null/); checks++;
  assert.throws(() => checkDescriptor({ ...good, id: "m46-checkpoint-avf" }, cfg), /no server-side id/); checks++;

  // --ssh-opt: one KEY=VALUE word each, spliced into every step in order.
  {
    const withOpt = parseConfig([...base, "--ssh-opt", "UserKnownHostsFile=/workspace/known_hosts", "--ssh-opt", "LogLevel=ERROR"]);
    assert.match(execStep(withOpt), /ConnectTimeout=20 -o UserKnownHostsFile=\/workspace\/known_hosts -o LogLevel=ERROR -p 22 core@192\.0\.2\.21 true$/); checks++;
    assert.throws(() => parseConfig([...base, "--ssh-opt", "ProxyCommand=sh -c x"]), /not one KEY=VALUE word/); checks++;
    assert.throws(() => parseConfig([...base, "--ssh-opt", "X=$(id)"]), /not one KEY=VALUE word/); checks++;
    assert.deepEqual(trustSources(withOpt, "/home/core"), ["/home/core/.ssh/known_hosts", "/etc/ssh/ssh_known_hosts", "/ws/known_hosts"]); checks++;
    assert.equal(hostToken("192.0.2.21", 22), "192.0.2.21"); checks++;
    assert.equal(hostToken("192.0.2.21", 2222), "[192.0.2.21]:2222"); checks++;
  }

  // checkHostKeys: exact scan, non-empty trust, no stray trusted key.
  const FRIGG = loadFleetFacts(TRANSCRIPTS).friggHostKeys;
  assert.equal(FRIGG.length, 3, "the committed facts carry frigg's three host keys"); checks++;
  const OTHER = "SHA256:2CjrSgAi011ZaKT3pGP/K/FMJAnvszOYZ//O14I/qu8";
  {
    const token = "192.0.2.21";
    checkHostKeys({ token, scanned: [...FRIGG].sort(), trusted: [FRIGG[0]], expected: FRIGG }); checks++;
    assert.throws(() => checkHostKeys({ token, scanned: [], trusted: [FRIGG[0]], expected: FRIGG }), /no host keys — is frigg's flip reverted/); checks++;
    assert.throws(() => checkHostKeys({ token, scanned: [OTHER], trusted: [FRIGG[0]], expected: FRIGG }), /not frigg's three recorded host keys/); checks++;
    assert.throws(() => checkHostKeys({ token, scanned: [...FRIGG].sort(), trusted: [], expected: FRIGG }), /no trust source/); checks++;
    assert.throws(() => checkHostKeys({ token, scanned: [...FRIGG].sort(), trusted: [FRIGG[0], OTHER], expected: FRIGG }), /stale entry/); checks++;
  }

  // A hermetic run: the host keys are read BEFORE register, launch is BY ID
  // (the positional after `launch`), N steps.
  {
    const root = mkdtempSync(join(tmpdir(), "checkpoint-"));
    const home = join(root, "home");
    mkdirSync(join(home, ".ssh"), { recursive: true });
    writeFileSync(join(home, ".ssh", "known_hosts"), "placeholder\n");
    const rcfg = { ...cfg, outDir: root };
    const trap = { signal: null };
    let launchedWith = null;
    let launchArgs = null;
    const order = [];
    const runShim = (a) => {
      order.push(a[0] === "tc" ? a[3] : a[0]);
      if (a[0] === "ssh-keyscan") return { status: 0, stdout: "192.0.2.21 ssh-ed25519 AAAA\n", stderr: "" };
      if (a[0] === "ssh-keygen" && a.includes("-F")) return a.includes(join(home, ".ssh", "known_hosts")) ? { status: 0, stdout: `192.0.2.21 ED25519 ${FRIGG[1]}\n`, stderr: "" } : { status: 1, stdout: "", stderr: "" };
      if (a[0] === "ssh-keygen") return { status: 0, stdout: FRIGG.map((f) => `256 ${f} 192.0.2.21 (X)`).join("\n"), stderr: "" };
      if (a.includes("register")) return { status: 0, stdout: JSON.stringify(good), stderr: "" };
      if (a.includes("launch")) {
        launchedWith = a[a.indexOf("launch") + 1];
        launchArgs = a;
        return { status: 1, stdout: JSON.stringify({ launch: { sandbox_id: "sb-9" }, steps: [{ exit_code: 0 }, { exit_code: 255 }, { exit_code: 0 }], all_steps_ok: false }), stderr: "" };
      }
      throw new Error(`unexpected argv ${a.join(" ")}`);
    };
    const driver = run(rcfg, { deps: { run: runShim, home, trap } });
    assert.equal(launchedWith, ID, "recipe launch takes the server-side id, never the name"); checks++;
    assert.deepEqual(launchArgs.slice(launchArgs.indexOf("--workspace"), launchArgs.indexOf("--workspace") + 4), ["--workspace", "/ws", "--harness", "/hs"], "both mount roles the recipe declares get a host path"); checks++;
    assert(order.indexOf("ssh-keyscan") < order.indexOf("recipe"), "the host keys are read before anything is registered"); checks++;
    assert.equal(driver.steps_exit_zero, 2); checks++;
    assert.equal(driver.sandbox_id, "sb-9"); checks++;
    assert.deepEqual(driver.host_keys.trusted, [FRIGG[1]]); checks++;
    assert(existsSync(join(root, "M4.6-checkpoint-avf-driver.json"))); checks++;
    assert.equal(JSON.parse(readFileSync(join(root, "M4.6-checkpoint-avf-driver.json"), "utf8")).kind_requested, "native_vm"); checks++;
    // A launch that prints no record refuses with its stderr — after writing.
    const noRecord = (a) => (a.includes("launch") ? { status: 2, stdout: "", stderr: "recipe_id is not a UUID" } : runShim(a));
    assert.throws(() => run(rcfg, { deps: { run: noRecord, home, trap } }), /printed no record.*not a UUID/); checks++;
    assert.equal(JSON.parse(readFileSync(join(root, "M4.6-checkpoint-avf-driver.json"), "utf8")).launch_stderr, "recipe_id is not a UUID"); checks++;
    // A launch that times out is recorded, then refused.
    const timeout = (a) => { if (a.includes("launch")) throw new Error("tc: spawnSync tc ETIMEDOUT"); return runShim(a); };
    assert.throws(() => run(rcfg, { deps: { run: timeout, home, trap } }), /failed to run \(tc: spawnSync tc ETIMEDOUT\).*record is written/); checks++;
    assert.equal(JSON.parse(readFileSync(join(root, "M4.6-checkpoint-avf-driver.json"), "utf8")).launch_error, "tc: spawnSync tc ETIMEDOUT"); checks++;
    // The record is on disk, marked unfinished, while the launch runs; a
    // launch killed by a ^C is recorded with its signal.
    let during = null;
    const killed = (a) => {
      if (!a.includes("launch")) return runShim(a);
      during = JSON.parse(readFileSync(join(root, "M4.6-checkpoint-avf-driver.json"), "utf8"));
      return { status: null, signal: "SIGINT", stdout: "", stderr: "" };
    };
    assert.throws(() => run(rcfg, { deps: { run: killed, home, trap } }), /killed by SIGINT/); checks++;
    assert.match(during.launch_error, /in progress/); checks++;
    assert.equal(JSON.parse(readFileSync(join(root, "M4.6-checkpoint-avf-driver.json"), "utf8")).launch_signal, "SIGINT"); checks++;
    // A wrong address (frigg's keys absent) refuses BEFORE register.
    order.length = 0;
    const wrongHost = (a) => (a[0] === "ssh-keygen" && !a.includes("-F") ? { status: 0, stdout: `256 ${OTHER} x (ED25519)`, stderr: "" } : runShim(a));
    assert.throws(() => run(rcfg, { deps: { run: wrongHost, home, trap } }), /not frigg's three recorded host keys/); checks++;
    assert(!order.includes("recipe"), "nothing is registered after a host-key refusal"); checks++;
    rmSync(root, { recursive: true, force: true });
  }

  console.log(`${NAME} self-test: ${checks} checks, OK`);
}

if (isMain(import.meta.url)) {
  if (process.argv.includes("--self-test")) {
    try { selfTest(); } catch (e) { console.error(`${NAME} self-test FAILED: ${e.stack || e.message}`); process.exit(1); }
  } else {
    runMain(NAME, () => { run(parseConfig(process.argv.slice(2))); return 0; });
  }
}
