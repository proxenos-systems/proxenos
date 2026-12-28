// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import { expect, it, vi } from "vitest";

vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}) }));
const { jobs, jobsForSession, trackLaunch } = await import("../src/lib/jobs.svelte");
const { errors } = await import("../src/lib/launchErrors.svelte");

it("a launch lasts as long as its session, also when another replaces it with no disconnect", () => {
  jobsForSession("s1", "");
  trackLaunch("j1", "r1", "pi");
  jobsForSession("s1", "");
  expect(Object.keys(jobs.launchingRecipe)).toEqual(["j1"]);
  // Apply & reconnect.
  jobsForSession("s2", "");
  expect(Object.keys(jobs.launchingRecipe)).toEqual([]);
  trackLaunch("j2", "r1", "pi");
  jobsForSession("s2", "");
  expect(Object.keys(jobs.launchingRecipe)).toEqual(["j2"]);
});

it("a connect that failed loses nothing of the session that is still there", () => {
  jobsForSession("s1", "/good");
  errors.startAfresh();
  errors.attachFailed("x", "sandbox not found");
  trackLaunch("j1", "r1", "pi");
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
  trackLaunch("j1", "r1", "pi");
  trackLaunch("j2", "r2", "opencode");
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
  errors.attachFailed("x", "sandbox not found");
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
