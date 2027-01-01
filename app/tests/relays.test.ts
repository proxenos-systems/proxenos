// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// The relay workflow's state machine (release-readiness T4 E): the PRD's
// pinned sequences that involve writes, restarts and connections, with the
// Tauri invoke layer mocked.

import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import type { FleetSelectionStatus, MeshStatusView } from "../src/lib/ipc";

const ipc = vi.hoisted(() => ({
  fleetSelectionSet: vi.fn(),
  fleetSelectionStatus: vi.fn(),
  fleetStatus: vi.fn(),
  launchAgentStatus: vi.fn(),
  proxdRestart: vi.fn(),
  sandboxesList: vi.fn(),
  closeGuardSet: vi.fn(async (_armed: boolean) => {}),
  closeGuardRelease: vi.fn(async () => {}),
}));
const daemonMock = vi.hoisted(() => ({
  daemon: { status: { connected: true, session_id: "s1" } as { connected: boolean; session_id: string | null } },
  connect: vi.fn(async () => {}),
}));

vi.mock("../src/lib/ipc", () => ({
  ...ipc,
  isAppError: (e: unknown) =>
    typeof e === "object" && e !== null && typeof (e as { code?: unknown }).code === "string",
}));
vi.mock("../src/lib/daemon.svelte", () => daemonMock);
vi.mock("@tauri-apps/api/event", () => ({ listen: vi.fn(async () => () => {}) }));

const R = await import("../src/lib/relays.svelte");
const { relays, relayView } = R;

const PATH = "/state/config.toml";

function mesh(over: Partial<MeshStatusView["relays"]> = {}): MeshStatusView {
  return {
    enabled: true,
    device_uuid: null,
    endpoint_id: "",
    installed_epoch: 1,
    local_capability_pubkey: "",
    seat_words: null,
    key_binding: null,
    members: [],
    peers: [],
    coordinator: {} as MeshStatusView["coordinator"],
    last_host_resume: null,
    relays: {
      authorized: [
        { name: "fsn1", url: "https://relay.fsn1.example", region: null },
        { name: "beta", url: "https://relay.beta.example", region: null },
      ] as MeshStatusView["relays"]["authorized"],
      selection: null,
      effective: [],
      bootstrap_active: false,
      staged_rebind: false,
      bootstrap: [],
      ...over,
    },
  };
}

function saved(selection: string[] | null, revision = "r1", path = PATH): FleetSelectionStatus {
  return {
    config_path: path,
    default_state_dir: true,
    mesh_present: true,
    selection,
    parse_error: null,
    revision,
  };
}

function reset() {
  daemonMock.daemon.status = { connected: true, session_id: "s1" };
  Object.assign(relays, {
    sessionId: "s1",
    status: mesh(),
    echoFresh: true,
    saved: saved(null),
    savedError: null,
    savedRefusal: null,
    draft: null,
    conflict: false,
    busy: null,
    outcome: null,
    launchAgent: { available: true, enabled: true, loaded: true, running: true } as never,
    confirm: null,
    closePrompt: false,
    closeError: null,
  });
  for (const f of Object.values(ipc)) f.mockReset();
  ipc.closeGuardRelease.mockResolvedValue(undefined);
  ipc.closeGuardSet.mockResolvedValue(undefined);
  ipc.launchAgentStatus.mockResolvedValue({ running: true });
  daemonMock.connect.mockReset();
}

beforeEach(reset);
afterEach(() => vi.useRealTimers());

describe("drafting writes nothing", () => {
  it("toggles stage a draft scoped to the session and file", () => {
    R.toggle("beta", false);
    expect(relays.draft).toEqual({
      selection: ["fsn1"],
      sessionId: "s1",
      configPath: PATH,
      revision: "r1",
    });
    expect(ipc.fleetSelectionSet).not.toHaveBeenCalled();
    expect(relayView().reminder?.fill).toBe("hollow");
    // Back to the saved selection: no draft left.
    R.toggle("beta", true);
    expect(relays.draft).toBeNull();
  });

  it("stages the removal of an unknown name instead of writing it", () => {
    relays.saved = saved(["fsn1", "ghost"]);
    R.removeUnknown("ghost");
    expect(relays.draft?.selection).toEqual(["fsn1"]);
    expect(ipc.fleetSelectionSet).not.toHaveBeenCalled();
  });
});

