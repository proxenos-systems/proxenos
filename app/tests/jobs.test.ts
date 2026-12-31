// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import { expect, it, vi } from "vitest";
import type { SandboxView } from "../src/lib/bindings/SandboxView";

const calibrateSubmit = vi.hoisted(() => vi.fn());
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}) }));
vi.mock("../src/lib/ipc", () => ({ calibrateSubmit, describeError: (e: unknown) => String(e) }));
const {
  calibrate,
  calibrationsEnded,
  jobs,
  jobsForSession,
  launchesEnded,
  launchRows,
  newestFirst,
  trackLaunch,
} = await import("../src/lib/jobs.svelte");
const { errors } = await import("../src/lib/launchErrors.svelte");
const { launchInstructions } = await import("../src/lib/launchInstructions.svelte");

it("a launch lasts as long as its session, also when another replaces it with no disconnect", () => {
  jobsForSession("s1", "");
  trackLaunch("j1", "r1", "pi", null, "s");
  jobsForSession("s1", "");
  expect(Object.keys(jobs.launchingRecipe)).toEqual(["j1"]);
  // Apply & reconnect.
  jobsForSession("s2", "");
  expect(Object.keys(jobs.launchingRecipe)).toEqual([]);
  trackLaunch("j2", "r1", "pi", null, "s");
  jobsForSession("s2", "");
  expect(Object.keys(jobs.launchingRecipe)).toEqual(["j2"]);
});

it("a connect that failed loses nothing of the session that is still there", () => {
  jobsForSession("s1", "/good");
  errors.startAfresh();
  errors.attachFailed("x", "pi", "sandbox not found");
  trackLaunch("j1", "r1", "pi", null, "s");
  // Apply & reconnect with a wrong folder, then Refresh.
  jobsForSession(null, "/bad");
  jobsForSession("s1", "/bad");
  expect(Object.keys(jobs.launchingRecipe)).toEqual(["j1"]);
  expect(errors.launch.length).toBe(1);
  // The right folder again: the same daemon.
  jobsForSession("s2", "/good");
  expect(Object.keys(jobs.launchingRecipe)).toEqual([]);
  expect(errors.launch.length).toBe(1);
  errors.startAfresh();
});

it("a launch that failed while another page was open tells its reason when the session goes", () => {
  jobsForSession("s3", "/good");
  trackLaunch("j1", "r1", "pi", null, "s");
  trackLaunch("j2", "r2", "opencode", null, "s");
  const job = { kind: "recipe_launch", error_code: "internal", error_message: "the setup step failed." };
  jobs.byId["j1"] = { ...job, id: "j1", state: "failed" } as never;
  jobs.byId["j2"] = { ...job, id: "j2", state: "running" } as never;
  jobsForSession("s4", "/good");
  expect(errors.launch.map((r) => r.text)).toEqual(["pi did not start: the setup step failed. (internal)"]);
  jobsForSession(null, "");
  expect(errors.launch.length).toBe(1);
});

it("a reason stays in the next session of the same state folder, and does not go along to another one", async () => {
  vi.resetModules();
  const { jobsForSession } = await import("../src/lib/jobs.svelte");
  const { errors } = await import("../src/lib/launchErrors.svelte");
  // The app has just started: no folder is known yet.
  errors.attachFailed("x", "pi", "sandbox not found");
  jobsForSession("s1", "");
  expect(errors.launch.length).toBe(1);
  jobsForSession(null, "");
  // The folder is edited while there is no session, and set back.
  jobsForSession(null, "/other");
  jobsForSession("s2", "");
  expect(errors.launch.length).toBe(1);
  jobsForSession("s3", "/other");
  expect(errors.launch.length).toBe(0);
});

const here = { returning: false, dialogOpen: false, terminalOpen: false };

/** Launches of `names`, one a second, none of the tests before in the way. */
function launches(...names: string[]): void {
  jobs.byId = {};
  jobs.launchingRecipe = {};
  errors.startAfresh();
  names.forEach((name, i) => {
    trackLaunch(`j-${name}`, `r-${name}`, name, [name], "s");
    jobs.launchingRecipe[`j-${name}`].startedAt = 1000 * (i + 1);
  });
}
function ends(name: string, how: "completed" | "failed"): void {
  jobs.byId[`j-${name}`] = {
    id: `j-${name}`,
    kind: "recipe_launch",
    state: how,
    error_code: how === "failed" ? "internal" : null,
    error_message: how === "failed" ? "the setup step failed." : null,
    result: how === "failed" ? null : { kind: "recipe_launch", sandbox_id: `s-${name}` },
  } as never;
}
const terminal = (name: string) => ({ sandboxId: `s-${name}`, title: name, argv: [name] });
const started = (name: string) => ({ any: true, failed: null, attach: terminal(name) });

it("a launch that ended opens its recipe's program, once, also after another page was open", () => {
  launches("pi");
  const nothing = { any: false, failed: null, attach: null };
  expect(launchesEnded(here)).toEqual(nothing);
  ends("pi", "completed");
  expect(launchesEnded({ ...here, returning: true })).toEqual(started("pi"));
  expect(launchesEnded(here)).toEqual(nothing);
});

it("a launch without a terminal, or one that failed, opens none", () => {
  launches("pi", "opencode");
  jobs.launchingRecipe["j-pi"].attach = null;
  ends("pi", "completed");
  ends("opencode", "failed");
  expect(launchesEnded(here)).toEqual({ any: true, failed: "j-opencode", attach: null });
  // The failure is told once, though its row stays.
  expect(launchesEnded(here).failed).toBe(null);
  expect(launchRows().map((r) => r.name)).toEqual(["opencode"]);
});

