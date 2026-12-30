// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Whether the last attempt to connect failed, which is all that Setup knows
// of a daemon it is not connected to. The Tauri layer is mocked.

import { expect, it, vi } from "vitest";

const ipc = vi.hoisted(() => ({
  daemonCapabilities: vi.fn(async () => []),
  daemonConnect: vi.fn(),
  daemonDisconnect: vi.fn(),
  daemonStatus: vi.fn(),
}));
const events = vi.hoisted(() => ({ dropped: (_: { payload: string }) => {} }));
vi.mock("../src/lib/ipc", () => ({ ...ipc, describeError: (e: Error) => e.message }));
vi.mock("@tauri-apps/api/event", () => ({
  listen: async (_: string, on: typeof events.dropped) => {
    events.dropped = on;
  },
}));

const { connect, connectAtOpen, daemon, disconnect, forgetAttempt, initDaemonEvents, refresh } =
  await import("../src/lib/daemon.svelte");

const up = { connected: true, session_id: "s1" };
const down = { connected: false, session_id: null };

/** Every test starts connected. A function and not a hook, so that a fault
 * run shows which assertion failed. */
async function connected() {
  ipc.daemonConnect.mockReset().mockResolvedValue(up);
  ipc.daemonDisconnect.mockReset().mockResolvedValue(down);
  ipc.daemonStatus.mockReset().mockResolvedValue(down);
  await connect();
}

it("knows of a failed attempt until one succeeds", async () => {
  await connected();
  expect(daemon.connectFailed).toBe(false);
  ipc.daemonConnect.mockRejectedValueOnce(new Error("no daemon"));
  await connect();
  expect([daemon.status.connected, daemon.connectFailed]).toEqual([false, true]);
  // Reading the status is no attempt.
  await refresh();
  expect(daemon.connectFailed).toBe(true);
  await connect();
  expect([daemon.status.connected, daemon.connectFailed]).toEqual([true, false]);
});

it("knows of the failed attempt as the app opens, though it shows no error", async () => {
  await connected();
  ipc.daemonConnect.mockRejectedValueOnce(new Error("no daemon"));
  await connectAtOpen();
  expect([daemon.error, daemon.connectFailed]).toEqual([null, true]);
});

it("forgets an attempt that was made with another state folder", async () => {
  await connected();
  ipc.daemonConnect.mockRejectedValueOnce(new Error("no daemon"));
  await connect();
  expect([daemon.error, daemon.connectFailed]).toEqual(["no daemon", true]);
  forgetAttempt();
  expect([daemon.error, daemon.connectFailed]).toEqual([null, false]);
});

it("does not take a disconnect or a dropped session for a failed attempt", async () => {
  await connected();
  await disconnect();
  expect([daemon.status.connected, daemon.connectFailed]).toEqual([false, false]);
  await connect();
  await initDaemonEvents();
  events.dropped({ payload: "s1" });
  expect([daemon.status.connected, daemon.connectFailed]).toEqual([false, false]);
});