describe("Save, restart later", () => {
  it("writes the draft against the reviewed revision and clears only the draft", async () => {
    R.toggle("beta", false);
    ipc.fleetSelectionSet.mockResolvedValue(saved(["fsn1"], "r2"));
    expect(await R.saveOnly()).toBe(true);
    expect(ipc.fleetSelectionSet).toHaveBeenCalledWith(["fsn1"], expect.objectContaining({ revision: "r1", config_path: PATH }));
    expect(relays.draft).toBeNull();
    // S now differs from R: saved pending, filled dot.
    expect(relayView().savedPending).toBe(true);
    expect(relayView().reminder?.fill).toBe("filled");
  });

  it("a failed write keeps the draft and names the failure", async () => {
    R.toggle("beta", false);
    ipc.fleetSelectionSet.mockRejectedValue({ code: "io", message: "disk full" });
    expect(await R.saveOnly()).toBe(false);
    expect(relays.draft?.selection).toEqual(["fsn1"]);
    expect(relays.outcome).toEqual({ tone: "err", text: "Saving failed: disk full" });
  });

  it("a conflict keeps the draft, blocks saving, and Reload and review re-baselines", async () => {
    R.toggle("beta", false);
    ipc.fleetSelectionSet.mockRejectedValue({ code: "conflict", message: "changed" });
    await R.saveOnly();
    expect(relays.conflict).toBe(true);
    expect(relays.draft?.selection).toEqual(["fsn1"]);
    expect(relayView().canWrite).toBe(false);
    expect(relays.outcome?.text).toBe("File changed — review the current selection before saving.");
    // Another window saved [] meanwhile.
    ipc.fleetStatus.mockResolvedValue(mesh());
    ipc.fleetSelectionStatus.mockResolvedValue(saved([], "r9"));
    await R.reloadAndReview();
    expect(relays.conflict).toBe(false);
    expect(relays.saved?.revision).toBe("r9");
    // The draft survives, now reviewed against the newer file.
    expect(relays.draft?.selection).toEqual(["fsn1"]);
    expect(relayView().draftChanges).toEqual([{ kind: "add", name: "fsn1" }]);
    expect(relayView().canWrite).toBe(true);
  });
});

describe("another writer moves the file under a draft", () => {
  it("a poll that re-reads a newer file blocks Save until the draft is reviewed", async () => {
    relays.saved = saved(["fsn1"], "r1");
    R.toggle("beta", true);
    expect(relays.draft?.revision).toBe("r1");
    // A second app process saves; this window's poll re-reads it.
    ipc.fleetSelectionStatus.mockResolvedValue(saved(["fsn1", "gamma"], "r2"));
    await R.loadSaved();
    expect(relayView().fileMoved).toBe(true);
    expect(relayView().canWrite).toBe(false);
    expect(await R.saveOnly()).toBe(false);
    expect(ipc.fleetSelectionSet).not.toHaveBeenCalled();
    // Reload and review adopts the newer file as the draft's baseline.
    ipc.fleetStatus.mockResolvedValue(mesh());
    await R.reloadAndReview();
    expect(relays.draft?.revision).toBe("r2");
    expect(relayView().canWrite).toBe(true);
    ipc.fleetSelectionSet.mockResolvedValue(saved(null, "r3"));
    await R.saveOnly();
    expect(ipc.fleetSelectionSet).toHaveBeenCalledWith(
      null,
      expect.objectContaining({ revision: "r2" }),
    );
  });
});

