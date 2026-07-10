// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Shared daemon-connection state (Svelte 5 runes module — the house
// "no stores" rule: one exported $state object, mutated by the
// transition actions below, read reactively by every pane).

import {
  daemonCapabilities,
  daemonConnect,
  daemonDisconnect,
  daemonStatus,
  describeError,
  type DaemonStatus,
  type SessionCapability,
} from "./ipc";
import { settings } from "./settings.svelte";

const DISCONNECTED: DaemonStatus = {
  connected: false,
  daemon_version: null,
  session_id: null,
  user_handle: null,
  capabilities_issued: null,
  socket_path: null,
};

export const daemon = $state({
  status: DISCONNECTED as DaemonStatus,
  capabilities: [] as SessionCapability[],
  busy: false,
  error: null as string | null,
});

async function transition(op: () => Promise<DaemonStatus>) {
  daemon.busy = true;
  daemon.error = null;
  try {
    daemon.status = await op();
    // Capability discovery rides every status transition: show what
    // the session holds, or nothing when there is no session.
    daemon.capabilities = daemon.status.connected
      ? await daemonCapabilities()
      : [];
  } catch (e) {
    daemon.error = describeError(e);
  } finally {
    daemon.busy = false;
  }
}

export function connect(): Promise<void> {
  // Honor the operator's state-dir override (Settings → Connection); an
  // empty override means the per-OS default.
  return transition(() => daemonConnect(settings.stateDir || undefined));
}

export function disconnect(): Promise<void> {
  return transition(daemonDisconnect);
}

export function refresh(): Promise<void> {
  return transition(daemonStatus);
}
