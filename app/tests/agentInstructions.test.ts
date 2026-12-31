// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// The recipe editor's section "Agent instructions": what it shows for each stored
// state, and what a save sends.

import { describe, expect, it } from "vitest";
import {
  chooseInstructions,
  clearInstructions,
  keptInstructions,
  instructionsDraft,
  instructionsLine,
  instructionsNotInstalled,
  installOutput,
  instructionsProblem,
  instructionsToSave,
  whyNotInstalled,
} from "../src/lib/agentInstructions";

const DEFAULT = "the default text";
const stored = (text: string | null, off = false) => ({ command: "place it", text, off });

describe("loaded instructions", () => {
  it.each([
    ["Off", null],
    ["Default", stored(null)],
    ["Custom", stored("a\r\nb")],
    ["Custom, empty", stored("")],
    ["Off", stored(null, true)],
    ["Off", stored("mine", true)],
    ["Off", stored("", true)],
  ])("shows %s, and an untouched save sends it back", (line, loaded) => {
    const draft = instructionsDraft(loaded);
    expect(instructionsLine(draft, DEFAULT)).toBe(line);
    expect(instructionsProblem(draft)).toBeNull();
    expect(instructionsToSave(draft, loaded, DEFAULT)).toEqual(loaded);
  });

  it("goes back as it was when the daemon has no default text", () => {
    for (const loaded of [null, stored("mine"), stored("mine", true)]) {
      const draft = { ...instructionsDraft(loaded), choice: "custom" as const, command: "changed" };
      expect(instructionsToSave(draft, loaded, null)).toBe(loaded);
    }
  });
});

describe("a custom text", () => {
  it("starts as a copy of the default, which is still the default", () => {
    const draft = chooseInstructions(instructionsDraft(stored(null)), "custom", DEFAULT);
    expect(draft.custom).toBe(DEFAULT);
    expect(instructionsLine(draft, DEFAULT)).toBe("Default");
    expect(instructionsToSave(draft, null, DEFAULT)).toEqual(stored(null));
    const changed = { ...draft, custom: `${DEFAULT} ` };
    expect(instructionsLine(changed, DEFAULT)).toBe("Custom");
    expect(instructionsToSave(changed, null, DEFAULT)).toEqual(stored(`${DEFAULT} `));
  });

  it("that was emptied is sent as an empty text, which empties an earlier one", () => {
    const draft = { ...chooseInstructions(instructionsDraft(stored(null)), "custom", DEFAULT), custom: "" };
    expect(instructionsProblem(draft)).toBeNull();
    expect(instructionsToSave(draft, null, DEFAULT)).toEqual(stored(""));
  });
});

describe("Off", () => {
  it("saved and opened again, gives back the command and the text", () => {
    for (const text of [null, "mine", ""]) {
      const choice = text === null ? "default" : "custom";
      const away = instructionsToSave(chooseInstructions(instructionsDraft(stored(text)), "off", DEFAULT), null, DEFAULT);
      expect(away).toEqual(stored(text, true));
      const back = chooseInstructions(instructionsDraft(away), choice, DEFAULT);
      expect(instructionsToSave(back, null, DEFAULT)).toEqual(stored(text));
    }
  });

  it("is nothing where there is no command", () => {
    for (const command of ["", " \n"]) {
      const draft = { ...chooseInstructions(instructionsDraft(null), "custom", DEFAULT), command };
      expect(instructionsToSave(chooseInstructions(draft, "off", DEFAULT), null, DEFAULT)).toBeNull();
    }
  });

  it("shows the kept command and custom text, and nothing without a command", () => {
    const kept = (loaded: ReturnType<typeof stored> | null) => keptInstructions(instructionsDraft(loaded), DEFAULT);
    expect(kept(null)).toBeNull();
    expect(kept(stored(null, true))).toEqual({ command: "place it", text: null });
    expect(kept(stored("", true))?.text).toBeNull();
    expect(kept(stored("mine", true))?.text).toBe("mine");
    const copy = chooseInstructions(instructionsDraft(stored(null)), "custom", DEFAULT);
    expect(keptInstructions(chooseInstructions(copy, "off", DEFAULT), DEFAULT)?.text).toBeNull();
    expect(keptInstructions({ ...instructionsDraft(stored("mine", true)), command: " " }, DEFAULT)).toBeNull();
  });

  it("that was cleared is nothing to save, and asks for a command again", () => {
    const cleared = clearInstructions();
    expect(instructionsLine(cleared, DEFAULT)).toBe("Off");
    expect(keptInstructions(cleared, DEFAULT)).toBeNull();
    expect(instructionsToSave(cleared, stored("mine", true), DEFAULT)).toBeNull();
    const again = chooseInstructions(cleared, "custom", DEFAULT);
    expect(again.custom).toBe(DEFAULT);
    expect(instructionsProblem(again)).toContain("command");
  });
});

