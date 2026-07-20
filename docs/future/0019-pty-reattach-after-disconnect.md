# future/0019 — PTY reattach after client disconnect

> **Status:** Open
> **Kind:** deferred-feature
> **Severity:** low
> **Blocking:** Not blocking v1.0 (deliberate scope cut, v1.0/8.1); client
> disconnect = SIGHUP hangup, no reattach. Trigger = an operator-facing
> reattach need.
> **Note:** Deliberate v1.0 scope cut, recorded at v1.0/8.1.

## What

A `SandboxAttach` (IPC tag 91) session is bound to its connection: when the
client disconnects — deliberately or by crash — the daemon hangs the guest
terminal up (`PtyClose` → the entrypoint closes every master fd → SIGHUP to
the child's session) and the interactive exec dies. There is no way to
reattach to a still-running interactive exec, and no daemon-side scrollback
buffer to replay on a later attach.

## Why deferred

The v1.0 consumer set is the operator's own terminal (`proxenos-test-client
attach`) and the phase-8 app's xterm.js pane — both local, both short-lived
relative to the sandbox, and both fine with "disconnect = hang up" (it is
exactly what closing a terminal-emulator window does to a local shell). A
reattach needs three new pieces, each with real design weight:

1. **Session identity decoupled from the connection** — an attach handle that
   outlives its transport, with an authorization story for the re-claimer
   (today the mode-switched connection IS the session; no handle exists to
   steal or leak).
2. **Daemon-side output buffering** while detached (size/eviction policy, and
   what "missed output" means for a TUI that repaints from escape sequences).
3. **Hangup policy split** — distinguishing "client vanished, keep the exec"
   from "client closed it on purpose," which today is structurally one event.

## Trigger to revisit

A remote-operator surface (v2 territory: the app talking to a non-local
daemon) or a v1.x request for long-lived interactive sessions that survive a
laptop sleep. If it lands, the natural shape is an attach-handle table beside
`active_attaches` plus an explicit `Detach` client frame — the wire tags for
both extend append-only (AttachClientFrame/AttachServerFrame oneofs are clean
extension points).
