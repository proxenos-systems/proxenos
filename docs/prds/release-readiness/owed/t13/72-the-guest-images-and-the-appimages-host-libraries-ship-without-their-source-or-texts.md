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

- **The Firecracker guest's kernel.** `vmlinux`, built from Linux 6.18.70 (6.6.87 before #1033) by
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
- **musl libc in each guest's agent.** `proxenos-agent-entrypoint`, which every guest image
  carries, is linked statically against musl (`assets/*/build.sh`). Its Rust crates' texts ship
  with t13/59's; musl's (MIT) does not.
- **The AppImage's bundled host libraries.** `tauri build` bundles the build host's (Ubuntu
  22.04) webkit2gtk-4.1 and GTK libraries and their dependencies into the AppImage
  (`scripts/build-app-appimage-linux.sh` header; the repack removes only `libwayland-*` and
  `libepoxy`).

When this was filed the repository was private, so the recipes in it were not available to an outside tester.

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

The fix is engineering work, a later build session that proxenos-cf plans. It is not part of
`owed/release-readiness/t13/59`'s change. The session works in this order (rr-licence-texts-5):

1. Its plan carries four measurements before any build work: the AppImage's bundled libraries,
   listed and sized; whether the build can fetch the exact source versions it just installed
   (the Ubuntu-built AppImage especially); the real archive size; and what the `node` and `bun`
   binaries bundle (their own third-party components and licences) and where each one's source
   comes from.
2. The build records a manifest per artifact: its packages and their versions, the kernel with
   its config, and every binary copied in from outside a package manager (`node`, `bun`) with
   its image digest and version.
3. Each bundle that goes outside the PBC has its full source on the same release, or in the same CI
   run (rr-source-archives-gate-1). Every release carries all four archives itself, also when an
   earlier one had the same.

The source of the MPL-2.0 crates in each artifact's graph joins that archive too. Until then each
artifact's licence file names where their source is published (rr-licence-texts-9). Pinning the
packages' versions is `owed/release-readiness/t9/03`'s, not this item's. Counsel reviews the
result in the single pre-launch review, `owed/release-readiness/t13/71`; the gate does not wait
for that review.

**State, 2026-12-22.** PR #1025 built both steps, and the item stays Owed. The first build on demand after it,
`ci.yml` on main, run 51251856065 at 350021ac0e38206ffe304024f15847cc0d052532, shows them for the three
`proxd` bundles. Each bundle carries `GUEST-LICENSES.txt` and the package list of each guest image in it.
These archives were packed and checked, and each went up before the image built from it, for 3 days, as long as the
bundles:

| Archive | Debian source packages | Packing step, of 30 min | Its whole job | Size |
|---|---|---|---|---|
| `source-runtimes` | none | 3 min 5 s, no limit of its own | 14 min 1 s of 30 | 422 MB |
| `source-linux-guests` | 153 | 3 min 4 s | 9 min 24 s of 60, kernel from the cache | 623 MB |
| `source-macos-guest` | 160 | 3 min 34 s | 10 min 1 s of 90 | 645 MB |
| `source-windows-guest` | 144 | 2 min 7 s | 17 min 19 s of 90, kernel built | 611 MB |

About 81 GB of the runner's 145 GB disk was free after each packing.

Not shown yet:

- The release's own path, which runs only at a tag: `source-appimage` packed on a CI runner, the AppImage and
  the DMG that `release.yml` builds with their texts, and the draft with its four archives. The item closes when
  one tag's run has shown it.
- The first hit of the Windows kernel's cache. The run saved an entry with the kernel's configuration, but for 6.6.87.
  PR #1033 changed the build script, whose hash is the cache's key, so that entry no longer matches: one build on
  demand has to build 6.18.70 and save it before a later one can restore it.
