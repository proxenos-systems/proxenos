// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// The relay-selection workflow's shared state (release-readiness T4 E, PRD
// ux.md "E implementation contract"; runes module, the house "no stores"
// rule). The Fleet pane unmounts on navigation, so the draft, the last
// observations and an in-flight restart live here, and the shell's Fleet
// nav dot and the close prompt read them from any pane.
//
// Three values per connected config path: the draft D (`relays.draft`,
// RAM only, never written until Save), the saved selection S (the config
// file, `relays.saved`) and the running echo R (the tag-98 frame,
// `relays.status`). Each observation carries its freshness: a failed read
// keeps the last value for comparison but marks it unavailable, and no
// write or Undo that needs it as a baseline runs on it.

import { listen } from "@tauri-apps/api/event";
import { untrack } from "svelte";
import { connect, daemon } from "./daemon.svelte";
import {
  closeGuardRelease,
  closeGuardSet,
  fleetSelectionSet,
  fleetSelectionStatus,
  fleetStatus,
  isAppError,
  launchAgentStatus,
  proxdRestart,
  sandboxesList,
  type FleetSelectionStatus,
  type LaunchAgentStatus,
  type MeshStatusView,
} from "./ipc";
import {
  changeLabel,
  diffSelections,
  draftChangeLabel,
  leavesNoRelay,
  navReminder,
  dropUnknown as dropUnknownFrom,
  toggle as toggleIn,
  undoChange as undoChangeIn,
  sameSelection,
  type RelayChange,
  type RelayFacts,
  type Selection,
} from "./relayModel";
import { ui } from "./ui.svelte";

// Keep in lockstep with CLOSE_REQUESTED_EVENT in
// app/src-tauri/src/close_guard.rs.
const CLOSE_REQUESTED_EVENT = "relay-close-requested";

/** A draft, scoped to the session and config file it was made against:
 * after a connection change it is stale and cannot be saved until the
 * operator reloads and reviews it (it never follows a new daemon). */
export type RelayDraft = {
  selection: Selection;
  sessionId: string;
  configPath: string;
  /** The file revision the draft was reviewed against. Save sends it, so
   * a file another writer changed since is a conflict, even after the
   * poll has re-read the newer file. */
  revision: string;
};

/** The one restart-cost review every restart path shares. */
export type RelayConfirm = {
  action: "save-restart" | "restart";
  /** The change labels the dialog lists. */
  changes: string[];
  /** Running sandboxes from a fresh `sandboxes_list` read; null = unknown. */
  sandboxes: number | null;
  /** The selection being applied leaves no relay (the red line). */
  noRelay: boolean;
  /** What the review was built on; a change before confirming voids it. */
  key: string;
};

/** The last action's outcome line. */
export type RelayOutcome = {
  tone: "warn" | "err";
  text: string;
  /** The recovery the outcome offers, if any. */
  retry?: "restart" | "observe";
  /** The underlying error's own words, for the (i) beside the line. */
  detail?: string;
};

export const relays = $state({
  /** The session these observations belong to. */
  sessionId: null as string | null,
  /** R: the last-good tag-98 frame. */
  status: null as MeshStatusView | null,
  /** Whether the latest R read succeeded (else "Running selection unavailable"). */
  echoFresh: false,
  /** S: the last-good file read. */
  saved: null as FleetSelectionStatus | null,
  /** The latest S read's failure (S unavailable while set). */
  savedError: null as string | null,
  draft: null as RelayDraft | null,
  /** A save came back `conflict`: the file is not the one reviewed. */
  conflict: false,
  busy: null as null | "save" | "restart" | "undo",
  outcome: null as RelayOutcome | null,
  /** Whether the login service runs a daemon here (once per session). */
  launchAgent: null as LaunchAgentStatus | null,
  confirm: null as RelayConfirm | null,
  /** The window's close was held for a draft (the close prompt shows). */
  closePrompt: false,
  closeError: null as string | null,
});

function errorText(e: unknown): string {
  return isAppError(e) ? e.message : String(e);
}

/** Everything the table, the review slot, the nav dot and the close guard
 * derive. Pure over `relays`; call it inside `$derived`. */
