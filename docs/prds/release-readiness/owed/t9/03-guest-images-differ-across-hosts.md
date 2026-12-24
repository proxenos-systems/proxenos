# owed/release-readiness/t9/03 — The Linux-built guests differ between an Odin build and a CI build of one commit

> **Status:** Fixed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE (REL-5), for the mirror arm: Someone who rebuilds a tagged guest on
> another host gets different bytes and cannot confirm the published image; function is
> unaffected. The mirror arm is ruled as part of REL-5's tag procedure (the item's Q1 paraphrase;
> `README.md` Close texts, the REL-5 entry's operator ruling of 2026-10-18; lines 2289-2292 at
> 6926b8cf). The linker and `/etc/hosts` arms, which could ship in 1.0 with the same-host
> claim (rr-owed-gates-1117-1), are fixed (PR #1005). The two causes found since (below)
> do not block it on their own, as long as what the release publishes for a rebuild names podman
> and a toolchain without `rust-src` (rr-owed-t9-03-1).
> **Filed:** 2026-10-18 — release-readiness/T9 (step 0, the cross-host pair)
> **Fixed:** PR #1060 (2026-12-24) — shipped .github/workflows/release.yml::archive-sha256; deviation the release publishes the hashes and pins no package source, and no script changed for rust-src or docker; pin none it is text that a release job writes at a tag, and no test runs that job; run none; applies when a release draft is made

## The gap

The Firecracker guest of `b85462d5` (the 0.29.0 close) built on Odin
(rootdisk `104565dc…`) differs from the one CI built and the close bundle
embeds (archive `237e1bac…`, rootdisk `e792df2d…`). Per-file, besides the
SELinux labels T9 fixed:
- **The entrypoint** (`e2869ffc…` on Odin, `dd8af11c…` on CI, 1,517,280 vs
  1,517,352 B). Every function symbol matches in name and size; the GOT,
  `__EH_FRAME_LIST__` and `__GNU_EH_FRAME_HDR` differ. The x86_64 musl link
  goes through the host `cc`, so the layout follows the host linker (the
  aarch64 stanza already pins `rust-lld`).
- **`/etc/hosts`**: an empty file only the CI runner's podman export adds
  (Odin runs podman 5.8.7).
- **apt packages the mirror moved** between the builds (curl, libexpat
  1.12.3 → 1.13.0, their dpkg records). The operator ruled Q1 on
  2026-10-18 (paraphrased): no pin for dev builds; a release tag pins
  `snapshot.debian.org` for its build or publishes its shas within the
  mirror window.

The Windows guest shares the recipe and very likely the first two causes
(not measured cross-host).

**2026-12-21, PR #1005.** The first two causes are fixed: the three x86_64
scripts link the entrypoint with the toolchain's `rust-lld` and scrub
`/etc/hosts`. CI's Firecracker guest (run 50979139074) and an Odin build of the
commit that run checked out are byte-identical, archive included
(`e1f1ae3a…`), at equal package versions. That is one pair on one evening, and
Odin's build packed a copy of a CI kernel, so it shows nothing new about the
kernel. The Linux rootfs and the Windows guest are not compared across hosts.

What is left is the mirror (above), and two causes found with that fix:
- **The `rust-src` component.** A toolchain that has it puts std source paths
  into the entrypoint as `/rustc-sysroot/…` instead of `/rustc/<commit>/…`: 20
  such strings on a Mac, none in Odin's or CI's binary, whose toolchains lack
  the component.
- **A docker export.** The scripts fall back to docker where podman is absent.
  Its export adds `/.dockerenv`, an `/etc/mtab` link and entries under `/dev`,
  and empties `/etc/hostname` and `/etc/resolv.conf` (Docker 29.10.2, on the
  pinned base image). The scrub covers only `/etc/hosts`.

## Bounds

Nothing ships an Odin-built guest; bundles embed CI's. It matters when
someone checks a CI-built image by rebuilding it elsewhere, which REL-5's
byte-honesty control may ask for at a tag. T9 claims same-host only.

## Candidate fixes

- The mirror, as ruled (Q1): the tag's build pins `snapshot.debian.org`,
  or the release procedure builds once and publishes the shas.
- `rust-src`: one more `--remap-path-prefix`, for the component's std sources.
  It removed the strings on a Mac; it is not tried on a Linux host.
- The docker export: build with podman only, or restore the files it changes
  from the image's own layer. Neither is tried.

**Shipped in PR #1060** (`rr-release-guest-hashes-1`). The draft's text lists the sha256 of the archives of the macOS guest, the Firecracker guest and the Linux base image, and the sha256 of the Firecracker guest's two unpacked files, and a draft with one of these five missing is refused. Two sentences say how to rebuild the Firecracker guest and compare: with podman and a toolchain without `rust-src`, while the mirror still has the same versions; and to compare the unpacked files where another `tar` or `zstd` gives another hash.

**Not shown.**
- The step has not run at a tag. It was tried on made-up files, a missing hash included.
- Whether another version of `tar` or `zstd` really gives another hash. With zstd 1.6.0 the number of threads made no difference (100 MB, 1, 4 and 8 threads).
- The Linux base image and the Windows guest across two hosts. So the two sentences name the Firecracker guest alone.
