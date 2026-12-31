// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// The two reasons for the dot on Settings, and the release's age as one of them,
// with the Tauri invoke layer mocked. No lifecycle hooks: the splice proofs'
// runner (scripts/discriminate-vitest.sh) refuses a file that has one.

import { describe, expect, it, vi } from "vitest";

const { proxdRefreshStatus, releaseAgeNotice } = vi.hoisted(() => ({
  proxdRefreshStatus: vi.fn(),
  releaseAgeNotice: vi.fn(),
}));
vi.mock("../src/lib/ipc", () => ({ proxdRefreshStatus, releaseAgeNotice }));
vi.mock("../src/lib/daemon.svelte", () => ({
  daemon: { status: { daemon_version: "0.31.1" } },
  connect: vi.fn(),
  refresh: vi.fn(),
}));

const { markSettings, settingsDot } = await import("../src/lib/settingsDot");
const { checkReleaseAge, initReleaseAge, releaseAge } = await import(
  "../src/lib/releaseAge.svelte"
);
const { checkRefresh } = await import("../src/lib/proxdRefresh.svelte");
const { ui } = await import("../src/lib/ui.svelte");

const DAEMON = { fill: "filled", label: "The daemon is older than this app" };
const BOTH = {
  fill: "filled",
  label: "The daemon is older than this app, and this version is more than 90 days old",
};
const VERSION = { fill: "filled", label: "This version is more than 90 days old" };

function reset() {
  releaseAgeNotice.mockReset().mockResolvedValue(null);
  releaseAge.date = null;
  markSettings({ daemonOld: false, versionOld: false });
}

describe("the dot on Settings", () => {
  it("names every reason, the daemon's first", () => {
    expect(settingsDot(false, false)).toBeNull();
    expect(settingsDot(true, false)).toEqual(DAEMON);
    expect(settingsDot(false, true)).toEqual(VERSION);
    expect(settingsDot(true, true)).toEqual(BOTH);
  });

  it("keeps one reason when the other goes", () => {
    reset();
    markSettings({ versionOld: true });
    markSettings({ daemonOld: true });
    expect(ui.reminders.Settings).toEqual(BOTH);
    markSettings({ daemonOld: false });
    expect(ui.reminders.Settings).toEqual(VERSION);
    markSettings({ versionOld: false });
    expect(ui.reminders.Settings).toBeUndefined();
  });

  it("keeps the version's age when the daemon turns out current", async () => {
    reset();
    markSettings({ daemonOld: true, versionOld: true });
    proxdRefreshStatus.mockResolvedValueOnce({ refresh_available: false });
    await checkRefresh();
    expect(ui.reminders.Settings).toEqual(VERSION);
  });
});

describe("the release's age", () => {
  it("keeps its answer when a later question fails", async () => {
    reset();
    releaseAgeNotice.mockResolvedValueOnce("3 March 2027");
    await checkReleaseAge();
    const warn = vi.spyOn(console, "warn").mockImplementation(() => {});
    releaseAgeNotice.mockRejectedValueOnce(new Error("no"));
    await checkReleaseAge();
    const warnings = warn.mock.calls.length;
    warn.mockRestore();
    expect(warnings).toBe(1);
    expect(releaseAge.date).toBe("3 March 2027");
    expect(ui.reminders.Settings).toEqual(VERSION);
  });

  it("takes its dot away when the clock is set right", async () => {
    reset();
    releaseAgeNotice.mockResolvedValueOnce("3 March 2027");
    await checkReleaseAge();
    expect(ui.reminders.Settings).toEqual(VERSION);
    await checkReleaseAge();
    expect(releaseAge.date).toBeNull();
    expect(ui.reminders.Settings).toBeUndefined();
  });

  it("is asked at the start and again while the app stays open", async () => {
    reset();
    vi.useFakeTimers();
    initReleaseAge();
    // A second call starts no second timer.
    initReleaseAge();
    await vi.advanceTimersByTimeAsync(0);
    expect(releaseAgeNotice).toHaveBeenCalledTimes(1);
    expect(ui.reminders.Settings).toBeUndefined();
    releaseAgeNotice.mockResolvedValue("3 March 2027");
    await vi.advanceTimersByTimeAsync(6 * 60 * 60 * 1000);
    vi.useRealTimers();
    expect(releaseAgeNotice).toHaveBeenCalledTimes(2);
    expect(releaseAge.date).toBe("3 March 2027");
    expect(ui.reminders.Settings).toEqual(VERSION);
  });
});
