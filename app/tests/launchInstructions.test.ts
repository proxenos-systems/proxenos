// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Which sandboxes have the mark "Agent instructions not installed", and where its box finds what
// the command printed.

import { expect, it } from "vitest";
import { launchInstructions, instructionsOfLaunch, instructionsReport, instructionsRead } from "../src/lib/launchInstructions.svelte";

const row = (sandbox_id: string, agent_instructions_result: string | null) => ({
  sequence: 1,
  timestamp: "",
  recipe_id: "r1",
  recipe_name: "pi",
  sandbox_id,
  agent_instructions_result,
  agent_instructions_exit_code: null,
});
const report = { result: "failed", exit_code: 3, detail: "", stdout: "out", stderr: "" };
const ended = (sandbox_id: string, agent_instructions_report: typeof report | null) => ({
  result: { kind: "recipe_launch" as const, sandbox_id, agent_instructions_report },
});

it("a launch's own answer sets the mark, and an older read of the lists keeps it", () => {
  instructionsOfLaunch("r1", ended("s1", report));
  instructionsRead([row("s0", "wall_clock")], ["r1"]);
  expect(launchInstructions.outcomes["s1"]).toMatchObject({
    recipe_id: "r1",
    agent_instructions_result: "failed",
    agent_instructions_exit_code: 3,
  });
  expect(launchInstructions.outcomes["s0"].agent_instructions_result).toBe("wall_clock");
  expect(launchInstructions.recipeIds).toEqual(["r1"]);
});

it("a launch without instructions, and one that failed, set no mark", () => {
  instructionsOfLaunch("r1", ended("s2", null));
  expect(launchInstructions.outcomes["s2"].agent_instructions_result).toBeNull();
  const before = Object.keys(launchInstructions.outcomes);
  instructionsOfLaunch("r1", { result: null });
  expect(Object.keys(launchInstructions.outcomes)).toEqual(before);
});

it("the report is that of the sandbox's own launch, and none in a later session", () => {
  const other = { ...report, stdout: "other" };
  const jobs = { j0: { result: null }, j1: ended("s3", other), j2: ended("s1", report) };
  expect(instructionsReport(jobs, "s1")).toEqual(report);
  expect(instructionsReport(jobs, "s4")).toBeNull();
  expect(instructionsReport({}, "s1")).toBeNull();
});
