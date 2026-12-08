# owed/release-readiness/t13/121 — The AppImage build takes its AppImage tooling from unpinned upstream downloads

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** Blocks the next release.yml run (the operator's decision of 2026-12-07: a
> release would otherwise ship an unreviewed type-2 runtime)
> **Filed:** 2026-12-07 — the appimage-modes lane (fix/appimage-appdir-modes); number assigned by the orchestrator

## The gap

`scripts/build-app-appimage-linux.sh` builds with tauri's AppImage tooling, which tauri downloads
into `~/.cache/tauri` when the cache is cold: AppRun (tauri-apps/binary-releases tag `apprun-old`),
linuxdeploy (tag `linuxdeploy-07333c6`) and linuxdeploy-plugin-appimage (the `continuous`
release). The repack runs the plugin's appimagetool, which downloads the type-2 runtime from
AppImage/type2-runtime's `continuous` release on every run. Nothing checks a digest, and the
continuous files change without a change on our side. A shipped AppImage is built from whichever
copies a runner fetched, so the build is neither pinned against a substituted file nor
reproducible. On 2026-12-07 the self-hosted app runners, rebuilt with cold caches, fetched
appimagetool build 370 (2026-11-06), which refuses an AppDir other users cannot read, and every
app-bundle job failed (nightly-cache-refresh run 47954792595, job 147101877561).

## Bounds

- The runtime's 0700 directories (upstream 8f39b89e, 2026-09-28) were already in CI's builds: the
  AppImage built by the push to main at 3899afe4 (ci.yml run 47932663542, artifact
  `proxenos-appimage`, appimagetool build 295) holds 138 of its 142 directories at 0700, owned by
  root. The other four are the ones the script makes with `install -d`.
- Run normally, the AppImage is mounted through FUSE as the user who runs it. Its runtime's
  strings hold no `default_permissions`, so the kernel would not check those modes: assumed, not
  tested on a second account.
- release.yml's last run (2026-08-21) predates the runtime change.

## Candidate fix

Fetch each file by a fixed URL into `~/.cache/tauri` before `tauri build`, check its sha256
against a value committed in the repo, and refuse on a mismatch; pass appimagetool the same
checked runtime with `--runtime-file`. A bump is then a reviewed edit of the digests.
