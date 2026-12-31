// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// One press of a launch button, and the terminal that is opened after it or by
// hand. The dialog can be closed while the app core or the daemon is asked, and
// another opened: everything the launch needs is taken before the first wait,
// and only the dialog it was pressed in hears of it.

import type { LaunchMountArg } from "./bindings/LaunchMountArg";
import type { MemoryOvercommit } from "./bindings/MemoryOvercommit";
import type { RecipeView } from "./bindings/RecipeView";
import { openTerminal } from "./attach.svelte";
import { connectedSession } from "./daemon.svelte";
import {
  describeError,
  prefsSetWorkspace,
  recipeLaunchMemoryCheck,
  recipeLaunchSubmit,
} from "./ipc";
import { trackLaunch, type Terminal } from "./jobs.svelte";
import { errors } from "./launchErrors.svelte";
import { ui } from "./ui.svelte";

export interface LaunchPress {
  recipe: Pick<RecipeView, "id" | "name" | "entrypoint" | "limits">;
  mounts: LaunchMountArg[];
  /** The workspace folder to remember, `null` to forget the remembered one,
   * `undefined` to leave it as it is. */
  remember: string | null | undefined;
  thenAttach: boolean;
  /** The session that was connected at the press. */
  session: string | null;
  /** Whether the dialog it was pressed in is still open. */
  open: () => boolean;
}

/** `over`: not launched, the host's memory budget is in the way. `error`: the
 * launch was refused, or its connection ended before it was sent. `elsewhere`:
 * a daemon took it, but the app was connected anew meanwhile. The launch names
 * no session, so it may be the daemon from before or the one connected now.
 * None of them: it began, or the dialog was closed in time. */
export interface LaunchOutcome {
  over?: MemoryOvercommit;
  error?: string;
  elsewhere?: true;
}

/** Checks the host's memory budget first (Rust-side, `memory_budget_check`).
 * The check is advisory, so a failed check launches: the launch reports its own
 * errors. A dialog closed meanwhile launches nothing. */
export async function checkAndLaunch(press: LaunchPress): Promise<LaunchOutcome> {
  const clearEarlier = errors.standing();
  const over = await recipeLaunchMemoryCheck(press.recipe.limits.memory_bytes).catch(
    () => null,
  );
  if (!press.open()) {
    return connectedSession() === press.session
      ? {}
      : { error: "the connection ended before it was sent" };
  }
  return over ? { over } : launch(press, clearEarlier);
}

/** Asks the daemon. The page's lines from before the press (`clearEarlier`) go
 * only once the launch has begun. A dialog closed meanwhile cannot call it back:
 * it shows as running, opens no terminal, and its folder is not remembered. In
 * another session it has no row: the page cannot tell which daemon took it. */
export async function launch(
  press: LaunchPress,
  clearEarlier = errors.standing(),
): Promise<LaunchOutcome> {
  const { id, name, entrypoint } = press.recipe;
  let jobId: string;
  try {
    jobId = await recipeLaunchSubmit(id, press.mounts);
  } catch (e) {
    return { error: describeError(e) };
  }
  const now = connectedSession();
  if (now !== null && now !== press.session) return { elsewhere: true };
  clearEarlier();
  const open = press.open();
  trackLaunch(jobId, id, name, open && press.thenAttach ? entrypoint : null, press.session);
  if (open && press.remember !== undefined) {
    const folder = press.remember;
    prefsSetWorkspace(id, folder).catch((e) => {
      errors.workspaceNotSaved(name, folder === null, describeError(e));
    });
  }
  return {};
}

/** Opens a sandbox's terminal and shows its page, unless the person has left
 * the Sandboxes page meanwhile or a dialog is open on it: the page would take
 * the dialog along, with what is typed in it. When it does not open, the lists
 * are read first, so that the reason stands in its place at once: the sandbox's
 * row, or the top of the page when the sandbox is gone. Whether it opened. */
export async function showTerminal(
  { sandboxId, title, argv }: Terminal,
  page: { dialogOpen: () => boolean; reload: () => Promise<unknown> },
): Promise<boolean> {
  try {
    await openTerminal(sandboxId, title, argv.length > 0 ? argv : ["/bin/sh"]);
  } catch (e) {
    await page.reload();
    errors.attachFailed(sandboxId, title, describeError(e));
    return false;
  }
  if (ui.active === "Sandboxes" && !page.dialogOpen()) ui.active = "Terminal";
  return true;
}