export function relayView() {
  const status = relays.status;
  const saved = relays.saved;
  const facts: RelayFacts | null = status
    ? {
        authorized: status.relays.authorized.map((a) => a.name),
        bootstrapActive: status.relays.bootstrap_active,
        stagedRebind: status.relays.staged_rebind,
        effective: new Set(status.relays.effective.map((e) => e.name)),
      }
    : null;
  const running: Selection | undefined = status ? status.relays.selection : undefined;
  const savedUsable =
    saved != null &&
    relays.savedError == null &&
    saved.mesh_present &&
    saved.parse_error == null;
  const savedSel: Selection | undefined = savedUsable ? saved.selection : undefined;
  const draft = relays.draft;
  const stale =
    draft != null &&
    (draft.sessionId !== relays.sessionId || (saved != null && draft.configPath !== saved.config_path));
  // The file moved under the draft (another app window, or a hand edit,
  // re-read by the poll): the review no longer describes what Save would
  // replace.
  const fileMoved =
    draft != null && !stale && savedUsable && saved.revision !== draft.revision;
  const draftSel: Selection | undefined = draft ? draft.selection : undefined;
  const authorized = facts?.authorized ?? [];
  const draftChanges: RelayChange[] =
    draftSel !== undefined && savedSel !== undefined
      ? diffSelections(savedSel, draftSel, authorized)
      : [];
  const savedChanges: RelayChange[] =
    savedSel !== undefined && running !== undefined
      ? diffSelections(running, savedSel, authorized)
      : [];
  const hasDraft = draft != null;
  // A restart is owed when S differs from R, or when R itself waits for
  // one (the 0→n floor). Shown only on a usable observation of both.
  const savedPending = savedChanges.length > 0;
  const restartOwed = savedPending || (facts?.stagedRebind ?? false);
  const restartOffered =
    (relays.launchAgent?.running ?? false) && (saved?.default_state_dir ?? false);
  const echoUsable = status != null && relays.echoFresh;
  const needsReview = relays.conflict || stale || fileMoved;
  const canWrite = savedUsable && relays.busy === null && !needsReview;
  // Editing needs an installed list (bootstrap names are not editable here)
  // and a baseline.
  const editable = canWrite && !(facts?.bootstrapActive ?? true);
  // `null` is a selection (every authorized relay): test for `undefined`.
  const proposed: Selection | undefined = draftSel !== undefined ? draftSel : savedSel;
  const noRelay = facts != null && proposed !== undefined && leavesNoRelay(proposed, facts);
  // Undo saved changes writes fresh R back over S: no draft, both fresh,
  // and something to undo (staged_rebind alone needs a restart, not a write).
  const canUndoSaved = canWrite && !hasDraft && echoUsable && savedPending;
  return {
    facts,
    running,
    saved: savedSel,
    savedUsable,
    echoUsable,
    draft: draftSel,
    stale,
    fileMoved,
    draftChanges,
    savedChanges,
    hasDraft,
    savedPending,
    restartOwed,
    restartOffered,
    needsReview,
    canWrite,
    editable,
    noRelay,
    canUndoSaved,
    reminder: navReminder(hasDraft, restartOwed && echoUsable && savedUsable),
  };
}

// --- observations --------------------------------------------------------

/** Record a tag-98 outcome (the Fleet pane's poll, or `observe`). */
export function noteEcho(status: MeshStatusView | null, sessionId: string | null, fresh: boolean) {
  if (sessionId !== relays.sessionId) noteSession(sessionId);
  if (status) relays.status = status;
  relays.echoFresh = fresh && status != null;
}

/** The Fleet pane's tag-98 outcome. `readSession` is the session the read
 * was made under: a frame read under another session (a reconnect, or a
 * poll that outlived its session) is dropped, never filed as the current
 * daemon's echo. A fresh frame of the current session re-reads S. */
export function noteReload(
  frame: MeshStatusView | null,
  readSession: string | null,
  fresh: boolean,
): void {
  if (readSession === null || readSession !== currentSession()) return;
  noteEcho(fresh ? frame : null, readSession, fresh);
  if (fresh) void loadSaved();
}

/** Bumped by every write that lands: a file read that started before it
 * returns the older bytes and must not roll S back. */
let writesLanded = 0;

/** Re-read S. A failure marks S unavailable (kept for comparison only). */
export async function loadSaved(): Promise<void> {
  const sessionId = relays.sessionId;
  const writesBefore = writesLanded;
  try {
    const s = await fleetSelectionStatus();
    if (relays.sessionId !== sessionId || writesLanded !== writesBefore) return;
    relays.saved = s;
    relays.savedError = null;
  } catch (e) {
    if (relays.sessionId !== sessionId || writesLanded !== writesBefore) return;
    relays.savedError = errorText(e);
  }
}

function currentSession(): string | null {
  return daemon.status.connected ? daemon.status.session_id : null;
}

