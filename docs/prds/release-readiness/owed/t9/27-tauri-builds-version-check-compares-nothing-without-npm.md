# owed/release-readiness/t9/27 — `tauri build`'s version check compares nothing without npm, so CI can't see a mismatch
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** fix-optimization
> **Blocking:** None: Nothing for a user or tester: a mismatch stops a build before it compiles on
> any host with npm (the local disk-image script, and `release.yml`'s runners as the item
> assumes), so it cannot ship. The cost is a late red build that a re-resolve fixes
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-30 — rr-zip-advisory, #791's delta review, by operator ruling (via proxenos-cf)

## The gap

`tauri build` exits 1 before compiling when a Tauri crate and its npm package differ by major or minor
("Found version mismatched Tauri packages"), but only where npm is on PATH. On a Bun project, tauri-cli 2.12.3
lists the npm side with `npm list`, and a failure reads as no packages, so nothing gets compared.

Measured on main at 7db94a6c, which has four mismatched pairs:
- **npm on PATH:** refused, exit 1, naming the four pairs.
- **A PATH with bun, cargo and rustc but no npm:** the check passes and the build goes on.

CI's `linux-app-build` lane runs `tauri build` through `scripts/build-app-appimage-linux.sh`, inside the
`scripts/ci-app-image` container, which installs bun and no npm. So it passed on trees with mismatched pairs:
run 41149623515 at #791's 7ce03eff, with two. A host with npm refuses those same trees, including a Mac running
`tools/selfhost/selfhost` or the release scripts (`scripts/build-app-dmg-macos.sh:146`,
`scripts/build-app-appimage-linux.sh:138`, no ignore flag in either).

`release.yml` runs those scripts directly on hosted `macos-15` and `ubuntu-22.04` runners. That they carry npm,
and so would refuse, is assumed from those images' usual contents: no release has run since the mismatch.

## History

The bun re-resolve at 92e8fa3b (2026-10-21) moved the npm side past the Rust side. #791's delta review raised it
nine days later, and #791 took the four pairs to none.

## Bounds

- **Builds only:** it stops a build, not an installed app.
- **Not fixed by #791's move:** it moved lock entries, and the manifests still float (`"2"` in Cargo, `^2` in
  `package.json`), so the next `cargo update` or bun re-resolve can open a mismatch again.
  *(Note, 2026-12-28: since #1166 the lowest versions are 2.9 for the dialog plugin and 2.14.1 for the updater, on both
  sides. The process plugin is still at 2. All can still move up, so a mismatch can come back.)*
- **The check itself is fast:** it reports before any compile.

## Done when

A PR that leaves a Tauri crate and its npm package on different major or minor versions fails a lane.