describe("connection changes", () => {
  it("drops a frame read under another session", () => {
    daemonMock.daemon.status = { connected: true, session_id: "s2" };
    const before = relays.status;
    R.noteReload(mesh({ selection: [] }), "s1", true);
    expect(relays.status).toBe(before);
    expect(relays.sessionId).toBe("s1");
    expect(ipc.fleetSelectionStatus).not.toHaveBeenCalled();
    // The new session's own read lands and re-reads S.
    ipc.fleetSelectionStatus.mockResolvedValue(saved(null, "r7"));
    R.noteReload(mesh({ selection: [] }), "s2", true);
    expect(relays.sessionId).toBe("s2");
    expect(relays.echoFresh).toBe(true);
    expect(ipc.fleetSelectionStatus).toHaveBeenCalledOnce();
  });

  it("a failed read of the current session marks R unavailable", () => {
    R.noteReload(mesh(), "s1", false);
    expect(relayView().echoUsable).toBe(false);
    expect(ipc.fleetSelectionStatus).not.toHaveBeenCalled();
  });

  it("make a draft stale and unsavable until reloaded", async () => {
    R.toggle("beta", false);
    R.noteEcho(mesh(), "s2", true);
    expect(relays.draft?.sessionId).toBe("s1");
    expect(relayView().stale).toBe(true);
    // The new session's file has not been read yet.
    expect(await R.saveOnly()).toBe(false);
    relays.saved = saved(null, "r1", "/other/config.toml");
    expect(relayView().canWrite).toBe(false);
    expect(ipc.fleetSelectionSet).not.toHaveBeenCalled();
  });

  it("a read that outlives its session is replaced by the new session's read", async () => {
    let finish: (v: MeshStatusView) => void = () => {};
    ipc.fleetStatus.mockReturnValueOnce(new Promise((r) => (finish = r)));
    // The new session's own read.
    ipc.fleetStatus.mockResolvedValue(mesh({ selection: ["fsn1"] }));
    ipc.fleetSelectionStatus.mockResolvedValue(saved(["fsn1"], "r5"));
    const late = R.observe();
    // The daemon restarted meanwhile.
    daemonMock.daemon.status = { connected: true, session_id: "s2" };
    finish(mesh({ selection: [] }));
    await late;
    expect(relays.sessionId).toBe("s2");
    expect(relays.status?.relays.selection).toEqual(["fsn1"]);
    expect(relays.echoFresh).toBe(true);
    expect(relays.saved?.revision).toBe("r5");
  });

  it("a failed restart whose daemon bounced anyway observes the new session", async () => {
    relays.saved = saved(["fsn1"]);
    R.requestRestart("restart");
    ipc.proxdRestart.mockRejectedValue({ code: "io", message: "launchctl timed out" });
    let finish: (v: MeshStatusView) => void = () => {};
    ipc.fleetStatus.mockReturnValueOnce(new Promise((r) => (finish = r)));
    ipc.fleetStatus.mockResolvedValue(mesh({ selection: ["fsn1"] }));
    ipc.fleetSelectionStatus.mockResolvedValue(saved(["fsn1"], "r6"));
    const done = R.proceed();
    await Promise.resolve();
    // The daemon reconnects while restart()'s own read is in flight.
    daemonMock.daemon.status = { connected: true, session_id: "s2" };
    finish(mesh());
    await done;
    expect(relays.sessionId).toBe("s2");
    expect(relays.saved?.revision).toBe("r6");
    expect(relayView().savedPending).toBe(false);
  });

  it("a plain restart's no-relay line reads the saved file, not the draft", () => {
    relays.saved = saved([]);
    R.toggle("fsn1", true);
    R.toggle("beta", true);
    expect(relayView().noRelay).toBe(false);
    R.requestRestart("restart");
    expect(relays.confirm?.noRelay).toBe(true);
  });

  it("a failed echo read marks R unavailable rather than current", () => {
    R.noteEcho(mesh(), "s1", false);
    expect(relayView().echoUsable).toBe(false);
    // Undo saved changes needs a fresh R.
    relays.saved = saved(["fsn1"]);
    expect(relayView().canUndoSaved).toBe(false);
  });

  it("a state directory that is not the daemon's is said in the refusal's words", async () => {
    const message = "The connected daemon does not use the state directory D:\\other.";
    ipc.fleetSelectionStatus.mockRejectedValueOnce({ code: "unavailable", message });
    await R.loadSaved();
    expect(relays.savedError).toBe(message);
    expect(relays.savedRefusal).toBe(message);
    ipc.fleetSelectionStatus.mockResolvedValueOnce(saved(null));
    await R.loadSaved();
    expect(relays.savedRefusal).toBeNull();
    // Any other failure keeps the page's own words.
    ipc.fleetSelectionStatus.mockRejectedValueOnce({ code: "io", message: "permission denied" });
    await R.loadSaved();
    expect(relays.savedError).toBe("permission denied");
    expect(relays.savedRefusal).toBeNull();
  });

  it("a failed file read marks S unavailable and disables writes", async () => {
    R.toggle("beta", false);
    ipc.fleetSelectionStatus.mockRejectedValue({ code: "io", message: "permission denied" });
    await R.loadSaved();
    expect(relays.savedError).toBe("permission denied");
    expect(relayView().saved).toBeUndefined();
    expect(relayView().canWrite).toBe(false);
    // The draft is retained.
    expect(relays.draft?.selection).toEqual(["fsn1"]);
  });
});