describe("another choice", () => {
  it("Default drops the custom text at the save, and not before", () => {
    const away = chooseInstructions(instructionsDraft(stored("mine")), "default", DEFAULT);
    expect(instructionsToSave(away, null, DEFAULT)).toEqual(stored(null));
    expect(instructionsToSave(chooseInstructions(away, "custom", DEFAULT), null, DEFAULT)).toEqual(stored("mine"));
  });

  it("needs a command, blanks are none, unless it is Off", () => {
    for (const choice of ["default", "custom"] as const) {
      const draft = chooseInstructions(instructionsDraft(null), choice, DEFAULT);
      expect(instructionsProblem(draft)).toContain("command");
      expect(instructionsProblem({ ...draft, command: " \n" })).toContain("command");
      expect(instructionsProblem({ ...draft, command: "place it" })).toBeNull();
    }
    expect(instructionsProblem(instructionsDraft(null))).toBeNull();
  });
});

const launch = (result: string | null, code: number | null = null) => ({
  agent_instructions_result: result,
  agent_instructions_exit_code: code,
});
const report = (over = {}) => ({
  result: "failed",
  exit_code: null,
  detail: "",
  stdout: "",
  stderr: "",
  ...over,
});

describe("a launch", () => {
  it("is marked only when its instructions are known not to be in place", () => {
    expect(instructionsNotInstalled(launch(null))).toBe(false);
    expect(instructionsNotInstalled(launch("ran", 0))).toBe(false);
    expect(instructionsNotInstalled(launch("failed", 3))).toBe(true);
    expect(instructionsNotInstalled(launch("wall_clock"))).toBe(true);
    // A word from a newer daemon is no "ran".
    expect(instructionsNotInstalled(launch("later"))).toBe(true);
  });

  it("says why, with and without the launch's own report", () => {
    expect(whyNotInstalled(launch("wall_clock"), null)).toBe("The install command did not finish in time.");
    expect(whyNotInstalled(launch("failed", 3), report({ detail: "x" }))).toContain("exit code 3.");
    const detail = "the command was ended by signal 9";
    expect(whyNotInstalled(launch("failed", 0), report({ detail }))).toContain(detail);
    expect(whyNotInstalled(launch("failed", 0), null)).toContain("did not run");
    expect(whyNotInstalled(launch("failed", -1), report({ exit_code: -1 }))).toContain("did not run");
    expect(whyNotInstalled(launch("failed"), report({ detail }))).toContain(detail);
    expect(whyNotInstalled(launch("failed"), report())).toContain("did not run");
    expect(whyNotInstalled(launch("failed"), null)).toContain("did not run");
  });

  it("shows what the command printed, and says when that is gone or nothing", () => {
    const both = installOutput(report({ stdout: "out\n", stderr: "  err\n\n" }));
    expect(both).toEqual({ output: "out\n  err", line: "Last output:" });
    expect(installOutput(report({ stderr: "\n" }))).toEqual({ output: "", line: "The command gave no output." });
    // The reason above it says that the output was lost, or that nothing ran.
    expect(installOutput(report({ detail: "the output was lost" }))).toEqual({ output: "", line: "" });
    expect(installOutput(null).output).toBe("");
    expect(installOutput(null).line).toContain("no longer available");
  });
});
