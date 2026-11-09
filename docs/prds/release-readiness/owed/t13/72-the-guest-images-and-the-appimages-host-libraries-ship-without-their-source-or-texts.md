# owed/release-readiness/t13/72 — the guest images and the AppImage's host libraries ship without their source or texts

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** **Gate BETA, outside distribution (DIST-10)**: before any proxd bundle, AppImage
> or DMG goes outside the PBC. It does not gate an external TestFlight build of LLM Root, which
> carries none of these components.
> **Filed:** 2026-11-09 — the rr-licence-texts builder, from the operator's rulings rr-licence-texts-4 and rr-licence-texts-5; found while planning `owed/release-readiness/t13/59`; number assigned by proxenos-cf

## The gap

`owed/release-readiness/t13/59` covers the licence texts of the Rust crates and npm packages
compiled into each artifact. The artifacts also carry the following components, which that item
does not cover. No artifact ships a source or a source offer for them, nor their licence texts
beside the artifact's own:

- **The Firecracker guest's kernel.** `vmlinux`, built from Linux 6.6.87 by
  `assets/firecracker-guest/build-kernel.sh`, is in the guest image that the Linux proxd bundles
  and the AppImage carry.
- **The macOS guest's kernel.** `assets/macos-guest/Containerfile` installs Debian's
  `linux-image-cloud-arm64` (~:101). The guest image is embedded in the macOS `proxd`
  (`crates/proxenos-sandbox/build.rs`), so the macOS proxd bundle and the DMG carry it.
- **The Debian rootfs of each guest image** (trixie-slim, pinned by digest), plus the `node` and
  `bun` binaries copied into the Firecracker and macOS guests. The Linux `proxd` embeds the
  container-tier base-image rootfs (`crates/proxenos-sandbox/build.rs`). Its recipe deletes
  `/usr/share/doc/*` (`assets/base-image/Containerfile` ~:110-111), which holds each Debian
  package's `copyright` file. Whether the Firecracker and macOS guest rootfs keep those files is
  unchecked.
- **The AppImage's bundled host libraries.** `tauri build` bundles the build host's (Ubuntu
  22.04) webkit2gtk-4.1 and GTK libraries and their dependencies into the AppImage
  (`scripts/build-app-appimage-linux.sh` header; the repack removes only `libwayland-*` and
  `libepoxy`).

The repository is private, so the recipes in it are not available to an outside tester.

## Bounds

- Affected: the Linux and macOS proxd bundles, the AppImage and the DMG. The Windows bundle's
  `proxd` embeds the Windows HCS guest image, but no Windows bundle goes outside the PBC in the
  beta (the PRD's Gate BETA).
- LLM Root is unaffected: it carries no guest image and no bundled host library.
- Internal testing is not gated (rr-licence-1).

## The fix (chosen, rr-licence-texts-5)

Before any of the affected artifacts goes outside the PBC:

1. each one ships the licence texts of the components above (the Debian `copyright` files, the
   kernel's `COPYING`, and the bundled libraries' texts); and
2. each bundle's source for those components is published beside it.

The fix is engineering work, a later build session that proxenos-cf plans. That session's plan
sizes the per-build source archive (the kernel source at the exact version, with our config and
build script; the Debian source packages for the installed set; the AppImage's bundled
libraries), and says where it is hosted. It is not part of `owed/release-readiness/t13/59`'s
change. Counsel reviews the result in the single pre-launch review,
`owed/release-readiness/t13/71`; the gate does not wait for that review.