it("several launches that ended meanwhile open the newest one's terminal alone", () => {
  launches("pi", "opencode", "codex");
  jobs.launchingRecipe["j-pi"].startedAt = 2500;
  ends("pi", "completed");
  ends("opencode", "completed");
  expect(launchesEnded({ ...here, returning: true })).toEqual(started("pi"));
  expect(Object.keys(jobs.launchingRecipe)).toEqual(["j-codex"]);
});

it("nobody is taken away from a dialog, nor on return from another terminal", () => {
  const cases = [
    [{ returning: true, dialogOpen: false, terminalOpen: true }, null],
    [{ returning: true, dialogOpen: false, terminalOpen: false }, terminal("pi")],
    [{ returning: false, dialogOpen: true, terminalOpen: false }, null],
    [{ returning: false, dialogOpen: false, terminalOpen: true }, terminal("pi")],
  ] as const;
  for (const [page, attach] of cases) {
    launches("pi");
    ends("pi", "completed");
    expect(launchesEnded(page)).toEqual({ any: true, failed: null, attach });
  }
});

it("a launch that failed keeps its row, among those that run, the newest first, and says why there", () => {
  launches("pi", "opencode", "codex");
  ends("opencode", "failed");
  launchesEnded(here);
  expect(launchRows().map((r) => [r.jobId, r.reason])).toEqual([
    ["j-codex", null],
    ["j-opencode", "opencode did not start: the setup step failed. (internal)"],
    ["j-pi", null],
  ]);
  // Neither has a launch's row of its own.
  errors.attachFailed("s1", "pi", "sandbox not found");
  errors.workspaceNotSaved("pi", false, "the disk is full");
  expect(launchRows().length).toBe(3);
  errors.startAfresh();
  expect(launchRows().map((r) => r.jobId)).toEqual(["j-codex", "j-pi"]);
});

it("launches and sandboxes stand in one list, the newest first", () => {
  const sandbox = (name: string, at: number) =>
    ({ id: `s-${name}`, created_at: new Date(at).toISOString() }) as SandboxView;
  const ids = (...sandboxes: SandboxView[]) => newestFirst(launchRows(), sandboxes).map((r) => r.id);
  // They began at 1000, 2000, 3000 and 4000.
  launches("pi", "opencode", "third", "mine");
  ends("opencode", "failed");
  expect(launchesEnded(here).failed).toBe("j-opencode");
  const [old, older] = [sandbox("old", 1500), sandbox("older", 500)];
  // The daemon lists the oldest first.
  expect(ids(older, old)).toEqual(["j-mine", "j-third", "j-opencode", "s-old", "j-pi", "s-older"]);
  // The newest launch ends well: its sandbox is at the top, above those that run or failed.
  ends("mine", "completed");
  launchesEnded(here);
  expect(ids(older, old, sandbox("mine", 4500))[0]).toBe("s-mine");
  // The oldest ends last: its sandbox is newer than the launches that began meanwhile.
  ends("pi", "completed");
  launchesEnded(here);
  expect(ids(older, old, sandbox("mine", 4500), sandbox("pi", 5000))).toEqual([
    "s-pi", "s-mine", "j-third", "j-opencode", "s-old", "s-older",
  ]);
});

it("of several launches that failed at once the newest is named", () => {
  launches("pi", "opencode");
  jobs.launchingRecipe["j-pi"].startedAt = 2500;
  ends("pi", "failed");
  ends("opencode", "failed");
  expect(launchesEnded(here).failed).toBe("j-pi");
});

it("a failed calibration's reason stays until the next calibration", async () => {
  const job = (id: string, state: string) =>
    (jobs.byId[id] = { id, state, error_code: "internal", error_message: "no tokens" } as never);
  calibrateSubmit.mockImplementation(async (pool: string) => pool.replace("p", "c"));
  await calibrate("p1");
  await calibrate("p2");
  await calibrate("p3");
  job("c1", "failed");
  expect(calibrationsEnded()).toBe(true);
  // The page reads its list again, and another calibration ends well.
  job("c2", "completed");
  expect(calibrationsEnded()).toBe(true);
  expect(calibrationsEnded()).toBe(false);
  expect(jobs.calibrationError).toBe("Calibration failed: no tokens");
  expect(Object.keys(jobs.calibratingPool)).toEqual(["c3"]);
  // One that the daemon refuses, while another runs and ends well.
  calibrateSubmit.mockRejectedValue("not connected");
  await calibrate("p4");
  expect(jobs.calibrationError).toBe("not connected");
  job("c3", "completed");
  expect(calibrationsEnded()).toBe(true);
  expect(jobs.calibrationError).toBe("not connected");
  calibrateSubmit.mockResolvedValue("c5");
  await calibrate("p5");
  expect(jobs.calibrationError).toBe(null);
});

it("a launch that ended says at once how its agent instructions were installed", () => {
  jobsForSession("s-instructions", "");
  trackLaunch("j-instructions", "r1", "pi", ["pi"], "s");
  const report = { result: "failed", exit_code: 3, detail: "", stdout: "", stderr: "" };
  const result = { kind: "recipe_launch", sandbox_id: "sb-instructions", agent_instructions_report: report };
  jobs.byId["j-instructions"] = { id: "j-instructions", state: "completed", result } as never;
  // Before the terminal opens, and before the lists are read again.
  const { attach } = launchesEnded({ returning: false, dialogOpen: false, terminalOpen: false });
  expect(attach?.sandboxId).toBe("sb-instructions");
  // The session is that of the press, whatever is connected now.
  expect(launchInstructions.outcomes["sb-instructions"]).toEqual({
    recipe_id: "r1",
    session: "s",
    agent_instructions_result: "failed",
    agent_instructions_exit_code: 3,
  });
});
