# future/0225 — A hung daemon wedges every app command

> **Status:** Open
> **Kind:** defect
> **Severity:** minor
> **Blocking:** Not blocking. The desktop app's `round_trip`
> (`app/src-tauri/src/daemon.rs`) has no deadline. A daemon that stops
> answering with its socket still open (`SIGSTOP`, a deadlock, a stalled
> dispatch) leaves the command that sent the request waiting forever while it
> holds the session mutex, so every later command waits behind it. The panes
> spin, Refresh never answers and Connect never runs: `daemon_connect` takes
> the same lock.
> **Trigger:** the first report of an app that stops responding while proxd is
> still running, or the next change to the app's session lock.
> **Related:** [`0197`](0197-the-app-does-not-reconnect-after-a-proxd-restart.md)
> (the dead-socket case, which this is not: there the read fails at once and
> the session drops).

## Where it came from

The `/review medium` round on the 0197 fix PR (release-readiness F2,
2026-10-12) listed it beside that PR's findings; the coordinator ruled it out
of that PR's scope.

## The scenario

1. The app holds a live session; proxd is stopped with `kill -STOP` (or hangs
   inside a dispatch).
2. Any pane command locks the slot and sends its request; the write succeeds
   (the socket is open) and `conn.recv()` waits with no bound.
3. Every other command, the Status pane's ping and Connect all block on the
   session mutex behind it. 0197's drop never fires, because nothing fails.

## Options, none chosen

1. **A per-request deadline in `round_trip`.** On expiry, mark the session's
   transport failed, so the slot guard drops it, logs the WARN and flips the
   sidebar, as for a dead socket. The bound must cover the slowest legitimate
   synchronous RPC; the async job doors exist so that none should be long.
   Measure before choosing it.
2. **Don't hold the mutex across the await:** a request/response multiplexer
   over the connection. A larger change; it fixes the convoy but not the hung
   request itself.
