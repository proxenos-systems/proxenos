// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// The shell's half of the daemon refresh, with the Tauri invoke layer mocked:
// the offer shows as a dot on Settings, and a refresh ends connected to the
// new daemon, not on the old one's version.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { ProxdRefreshState } from "../src/lib/ipc";

const ipc = vi.hoisted(() => ({
  launchAgentSet: vi.fn(),
  launchAgentStatus: vi.fn(),
  proxdRefresh: vi.fn(),
  proxdRefreshStatus: vi.fn(),
}));
const daemonMock = vi.hoisted(() => ({
  daemon: { status: { connected: true, session_id: "s1", daemon_version: "0.31.1" } },
  connect: vi.fn(async () => {}),
  refresh: vi.fn(async () => {}),
}));
vi.mock("../src/lib/ipc", () => ({
  ...ipc,
  isAppError: (e: object) => "code" in e,
  describeError: (e: { message?: string }) => e.message ?? String(e),
}));
vi.mock("../src/lib/daemon.svelte", () => daemonMock);

const { checkRefresh, proxdRefresh, readLoginItem, refreshDaemon, sessionChanged, setLoginItem } =
  await import("../src/lib/proxdRefresh.svelte");
const { ui } = await import("../src/lib/ui.svelte");

/** The app core's answer for a bundle at 0.31.2. */
function answer(running: string | null | undefined): ProxdRefreshState {
  return {
    running_version: running ?? null,
    resolved_version: "0.31.2",
    external: false,
    refresh_available: running === "0.31.1",
  };
}
const status = (connected: boolean, version: string | null) =>
  ({ connected, session_id: connected ? version : null, daemon_version: version }) as never;

beforeEach(() => {
  vi.useFakeTimers();
  daemonMock.daemon.status = status(true, "0.31.1");
  daemonMock.connect.mockReset();
  daemonMock.refresh.mockReset();
  ipc.launchAgentSet.mockReset().mockResolvedValue({ registered: false });
  ipc.launchAgentStatus.mockReset().mockResolvedValue({ running: true });
  ipc.proxdRefresh.mockReset().mockResolvedValue({ running: false });
  ipc.proxdRefreshStatus.mockReset().mockImplementation(async (v) => answer(v));
  proxdRefresh.error = null;
  proxdRefresh.switchError = null;
  proxdRefresh.loginItem = null;
  sessionChanged();
});
afterEach(() => vi.useRealTimers());

describe("the offer", () => {
  it("puts a dot on Settings, and takes it away with the offer", async () => {
    await checkRefresh();
    expect(proxdRefresh.state?.refresh_available).toBe(true);
    expect(ui.reminders.Settings).toEqual({
      fill: "filled",
      label: "The daemon is older than this app",
    });
    daemonMock.daemon.status = status(true, "0.31.2");
    await checkRefresh();
    expect(ui.reminders.Settings).toBeUndefined();
  });

  it("goes when the question fails", async () => {
    await checkRefresh();
    ipc.proxdRefreshStatus.mockRejectedValue({ message: "no" });
    await checkRefresh();
    expect(proxdRefresh.state).toBeNull();
    expect(ui.reminders.Settings).toBeUndefined();
  });

  it("keeps the newest question's answer when an older one comes late", async () => {
    let late: (s: ProxdRefreshState) => void = () => {};
    ipc.proxdRefreshStatus.mockReturnValueOnce(new Promise((r) => (late = r)));
    const first = checkRefresh();
    daemonMock.daemon.status = status(true, "0.31.2");
    await checkRefresh();
    late(answer("0.31.1"));
    await first;
    expect(proxdRefresh.state?.running_version).toBe("0.31.2");
    expect(ui.reminders.Settings).toBeUndefined();
  });
});

