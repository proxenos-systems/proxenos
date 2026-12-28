// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import { describe, expect, it } from "vitest";
import { LaunchErrors } from "../src/lib/launchErrors.svelte";

const failed = { state: "failed", error_code: "internal", error_message: "the setup step failed." };
const completed = { state: "completed", error_code: null, error_message: null };
const names = (id: string) => ({ ...failed, error_message: `Sandbox ${id} is still running.` });
const launch = (name: string, startedAt = 0) => ({ name, startedAt });
const texts = (errors: LaunchErrors) => errors.launch.map((r) => r.text);

describe("why a launch failed", () => {
  it("stays when the lists are read again, by its own end or another launch's", () => {
    const errors = new LaunchErrors();
    errors.launchEnded(launch("pi"), failed);
    errors.reload();
    expect(texts(errors)).toEqual(["pi did not start: the setup step failed. (internal)"]);
    errors.launchEnded(launch("opencode"), completed);
    errors.reload();
    expect(texts(errors)).toEqual(["pi did not start: the setup step failed. (internal)"]);
  });

  it("stays beside the reason of another launch, or attach, that failed after it", () => {
    const errors = new LaunchErrors();
    errors.launchEnded(launch("pi"), failed);
    errors.launchEnded(launch("opencode"), failed);
    errors.attachFailed("s1", "sandbox not found");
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
    errors.attachFailed("s1", "sandbox not found");
    errors.destroyed("s1");
    expect(texts(errors)).toEqual([
      "opencode did not start: Sandbox s2 is still running. (internal)",
    ]);
  });

  it("does not come after the person destroyed that sandbox, unless a later launch names it", () => {
    const errors = new LaunchErrors();
    errors.launchEnded(launch("pi"), names("s1"));
    const refused = errors.startAfresh();
    errors.destroyed("s1");
    refused();
    errors.launchEnded(launch("pi"), names("s1"));
    expect(texts(errors)).toEqual([]);
    errors.launchEnded(launch("pi", Date.now() + 1000), names("s1"));
    expect(errors.launch.length).toBe(1);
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

  it("goes when the next launch starts", () => {
    const errors = new LaunchErrors();
    errors.launchEnded(launch("pi"), failed);
    errors.startAfresh();
    expect(texts(errors)).toEqual([]);
  });

  it("leaves the page's own error to the next read", () => {
    const errors = new LaunchErrors();
    errors.page = "not connected";
    errors.launchEnded(launch("pi"), failed);
    expect(errors.page).toBe("not connected");
    errors.reload();
    expect(errors.page).toBe(null);
  });
});
