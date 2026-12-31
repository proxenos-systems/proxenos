// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Shared daemon-connection state (Svelte 5 runes module — the house
// "no stores" rule: one exported $state object, mutated by the
// transition actions below, read reactively by every pane).

import { listen } from "@tauri-apps/api/event";
import {
  daemonCapabilities,
  daemonConnect,
  daemonDisconnect,
  daemonSocketTaken,
  daemonStatus,
  describeError,
  isAppError,
  type DaemonStatus,
  type SessionCapability,
} from "./ipc";
import { settings } from "./settings.svelte";

// Keep in lockstep with SESSION_DROPPED_EVENT in app/src-tauri/src/daemon.rs.
const SESSION_DROPPED_EVENT = "daemon-session-dropped";

const DISCONNECTED: DaemonStatus = {
  connected: false,
  daemon_version: null,
  session_id: null,
  user_handle: null,
  capabilities_issued: null,
  socket_path: null,
  sandbox_unavailable_reason: null,
};

/** Said when nobody listens in this app's folder, but somebody does on the
 * socket that all daemons of one user share: a second one does not start there. */
export const OTHER_DAEMON =
  "Another Proxenos daemon of yours is running, with a different state folder. Stop it first, or enter its folder in Settings.";

/** Why an attempt to connect failed. `nobody`: no daemon listens, and one may
 * be started. */
export type ConnectFailure = { nobody: boolean; error: string };

export const daemon = $state({
  status: DISCONNECTED as DaemonStatus,
  capabilities: [] as SessionCapability[],
  busy: false,
  error: null as string | null,
  /** Why the last attempt to connect failed. `null` again once the app is
   * connected, so it is `null` after a disconnect or a dropped session: the
   * daemon may well run then, and nobody has asked it. */
  connectFailure: null as ConnectFailure | null,
});

/** The session of the connected daemon. Every connect opens a new one. */
export function connectedSession(): string | null {
  return daemon.status.connected ? daemon.status.session_id : null;
}

async function transition(op: () => Promise<DaemonStatus>) {
  daemon.busy = true;
  daemon.error = null;
  try {
    daemon.status = await op();
    // Also after a refresh: the app core keeps the old session when a connect
    // to another daemon fails.
    if (daemon.status.connected) daemon.connectFailure = null;
    // Capability discovery rides every status transition: show what
    // the session holds, or nothing when there is no session.
    daemon.capabilities = daemon.status.connected
      ? await daemonCapabilities()
      : [];
  } catch (e) {
    // Fail safe. The catch used to set only `error`, leaving `status` (and
    // `capabilities`) at their previous values — so a failed reconnect left
    // every `{#if daemon.status.connected}` pane rendering a live surface
    // over a session the Rust side no longer had. DISCONNECTED is the only
    // safe reading of a transition that threw: it can under-report a session
    // that is in fact still alive (one Reconnect/Refresh away from re-syncing)
    // but it can never over-report one that is gone.
    //
    // The reset stays INSIDE the catch. Hoisting it above the `await` would
    // flash disconnected mid-flight on every successful transition and tear
    // down each pane's connected-gated `$effect` — the layout shift the
    // no-CLS rule bans.
    daemon.status = DISCONNECTED;
    daemon.capabilities = [];
    daemon.error = describeError(e);
  } finally {
    daemon.busy = false;
  }
}

export async function connect(): Promise<void> {
  let nobody = false;
  await transition(async () => {
    try {
      // Honor the operator's state-dir override (Settings → Connection); an
      // empty override means the per-OS default.
      return await daemonConnect(settings.stateDir || undefined);
    } catch (e) {
      if (isAppError(e) && e.code === "not_running") {
        if (await daemonSocketTaken()) throw OTHER_DAEMON;
        nobody = true;
      }
      throw e;
    }
  });
  if (!daemon.status.connected) {
    daemon.connectFailure = { nobody, error: daemon.error ?? "" };
  }
}

/** Connect, and try again once a second up to `tries` times: a daemon that
 * was just started does not listen at once. Whether it is connected. */
export async function connectWithin(tries: number): Promise<boolean> {
  for (let i = 0; i < tries; i++) {
    if (i > 0) await new Promise((r) => setTimeout(r, 1000));
    await connect();
    if (daemon.status.connected) return true;
  }
  return false;
}

/** Connect once as the app opens. No daemon there is no error yet: nobody
 * has asked for one. Any other failure is one. */
export async function connectAtOpen(): Promise<void> {
  await connect();
  if (daemon.connectFailure?.nobody) daemon.error = null;
}

/** Forget the last attempt to connect: the state folder was changed since, and
 * nobody has asked the daemon there. */
export function forgetAttempt(): void {
  daemon.connectFailure = null;
  daemon.error = null;
}

export function disconnect(): Promise<void> {
  return transition(daemonDisconnect);
}

export function refresh(): Promise<void> {
  return transition(daemonStatus);
}

let listening = false;

/** Install the app-level listener for the Rust side dropping a session
 * whose connection died (future/0197): every pane's command shares that
 * one site, so the sidebar stops reading "connected" over panes failing
 * with a broken pipe — without each pane calling `refresh()` itself.
 * Idempotent; called once from the shell. */
export async function initDaemonEvents(): Promise<void> {
  // Claimed before the await so two concurrent calls install one listener;
  // released on failure so the next call can try again.
  if (listening) return;
  listening = true;
  try {
    await listen<string>(SESSION_DROPPED_EVENT, (e) => {
      // Only the session that died: a reconnect that already replaced it
      // must not be flipped back to disconnected by a late event.
      if (daemon.status.session_id !== e.payload) return;
      daemon.status = DISCONNECTED;
      daemon.capabilities = [];
    });
  } catch (e) {
    listening = false;
    // The shell calls this with `void`, so a rejection would vanish: without
    // the listener a dead session again reads "connected" until a Refresh.
    console.error(`could not listen for ${SESSION_DROPPED_EVENT}:`, e);
  }
}
