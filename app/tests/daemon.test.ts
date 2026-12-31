// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Why the last attempt to connect failed, which is all that Setup knows of a
// daemon it is not connected to. The Tauri layer is mocked.

import { expect, it, vi } from "vitest";

const ipc = vi.hoisted(() => ({
  daemonCapabilities: vi.fn(async () => []),
  daemonConnect: vi.fn(),
  daemonDisconnect: vi.fn(),
  daemonSocketTaken: vi.fn(),
  daemonStatus: vi.fn(),
}));
const events = vi.hoisted(() => ({ dropped: (_: { payload: string }) => {} }));
vi.mock("../src/lib/ipc", async (original) => {
  const { describeError, isAppError } = await original<typeof import("../src/lib/ipc")>();
  return { ...ipc, describeError, isAppError };
});
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (_: string, on: typeof events.dropped) => {
    events.dropped = on;
  },
}));

const {
  OTHER_DAEMON,
  connect,
  connectAtOpen,
  daemon,
  disconnect,
  forgetAttempt,
  initDaemonEvents,
  refresh,
} = await import("../src/lib/daemon.svelte");

const up = { connected: true, session_id: "s1" };
const down = { connected: false, session_id: null };
const nobody = { code: "not_running", message: "no daemon" };
const refused = { code: "io", message: "refused" };

/** Every test starts connected. A function and not a hook, so that a fault
 * run shows which assertion failed. */
async function connected() {
  ipc.daemonConnect.mockReset().mockResolvedValue(up);
  ipc.daemonDisconnect.mockReset().mockResolvedValue(down);
  ipc.daemonStatus.mockReset().mockResolvedValue(down);
  ipc.daemonSocketTaken.mockReset().mockResolvedValue(false);
  await connect();
}

it("knows of a failed attempt until one succeeds", async () => {
  await connected();
  expect(daemon.connectFailure).toBe(null);
  ipc.daemonConnect.mockRejectedValueOnce(nobody);
  await connect();
  const failure = { nobody: true, error: "no daemon (not_running)" };
  expect([daemon.status.connected, daemon.connectFailure]).toEqual([false, failure]);
  // Reading the status is no attempt.
  await refresh();
  expect(daemon.connectFailure).toEqual(failure);
  await connect();
  expect([daemon.status.connected, daemon.connectFailure]).toEqual([true, null]);
});

it("tells a daemon that refuses from no daemon", async () => {
  await connected();
  ipc.daemonConnect.mockRejectedValueOnce(refused);
  await connect();
  expect(daemon.connectFailure).toEqual({ nobody: false, error: "refused (io)" });
  expect(ipc.daemonSocketTaken).not.toHaveBeenCalled();
});

it("starts nothing beside another daemon of this user", async () => {
  await connected();
  ipc.daemonConnect.mockRejectedValueOnce(nobody);
  ipc.daemonSocketTaken.mockResolvedValueOnce(true);
  await connect();
  expect(daemon.connectFailure).toEqual({ nobody: false, error: OTHER_DAEMON });
  expect(daemon.error).toBe(
    "Another Proxenos daemon of yours is running, with a different state folder. Stop it first, or enter its folder in Settings.",
  );
});

it("starts nothing when it cannot ask whether another daemon runs", async () => {
  await connected();
  ipc.daemonConnect.mockRejectedValueOnce(nobody);
  ipc.daemonSocketTaken.mockRejectedValueOnce(refused);
  await connect();
  expect(daemon.connectFailure).toEqual({ nobody: false, error: "refused (io)" });
});

it("shows no error as the app opens where no daemon is, and any other one", async () => {
  await connected();
  ipc.daemonConnect.mockRejectedValueOnce(nobody);
  await connectAtOpen();
  expect([daemon.error, daemon.connectFailure?.nobody]).toEqual([null, true]);
  ipc.daemonConnect.mockRejectedValueOnce(refused);
  await connectAtOpen();
  expect([daemon.error, daemon.connectFailure?.nobody]).toEqual(["refused (io)", false]);
});

it("forgets an attempt that was made with another state folder", async () => {
  await connected();
  ipc.daemonConnect.mockRejectedValueOnce(refused);
  await connect();
  expect([daemon.error, daemon.connectFailure?.error]).toEqual(["refused (io)", "refused (io)"]);
  forgetAttempt();
  expect([daemon.error, daemon.connectFailure]).toEqual([null, null]);
});

it("forgets a failed attempt once it is connected again without one", async () => {
  await connected();
  ipc.daemonConnect.mockRejectedValueOnce(refused);
  await connect();
  // The app core kept the session of the daemon before.
  ipc.daemonStatus.mockResolvedValueOnce(up);
  await refresh();
  expect([daemon.status.connected, daemon.connectFailure]).toEqual([true, null]);
  await disconnect();
  expect([daemon.status.connected, daemon.connectFailure]).toEqual([false, null]);
});

it("does not take a disconnect or a dropped session for a failed attempt", async () => {
  await connected();
  await disconnect();
  expect([daemon.status.connected, daemon.connectFailure]).toEqual([false, null]);
  await connect();
  await initDaemonEvents();
  events.dropped({ payload: "s1" });
  expect([daemon.status.connected, daemon.connectFailure]).toEqual([false, null]);
});