describe("a refresh", () => {
  it("connects to the new daemon and asks again", async () => {
    await checkRefresh();
    let tries = 0;
    daemonMock.connect.mockImplementation(async () => {
      tries += 1;
      daemonMock.daemon.status = tries < 3 ? status(false, null) : status(true, "0.31.2");
    });
    const done = refreshDaemon();
    expect(proxdRefresh.busy).toBe(true);
    await vi.runAllTimersAsync();
    await done;
    expect(proxdRefresh.loginItem).toEqual({ running: true });
    expect(tries).toBe(3);
    expect(proxdRefresh.busy).toBe(false);
    expect(proxdRefresh.error).toBeNull();
    expect(proxdRefresh.state?.refresh_available).toBe(false);
    expect(ui.reminders.Settings).toBeUndefined();
  });

  it("leaves the login item as it is at the end", async () => {
    // The switch is turned off while the app waits for the new daemon.
    daemonMock.connect.mockImplementation(async () => {
      ipc.launchAgentStatus.mockResolvedValue({ registered: false });
    });
    const done = refreshDaemon();
    await vi.runAllTimersAsync();
    await done;
    expect(proxdRefresh.loginItem).toEqual({ registered: false });
  });

  it("does not ask to reconnect when the switch was turned off meanwhile", async () => {
    daemonMock.connect.mockImplementation(async () => {
      daemonMock.daemon.status = status(false, null);
    });
    const done = refreshDaemon();
    await vi.advanceTimersByTimeAsync(1500);
    await setLoginItem(false);
    expect(proxdRefresh.busy).toBe(true);
    await vi.runAllTimersAsync();
    await done;
    expect(daemonMock.daemon.status).toEqual(status(false, null));
    expect(proxdRefresh.error).toBeNull();

    // Turned on again, there is one to connect to.
    const again = refreshDaemon();
    await vi.advanceTimersByTimeAsync(1500);
    await setLoginItem(false);
    await setLoginItem(true);
    await vi.runAllTimersAsync();
    await again;
    expect(proxdRefresh.error).toContain("could not connect to it yet");
  });

  it("keeps its offer while the session comes and goes", async () => {
    await checkRefresh();
    daemonMock.connect.mockImplementation(async () => {
      daemonMock.daemon.status = status(false, null);
      sessionChanged();
      expect(proxdRefresh.state?.refresh_available).toBe(true);
    });
    const done = refreshDaemon();
    await vi.advanceTimersByTimeAsync(3000);
    expect(proxdRefresh.busy).toBe(true);
    expect(proxdRefresh.state?.refresh_available).toBe(true);
    await vi.runAllTimersAsync();
    await done;
    expect(proxdRefresh.state?.refresh_available).toBe(false);
  });

  it("that failed is no longer spoken of once a daemon is connected", async () => {
    proxdRefresh.error = "the daemon is not running now";
    daemonMock.daemon.status = status(false, null);
    sessionChanged();
    expect(proxdRefresh.error).toBe("the daemon is not running now");
    daemonMock.daemon.status = status(true, "0.31.2");
    sessionChanged();
    expect(proxdRefresh.error).toBeNull();
  });

  it("that failed is still spoken of when the same session is read again", async () => {
    // The old daemon was started again, and the refresh connected to it.
    ipc.proxdRefresh.mockRejectedValue({ code: "io", message: "copy: no space" });
    daemonMock.refresh.mockImplementation(async () => {
      daemonMock.daemon.status = status(false, null);
    });
    daemonMock.connect.mockImplementation(async () => {
      daemonMock.daemon.status = status(true, "0.31.1");
      sessionChanged();
    });
    const done = refreshDaemon();
    await vi.runAllTimersAsync();
    await done;
    sessionChanged();
    expect(proxdRefresh.error).toBe("copy: no space");
  });

  it("says so when the new daemon does not answer in time", async () => {
    daemonMock.connect.mockImplementation(async () => {
      daemonMock.daemon.status = status(false, null);
    });
    const done = refreshDaemon();
    await vi.runAllTimersAsync();
    await done;
    expect(daemonMock.connect).toHaveBeenCalledTimes(8);
    expect(proxdRefresh.error).toContain("could not connect to it yet");
    expect(proxdRefresh.busy).toBe(false);
  });

  it("that is refused keeps the connection and shows why", async () => {
    ipc.proxdRefresh.mockRejectedValue({ code: "unavailable", message: "refresh skipped: busy" });
    await refreshDaemon();
    expect(daemonMock.refresh).not.toHaveBeenCalled();
    expect(daemonMock.connect).not.toHaveBeenCalled();
    expect(proxdRefresh.error).toBe("refresh skipped: busy");
    expect(proxdRefresh.state?.refresh_available).toBe(true);
  });

  it("that fails half way does not leave the app on the dead session", async () => {
    // The old daemon was started again: the app connects to it.
    const failed = { code: "io", message: "copy: no space" };
    ipc.proxdRefresh.mockRejectedValue(failed);
    daemonMock.refresh.mockImplementation(async () => {
      daemonMock.daemon.status = status(false, null);
    });
    daemonMock.connect.mockImplementation(async () => {
      daemonMock.daemon.status = status(true, "0.31.1");
    });
    let done = refreshDaemon();
    await vi.runAllTimersAsync();
    await done;
    expect(daemonMock.connect).toHaveBeenCalledTimes(1);
    expect(proxdRefresh.error).toBe("copy: no space");
    expect(proxdRefresh.state?.refresh_available).toBe(true);

    // None runs: the app says so, in the offer and in the login item too.
    daemonMock.connect.mockReset();
    ipc.launchAgentStatus.mockResolvedValue({ running: false });
    done = refreshDaemon();
    await vi.runAllTimersAsync();
    await done;
    expect(daemonMock.daemon.status).toEqual(status(false, null));
    expect(proxdRefresh.state?.refresh_available).toBe(false);
    expect(proxdRefresh.loginItem).toEqual({ running: false });
  });

  it("that fails before anything stopped keeps the session", async () => {
    ipc.proxdRefresh.mockRejectedValue({ code: "io", message: "write plist: denied" });
    await refreshDaemon();
    expect(daemonMock.refresh).toHaveBeenCalledTimes(1);
    expect(daemonMock.connect).not.toHaveBeenCalled();
  });

  it("keeps the login item's last answer when it cannot be read", async () => {
    await readLoginItem();
    ipc.launchAgentStatus.mockRejectedValue({ message: "no" });
    await readLoginItem();
    expect(proxdRefresh.loginItem).toEqual({ running: true });
  });
});

