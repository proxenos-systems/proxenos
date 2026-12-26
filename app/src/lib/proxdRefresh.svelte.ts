// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// The daemon refresh, shell-wide. An app update replaces proxd's file and
// leaves the old daemon running, so the offer to start the new one must be
// seen without opening Settings: its nav item carries a dot while there is
// one. The app never restarts the daemon by itself: that ends running
// sandboxes.

import { untrack } from "svelte";
import { connect, daemon, refresh } from "./daemon.svelte";
import {
  describeError,
  isAppError,
  launchAgentSet,
  launchAgentStatus,
  proxdRefresh as refreshCommand,
  proxdRefreshStatus,
  type LaunchAgentStatus,
  type ProxdRefreshState,
} from "./ipc";
import { ui } from "./ui.svelte";

export const proxdRefresh = $state({
  /** The app core's last answer; `null` until it has one. */
  state: null as ProxdRefreshState | null,
  busy: false,
  error: null as string | null,
  /** Why the last use of the login switch failed. */
  switchError: null as string | null,
  /** The login switch is in use. Here, not in the pane, for the reason below:
   * turning it off waits for the daemon to end. */
  switchBusy: false,
  /** The login item, as last read. Here, not in the pane: a refresh outlives a
   * pane that is left and opened again. */
  loginItem: null as LaunchAgentStatus | null,
});

/** Counts the reads and the uses of the switch, so a read that answers after a
 * newer one, or after the switch, is dropped. */
let reads = 0;

/** Read the login item afresh. When it cannot be read, the last answer stays. */
export async function readLoginItem(): Promise<void> {
  const read = ++reads;
  const answer = await launchAgentStatus().catch(() => null);
  if (answer && read === reads) proxdRefresh.loginItem = answer;
}

/** Whether the switch was turned off since the last refresh began. */
let switchedOff = false;

/** Turn launch at login on or off, which starts or stops the daemon.
 * `switchError` says why it failed; it may have stopped the daemon before that,
 * so the login item is read again. */
export async function setLoginItem(enabled: boolean): Promise<void> {
  proxdRefresh.switchError = null;
  proxdRefresh.switchBusy = true;
  try {
    const status = await launchAgentSet(enabled);
    reads++;
    switchedOff = !enabled;
    proxdRefresh.loginItem = status;
    // What a failed refresh said of the daemon is no longer so.
    proxdRefresh.error = null;
  } catch (e) {
    proxdRefresh.switchError = describeError(e);
    void readLoginItem();
  } finally {
    proxdRefresh.switchBusy = false;
  }
  // The connected daemon may be gone, and the offer with it. A refresh that
  // runs asks at its own end.
  if (!proxdRefresh.busy) void askAfresh();
}

/** Ping the session, which ends one whose daemon is gone, and ask again. */
async function askAfresh(): Promise<void> {
  await refresh();
  sessionChanged();
}

/** Counts the questions, so only the newest one's answer is kept. */
let asked = 0;

/** Ask whether a refresh is offered to the daemon connected now. */
export async function checkRefresh(): Promise<void> {
  const question = ++asked;
  const answer = await proxdRefreshStatus(daemon.status.daemon_version).catch(() => null);
  if (question !== asked) return;
  proxdRefresh.state = answer;
  if (answer?.refresh_available) {
    ui.reminders.Settings = { fill: "filled", label: "The daemon is older than this app" };
  } else {
    delete ui.reminders.Settings;
  }
}

/** Connect to the daemon that the login service has just started. It does not
 * listen at once, and until the app is connected to it, the old one's version
 * is all the app knows. */
async function connectToNew(): Promise<void> {
  for (let i = 0; i < 8; i++) {
    await new Promise((r) => setTimeout(r, 1000));
    await connect();
    if (daemon.status.connected) break;
  }
}

/** Refresh the daemon and connect to the new one. `error` says why it failed.
 * The login item is read last, whether or not it failed: a failed refresh may
 * have stopped the old daemon, and the switch can be used while the app waits
 * for the new one. */
export async function refreshDaemon(): Promise<void> {
  proxdRefresh.busy = true;
  proxdRefresh.error = null;
  switchedOff = false;
  try {
    try {
      await refreshCommand();
    } finally {
      // While the command ran, the switch was refused: that has passed.
      proxdRefresh.switchError = null;
    }
    await connectToNew();
    // With the switch turned off meanwhile, there is none to connect to.
    if (!daemon.status.connected && !switchedOff) {
      proxdRefresh.error =
        "The daemon was refreshed, but the app could not connect to it yet. Use Apply & reconnect.";
    }
  } catch (e) {
    proxdRefresh.error = describeError(e);
    // A refusal ("unavailable") touched nothing. After any other failure the
    // old daemon may be gone, or started again: then its session is dead.
    if (!isAppError(e) || e.code !== "unavailable") {
      await refresh();
      if (!daemon.status.connected) await connectToNew();
    }
  } finally {
    proxdRefresh.busy = false;
    await Promise.all([checkRefresh(), readLoginItem()]);
  }
}

let session: string | null = null;

/** The connection's status was read: ask again. A NEW session also ends what a
 * failed refresh or switch said: "could not connect", "not running now". A
 * refresh ends the session itself and asks at its own end, so until then the
 * pane keeps the offer it runs from, and the session it ends with is not new. */
export function sessionChanged(): void {
  const opened = daemon.status.connected && daemon.status.session_id !== session;
  session = daemon.status.session_id;
  if (proxdRefresh.busy) return;
  if (opened) {
    proxdRefresh.error = null;
    proxdRefresh.switchError = null;
  }
  void checkRefresh();
}

let started = false;

/** Ask at every new session, from the shell. Called once. */
export function initProxdRefresh(): void {
  if (started) return;
  started = true;
  $effect.root(() => {
    $effect(() => {
      void daemon.status.session_id;
      void daemon.status.daemon_version;
      untrack(sessionChanged);
    });
  });
}
