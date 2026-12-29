// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import { describe, expect, it } from "vitest";
import { LaunchErrors } from "../src/lib/launchErrors.svelte";

const failed = { state: "failed", error_code: "internal", error_message: "the setup step failed." };
const completed = { state: "completed", error_code: null, error_message: null };
const names = (id: string) => ({ ...failed, error_message: `Sandbox ${id} is still running.` });
const launch = (name: string, startedAt = 0) => ({ jobId: `job-${name}`, name, startedAt });
const texts = (errors: LaunchErrors) => errors.launch.map((r) => r.text);

describe("why a launch failed", () => {
  it("stays when another launch ends well", () => {
    const errors = new LaunchErrors();
    errors.launchEnded(launch("pi"), failed);
    errors.launchEnded(launch("opencode"), completed);
    expect(texts(errors)).toEqual(["pi did not start: the setup step failed. (internal)"]);
  });

  it("stays beside the reason of another launch, or attach, that failed after it", () => {
    const errors = new LaunchErrors();
    errors.launchEnded(launch("pi"), failed);
    errors.launchEnded(launch("opencode"), failed);
    errors.attachFailed("s1", "pi", "sandbox not found");
    expect(texts(errors)).toEqual([
      "pi did not start: the setup step failed. (internal)",
      "opencode did not start: the setup step failed. (internal)",
      "attach failed: sandbox not found",
    ]);
  });

  it("goes when the person destroys the sandbox it names, and no other's", () => {
    const errors = new LaunchErrors();
    errors.launchEnded(launch("pi"), names("s1"));
    errors.launchEnded(launch("opencode"), names("s2"));
    errors.attachFailed("s1", "pi", "sandbox not found");
    errors.destroyed("s1");
    expect(texts(errors)).toEqual([
      "opencode did not start: Sandbox s2 is still running. (internal)",
    ]);
  });

  it("says that the person has destroyed the sandbox since, unless a later launch names it", () => {
    const errors = new LaunchErrors();
    errors.launchEnded(launch("pi"), names("s1"));
    const refused = errors.startAfresh();
    errors.destroyed("s1");
    refused();
    expect(texts(errors)).toEqual([]);
    const reason = "pi did not start: Sandbox s1 is still running. (internal)";
    errors.launchEnded(launch("pi"), names("s1"));
    errors.launchEnded(launch("pi", Date.now() + 1000), names("s1"));
    expect(texts(errors)).toEqual([`${reason} You have destroyed this sandbox since.`, reason]);
  });

  it("does not take the line on the workspace folder with it when that launch ends", () => {
    const errors = new LaunchErrors();
    errors.startAfresh();
    errors.workspaceNotSaved("pi", false, "the disk is full");
    errors.workspaceNotSaved("opencode", true, "the disk is full");
    errors.launchEnded(launch("pi"), completed);
    expect(texts(errors)).toEqual([
      "pi: the workspace folder was not remembered: the disk is full",
      "opencode: the workspace folder was not forgotten: the disk is full",
    ]);
  });

  it("comes back when the next launch is refused at once, before one that failed meanwhile", () => {
    const errors = new LaunchErrors();
    errors.launchEnded(launch("pi"), failed);
    const refused = errors.startAfresh();
    errors.launchEnded(launch("opencode"), failed);
    refused();
    expect(texts(errors)).toEqual([
      "pi did not start: the setup step failed. (internal)",
      "opencode did not start: the setup step failed. (internal)",
    ]);
  });

  it("does not come back for a refused launch once the person has begun something else", () => {
    const errors = new LaunchErrors();
    errors.launchEnded(launch("pi"), failed);
    // The dialog is closed while the daemon is asked, then Refresh is pressed.
    const refused = errors.startAfresh();
    errors.startAfresh();
    refused();
    expect(texts(errors)).toEqual([]);
  });

  it("goes when the next launch starts", () => {
    const errors = new LaunchErrors();
    errors.launchEnded(launch("pi"), failed);
    errors.startAfresh();
    expect(texts(errors)).toEqual([]);
  });

  it("leaves the page's own error to the person's next action", () => {
    const errors = new LaunchErrors();
    errors.page = "sandbox not found";
    errors.launchEnded(launch("pi"), failed);
    expect(errors.page).toBe("sandbox not found");
    errors.startAfresh();
    expect(errors.page).toBe(null);
  });

  it("is one line for a sandbox whose terminal does not open twice", () => {
    const errors = new LaunchErrors();
    errors.attachFailed("s1", "pi", "sandbox not found");
    errors.attachFailed("s2", "opencode", "sandbox not found");
    errors.attachFailed("s1", "pi", "timed out");
    expect(errors.launch).toEqual([
      { text: "attach failed: sandbox not found", sandbox: "s2", title: "opencode" },
      { text: "attach failed: timed out", sandbox: "s1", title: "pi" },
    ]);
  });

  it("stands at the top of the page, with the recipe's name, once the sandbox of its terminal is gone", () => {
    const errors = new LaunchErrors();
    errors.attachFailed("s1", "pi", "sandbox not found");
    errors.launchEnded(launch("codex"), failed);
    errors.workspaceNotSaved("opencode", false, "the disk is full");
    const folder = "opencode: the workspace folder was not remembered: the disk is full";
    expect(errors.withoutRow(["s1", "s2"])).toEqual([folder]);
    // The list is not read yet: it may have the sandbox.
    expect(errors.withoutRow(null)).toEqual([folder]);
    const gone = [folder, "pi: attach failed: sandbox not found"];
    expect(errors.withoutRow(["s2"])).toEqual(gone);
    // How another recipe's launch ends does not take it away.
    errors.launchEnded(launch("opencode"), completed);
    errors.launchEnded(launch("opencode"), failed);
    expect(errors.withoutRow(["s2"])).toEqual(gone);
  });

  it("does not come for the terminal of a sandbox that the person has destroyed", () => {
    const errors = new LaunchErrors();
    errors.destroyed("s1");
    errors.attachFailed("s1", "pi", "sandbox not found");
    errors.attachFailed("s2", "opencode", "sandbox not found");
    expect(errors.withoutRow([])).toEqual(["opencode: attach failed: sandbox not found"]);
  });
});