describe("the switch", () => {
  it("is not undone by an older read that answers late", async () => {
    let late: (s: object) => void = () => {};
    ipc.launchAgentStatus.mockReturnValueOnce(new Promise((r) => (late = r)));
    const read = readLoginItem();
    await setLoginItem(false);
    late({ registered: true });
    await read;
    expect(proxdRefresh.loginItem).toEqual({ registered: false });
  });

  it("is busy until its use ends, for a pane opened meanwhile too", async () => {
    let end: (s: object) => void = () => {};
    ipc.launchAgentSet.mockReturnValueOnce(new Promise((r) => (end = r)));
    const use = setLoginItem(false);
    expect(proxdRefresh.switchBusy).toBe(true);
    end({ registered: false });
    await use;
    expect(proxdRefresh.switchBusy).toBe(false);

    ipc.launchAgentSet.mockRejectedValue({ code: "io", message: "no" });
    await setLoginItem(true);
    expect(proxdRefresh.switchBusy).toBe(false);
  });

  it("takes the offer away with the daemon that it stopped", async () => {
    await checkRefresh();
    expect(proxdRefresh.state?.refresh_available).toBe(true);
    daemonMock.refresh.mockImplementation(async () => {
      daemonMock.daemon.status = status(false, null);
    });
    await setLoginItem(false);
    await vi.runAllTimersAsync();
    expect(proxdRefresh.state?.refresh_available).toBe(false);
    expect(ui.reminders.Settings).toBeUndefined();
  });

  it("that failed says so, and shows the login item as it is now", async () => {
    await readLoginItem();
    const failed = { code: "io", message: "launchctl bootstrap: the daemon is not running now" };
    ipc.launchAgentSet.mockRejectedValue(failed);
    ipc.launchAgentStatus.mockResolvedValue({ running: false });
    await setLoginItem(true);
    await vi.runAllTimersAsync();
    expect(proxdRefresh.switchError).toBe(failed.message);
    expect(proxdRefresh.loginItem).toEqual({ running: false });

    // Until a daemon answers again.
    daemonMock.daemon.status = status(true, "0.31.2");
    sessionChanged();
    expect(proxdRefresh.switchError).toBeNull();
  });

  it("refused during a refresh says so no longer than the refresh runs", async () => {
    let end: (s: object) => void = () => {};
    ipc.proxdRefresh.mockReturnValue(new Promise((r) => (end = r)));
    ipc.launchAgentSet.mockRejectedValue({ code: "unavailable", message: "in progress" });
    const done = refreshDaemon();
    await setLoginItem(false);
    expect(proxdRefresh.switchError).toBe("in progress");
    end({ running: true });
    await vi.runAllTimersAsync();
    await done;
    expect(proxdRefresh.switchError).toBeNull();
  });
});
