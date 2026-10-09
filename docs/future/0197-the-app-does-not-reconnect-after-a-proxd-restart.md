# future/0197 — the app keeps a dead daemon session after proxd restarts, and logs nothing

> **Status:** Open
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
