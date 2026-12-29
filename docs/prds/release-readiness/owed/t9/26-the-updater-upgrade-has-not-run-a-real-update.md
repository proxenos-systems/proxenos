# owed/release-readiness/t9/26 — the upgraded updater has not run a real update
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** Gate RELEASE (REL-5, the first tagged release): A fault in the upgraded updater
> shows only at the second update: every user on the first tagged build would fail to update in
> the app and would have to reinstall by hand (rr-owed-gates-1117-1).
> **Filed:** 2026-10-30 — rr-zip-advisory, #791, by operator ruling rr-zip-advisory-82-1

## The gap

#791 moved `tauri-plugin-updater` from 2.10.1 to 2.14.1 to clear GHSA-m665-v7pm-7grj, which also moved
the desktop runtime (`tauri` 2.12, `wry`, `tao`) and the signature verifier (`minisign-verify` 0.3). The
gates compile this code and run its tests. Nobody has opened the upgraded app or installed an update
with it.

A bug in the new updater would not affect the update that delivers it, only the one after. Users on that
release would then have to reinstall by hand.

## What was measured without running the app

All of it on the registry source of `tauri-plugin-updater-2.14.1`, the version that ships, whose files the
bare `src/updater.rs` and `Cargo.toml` anchors below name:
- **Verify order:** `download` verifies at `src/updater.rs:891`, and `install` verifies again at `:923`, both
  before the zip parse at `:1145`. Zip is a Windows-only dependency (`Cargo.toml:198`).
- **The new signed-version check doesn't apply to our signatures:** a signature that records a version
  must match the version `latest.json` announces (`src/updater.rs:1925-1959`). One that records none passes
  unless `requireSignedVersion` is set; it defaults to false and we don't set it. Both of our signing paths
  omit `--app-version` (`release.yml:280`, `scripts/build-app-appimage-linux.sh:237`).
  *(2026-11-06, owed/release-readiness/t13/60: both signing paths now pass `--app-version` and the app
  sets `requireSignedVersion: true`. The check applies to every update run by a build that carries
  that setting, from this change on. Builds made earlier, the hand-built beta builds on macOS and
  Linux included, read their own config and still skip it. A hand-signed tarball for this item's
  real-update test, updating from a build that carries the setting, must be signed with
  `--app-version <the version latest.json announces>` (`docs/build/updater.md` §3), or that app
  refuses it.)*
- **The verifier accepts our signer:** `minisign-verify` 0.3.0 accepts a signature from our locked
  tauri-cli 2.12.3 and rejects the same file with one byte added. This used a throwaway key in a scratch
  program, directly against the crate and not through the plugin.
- **The real feed has nothing to test:** on 2026-10-30, `gh release list` was empty and the feed URL
  returned 404.

## What is untested

- Download → install on the 2.14.1 updater, and the relaunch on `tauri-plugin-process` 2.4.0, which #791 also
  moved (`app/src/lib/panes/SettingsPane.svelte:184`).
- First launch on `tauri` 2.12, `wry` and `tao`, and `tauri-plugin-dialog` 2.8.3's file picker.
  *(Note, 2026-12-27: #1114 moved the app to `tauri` 2.13.1, `wry` 0.58, `tao` 0.38 and tauri-cli 2.13.1. The run of
  2026-12-26 below was on builds from before that, so it says nothing on their first launch.)*
  *(Note, 2026-12-28: #1166 moved `tauri-plugin-dialog` to 2.9.0. Its folder dialog was opened by hand on macOS, in a
  test build of that PR's head (told in the PR's text). A run on an earlier build says nothing on it.)*

## The test

Acceptance #7 (`docs/build/clean-machine-acceptance.md`): install vN on a clean Tart VM, serve vN+1 from a
local manifest, update from the app's Settings, and confirm the bundled `proxd` version changed and the
daemon reconnected. It costs two notarized builds and an estimated hour at the VM, and a person has to
click the update. Its last recorded run, 0.7.0→0.7.1 (`docs/prds/v1.0/phase-8.6-close-checklist.md:8`), predates
this updater.
*(Note, 2026-12-25: the running daemon is still vN after the update. The run also presses Refresh daemon and
reads the version that the app then shows for the daemon.)*
*(Note, 2026-12-26: two test builds, signed ad hoc and with a throwaway updater key, went through this once in a
macOS 15.7 VM: from `main` at 1ed7e06f (0.31.1) to #1090 at e8a7178d, numbered 0.31.90, served from a local
address. The app updated itself and opened again, the old daemon ran on, Refresh daemon replaced it, and the new one
started by itself after a restart of the VM. That is no notarized build and no update from the real feed, so this
item stays owed.)*

## Bounds

- **No exposure today:** no releases exist, so no installed app can take an update from the feed. Beta
  updates are manual (`docs/prds/release-readiness/README.md` Defaults, the
  "Desktop builds to testers" line; lines 383-384 at 6926b8cf).
- **The installed side is what counts:** vN must be built from #791's merge or later, because the installed
  app's updater and process plugin perform the update. A run starting from an older vN, or from an earlier
  commit on #791's branch, would test other code.

## Done when

Acceptance #7 passes on the 2.14.1 updater or newer, before the first public release (Gate RELEASE), with the
run recorded by an after-action entry rather than a status line. That is the date ruling
rr-zip-advisory-82-1 named as "the first release that turns in-app updates on": no in-app-update switch
exists, beta updates are manual, and the endpoint and key already ship in `app/src-tauri/tauri.conf.json`.
Precisely, it means before the first tag: `release.yml`'s `updater-manifest` job is tag-gated, so neither a
dispatch nor the public flip gives the feed anything to serve, and the first tag gives every installed build
its first update.