describe("restart", () => {
  it("every restart opens the cost review, and nothing reads sandboxes", async () => {
    vi.useFakeTimers();
    R.toggle("beta", false);
    ipc.fleetSelectionSet.mockResolvedValue(saved(["fsn1"], "r2"));
    ipc.proxdRestart.mockResolvedValue({});
    daemonMock.connect.mockImplementation(async () => {
      daemonMock.daemon.status = { connected: true, session_id: "s2" };
    });
    ipc.fleetStatus.mockResolvedValue(mesh({ selection: ["fsn1"] }));
    ipc.fleetSelectionStatus.mockResolvedValue(saved(["fsn1"], "r2"));
    await R.requestRestart("save-restart");
    expect(relays.confirm).not.toBeNull();
    expect(ipc.proxdRestart).not.toHaveBeenCalled();
    const done = R.proceed();
    await vi.runAllTimersAsync();
    await done;
    expect(ipc.proxdRestart).toHaveBeenCalledOnce();
    expect(ipc.sandboxesList).not.toHaveBeenCalled();
    expect(relays.outcome).toBeNull();
    expect(relayView().savedPending).toBe(false);
  });
  it("the review lists the changes and carries the no-relay consequence", async () => {
    R.toggle("beta", false);
    await R.requestRestart("save-restart");
    expect(relays.confirm).toMatchObject({
      noRelay: false,
      // The policy flip is reviewed before it is committed.
      changes: ["Stop using beta", "Future authorized relays will no longer join automatically"],
    });
    R.cancelConfirm();
    R.toggle("fsn1", false);
    await R.requestRestart("save-restart");
    expect(relays.confirm?.noRelay).toBe(true);
    expect(ipc.proxdRestart).not.toHaveBeenCalled();
  });
  it("voids a review whose basis changed before confirming", async () => {
    R.toggle("beta", false);
    await R.requestRestart("save-restart");
    relays.saved = saved(null, "r5");
    await R.proceed();
    expect(ipc.fleetSelectionSet).not.toHaveBeenCalled();
    expect(ipc.proxdRestart).not.toHaveBeenCalled();
    expect(relays.outcome?.text).toBe("The selection changed before you confirmed. Review it and try again.");
  });

  it("a failed restart with a fresh echo says saved, not applied, and offers retry", async () => {
    R.toggle("beta", false);
    ipc.fleetSelectionSet.mockResolvedValue(saved(["fsn1"], "r2"));
    ipc.proxdRestart.mockRejectedValue({ code: "io", message: "launchctl failed" });
    ipc.fleetStatus.mockResolvedValue(mesh());
    ipc.fleetSelectionStatus.mockResolvedValue(saved(["fsn1"], "r2"));
    await R.requestRestart("save-restart");
    await R.proceed();
    expect(relays.outcome).toEqual({
      tone: "err",
      text: "Saved, but restart failed. The running selection has not changed.",
      retry: "restart",
      // The daemon helper's own reason stays reachable beside the ruled line.
      detail: "launchctl failed",
    });
    expect(relays.draft).toBeNull();
    expect(relayView().savedPending).toBe(true);
  });

  it("a failed restart without a fresh echo says the running selection is unavailable", async () => {
    R.toggle("beta", false);
    ipc.fleetSelectionSet.mockResolvedValue(saved(["fsn1"], "r2"));
    ipc.proxdRestart.mockRejectedValue({ code: "io", message: "launchctl failed" });
    ipc.fleetStatus.mockRejectedValue({ code: "io", message: "broken pipe" });
    await R.requestRestart("save-restart");
    await R.proceed();
    expect(relays.outcome?.text).toBe("Saved; running selection unavailable.");
    expect(relayView().echoUsable).toBe(false);
  });

  it("a returned restart is not proof: no reconnect means unavailable", async () => {
    vi.useFakeTimers();
    relays.saved = saved(["fsn1"]);
    ipc.proxdRestart.mockResolvedValue({});
    daemonMock.connect.mockImplementation(async () => {
      daemonMock.daemon.status = { connected: false, session_id: null };
    });
    await R.requestRestart("restart");
    const done = R.proceed();
    await vi.runAllTimersAsync();
    await done;
    expect(daemonMock.connect).toHaveBeenCalledTimes(8);
    expect(relays.outcome?.text).toBe("Running selection unavailable.");
  });

  it("a double click opens one review and runs one restart", async () => {
    vi.useFakeTimers();
    relays.saved = saved(["fsn1"]);
    ipc.proxdRestart.mockResolvedValue({});
    ipc.fleetStatus.mockResolvedValue(mesh({ selection: ["fsn1"] }));
    ipc.fleetSelectionStatus.mockResolvedValue(saved(["fsn1"]));
    daemonMock.connect.mockImplementation(async () => {});
    await Promise.all([R.requestRestart("restart"), R.requestRestart("restart")]);
    const first = R.proceed();
    const second = R.proceed();
    await vi.runAllTimersAsync();
    await Promise.all([first, second]);
    expect(ipc.proxdRestart).toHaveBeenCalledOnce();
  });
  it("is not offered for a daemon the app does not manage", async () => {
    relays.saved = { ...saved(["fsn1"]), default_state_dir: false };
    expect(relayView().restartOffered).toBe(false);
    await R.requestRestart("restart");
    expect(relays.confirm).toBeNull();
    expect(ipc.sandboxesList).not.toHaveBeenCalled();
  });
});

