# owed/release-readiness/t9/03 — The Linux-built guests differ between an Odin build and a CI build of one commit

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** None (the arbiter's default, rr-owed-t9-03-1; the operator may set it), but
> the first release waits for owed t9/163, which is to end these causes for a release build. The
> mirror arm, which blocked Gate RELEASE (REL-5), shipped in PR #1060: a release draft lists the
> hashes of the guests it ships (no Windows guest). Since #1136 it says how to rebuild the macOS and
> the Firecracker guest with Docker, and in a release build these causes are gone. What is left shows
> only to someone who compares ordinary builds, or rebuilds the Linux base image on another host.
> Function is unaffected.
> **Filed:** 2026-10-18 — release-readiness/T9 (step 0, the cross-host pair)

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

What was left then is the mirror (above), and two causes found with that fix:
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

- `rust-src`: one more `--remap-path-prefix`, for the component's std sources.
  It removed the strings on a Mac; it is not tried on a Linux host.
- The docker export: build with podman only, or restore the files it changes
  from the image's own layer. Neither is tried.

**Shipped so far: the mirror, in PR #1060** (`rr-release-guest-hashes-1`). The release builds once and publishes the hashes. The draft's text lists the sha256 of the archives of the macOS guest, the Firecracker guest and the Linux base image, and the sha256 of the Firecracker guest's two unpacked files, and a draft with one of these five missing is refused. Two sentences say how to rebuild the Firecracker guest and compare: with podman and a toolchain without `rust-src`, while the mirror still has the same versions; and to compare the unpacked files where another `tar` or `zstd` gives another hash.

**Not shown.**
- The step has not run at a tag. It was tried on made-up files, a missing hash included.
- Whether another version of `tar` or `zstd` really gives another hash. With zstd 1.6.0 the number of threads made no difference (100 MB, 1, 4 and 8 threads).

**What is left.**
- The `rust-src` component still changes the entrypoint; no script remaps its paths.
- A docker export still differs from podman's.
- The Linux base image was never compared across two hosts.
- Nor was the Windows guest. So the draft's two sentences name the Firecracker guest alone.
- Owed t9/163 is to end these causes for a release build. Until its PR the rebuild names podman.

**2026-12-27, t9/163's second change.** A release now builds the macOS and the Firecracker guest in the release mode,
and there these causes are gone. The rebuild names Docker, no longer podman. This item stays open for what is still
built the old way: ordinary builds of every guest, and the Linux base image.

Tried that day, before any tag, with the guest sources of commit `72c6e2c3` (run 52206888840: the release's guest jobs
and the weekly run's Windows pair, with the uploads taken out). Two hosted runners each built every guest, and both gave
the hash of a build made on a Mac with Docker some hours before:

| Guest | sha256 | Build, rebuild |
|---|---|---|
| macOS, the archive | `8e5e7be23588e7d82291835c5ecc55fe53ebfc214e95114ea93049e6698c6e7a` | 8 min, 2 min |
| Firecracker, the archive | `51d46b8bcf8de42eb402e0cbc0f3f7389f2edb9d372969456c40483532c11ac3` | 43 min, 34 min |
| Windows, the raw disk | `0162bab30ac8f78cc916d0d2c3addcaaed20568604f6f528b5329f14eb604c26` | 27 min, 25 min |

Then the two that a release ships were booted, as built on the Mac:
- Firecracker, on a Linux machine with KVM: 4 tests through `proxd` and the 20 of the live tier passed, one of them
  without its internet part.
- macOS, on an Apple Silicon Mac: `scripts/gate.sh avf`, 91 tests passed, one of them marked leaky by the test
  runner (its cause was not looked for; owed t9/62 describes such marks), 12 of them without a part that has its own
  switch, nine of those the internet's.

It shows equal builds on one day, not a rebuild weeks later. Not tried: the draft with its list, the look for a
published release, and the weekly run's macOS and Firecracker jobs.