/** Read R and S afresh (connect, reconnect, Retry, Reload and review). */
export async function observe(): Promise<void> {
  const sessionId = currentSession();
  if (sessionId === null) {
    noteEcho(null, null, false);
    return;
  }
  try {
    const status = await fleetStatus();
    // A read that outlived its session must not rescope the observations.
    if (currentSession() !== sessionId) return;
    noteEcho(status, sessionId, true);
    if (!status.enabled) return;
  } catch {
    if (currentSession() !== sessionId) return;
    noteEcho(null, sessionId, false);
  }
  await loadSaved();
}

/** A session change: observations of the old daemon stop being current.
 * The draft is kept, and goes stale (its scope no longer matches). */
function noteSession(sessionId: string | null) {
  relays.sessionId = sessionId;
  relays.status = null;
  relays.echoFresh = false;
  relays.saved = null;
  relays.savedError = null;
  relays.confirm = null;
  relays.launchAgent = null;
  // An outcome belongs to the session it happened on; the app's own
  // restart sets its outcome after the reconnect.
  if (relays.busy !== "restart") relays.outcome = null;
  if (sessionId !== null) {
    launchAgentStatus()
      .then((s) => {
        if (relays.sessionId === sessionId) relays.launchAgent = s;
      })
      .catch(() => {});
  }
}

// --- the draft -----------------------------------------------------------

function baseSelection(): Selection | undefined {
  const v = relayView();
  return v.draft !== undefined ? v.draft : v.saved;
}

function setDraft(next: Selection) {
  const v = relayView();
  const saved = relays.saved;
  if (v.saved === undefined || !saved || relays.sessionId === null) return;
  relays.outcome = null;
  if (sameSelection(next, v.saved)) {
    // Nothing left to save: the conflict voided only this draft's review,
    // and with the draft gone no control remains that could clear it.
    relays.draft = null;
    relays.conflict = false;
    return;
  }
  // An edit to an existing draft keeps the scope and revision it was
  // reviewed against (only Reload and review re-scopes a draft); a new
  // draft starts from the file on screen.
  relays.draft = {
    selection: next,
    sessionId: relays.draft?.sessionId ?? relays.sessionId,
    configPath: relays.draft?.configPath ?? saved.config_path,
    revision: relays.draft?.revision ?? saved.revision,
  };
}

export function toggle(name: string, checked: boolean) {
  const base = baseSelection();
  const authorized = relayView().facts?.authorized ?? [];
  if (base === undefined) return;
  setDraft(toggleIn(base, name, checked, authorized));
}

/** Removing a saved name outside the relay list is staged like any edit. */
export function removeUnknown(name: string) {
  const base = baseSelection();
  if (base === undefined) return;
  setDraft(dropUnknownFrom(base, name));
}

export function undoChange(change: RelayChange) {
  const v = relayView();
  if (v.draft === undefined || v.saved === undefined) return;
  setDraft(undoChangeIn(v.draft, v.saved, change, v.facts?.authorized ?? []));
}

export function discard() {
  relays.draft = null;
  relays.conflict = false;
  relays.outcome = null;
}

/** After a conflict or a connection change: read S and R afresh and make
 * them the draft's new baseline. Never saves or discards the draft. */
export async function reloadAndReview(): Promise<void> {
  await observe();
  const saved = relays.saved;
  if (relays.draft && saved && relays.sessionId !== null && relays.savedError == null) {
    relays.draft = {
      ...relays.draft,
      sessionId: relays.sessionId,
      configPath: saved.config_path,
      revision: saved.revision,
    };
    relays.conflict = false;
    relays.outcome = null;
    // A draft equal to the new baseline has nothing left to save.
    if (saved.mesh_present && sameSelection(relays.draft.selection, saved.selection)) {
      relays.draft = null;
    }
  }
}

// --- writes --------------------------------------------------------------

/** The guarded write of `selection` over the file the operator reviewed
 * (`reviewed`: its path and revision). Returns whether it landed; a
 * conflict keeps the draft and asks for a review. */
async function write(
  selection: Selection,
  reviewed: { config_path: string; revision: string },
): Promise<boolean> {
  const sessionId = relays.sessionId;
  try {
    const next = await fleetSelectionSet(selection, reviewed);
    writesLanded += 1;
    if (relays.sessionId === sessionId) {
      relays.saved = next;
      relays.savedError = null;
    } else {
      // The session changed meanwhile: its own read may have started
      // before these bytes landed (and is now dropped), so read again.
      void loadSaved();
    }
    return true;
  } catch (e) {
    if (isAppError(e) && e.code === "conflict") {
      // The flag voids the DRAFT's review (cleared by Reload and review or
      // Discard). Undo saved changes has no draft and re-reads its baseline
      // on every poll, so a conflict there is the outcome line alone; a
      // flag here would lock the editor with no control to clear it.
      if (relays.draft) relays.conflict = true;
      relays.outcome = {
        tone: "warn",
        text: "File changed — review the current selection before saving.",
      };
    } else {
      relays.outcome = { tone: "err", text: `Saving failed: ${errorText(e)}` };
    }
    return false;
  }
}