describe("Undo saved changes", () => {
  it("writes the fresh running selection back, without a restart", async () => {
    relays.saved = saved(["fsn1"]);
    relays.status = mesh({ selection: null });
    ipc.fleetSelectionSet.mockResolvedValue(saved(null, "r2"));
    await R.undoSaved();
    expect(ipc.fleetSelectionSet).toHaveBeenCalledWith(null, expect.objectContaining({ revision: "r1" }));
    expect(ipc.proxdRestart).not.toHaveBeenCalled();
  });

  it("needs the draft resolved first", async () => {
    relays.saved = saved(["fsn1"]);
    R.toggle("beta", true);
    expect(relayView().canUndoSaved).toBe(false);
  });

  it("is absent for staged rebind alone with S = R", () => {
    relays.status = mesh({ staged_rebind: true });
    const v = relayView();
    expect(v.savedPending).toBe(false);
    expect(v.restartOwed).toBe(true);
    expect(v.canUndoSaved).toBe(false);
  });
});

describe("closing mid-draft", () => {
  it("Save is save-only; a conflict keeps the app open", async () => {
    R.toggle("beta", false);
    relays.closePrompt = true;
    ipc.fleetSelectionSet.mockRejectedValue({ code: "conflict", message: "changed" });
    await R.closeSave();
    expect(ipc.closeGuardRelease).not.toHaveBeenCalled();
    expect(relays.closePrompt).toBe(true);
    expect(relays.closeError).toBe("File changed — review the current selection before saving.");
    expect(relays.draft).not.toBeNull();
  });

  it("Save releases the close once written, without a restart", async () => {
    R.toggle("beta", false);
    relays.closePrompt = true;
    ipc.fleetSelectionSet.mockResolvedValue(saved(["fsn1"], "r2"));
    await R.closeSave();
    expect(ipc.proxdRestart).not.toHaveBeenCalled();
    expect(ipc.closeGuardRelease).toHaveBeenCalledOnce();
    expect(relays.closePrompt).toBe(false);
  });

  it("Discard drops the draft and closes; Keep editing goes to Fleet", async () => {
    R.toggle("beta", false);
    relays.closePrompt = true;
    R.closeKeepEditing();
    expect(relays.closePrompt).toBe(false);
    expect(relays.draft).not.toBeNull();
    relays.closePrompt = true;
    await R.closeDiscard();
    expect(relays.draft).toBeNull();
    expect(ipc.fleetSelectionSet).not.toHaveBeenCalled();
    expect(ipc.closeGuardRelease).toHaveBeenCalledOnce();
  });
});

