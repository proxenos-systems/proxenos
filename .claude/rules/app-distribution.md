---
paths:
  - "app/**"
  - "scripts/build-app-*.sh"
  - "scripts/sign-app-dmg-macos.sh"
  - "scripts/codesign-proxd-macos.sh"
  - "scripts/package-proxd-bundle.sh"
  - "scripts/ci-app-*"
  - ".github/workflows/release.yml"
  - ".github/workflows/ci.yml"
---

# App + Linux packaging + release — invariant headlines (path-scoped)

Headlines only. Full normative text: `docs/architecture/invariants.md`
§"Control-plane app + distribution" + §"Linux packaging — AppImage + systemd
user service". Maintenance: a new headline for this subtree goes HERE, never
into CLAUDE.md; CLAUDE.md keeps only cross-cutting rules.

### Control-plane app + distribution
- The app is an ordinary IPC client (Principle 17, no authority); Rust↔TS DTO
  drift is a build error (ts-rs codegen, CI-checked).
- No UI element shifts already-placed elements (no-CLS): transient content
  fills a reserved slot or goes out-of-flow.
- The Fleet + Grants panes are ordinary READ surfaces over the wire (tags
  98/99), with no new authority. Their one write is the app core's key-scoped
  `[mesh].relay_selection` config edit. Grants decodes with the enforcement
  codecs.
- Updater: pinned pubkey, https-only endpoint, download+verify in the Rust
  core; the daemon helper ships with the app (one bundle, one version); no
  Mac App Store; a release build carries its tag's commit date, and the app
  says when that is more than 90 days ago, but never blocks.
- macOS signing is inside-out (`proxd` signed first with its entitlements);
  the release embeds the REAL guest image; the codesign self-probe is
  startup-logging only.
- A tag's macOS and Firecracker guest images are release builds
  (`assets/guest-snapshot`, `assets/guest-tools`): no live mirror, no host
  compiler, and no draft unless a rebuild gave the same hashes (invariants.md
  §"Build, image & versioning").

### Linux packaging — AppImage + systemd user service
- `proxd` never runs inside a sandbox-packaged app: the unsandboxed AppImage is
  the sole vehicle; Flatpak is a structural non-goal; `deb` a build
  convenience only.
- The `desktop` cargo feature stays OFF by default (the webkit2gtk-less `linux`
  `--workspace` gate stays types-only) and never regresses macOS.
- `proxd` resolution is installed-then-bundled; a bundled `proxd` is copied to
  `<state_dir>/bin/proxd` — the unit never ExecStart's the `$APPDIR` FUSE
  mount.
- Linux `proxd` bundles and the release AppImage embed the REAL Firecracker
  guest built from the same commit (a producer refuses a missing/empty one;
  only the self-hosted `linux` lane's tests set the hatch, sharing one unpack
  per guest hash) and carry the sha256-pinned `firecracker`
  VMM beside `proxd`, never the jailer; the VMM resolves env ▸ config ▸
  beside-the-executable ▸ PATH in the daemon and the doctor alike.
- The former container's image, which a release still builds, is built in the Firecracker guest's
  job, not in the AppImage's job, so its package manifest reaches the source
  archives.
- The shipped AppImage is REPACKED to exclude bundled
  `libwayland-*`/`libepoxy` (a HARD build step); updater artifacts are signed
  AFTER the repack.
- An app update never restarts the running daemon: the app OFFERS a refresh, on
  Linux as on macOS (no-op for a daemon that is not the app's to refresh).
