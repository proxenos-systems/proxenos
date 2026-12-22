# owed/release-readiness/t13/121 — The AppImage build takes its AppImage tooling from unpinned upstream downloads

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** Blocks the next release.yml run (the operator's decision of 2026-12-07: a
> release would otherwise ship an unreviewed type-2 runtime)
> **Filed:** 2026-12-07 — the appimage-modes lane (fix/appimage-appdir-modes); number assigned by the orchestrator
> **Fixed:** PR #986 (2026-12-21) — shipped scripts/fetch-appimage-tooling.sh::refuse; deviation the files go into a fresh folder on every build and not into `~/.cache/tauri`, because tauri changes three bytes of its cached linuxdeploy, so a warm cache could never match, and the runtime is upstream's dated release 20251108, not `continuous` (rr-appimage-runtime-1), and the plugin's sum is trust on first use, because GitHub publishes none for that file, and the build script's use of the files is not pinned; pin scripts/test-appimage-tooling.sh::row; run 20261222-013813Z-10254-000000 MET 6/8; applies when an AppImage is built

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

**What shipped.** Each AppImage build fetches AppRun, linuxdeploy, linuxdeploy's AppImage plugin and the type-2 runtime from fixed release URLs and stops unless the committed list, `scripts/appimage-tooling.sha256`, equals `sha256sum`'s own output for the four files (`scripts/fetch-appimage-tooling.sh`). tauri, the plugin and the repack use those files. The build compares the AppImage's first bytes with the checked runtime before it runs the AppImage and again after the repack.

**Deviations from the candidate fix.** The files go into a fresh folder on every build, not into `~/.cache/tauri`: tauri changes three bytes of its cached linuxdeploy, so a warm cache could never match. The runtime is upstream's dated release 20251108, not `continuous` (rr-appimage-runtime-1). The plugin's sum is trust on first use, because GitHub publishes none for that file.

**Pin.** `scripts/test-appimage-tooling.sh`, proved to discriminate at fa4690c8991eac174076d65784b1635b63ff50ab by `discriminate-appimage-tooling`: control `20261222-013810Z-8456-000000` VIOLATED, 14 run, 0 failed; the comparison dropped `20261222-013813Z-10254-000000` MET, 8 failed; the old `sha256sum --strict -c` back `20261222-013816Z-12032-000000` MET, 7 failed; the refusal's message dropped `20261222-013819Z-13711-000000` MET, 8 failed. These ran on macOS. That the old check let a commented-out line hide a file on Linux rests on a hand run on Ubuntu 22.04.

**Not pinned.** The build script's use of the files: the cache folder, the mirror switch, the runtime comparison and the search for the finished AppImage. `linux-app-build` runs them on every PR and passed at that head, with 16 differing bytes on both runtime lines (job 157272202659).
