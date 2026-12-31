// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

import { expect, it, vi } from "vitest";

const ipc = vi.hoisted(() => ({
  recipeLaunchMemoryCheck: vi.fn(),
  recipeLaunchSubmit: vi.fn(),
  prefsSetWorkspace: vi.fn(),
  describeError: (e: unknown) => String(e),
}));
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}) }));
const openTerminal = vi.hoisted(() => vi.fn());
vi.mock("../src/lib/ipc", () => ipc);
vi.mock("../src/lib/attach.svelte", () => ({ openTerminal }));
const { checkAndLaunch, launch, showTerminal } = await import("../src/lib/launch");
const { daemon } = await import("../src/lib/daemon.svelte");
const { jobs } = await import("../src/lib/jobs.svelte");
const { errors } = await import("../src/lib/launchErrors.svelte");
const { ui } = await import("../src/lib/ui.svelte");

const recipe = { id: "r1", name: "pi", entrypoint: ["pi"], limits: { memory_bytes: 4 } } as never;
const mounts = [{ role: "workspace", host_path: "/w" }];

function connected(session: string | null): void {
  daemon.status = { ...daemon.status, connected: session !== null, session_id: session };
}

/** Nothing launched yet, and an app core that says yes to everything. */
function fresh(): void {
  jobs.launchingRecipe = {};
  connected("one");
  errors.startAfresh();
  ipc.recipeLaunchMemoryCheck.mockReset().mockResolvedValue(null);
  ipc.recipeLaunchSubmit.mockReset().mockResolvedValue("j1");
  ipc.prefsSetWorkspace.mockReset().mockResolvedValue(undefined);
}

/** A press in a dialog that a test can close. */
function pressed(remember: string | null = "/w") {
  const dialog = { open: true };
  const open = () => dialog.open;
  return { dialog, press: { recipe, mounts, remember, thenAttach: true, session: "one", open } };
}
const program = () => jobs.launchingRecipe["j1"]?.attach;

it("launches with its folder, remembers it, and keeps the program to open", async () => {
  fresh();
  expect(await checkAndLaunch(pressed().press)).toEqual({});
  expect(ipc.recipeLaunchSubmit).toHaveBeenCalledExactlyOnceWith("r1", mounts);
  expect(ipc.prefsSetWorkspace).toHaveBeenCalledExactlyOnceWith("r1", "/w");
  expect(program()).toEqual(["pi"]);
});

it("launches nothing when the dialog is closed while the memory is checked", async () => {
  fresh();
  for (const over of [null, { total_bytes: 9 }]) {
    const { dialog, press } = pressed();
    ipc.recipeLaunchMemoryCheck.mockImplementation(async () => {
      dialog.open = false;
      return over;
    });
    expect(await checkAndLaunch(press)).toEqual({});
  }
  expect(ipc.recipeLaunchSubmit).not.toHaveBeenCalled();
});

it("says that it launched nothing when the connection ends while the memory is checked", async () => {
  // No daemon answers any more, or another one does.
  for (const now of [null, "two"]) {
    fresh();
    const { dialog, press } = pressed();
    ipc.recipeLaunchMemoryCheck.mockImplementation(async () => {
      connected(now);
      dialog.open = false;
      throw "daemon closed the connection";
    });
    const error = "the connection ended before it was sent";
    expect(await checkAndLaunch(press)).toEqual({ error });
    expect(ipc.recipeLaunchSubmit).not.toHaveBeenCalled();
  }
});

it("shows a launch as running, no more, when the dialog is closed while the daemon is asked", async () => {
  fresh();
  const { dialog, press } = pressed();
  ipc.recipeLaunchSubmit.mockImplementation(async () => {
    dialog.open = false;
    return "j1";
  });
  await launch(press);
  expect(jobs.launchingRecipe["j1"]).toMatchObject({ recipeId: "r1", name: "pi", attach: null });
  expect(ipc.prefsSetWorkspace).not.toHaveBeenCalled();
});

it("a launch belongs to the session it was pressed in, and has no row in another one", async () => {
  // While the daemon is asked: nothing, a connection that is lost, another daemon.
  for (const [now, tracked] of [["one", true], [null, true], ["two", false]] as const) {
    fresh();
    errors.page = "sandbox not found";
    ipc.recipeLaunchSubmit.mockImplementation(async () => {
      connected(now);
      return "j1";
    });
    expect(await launch(pressed().press)).toEqual(tracked ? {} : { elsewhere: true });
    expect(jobs.launchingRecipe["j1"]?.session).toBe(tracked ? "one" : undefined);
    expect(errors.page).toBe(tracked ? null : "sandbox not found");
    expect(ipc.prefsSetWorkspace).toHaveBeenCalledTimes(tracked ? 1 : 0);
  }
});

