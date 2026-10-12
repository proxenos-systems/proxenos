# future/0197 — the app keeps a dead daemon session after proxd restarts, and logs nothing

> **Status:** Resolved
> **Kind:** defect
> **Severity:** minor
> **Blocking:** **Gate BETA** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). After a proxd
> restart the app's panes fail with "Broken pipe (os error 32)" and render empty
> ("No recipes", "Nothing running") while the sidebar reads "connected", until
> the operator reconnects in Settings or restarts the app. Nothing records it:
> the app's log file is empty.
> **Trigger:** the next app-side change to `daemon.rs`, or a proxd update rolled to a seat while the app
> is open.
> **Related:** `docs/prds/gortyn/results/hermes-daily.md` §S1b ("the app keeps a dead daemon session")
> and §S4 event 6.
> **Resolved:** release-readiness F2, branch `release-readiness/f2-app-session`
> (2026-10-12) — options 1 and 3: a dead connection drops the session at one
> site, the sidebar flips to "disconnected", and the app logs a WARN; option 2
> (auto-reconnect) not taken; see Resolution.

## What was observed

- **S1b, 2026-10-02:** after mac-dev's proxd restarted, the Sandbox Recipes pane showed `send to daemon:
  i/o error: Broken pipe (os error 32)` and rendered "No recipes" and "Nothing running"; the sidebar
  still read "connected". Settings → reconnect cleared it.
- **S4, 2026-10-04:** after `launchctl kickstart -k` of proxd, the app couldn't reach it ("os error 32,
  broken pipe") while the CLI could. Quitting and reopening the app fixed it. The app's
  `app.out.log` had been empty since 2026-09-28.

## Why

- Only `daemon_status` drops a dead session: it pings, and on error sets the slot to `None`
  (`app/src-tauri/src/daemon.rs:265-285`). Every other command returns the error and keeps the slot
  (`daemon_capabilities`, `:290-324`, is one).
- `app.out.log` is the process's captured stdout/stderr (`tools/selfhost/selfhost:1251`), and the app
  has no logging set up: no tracing subscriber or log plugin, and no logging dependency in
  `app/src-tauri/Cargo.toml`.

## Options, none chosen

1. **Drop the session on a transport error** in the shared round-trip path, as `daemon_status` does,
   so the next call reconnects or the sidebar reads "disconnected".
2. **Reconnect on its own** with a backoff after a broken pipe, re-issuing nothing that needs a new
   capability without the operator.
3. **Log.** A tracing subscriber writing the app's own WARNs, so a failure like this leaves a line.

(1) and (3) are each small and independent.

## Resolution

release-readiness F2 (2026-10-12), options 1 and 3.

- **Option 1, the drop.** `DaemonState`'s slot is private; every command takes
  it through `DaemonState::lock`, a `SessionSlot` guard. `round_trip` records a
  transport failure (a send or read error, or the daemon closing the
  connection), and releasing the guard drops that session and emits
  `daemon-session-dropped` with its id. A protocol oddity (an undecodable or
  empty frame, an unexpected body) or a wire error code keeps the session and
  its cached capabilities. The frontend's one listener (`daemon.svelte.ts`)
  sets the status to disconnected only if the shown session is the one that
  died, so a reconnect that won the race stays connected; Grants'
  session-value latch resets once and does not reload.
- **Option 3, the log.** The app installs a `tracing-subscriber` writing WARN
  and above to stderr, and the drop logs one WARN naming the socket and the
  error. `tools/selfhost` captures stderr in `app.out.log` (the cite above at
  `:1251` had drifted; it is `:1353` at this fix's base). A bundle opened
  from Finder has no file behind stderr: [`0224`](0224-a-bundle-launched-app-writes-its-warnings-nowhere-you-can-read.md).
- **Option 2, auto-reconnect, not taken:** a reconnect opens a new session
  (fresh capabilities, audit rows) and a flapping daemon could loop it. The
  sidebar flips and Connect is one click; it stays an option.

The Status pane's ping follows the same rule: a dead connection reads
disconnected and drops through the guard; a live daemon that answers the ping
oddly keeps its session AND reads connected, with a WARN, so the sidebar
never says disconnected over a session the slot (and its job watchers) still
hold. proxd's shutdown notice (a request_id-0 `unavailable` frame, after which
it closes the session) is not "odd": any command that reads it marks the
transport dead, so the session drops at once. The WARN names the first transport error of a hold, and the log is
plain text (no ANSI codes in a redirected stderr).

Pinned by `daemon.rs`'s tests: a dead stub peer leaves the slot empty; a live
peer answering an empty frame, or a wire error, keeps it; an oversized frame
drops it at once (the codec ends the stream); the Status pane's ping drops a
dead session through the same guard and reports a live one answered oddly as
connected; the drop logs exactly one WARN, naming the first error, through the
app's own subscriber, in plain text; the event name matches the frontend's.
Splices: removing the failure mark fails the dead-peer test; marking every
reply fails both keep tests; re-exempting an oversized frame fails its test;
restoring the ping's own `*slot = None` fails both ping tests; returning the
odd ping as an error fails `a_status_ping_answered_oddly_keeps_the_live_session`;
letting a later error overwrite the first fails
`the_drop_names_the_first_transport_error`; ANSI on fails
`the_app_log_line_is_plain_text`; dropping the shutdown-notice check fails
`the_daemons_shutdown_notice_drops_the_session`; removing the `warn!` fails
the log test.

A daemon that HANGS with its socket open is a different failure — nothing
fails, so nothing drops — filed as
[`0225`](0225-a-hung-daemon-wedges-every-app-command.md).

**Reproduced live (2026-10-12)**, on a throwaway proxd (scratch state dir, its
own runtime dir and socket, the memory credential backend; the dogfood proxd
untouched) and the debug app pointed at it: connected on the Status pane,
the scratch proxd restarted, the sidebar still read "connected" (no command
had run); one click on Sandbox Recipes and the sidebar read "disconnected"
with the pane's Connect offer, and the app's stderr held
`WARN proxenos_app::daemon: daemon connection lost; dropping the session
(Connect opens a new one) socket=… error="send to daemon: i/o error: Broken
pipe (os error 32)"` — S1b's error, now a drop. Connect opened a new session.
S4's "the CLI could reach it, the app could not" fits the same mechanism (the
CLI opens a fresh connection per run).