/** Save the draft without a restart. Returns whether it landed. */
export async function saveOnly(): Promise<boolean> {
  const v = relayView();
  const draft = relays.draft;
  if (!v.canWrite || !draft) return false;
  relays.busy = "save";
  relays.outcome = null;
  try {
    const ok = await write(draft.selection, {
      config_path: draft.configPath,
      revision: draft.revision,
    });
    if (ok) relays.draft = null;
    return ok;
  } finally {
    relays.busy = null;
  }
}

/** Undo saved changes: write the fresh running selection back over S, no
 * restart. */
export async function undoSaved(): Promise<void> {
  const v = relayView();
  const saved = relays.saved;
  if (!v.canUndoSaved || v.running === undefined || !saved) return;
  relays.busy = "undo";
  relays.outcome = null;
  try {
    await write(v.running, saved);
  } finally {
    relays.busy = null;
  }
}

function reviewKey(): string {
  const v = relayView();
  return [
    relays.sessionId,
    relays.saved?.revision,
    relays.saved?.config_path,
    (v.facts?.authorized ?? []).join(","),
    v.draft === undefined ? "no draft" : JSON.stringify(v.draft),
    relays.draft?.revision,
    // A review lists S against R: an echo gone stale voids it.
    relays.echoFresh,
  ].join("|");
}

/** Save and restart now (`save-restart`) or Restart now (`restart`): the
 * one cost review. A fresh sandbox read showing none running, with a relay
 * left, needs no dialog; anything running, an unknown count, or a
 * no-relay result opens it. */
export async function requestRestart(action: "save-restart" | "restart"): Promise<void> {
  const v = relayView();
  if (!v.restartOffered || relays.busy !== null) return;
  if (action === "save-restart" && (!v.canWrite || v.draft === undefined)) return;
  // The same gate as the Restart now button: its review lists S against R.
  // Reached from Retry restart after the echo went stale, say so.
  if (action === "restart" && !v.echoUsable) {
    relays.outcome = { tone: "err", text: "Running selection unavailable.", retry: "observe" };
    return;
  }
  // The dialog words a change as the review slot does.
  const changes =
    action === "save-restart"
      ? v.draftChanges.map((c) => draftChangeLabel(c, v.running ?? null, v.facts?.authorized ?? []))
      : v.savedChanges.map(changeLabel);
  // The review is built on what is on screen now; the sandbox read below
  // awaits while the table stays editable.
  const key = reviewKey();
  let sandboxes: number | null = null;
  try {
    sandboxes = (await sandboxesList(false)).filter((s) => s.terminated_at == null).length;
  } catch {
    sandboxes = null;
  }
  // A second click (or another action) may have started while the count
  // was read: never run two restarts or open a review over a busy one.
  if (relays.busy !== null || relays.confirm !== null) return;
  if (reviewKey() !== key) {
    relays.outcome = {
      tone: "warn",
      text: "The selection changed before you confirmed. Review it and try again.",
    };
    return;
  }
  const confirm: RelayConfirm = { action, changes, sandboxes, noRelay: v.noRelay, key };
  if (sandboxes === 0 && !v.noRelay) {
    relays.confirm = confirm;
    await proceed();
    return;
  }
  relays.confirm = confirm;
}

export function cancelConfirm() {
  relays.confirm = null;
}

/** Carry out the open review. A review whose basis changed (session,
 * file, relay list or draft) is voided rather than applied. */
export async function proceed(): Promise<void> {
  const confirm = relays.confirm;
  relays.confirm = null;
  if (!confirm || relays.busy !== null) return;
  if (confirm.key !== reviewKey()) {
    relays.outcome = {
      tone: "warn",
      text: "The selection changed before you confirmed. Review it and try again.",
    };
    return;
  }
  if (confirm.action === "save-restart") {
    const ok = await saveOnly();
    if (!ok) return;
  }
  await restart(confirm.action === "save-restart");
}

/** Bounce the app-managed daemon and wait for a fresh echo. A returned
 * restart command is not proof: only a reconnect and a fresh R are. */