it("asks before it goes over the memory budget, and launches when the check fails", async () => {
  fresh();
  const over = { total_bytes: 9 };
  ipc.recipeLaunchMemoryCheck.mockResolvedValue(over);
  expect(await checkAndLaunch(pressed().press)).toEqual({ over });
  expect(ipc.recipeLaunchSubmit).not.toHaveBeenCalled();
  ipc.recipeLaunchMemoryCheck.mockRejectedValue("no answer");
  expect(await checkAndLaunch(pressed().press)).toEqual({});
  expect(ipc.recipeLaunchSubmit).toHaveBeenCalledOnce();
});

it("leaves the page's lines as they are when it is refused, also two at once", async () => {
  fresh();
  errors.page = "sandbox not found";
  errors.attachFailed("s1", "pi", "sandbox not found");
  ipc.recipeLaunchSubmit.mockRejectedValue("not connected");
  const error = "not connected";
  const two = [launch(pressed().press), launch(pressed().press)];
  expect(await Promise.all(two)).toEqual([{ error }, { error }]);
  expect(errors.page).toBe("sandbox not found");
  expect(errors.launch.map((r) => r.sandbox)).toEqual(["s1"]);
  expect(jobs.launchingRecipe).toEqual({});
});

it("takes the lines from before its press away once it has begun, and none that came since", async () => {
  // It waits twice: while the memory is checked, and while the daemon is asked.
  for (const wait of [ipc.recipeLaunchMemoryCheck, ipc.recipeLaunchSubmit]) {
    fresh();
    errors.page = "sandbox not found";
    errors.attachFailed("s1", "pi", "sandbox not found");
    errors.workspaceNotSaved("pi", false, "the disk is full");
    let during: string | null = null;
    wait.mockImplementation(async () => {
      during = errors.page;
      // The same words again: a new line all the same.
      errors.workspaceNotSaved("pi", false, "the disk is full");
      return wait === ipc.recipeLaunchSubmit ? "j1" : null;
    });
    expect(await checkAndLaunch(pressed().press)).toEqual({});
    expect(during).toBe("sandbox not found");
    expect(errors.page).toBe(null);
    expect(errors.launch.map((r) => r.sandbox)).toEqual([undefined]);
  }
});

it("brings no line back when it is refused after the person pressed Refresh", async () => {
  fresh();
  errors.page = "sandbox not found";
  errors.attachFailed("s1", "pi", "sandbox not found");
  ipc.recipeLaunchSubmit.mockImplementation(async () => {
    errors.startAfresh();
    throw "not connected";
  });
  expect(await launch(pressed().press)).toEqual({ error: "not connected" });
  expect(errors.page).toBe(null);
  expect(errors.launch).toEqual([]);
});

it("leaves the remembered folder alone unless one was chosen or cleared, and says what was not saved", async () => {
  fresh();
  await launch({ ...pressed().press, remember: undefined });
  expect(ipc.prefsSetWorkspace).not.toHaveBeenCalled();
  ipc.prefsSetWorkspace.mockRejectedValue("the disk is full");
  await launch(pressed(null).press);
  await vi.waitFor(() =>
    expect(errors.launch.map((r) => r.text)).toEqual([
      "pi: the workspace folder was not forgotten: the disk is full",
    ]),
  );
});

it("goes to the terminal it opened, unless the person has begun something else meanwhile", async () => {
  const pi = { sandboxId: "s1", title: "pi", argv: ["pi"] };
  const cases = [
    { goes: "Sandboxes", dialog: false, shows: "Terminal" },
    { goes: "Sandboxes", dialog: true, shows: "Sandboxes" },
    { goes: "Pools", dialog: false, shows: "Pools" },
  ] as const;
  for (const { goes, dialog, shows } of cases) {
    let open = false;
    ui.active = "Sandboxes";
    openTerminal.mockReset().mockImplementation(async () => {
      ui.active = goes;
      open = dialog;
    });
    const page = { dialogOpen: () => open, reload: async () => {} };
    expect(await showTerminal(pi, page)).toBe(true);
    expect(ui.active).toBe(shows);
    expect(openTerminal).toHaveBeenCalledExactlyOnceWith("s1", "pi", ["pi"]);
  }
  await showTerminal({ ...pi, argv: [] }, { dialogOpen: () => true, reload: async () => {} });
  expect(openTerminal).toHaveBeenLastCalledWith("s1", "pi", ["/bin/sh"]);
});

it("reads the list before it says why a terminal did not open, and stays on the page", async () => {
  fresh();
  ui.active = "Sandboxes";
  openTerminal.mockReset().mockRejectedValue("sandbox not found");
  let before = -1;
  const reload = async () => {
    before = errors.launch.length;
  };
  const pi = { sandboxId: "s1", title: "pi", argv: [] };
  expect(await showTerminal(pi, { dialogOpen: () => false, reload })).toBe(false);
  expect(before).toBe(0);
  expect(errors.withoutRow([])).toEqual(["pi: attach failed: sandbox not found"]);
  expect(ui.active).toBe("Sandboxes");
});
