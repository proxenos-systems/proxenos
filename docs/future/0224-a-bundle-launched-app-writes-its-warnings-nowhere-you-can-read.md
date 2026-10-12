# future/0224 — A bundle-launched app writes its warnings nowhere you can read

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking. The desktop app logs its own WARNs to stderr
> (future/0197's fix). `tools/selfhost` captures that stream in `app.out.log`,
> but an app opened from Finder, the Dock or a desktop launcher has no file
> behind its stderr, so a tester's report of "the app went blank" arrives with
> no line to read.
> **Trigger:** the first beta report about the app that needs its log, or the
> next app change that adds a WARN worth reading after the fact.
> **Related:** [`0197`](0197-the-app-does-not-reconnect-after-a-proxd-restart.md)
> (the WARN this item is about).

## What is known

- The app installs one `tracing_subscriber::fmt` subscriber at startup
  (`app/src-tauri/src/lib.rs`, `run()`), writing WARN and above to stderr
  (`RUST_LOG` overrides the level). Its first WARN is the dropped daemon
  session (`app/src-tauri/src/daemon.rs`, `SessionSlot`'s `Drop`).
- `tools/selfhost` starts the app with stdout/stderr redirected to
  `app.out.log`, so a dogfood seat keeps the line.
- **HYPOTHESIS, unmeasured:** a macOS app launched by LaunchServices (Finder,
  Dock, `open`) gets `/dev/null` for stderr, and a Linux AppImage started from
  a desktop entry sends it wherever the session puts it (the user journal on a
  systemd session, nowhere otherwise). Neither is a file a tester can be
  pointed at. Measure on a release bundle before choosing a fix.

## Options, none chosen

1. **A log file under the app's own data directory**, via a file writer on
   the existing subscriber (`tracing-appender` would be a new dependency; a
   plain `std::fs::File` writer would not) with a size bound.
2. **The OS log:** the unified log on macOS (`os_log`), the journal on Linux —
   readable with the platform's tools, no rotation to own, but a new
   dependency per platform.
3. **A "Copy diagnostics" control in Settings** that shows the last N lines
   from an in-memory ring — nothing written to disk, and the operator decides
   what leaves the machine (no telemetry either way).