describe("review-round regressions", () => {
  it("an Undo saved changes conflict leaves no sticky flag locking the editor", async () => {
    relays.saved = saved(["fsn1"]);
    expect(relayView().canUndoSaved).toBe(true);
    ipc.fleetSelectionSet.mockRejectedValue({ code: "conflict", message: "changed" });
    await R.undoSaved();
    expect(relays.outcome?.text).toBe("File changed — review the current selection before saving.");
    expect(relays.conflict).toBe(false);
    // The poll re-reads the newer file; editing and Undo work again.
    relays.saved = saved(["fsn1"], "r2");
    expect(relayView().canWrite).toBe(true);
    expect(relayView().canUndoSaved).toBe(true);
  });

  it("an Undo on a stale draft does not re-scope it past Reload and review", () => {
    relays.saved = saved(null);
    R.toggle("beta", false);
    // The daemon restarted: a new session with the same file.
    relays.sessionId = "s2";
    expect(relayView().stale).toBe(true);
    R.toggle("fsn1", false);
    expect(relays.draft?.sessionId).toBe("s1");
    expect(relayView().stale).toBe(true);
  });

  it("Retry restart with a stale echo says so instead of restarting", async () => {
    relays.saved = saved(["fsn1"]);
    relays.echoFresh = false;
    await R.requestRestart("restart");
    expect(ipc.sandboxesList).not.toHaveBeenCalled();
    expect(relays.outcome).toEqual({
      tone: "err",
      text: "Running selection unavailable.",
      retry: "observe",
    });
  });

  it("a key-absent draft is the proposal the no-relay check reads", () => {
    // Saved opts out of every relay; the draft ticks them all back.
    relays.saved = saved([]);
    R.toggle("fsn1", true);
    R.toggle("beta", true);
    expect(relays.draft?.selection).toBeNull();
    expect(relayView().noRelay).toBe(false);
  });

  it("the restart dialog words a draft change as the review slot does", async () => {
    relays.status = mesh({ selection: ["fsn1"] });
    relays.saved = saved(["beta"]);
    R.toggle("fsn1", true);
    await R.requestRestart("save-restart");
    expect(relays.confirm?.changes[0]).toBe("Keep fsn1");
  });

  it("the close prompt's Save with no draft just closes", async () => {
    relays.closePrompt = true;
    await R.closeSave();
    expect(relays.closeError).toBeNull();
    expect(ipc.closeGuardRelease).toHaveBeenCalledOnce();
    expect(ipc.fleetSelectionSet).not.toHaveBeenCalled();
  });

  it("an outcome from the old session does not survive a reconnect", () => {
    relays.outcome = { tone: "err", text: "Saving failed: disk full" };
    daemonMock.daemon.status = { connected: true, session_id: "s2" };
    R.noteReload(mesh(), "s2", true);
    expect(relays.outcome).toBeNull();
  });

  it("undoing every change after a conflict leaves the editor usable", async () => {
    R.toggle("beta", false);
    ipc.fleetSelectionSet.mockRejectedValue({ code: "conflict", message: "changed" });
    await R.saveOnly();
    expect(relays.conflict).toBe(true);
    for (const c of relayView().draftChanges) R.undoChange(c);
    expect(relays.draft).toBeNull();
    expect(relays.conflict).toBe(false);
    expect(relayView().canWrite).toBe(true);
    expect(relayView().editable).toBe(true);
  });

  it("a file read that started before a save landed does not roll S back", async () => {
    R.toggle("beta", false);
    let finish: (v: FleetSelectionStatus) => void = () => {};
    ipc.fleetSelectionStatus.mockReturnValue(new Promise((r) => (finish = r)));
    const poll = R.loadSaved();
    ipc.fleetSelectionSet.mockResolvedValue(saved(["fsn1"], "r2"));
    await R.saveOnly();
    finish(saved(null, "r1"));
    await poll;
    expect(relays.saved?.revision).toBe("r2");
    expect(relayView().savedPending).toBe(true);
  });

  it("a save that lands after a reconnect re-reads the new session's file", async () => {
    R.toggle("beta", false);
    let land: (v: FleetSelectionStatus) => void = () => {};
    ipc.fleetSelectionSet.mockReturnValue(new Promise((r) => (land = r)));
    const save = R.saveOnly();
    // Reconnect: the new session reads its file before the old write lands.
    daemonMock.daemon.status = { connected: true, session_id: "s2" };
    let finishRead: (v: FleetSelectionStatus) => void = () => {};
    ipc.fleetSelectionStatus.mockReturnValueOnce(new Promise((r) => (finishRead = r)));
    R.noteReload(mesh(), "s2", true);
    // The re-read the landed write triggers sees the new bytes.
    ipc.fleetSelectionStatus.mockResolvedValue(saved(["fsn1"], "r2"));
    land(saved(["fsn1"], "r2"));
    await save;
    finishRead(saved(null, "r1"));
    await vi.waitFor(() => expect(relays.saved?.revision).toBe("r2"));
  });

  it("a failed arm after the last edit is retried on its own", async () => {
    vi.useFakeTimers();
    // A known starting state: disarmed, and the core told so.
    R.armCloseGuard(true);
    R.armCloseGuard(false);
    await vi.advanceTimersByTimeAsync(0);
    ipc.closeGuardSet.mockClear();
    relays.draft = { selection: ["fsn1"], sessionId: "s1", configPath: PATH, revision: "r1" };
    // The last edit's arm fails, and no edit follows.
    ipc.closeGuardSet.mockRejectedValueOnce(new Error("ipc down"));
    R.armCloseGuard(true);
    await vi.advanceTimersByTimeAsync(1500);
    expect(ipc.closeGuardSet).toHaveBeenLastCalledWith(true);
    expect(ipc.closeGuardSet.mock.calls.filter((c) => c[0] === true)).toHaveLength(2);
  });

  it("an echo gone stale after the review opened voids it", async () => {
    relays.saved = saved(["fsn1"]);
    await R.requestRestart("restart");
    expect(relays.confirm).not.toBeNull();
    R.noteReload(null, "s1", false);
    await R.proceed();
    expect(ipc.proxdRestart).not.toHaveBeenCalled();
    expect(relays.outcome?.text).toBe(
      "The selection changed before you confirmed. Review it and try again.",
    );
  });
  it("a failed arm of the close guard is retried on the next draft change", async () => {
    // A known starting state: disarmed, and the core told so.
    R.armCloseGuard(true);
    R.armCloseGuard(false);
    await Promise.resolve();
    ipc.closeGuardSet.mockClear();
    ipc.closeGuardSet.mockRejectedValueOnce(new Error("ipc down"));
    R.armCloseGuard(true);
    await Promise.resolve();
    await Promise.resolve();
    R.armCloseGuard(true);
    expect(ipc.closeGuardSet).toHaveBeenCalledTimes(2);
    // Once it took, an unchanged state sends nothing.
    await Promise.resolve();
    R.armCloseGuard(true);
    expect(ipc.closeGuardSet).toHaveBeenCalledTimes(2);
    R.armCloseGuard(false);
    expect(ipc.closeGuardSet).toHaveBeenLastCalledWith(false);
  });
});
