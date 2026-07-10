// SPDX-License-Identifier: AGPL-3.0-only
// Copyright 2026 Proxenos Systems PBC

// Terminal-session state (runes module). Sessions are app-level —
// switching panes must never hang up a PTY — so the reactive metadata
// lives here and the xterm.js Terminal instances live in a plain
// (non-reactive) module map: proxying a Terminal through $state would
// break it, and only the metadata needs to drive UI.
//
// Wire shape (v1.0/8.5): each terminal rides its own daemon
// connection (the tag-91 mode switch consumes one per attach); output
// bytes arrive on a Tauri Channel with RAW payloads (ArrayBuffer →
// xterm verbatim); exit/disconnect arrives on the `attach-exit`
// event.

import { Channel } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { Terminal } from "@xterm/xterm";
import { FitAddon } from "@xterm/addon-fit";
import type { AttachExitEvent } from "./bindings/AttachExitEvent";
import { attachClose, attachOpen, attachResize, attachStdin } from "./ipc";

// Keep in lockstep with ATTACH_EXIT_EVENT in app/src-tauri/src/attach.rs
// (only the name can drift; the payload type is codegen'd).
const ATTACH_EXIT_EVENT = "attach-exit";

export interface TerminalSession {
  attachId: string;
  /** Tab label (recipe name or sandbox short id). */
  title: string;
  sandboxId: string;
  status: "open" | "exited";
  exitCode: number | null;
  signal: number | null;
}

export const attach = $state({
  sessions: [] as TerminalSession[],
  /** The attach id the Terminal pane is showing. */
  active: null as string | null,
});

/** xterm instances, deliberately outside $state. */
const terminals = new Map<string, { term: Terminal; fit: FitAddon }>();

let listening = false;

/** Install the app-level exit listener (idempotent). */
export async function initAttachEvents(): Promise<void> {
  if (listening) return;
  listening = true;
  await listen<AttachExitEvent>(ATTACH_EXIT_EVENT, (e) => {
    const s = attach.sessions.find((s) => s.attachId === e.payload.attach_id);
    if (!s) return;
    s.status = "exited";
    s.exitCode = e.payload.exit_code;
    s.signal = e.payload.signal;
    const t = terminals.get(s.attachId);
    const why =
      e.payload.signal != null
        ? `killed by signal ${e.payload.signal}`
        : e.payload.exit_code != null
          ? `exited with code ${e.payload.exit_code}`
          : "connection closed";
    t?.term.write(`\r\n\x1b[2m[session ended — ${why}]\x1b[0m\r\n`);
  });
}

/** Open a terminal attached to `sandboxId`, running `argv` on a fresh
 * PTY. Returns the attach id (already the active session). */
export async function openTerminal(
  sandboxId: string,
  title: string,
  argv: string[],
): Promise<string> {
  const term = new Terminal({
    fontFamily:
      "ui-monospace, SFMono-Regular, Menlo, Monaco, 'Courier New', monospace",
    fontSize: 13,
    cursorBlink: true,
    scrollback: 5000,
  });
  const fit = new FitAddon();
  term.loadAddon(fit);
  const onData = new Channel<ArrayBuffer>();
  onData.onmessage = (buf) => {
    term.write(new Uint8Array(buf));
  };
  const attachId = await attachOpen({
    sandboxId,
    argv,
    rows: term.rows,
    cols: term.cols,
    onData,
  });
  term.onData((data) => {
    void attachStdin(attachId, data).catch(() => {});
  });
  term.onResize(({ rows, cols }) => {
    void attachResize(attachId, rows, cols).catch(() => {});
  });
  terminals.set(attachId, { term, fit });
  attach.sessions.push({
    attachId,
    title,
    sandboxId,
    status: "open",
    exitCode: null,
    signal: null,
  });
  attach.active = attachId;
  return attachId;
}

/** The xterm instance for a session (pane-mount plumbing). */
export function terminalFor(
  attachId: string,
): { term: Terminal; fit: FitAddon } | undefined {
  return terminals.get(attachId);
}

/** Close a session: hang up (SIGHUP guest-side; no reattach in v1.0)
 * and drop the tab + terminal. */
export async function closeTerminal(attachId: string): Promise<void> {
  await attachClose(attachId).catch(() => {});
  terminals.get(attachId)?.term.dispose();
  terminals.delete(attachId);
  attach.sessions = attach.sessions.filter((s) => s.attachId !== attachId);
  if (attach.active === attachId) {
    attach.active =
      attach.sessions[attach.sessions.length - 1]?.attachId ?? null;
  }
}