async function restart(saved: boolean): Promise<void> {
  relays.busy = "restart";
  relays.outcome = null;
  try {
    try {
      await proxdRestart();
    } catch (e) {
      const detail = errorText(e);
      // Did anything change? Only a fresh echo can say.
      await observe();
      relays.outcome = relays.echoFresh
        ? {
            tone: "err",
            text: saved
              ? "Saved, but restart failed. The running selection has not changed."
              : "Restart failed. The running selection has not changed.",
            retry: "restart",
            detail,
          }
        : {
            tone: "err",
            text: saved ? "Saved; running selection unavailable." : "Running selection unavailable.",
            retry: "observe",
            detail,
          };
      return;
    }
    for (let i = 0; i < 8; i++) {
      await new Promise((r) => setTimeout(r, 1000));
      await connect();
      if (daemon.status.connected) break;
    }
    if (daemon.status.connected) await observe();
    if (!daemon.status.connected || !relays.echoFresh) {
      relays.outcome = {
        tone: "err",
        text: saved ? "Saved; running selection unavailable." : "Running selection unavailable.",
        retry: "observe",
      };
    }
  } finally {
    relays.busy = null;
  }
}

/** The outcome line's recovery. */
export async function retry(kind: "restart" | "observe"): Promise<void> {
  if (kind === "restart") {
    await requestRestart("restart");
  } else {
    relays.outcome = null;
    if (!daemon.status.connected) await connect();
    await observe();
  }
}

// --- the close prompt -----------------------------------------------------

/** Close-time Save: save-only; a conflict or failure keeps the app open. */
export async function closeSave(): Promise<void> {
  relays.closeError = null;
  // Nothing to save (the guard was still armed while a disarm retried).
  if (!relays.draft) {
    await releaseClose();
    return;
  }
  if (!relayView().canWrite) {
    relays.closeError =
      "This draft cannot be saved right now. Keep editing to review it, or discard it.";
    return;
  }
  const ok = await saveOnly();
  if (!ok) {
    relays.closeError = relays.outcome?.text ?? "Saving failed.";
    return;
  }
  await releaseClose();
}

export async function closeDiscard(): Promise<void> {
  discard();
  await releaseClose();
}

export function closeKeepEditing() {
  relays.closePrompt = false;
  relays.closeError = null;
  ui.active = "Fleet";
}

async function releaseClose() {
  relays.closePrompt = false;
  try {
    await closeGuardRelease();
  } catch (e) {
    relays.closeError = errorText(e);
    relays.closePrompt = true;
  }
}

/** How soon a failed close-guard call is retried. */
const CLOSE_GUARD_RETRY_MS = 1000;

/** What the app core's close guard was last told (null = unknown). */
let lastArmed: boolean | null = null;

/** Tell the app core whether a draft exists. The draft object changes on
 * every edit; only a flip needs the IPC. A failed call forgets the cached
 * state, so the next draft change tries again rather than leaving the
 * window closable over a draft. */
export function armCloseGuard(armed: boolean): void {
  if (armed === lastArmed) return;
  lastArmed = armed;
  void closeGuardSet(armed).catch((e) => {
    if (lastArmed === armed) lastArmed = null;
    console.error("could not arm the relay close guard:", e);
    // Retry without waiting for an edit: the failure may follow the last
    // one, and the window must not stay closable over a draft.
    setTimeout(() => armCloseGuard(relays.draft != null), CLOSE_GUARD_RETRY_MS);
  });
}

let started = false;

/** Install the shell-wide pieces once: a fresh read at every new session
 * (so the nav dot reflects S against R without visiting Fleet), the nav
 * dot itself, the close guard's armed flag and its event. */
export function initRelays(): void {
  if (started) return;
  started = true;
  $effect.root(() => {
    $effect(() => {
      const sessionId = daemon.status.connected ? daemon.status.session_id : null;
      untrack(() => {
        if (sessionId !== relays.sessionId) noteSession(sessionId);
        // The app's own restart observes the new session itself.
        if (sessionId !== null && relays.busy !== "restart") void observe();
      });
    });
    $effect(() => {
      const reminder = relayView().reminder;
      // relayView re-runs on every poll and returns a fresh object; write
      // only a real change so the nav does not re-render each tick.
      untrack(() => {
        const shown = ui.reminders.Fleet;
        if (reminder) {
          if (shown?.fill !== reminder.fill || shown?.label !== reminder.label) {
            ui.reminders.Fleet = reminder;
          }
        } else if (shown) {
          delete ui.reminders.Fleet;
        }
      });
    });
    $effect(() => {
      armCloseGuard(relays.draft != null);
    });
  });
  void listen(CLOSE_REQUESTED_EVENT, () => {
    relays.closeError = null;
    relays.closePrompt = true;
  }).catch((e) => console.error(`could not listen for ${CLOSE_REQUESTED_EVENT}:`, e));
}
