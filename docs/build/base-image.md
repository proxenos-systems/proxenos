# Guest image builds

How the images are made that every sandbox boots, and that `proxd` carries: the
macOS guest (AVF), the Firecracker guest (Linux) and the Windows guest (HCS).

The file is named after an image that is gone. `proxenos-base-image.tar.zst`, the
root filesystem of the Linux container, was built until `proxd` had no container
any more ([ADR 0039](../decisions/0039-every-sandbox-is-a-virtual-machine.md)).
Below it is called the Linux rootfs, and only measurements and hashes of it are left.

Maintainers reach this doc when they need to:

- Bump the pinned Debian digest (security update, breaking package
  change).
- Bump a guest's package set (e.g., add a tool that should always be in
  the rootfs).
- Verify a rebuild produces the same hash as an earlier build.
- Diagnose an image build failure on a new host.

## Where the pieces live

| Path | Purpose |
|---|---|
| `assets/macos-guest/`, `assets/firecracker-guest/`, `assets/windows-guest/` | One `Containerfile` and one `build.sh` for each guest: pinned digests, Node LTS + Bun donor stages, the packages, the entrypoint COPY; then the root disk and the archive. The Firecracker and the Windows guest also have a `build-kernel.sh`. |
| `assets/guest-*.sh`, `assets/guest-snapshot`, `assets/guest-tools/` | What the three share: the trust check, and the release mode ("Rebuilding a guest image", below). |
| `crates/proxenos-agent-entrypoint/` | The Rust binary at `/sbin/proxenos-agent-entrypoint` in every guest. Statically linked against musl. |
| `crates/proxenos-sandbox/build.rs` | Cargo build hook. On macOS it runs `assets/macos-guest/build.sh`. It never builds the other two: it copies the archive that `PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE` or `PROXENOS_PREBUILT_WINDOWS_GUEST_IMAGE` names, else it writes an empty placeholder. |

## What's in the rootfs

Every guest is a Debian-slim with ca-certificates, curl, Git, e2fsprogs, Node.js
LTS (with npm/npx/corepack;
`COPY --from` a digest-pinned `node:24-trixie-slim` donor stage —
v1.0/phase-4 design-notes decision 4, every first-class harness is
Node; the layering refinement is `docs/future/0015`), Bun (the `bun`
binary `COPY --from` a digest-pinned `oven/bun:1.4.4-debian` donor — the
in-repo offload CLI prefers it over Node, and it links only glibc so no
extra packages are needed), and the entrypoint binary. The macOS and the
Firecracker guest also have the OpenSSH client, tmux and `ncurses-term`; the macOS
guest has Debian's cloud kernel and `kmod`. Each `Containerfile` says why a package
is there.

`openssh-client` supplies `ssh` for Git-over-SSH and `ssh-keygen` for Git's
SSHSIG commit signing. Recipes that enable agent brokering use the daemon's
`SSH_AUTH_SOCK`; signing grants and destination network policy still govern
their requests. The package is included at image build time, so workloads
do not need to install it themselves.

## Why Debian Trixie

Trixie (Debian 13) shipped August 2025 and is current stable as of
May 2026. Reasoning for picking it over alternatives:

- **glibc 2.41**: matches what current prebuilt language tooling
  targets (`manylinux_2_34` Python wheels, modern Go cgo, etc.).
- **Full upstream security attention** through ~2030; Bookworm is
  oldstable and on LTS-pace fixes.
- **Reproducibility**: Debian's reproducible-builds infrastructure
  is the most mature of any general-purpose distro.
- **Tenant familiarity**: `apt-get install` is muscle memory.
  `python:slim`, `node:slim`, `golang:bookworm`, GHA Ubuntu
  runners, and the dominant agent-sandbox precedents (Daytona,
  Dagger, computer-use sandboxes) are all Debian/Ubuntu-derived.

Not Alpine: musl breaks too many prebuilt language binaries.
Not Fedora: ~3× larger and uncommon as a container base.
Not Distroless: it has no shell and no package manager.

## Pinned digest

Current pins, the same in all three `Containerfile`s:

```
FROM debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979
FROM node:24-trixie-slim@sha256:fc3d17e5f2086c620cceb5410af6a7b1e44e6e3079865fbd991101784c896fe6 AS node
FROM docker.io/oven/bun:1.4.4-debian@sha256:93d5032fe06d163427822dc1598f420363759bb18155c9cc90eb1be05a64a19e AS bun
```

Debian digest (13.8, made 2026-12-18) captured 2026-12-22 via `docker buildx
imagetools inspect debian:trixie-slim` (was 13.4, `cedb1ef4…`, captured
2026-05-07). Node donor digest (multi-arch index;
Node v24.24.0, an LTS line) captured 2026-12-22 via `docker buildx
imagetools inspect node:24-trixie-slim` (was Node v24.22.1, `43b9ba11…`,
captured 2026-10-21; 24.22.1 is the eMudhra-distrust floor). Bun donor digest (multi-arch
index; Bun 1.4.4, matching `.bun-version`) captured 2026-11-17 via
`docker buildx imagetools inspect oven/bun:1.4.4-debian` (was Bun 1.4.2,
`4f6e31d1…`, captured 2026-10-01). The three digests (Debian +
Node + Bun) are pinned in `assets/macos-guest/Containerfile`,
`assets/windows-guest/Containerfile`, and
`assets/firecracker-guest/Containerfile` — bump each pin in lockstep across
all three files. The Debian digest is also the build container of
`assets/firecracker-guest/build-kernel.sh` and
`assets/windows-guest/build-kernel.sh`; bump it there too (that moves the CI
kernel-cache keys, so the next `main` run of each job rebuilds its kernel once),
in `tools/licences/source-archive.sh`, whose container it is as well, and in
`assets/guest-tools/Containerfile`. The day in `assets/guest-snapshot` may not lie
before the day the new image was made: move it too, with its three sums, and build in
the release mode (both under "Rebuilding a guest image", below), which stops if the
packages of that day give another kernel.

To bump:

```bash
skopeo inspect docker://debian:trixie-slim | jq -r .Digest
# Update the FROM line in the three Containerfiles, and the places named above.
# Build each guest again ("Building locally").
# The archives' hashes change. Document the new ones below.
```

## Building locally

**The macOS guest** is built by cargo, on a Mac, as part of
`cargo build -p proxenos-daemon` or `cargo build -p proxenos-sandbox`. Cargo caches
the archive in `target/<profile>/build/proxenos-sandbox-<hash>/out/` and runs
`build.sh` again when one of these inputs changes:

- `assets/macos-guest/Containerfile` and `build.sh`
- `crates/proxenos-agent-entrypoint/src/` (the whole directory — watching
  only `main.rs` would silently ship a stale entrypoint)
- `crates/proxenos-agent-entrypoint/Cargo.toml`
- `crates/proxenos-proto/` (`src/`, `build.rs` and `Cargo.toml`) and `proto/`,
  which the entrypoint compiles
- `Cargo.lock` and the root `Cargo.toml` (most changes to these do not reach
  the entrypoint, and rebuild the image all the same)
- `assets/guest-trust-check.sh` (the trust check all three guests run)
- `assets/guest-release.sh`, `assets/guest-apt-snapshot.sh`,
  `assets/guest-snapshot`, `assets/guest-tools/Containerfile`,
  `rust-toolchain.toml` and the variable `PROXENOS_GUEST_RELEASE` (the release
  mode)
- `tools/licences/guest-licences.sh` and `.mjs`, `components.json` and
  `texts/` (the packages and licence texts, below)

It also runs again when a file of another guest changes, since `build.rs` watches
those too. With `PROXENOS_PREBUILT_MACOS_GUEST_IMAGE` set, cargo copies that archive
and builds nothing.

**The Firecracker and the Windows guest** are never built by cargo, because each
compiles a Linux kernel. Their `build.sh` runs by hand on Linux ("Manual run",
below) or in a CI job of its own. On Linux and Windows `cargo build` needs no
container engine.

### Packages and licence texts

Each guest's `build.sh` writes two files beside its archive, never
into the image:

- `<archive name>-packages.jsonl`: one JSON object for each Debian package, with
  its version, its source package and the source's version;
- `<archive name>-LICENSES.txt`: the copyright file of every package, Debian's
  common licence texts, and the texts of what no package carries (Node.js, Bun,
  musl and the kernels we build).

The npm packages that come with Node.js keep their own licence files inside the
image and are not in the second file.

`tools/licences/guest-licences.sh` makes them from the image itself, and fails
the build when a package has no copyright file, or when
`tools/licences/components.json` names another Node.js or Bun than the image
holds, or another kernel than the build was asked for. So a bump of one of these
changes that file too, and the text under `tools/licences/texts/`. Nothing checks
musl's version: it comes with the Rust toolchain.

### Sources

In a run that builds a bundle (a dispatch, or a release tag), the job that builds an
image also packs the sources of its packages and its kernel, with
`tools/licences/source-archive.sh`, and uploads them before the image:

- `source-linux-guests`: the Firecracker guest;
- `source-macos-guest`;
- `source-windows-guest`, on a dispatch, and at a tag when the release has Windows files
  (`.github/release-windows.txt`).

`source-runtimes` holds what the images and the bundles share: Bun, Node.js and the
crates under the MPL-2.0. It goes up before any image, from `licence-texts` on a
dispatch and from a job of its own at a tag.

A dispatch's archives are kept 3 days, like its bundles. A release carries its own
(`docs/build/release.md`). What is in an archive and what proves it:
`tools/licences/README.md`, "The sources".

### Prerequisites

The build host needs:

- A container engine on `PATH`. On a Mac: Docker Desktop, or
  `brew install colima docker && colima start`. On Linux: `podman` or `docker`
  (Aurora/Fedora ship podman by default; Debian/Ubuntu hosts: `sudo apt install
  podman` or `docker.io`).
- The musl rust-std target of the entrypoint: `aarch64-unknown-linux-musl` for the
  macOS guest, `x86_64-unknown-linux-musl` for the other two.
  `rust-toolchain.toml` names both, so rustup installs them.
- `rust-lld`, which links the entrypoint: rustup's toolchain carries it (no
  distro toolchain was tried).
- `tar`, `zstd`, `bash`.

On a Mac `build.rs` checks for the engine and the musl target before
invoking the script and panics with a friendly install hint if
either is missing.

### Manual run (debugging)

To run a guest's pipeline outside cargo (`macos-guest`, `firecracker-guest` or
`windows-guest`):

```bash
OUT_DIR=$(mktemp -d)
OUT_DIR=$OUT_DIR WORKSPACE_DIR=/path/to/project-proxenos \
bash assets/firecracker-guest/build.sh
ls -la $OUT_DIR
sha256sum $OUT_DIR/proxenos-firecracker-guest.tar.zst
```

To list what the archive holds (a kernel and a root disk):

```bash
tar -I zstd -tvf $OUT_DIR/proxenos-firecracker-guest.tar.zst
```

## Firecracker micro-VM guest (byzantion/8.2)

The Linux Firecracker micro-VM tier (ADR 0023) embeds a two-file guest —
`vmlinux` (an ELF Linux kernel) + `rootdisk.ext4` (a read-only ext4 rootdisk
of the same Debian-trixie userland) — as `proxenos-firecracker-guest.tar.zst`,
consumed by `firecracker_guest_image.rs` (the `.hash`-sentinel unpack, the
`macos_guest_image` twin). Like the Windows guest, it is **never built at
cargo time** (the kernel compile is minutes); `build.rs` supplies it via the
`PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE` hatch, else an empty placeholder
(the tier is then absent).

**In CI** the `guest-image-firecracker` job (`ci.yml`, copied in
`branch-bundles.yml` and `release.yml`) builds it from the same commit on a
hosted runner. The Linux bundle producers (`proxd-artifact-linux`, and
`appimage-linux` in `release.yml`) point the hatch at it, so every Linux proxd
bundle — and the release AppImage's proxd — embeds the real guest. Only the runs
that build a bundle upload it, as the `linux-guest-images` artifact: a dispatch, or
a release tag. On a pull request, a
queue entry or a push the job shows that the guest builds.

The self-hosted `linux` lane (the KVM guests, never hosted) builds its own copy
from the same commit and points the hatch at it for the whole job. The daemon's
Firecracker-tier tests then run against this commit's guest, and the lane's
Firecracker live step unpacks it once into `RUNNER_TEMP` and boots its two files.
Where the `linux` job is hosted and main's kernel is in the cache, its last steps
build a copy too, for `proxenos-sandbox`'s live tests alone; they block nothing.

In `ci.yml` and `branch-bundles.yml` the job caches `vmlinux` and its
configuration, `vmlinux.config`, under a key made of the doc-baseline sha below
plus the hashes of `build-kernel.sh` and `build.sh`; it verifies every restore, and only `main`'s `ci.yml` run saves,
only a kernel whose sha matches the baseline. `release.yml` restores nothing:
it builds the kernel on every tag, and a sha that differs from the baseline
stops the run. With a real
guest embedded, every proxd-spawning test would unpack ~540 MB into its own
state dir, which produced 24 ENOSPC failures on a 16 GiB `/tmp` at
byzantion/8.5. The daemon tests' fixture therefore unpacks once per guest hash
and symlinks that copy into each state dir (in CI the copy sits on the
runner's disk), and the hosted lanes leave the hatch unset
(`docs/build/self-hosted-ci-runner.md`, "The daemon's Firecracker tests").

**On a seat**, an embedded guest is necessary but not sufficient. The tier is
offered only when the startup probe also passes:

- `/dev/kvm` opens read-write for the daemon's user (Fedora-family ships it
  0666; elsewhere add the user to the `kvm` group);
- the pinned `firecracker` VMM (`v1.19.0` or a later `v1.19.x`) resolves. The
  daemon looks in this order: `PROXENOS_FIRECRACKER_BINARY` ▸ config.toml
  `firecracker_binary` ▸ the `firecracker` beside the running `proxd` ▸
  `PATH`. **A Linux bundle ships it beside `proxd`** (since 2026-10-01; ADR
  0023 decision 7, as built): `assets/firecracker-vmm/fetch.sh` fetches
  upstream's x86_64 release (v1.19.0 today), checks the tarball and the
  binary against sha256 pins, and never extracts the jailer. selfhost stages
  it as `bin/builds/<sha>/firecracker`, beside that build's `proxd` (a flat
  install from before the build directories kept `bin/firecracker-<sha>`
  behind an alias); the AppImage copies it beside the stable `proxd`. A
  source build has no sibling and falls through to `PATH`; under the systemd
  user unit `PATH` is short, so name a hand-installed VMM in
  `<state_dir>/config.toml` instead.

On the seat the check is the daemon's startup log: `firecracker (micro-VM)
tier OFFERED`, or `... ABSENT: <reason>` naming the failed probe or the empty
embedded guest. From a checkout, `proxenos-doctor virtualization
[--state-dir <dir>]` checks the two host prerequisites, resolving the VMM in
the daemon's order, config.toml included (the doctor is not in the bundle, so
its beside-the-executable arm looks next to the doctor). The first start after
an update re-unpacks ~540 MB into `<state_dir>/firecracker-guest/` whenever the
embedded archive's sha changed. Six CI runs of three commits within three
hours gave one sha (§Reproducibility). What moves it: an image input; and,
inferred rather than measured CI against CI, the trixie mirror between two cold
CI builds (the apt layers are not snapshot-pinned; curl and libexpat differ
between the 2026-10-07 CI build and a 2026-10-17 Odin build, a cross-host
pair). A change in the hosted runner's own tools (`tar`, `zstd`, podman)
is unmeasured (`owed/release-readiness/t9/03`).

**By hand**, build it on a Linux host with `podman` (typically Odin), then
point the hatch at it and rebuild `proxd`:

```bash
# Measured on Odin (32 cores): ~140 s cold, ~60 s with $OUT_DIR/vmlinux
# already present (the kernel step is skipped then).
OUT_DIR=$(mktemp -d) \
WORKSPACE_DIR=/path/to/project-proxenos \
bash assets/firecracker-guest/build.sh
# -> $OUT_DIR/proxenos-firecracker-guest.tar.zst  (vmlinux + rootdisk.ext4)

PROXENOS_PREBUILT_FIRECRACKER_GUEST_IMAGE=$OUT_DIR/proxenos-firecracker-guest.tar.zst \
  cargo build -p proxenos-daemon --release
```

The kernel (`build-kernel.sh`) is `linux-6.18.70`, x86_64 `defconfig` + the
virtio delta (`VIRTIO_MMIO`(+cmdline devices)/`VIRTIO_BLK`/`VIRTIO_VSOCKETS`)
+ the in-guest-MAC delta (`SECURITY_LANDLOCK` + `SECCOMP_FILTER` + `MEMCG`) —
the tier runs the full in-guest MAC stack (ADR 0023 decision 5), unlike the
AVF/HCS guests. `make vmlinux` (ELF), not `bzImage`. x86_64 only
(aarch64-linux is `future/0051`). Its downloaded inputs are pinned in
`build-kernel.sh`: the build container is `debian:trixie-slim` by the same
digest as the Containerfile, and the `linux-6.18.70.tar.xz` tarball is
sha256-checked against kernel.org's signed `sha256sums.asc`. The apt toolchain
inside the container is not pinned (as in every guest image here); the CI
baseline check is what notices a toolchain that moved the kernel's bytes.

<!-- Firecracker guest SHA-256 baselines (recorded at the byzantion/8.2 close,
     2026-07-17) are in the "Verifying a rebuild" block below, beside the
     macOS/Linux/Windows baselines. The runtime net is the
     firecracker_guest_image.rs .hash sentinel. -->

## Reproducibility

What is measured (release-readiness/T9, 2026-10-16/17) is the claim: same
host, same commit, same toolchain, within one mirror state, with a warm layer
cache — except hosted CI's Firecracker guest, which was measured stable cold.
Two results are newer than T9, both of 2026-12-21, with their hashes in that
date's blocks under "Verifying a rebuild": the macOS guest is stable cold on one
Mac; and on Odin a pair of each Linux-built image matched although every build
ran its own package install.
Across hosts, three pairs are measured: a Firecracker guest's (after the table);
a macOS guest's between a CI build and a Mac's, where the entrypoint is the only
file whose content differs; and a macOS guest's between two CI runners of one
dispatch run, equal down to the archive (2026-12-24).
`owed/release-readiness/t9/02` has the last two and lists what was not compared.
Nothing more is claimed for ordinary builds, two Macs included. The release mode
has measurements of its own ("Rebuilding a guest image" below).

| Image | Host | Result |
|---|---|---|
| Firecracker guest | hosted CI (`guest-image-firecracker`) | archive `d869c867…` in all 6 runs of 3 commits (2026-10-16), cold every run |
| Firecracker guest | Odin (SELinux, rootless podman), layer cache warm | rootdisk + archive identical in three builds, with `no_copy_xattrs` (without it, every build differed) |
| Windows HCS guest | Odin, layer cache warm | raw ext4 identical in three builds, with `no_copy_xattrs`; `.vhdx` and archive per-capture (qemu-img GUIDs) |
| Linux rootfs (no longer built) | Odin, layer cache warm | archive identical in three builds |
| macOS AVF guest | thor (Docker Desktop, native arm64) | cache-warm pair identical; a `--no-cache` pair identical too with the recipe of `c059d1e9` (the 2026-12-21 block under "Verifying a rebuild"). With the recipe before it a cold pair differs in `/etc/machine-id` and the initrd's cpio inode numbers |

The rows for the Linux-built images are T9's, on the recipe before `1a057c92`
(`rust-lld`, the `/etc/hosts` scrub). With that change, a pair of each image on
Odin matched again (the 2026-12-21 block of those images under "Verifying a
rebuild").

Across hosts, two causes are fixed and two are open
(`owed/release-readiness/t9/03`). Measured 2026-12-21, one commit, before the
fix: an Odin and a CI Firecracker rootdisk with equal package versions differed
in the entrypoint alone (paths and file contents compared), because the x86_64
musl link went through the host's `cc`. Linked with `rust-lld`, the entrypoint
is one binary on Odin (GCC 16) and in a Debian container there (GCC 14).

The linker fix is shown on one pair, built the same evening with equal package
versions: the Firecracker guest CI built for #1005 and an Odin build of the
same commit are byte-identical, archive included. The kernel in Odin's was a
copy of a CI artifact, so the pair shows nothing new about the kernel. Ordinary
builds of the Windows guest are not compared across hosts.
The other fixed cause, an empty `/etc/hosts` that some container engines add on
export, is scrubbed.

Two known causes stay open. A build with an empty layer cache picks up the apt
mirror's current packages, so two such builds days apart can differ. And a
toolchain with the `rust-src` component puts other std source paths into the
entrypoint (seen on a Mac, not in Odin's or CI's binary).

Compare images built with the same container engine. Odin and CI use podman;
the scripts fall back to docker where podman is absent, and a docker export
changes more than the scrub covers: it also adds `/.dockerenv`, an `/etc/mtab`
link and entries under `/dev`, and empties `/etc/hostname` and
`/etc/resolv.conf` (measured with Docker 29.10.2 on the pinned base image).

Reproducibility levers:

- **Pinned base digest** — `debian:trixie-slim@sha256:...` resolves
  to the same image regardless of when you pull.
- **Deterministic entrypoint** — built with `-Ccodegen-units=1` and
  `--remap-path-prefix` (workspace, cargo home, rustc sysroot, and the
  per-`OUT_DIR` target dir, each in both literal and realpath form), with
  the outer cargo's rustc env cleared (`env -u CARGO_ENCODED_RUSTFLAGS
  RUSTC_WORKSPACE_WRAPPER RUSTC_WRAPPER`) so a wrapping `cargo clippy`/
  sccache can't change the binary. Without these the musl binary varies
  build-to-build (parallel-codegen ordering + leaked absolute paths) and
  by itself defeats reproducibility. It is linked with the pinned
  toolchain's `rust-lld`, so the host's `cc` does not decide its layout.
  The comment block in `assets/firecracker-guest/build.sh` explains why each
  piece is needed.
- **Artifact scrub** — `/var/log/**` and `/var/cache/ldconfig/aux-cache`
  are removed from the staged rootfs before it is packed; they carry apt
  install timestamps and host-specific scan ordering. The macOS guest also loses
  `/etc/machine-id`, a random ID the systemd package writes when it is
  installed. The two Linux-built guests also lose the empty `/etc/hosts` that
  some container engines add on export.
- **No copied xattrs** —
  `mkfs.ext4 -E no_copy_xattrs`. On an SELinux host every file in the
  builder's staging folder carries the container's label, whose MCS categories are
  random per run, and `mkfs.ext4 -d` would copy it into every inode
  (`future/0183`). `tar -xf` restores no xattrs, so the label is the only one
  there is to copy.
- **`SOURCE_DATE_EPOCH=1`** — fixes the mtimes in the root disk and in
  the macOS guest's archive; the other two archives have them at 0.
  The macOS guest's Containerfile also sets it for the apt
  install: `mkinitramfs` then writes a reproducible initrd, and the account
  systemd creates carries no build day in `/etc/shadow`.
- **`tar --sort=name --owner=0 --group=0 --numeric-owner`** —
  byte-stable directory ordering, no host-uid metadata.
- **PAX header tweak** (`exthdr.name=...delete=atime,delete=ctime`)
  — in the macOS guest's archive alone: deletes access/change times that vary
  across rebuilds.
- **A fixed `zstd` level** — deterministic given identical input and the
  same number of threads. The macOS guest's ordinary build uses one thread for
  each core.

The daemon's startup hash check is the regression net:
if a future rebuild produces a different artifact, the embedded hash changes,
the on-disk `.hash` mismatches, and the daemon re-unpacks. Drift surfaces
immediately on next daemon start.

### Rebuilding a guest image

The macOS, the Firecracker and the Windows guest have a release mode, meant to
give the same bytes from the same commit on another machine and another day.
`release.yml` builds the macOS and the Firecracker guest in it, rebuilds both on fresh
machines before there is a draft, and lists their hashes in the release's
`guest-images.sha256`; no tag has run so yet (`owed/release-readiness/t9/163`). When a release has
Windows files, it does the same for the Windows guest, but compares the disk that goes into it and lists no hash. Each
Monday `guest-rebuild.yml` rebuilds those of the newest release, and main's Windows
guest, which no release carries. Every other build, a dev bundle's included, is an
ordinary one, so do not expect it to match.

```bash
git clone https://github.com/proxenos-systems/proxenos && cd proxenos
git checkout <tag or commit>
scripts/rebuild-guest-image.sh macos        # or: linux, windows
scripts/rebuild-guest-image.sh macos --expect <sha256>
```

At a release's tag, and without `--expect`, the command compares with that release's
`guest-images.sha256`; not for `windows`, whose archive never comes out the same twice (below).

It needs git and Docker, on an Apple Silicon Mac or on Linux. podman is refused:
podman 5.7.0 wrote images without what their last build step makes
(`rr-guest-rebuild-r2-1`). An x86_64 machine also needs arm64 emulation in Docker,
because the compiler container is always arm64. A Docker that shares only your home
folder needs `--out` with a folder in there.

What the switch, `PROXENOS_GUEST_RELEASE=1`, changes in the three `build.sh`:

| | Ordinary build | Release mode |
|---|---|---|
| Debian's packages | the live mirror's, on the day of the build | those of the day in `assets/guest-snapshot`, from snapshot.debian.org; the packages that came with the pinned image move to that day too |
| The guest agent | the host's toolchain | the compiler container, `assets/guest-tools` |
| Packing | the host's `tar` and `zstd` | the compiler container's, with a fixed thread count |
| Root file system | exported from a container | as it was built; an export adds files of the engine's own (the macOS guest is copied out in a container in both modes) |
| A kernel with another sha256 than `build-kernel.sh` names | CI warns | the build stops |

**A new package day** in `assets/guest-snapshot` needs three new sums in
`assets/guest-apt-snapshot.sh`. Debian's signature says who made a package list, not on
which day, so each update in a release build compares the three signed lists with these
sums, and a missing, another or a fourth list stops it. Fetch them twice, better over two
networks, and take them only when they are equal:

```bash
day=20261226T000000Z
for list in debian/$day/dists/trixie debian/$day/dists/trixie-updates \
    debian-security/$day/dists/trixie-security; do
    curl -fsSL "http://snapshot.debian.org/archive/$list/InRelease" | shasum -a 256
done
```

The test table shows that other lists stop the build. It does not see a plain
`apt-get update` in place of the script's `update`: that still asks for the package day,
but compares no sums. No run shows a server that sends an older state.

**A new kernel sum.** A new kernel version, or another compiler in Debian, gives a
self-built kernel another sha256. An ordinary build takes the live mirror's compiler, and
a release build that of the package day. So one commit moves all of these: the package day
with its three sums, to a day that has that compiler; `KERNEL_SHA256` in the guest's
`build-kernel.sh`; every `FCGUEST_VMLINUX_SHA256` and `WINGUEST_BZIMAGE_SHA256` line under
`.github/workflows`; and the kernel's sum under "Verifying a rebuild" below. No test compares
the copies. One left behind in `release.yml` stops the next tag; another can go unreported.

It never falls back: without Docker, without a valid day, or with a kernel already in
the output folder it stops. Debian's own package source is back in the finished
image, so `apt` in a sandbox works as in an ordinary build.

For the macOS and the Firecracker guest the archive is compared. For the Windows guest it is
`rootdisk.raw`, the disk before its last conversion, because `qemu-img` writes
random ids into the `.vhdx`. The self-built kernels are compared in both cases, by
`build-kernel.sh`.

A draft of this mode was measured on 2026-12-22 and 2026-12-25, with one package day.
A Mac and GitHub's runners gave the same images: the macOS guest on an arm64
runner, the other two on an x86_64 runner. The macOS guest came out the same on
that Mac again three days later, without Docker's cache. On 2026-12-26 the
same build commands ran on that Mac with that day's packages, before the last checks
and the macOS guest's `no_copy_xattrs` were added: the macOS guest came out the same
twice without Docker's cache, and both self-built kernels as `build-kernel.sh` names
them. Not measured: `--no-cache` for the Firecracker and the Windows guest, a second
Mac, a Linux host with SELinux, a later month. A rebuild works only as
long as its downloads are still served, and nobody promises that for all of them.

### Verifying a rebuild

The recorded SHA-256 sums (add a block when an input changes). The lines on the Linux
rootfs, `proxenos-base-image.tar.zst`, are kept as a record: it is not built any more.

```
# A newer Debian image and Node.js 24.24.0 (2026-12-22): `faa19aad…` in place of
# `cedb1ef4…`, and `fc3d17e5…` in place of `43b9ba11…`. The two kernels in the next
# block were built in the older Debian image first, then once more in this one, on a
# Mac (Docker) and on a GitHub x86_64 runner (podman): the same bytes each time. No
# guest image has been measured again: every image hash below is of an older recipe.
#
# The two self-built guest kernels, linux-6.18.70 (2026-12-22) — the Firecracker
# guest's and the Windows guest's moved from 6.6.87 together
# (owed/release-readiness/t9/165). Each was built on a Mac (Docker 29.10.2, x86_64
# emulated) and on a GitHub x86_64 runner (Docker 29.4.2), with Debian's packages
# as of 2026-12-15 (gcc 14.2.0-19, GNU ld 2.44). Both machines gave:
#   * Firecracker guest kernel (vmlinux), 52,862,456 bytes, FCGUEST_VMLINUX_SHA256:
#       6a4285ad31ca4ef9c917471d413887c4791a59e2a46effa4992e2bc6c588391b
#   * Windows HCS guest kernel (bzImage), 14,513,152 bytes, WINGUEST_BZIMAGE_SHA256:
#       a314069d06c263c1e476eb22d1a7185802b4f32e2f4d02aadb9304750483bba0
# Both have booted: vmlinux in the live Firecracker tests on one native-Linux
# machine, bzImage on one Windows machine in all nine live tests of
# native_windows_vm.rs:
#   vm_create_exec_destroy_round_trip
#   vm_registry_create_exec_destroy_round_trip
#   live_hcs_workspace_share_roundtrip
#   live_hcs_ro_share_host_enforcement
#   live_hcs_share_semantics_matrix
#   live_hcs_vhdx_rootdisk_boot
#   live_hcs_per_exec_wall_clock
#   live_hcs_exec_caller_stop
#   live_hcs_a_refused_connect_names_its_reason_with_no_pointer_and_no_file
# live_hcs_ro_share_host_enforcement passed twice: as it was, and made stricter. Its
# old remount fails on 6.18 inside the guest (9p refuses its own cache=0x5), so the
# test no longer reached Windows' own refusal. The new one asks without the old
# options and fails unless the guest's own side is writable. With the share's
# ReadOnly flag taken out it fails, because the write lands in the host folder.
# These two were one hand run each, not panoptest runs: 1 passed, 0 failed; and,
# with `PLAN9_FLAG_READ_ONLY & 0` in crates/proxenos-hcs/src/document.rs, 0 passed,
# 1 failed. The check of the write's error text came after them; it was tried on
# their recorded output, not in a VM.
# linux-6.18.70.tar.xz is 92226180…, from kernel.org's signed sha256sums.asc. A
# d3ecb779… or e224dcfb… in the blocks below is 6.6.87.
#
# Linux rootfs with its licence texts (2026-12-22) — the image keeps every
# package's copyright file (owed/release-readiness/t13/72), so the rootfs hash
# in the next block is the recipe before this one. Built by build.sh in a
# rust:1.98-trixie container on a Mac (Docker 29.10.2, x86_64 emulated, zstd
# level 12, layers cached), once from build.rs and once from a shell, with the
# same result:
#     proxenos-base-image.tar.zst
#       399475fc93e8edb2d39518af7e610ccd1e430d3fa802a9c5eae4a1501752ae10
#       126,178,721 bytes
# build.sh unpacks the rootfs under OUT_DIR, so OUT_DIR has to be on a
# case-sensitive Linux file system. With OUT_DIR on a folder shared from macOS,
# the same build merged directories such as terminfo/A and terminfo/a, changed
# file modes and gave another hash, with no error.
#
# Linux-built images linked with rust-lld (2026-12-21) — the recipe of
# `1a057c92` (owed/release-readiness/t9/03). Each image was built twice on Odin
# by build.sh (podman 6.2.1, rustc 1.98.0); the second build had an empty
# /etc/hosts planted in its podman export. Every build ran its own package
# install; the layer cache gave at most the `ENV` step before it. Both builds of
# a pair gave:
#
#   * Firecracker guest (proxenos-firecracker-guest.tar.zst):
#       archive        e1f1ae3a22be52e269c5fcd5847a31dd6b192adbde797a9e122a9e3b456774f1
#                      132,468,641 bytes
#       rootdisk.ext4  9b456220c2c8d79b08eabbc086f48b69e0ea1e6da63d15cfc44fb8e539ccaf73
#     So did CI's artifact for PR #1005 (`guest-image-firecracker`, run
#     50979139074) and an Odin build of the commit that run checked out,
#     591b9ddf05ab42ec919c8e41888583da071df437 (`ed3fcfef` merged into main at
#     `3806e903`). Each of the two ran its own package install.
#     vmlinux d3ecb779… = FCGUEST_VMLINUX_SHA256, the pin:
#     CI compiled it, Odin's builds packed a copy of an earlier CI artifact's.
#
#   * Windows HCS guest: rootdisk.raw (ext4), the anchor, NOT shipped:
#       3f537a577f3ef0fa33f0b4ca9b04e6f18a82f199b2f7b32080053348a37bdd6c
#     NOT booted, and packed with a stand-in for the kernel, so no archive hash
#     is recorded.
#
#   * Linux rootfs (proxenos-base-image.tar.zst):
#       a75e5ae9f8f01828ebcdbc81a5f0033f5131d1bcd11aa0ed4dbc9b191f84d726
#       125,998,493 bytes
#
# All three hold one entrypoint:
#       28216e910c794a5babeb2e65cce24f66cddab408fdedbeaa0cd643757bec795b
#
# macOS AVF guest, two cold builds (2026-12-21) — the recipe of `c059d1e9`
# (owed/release-readiness/t9/02), on `38fd8cd1`. Built on thor (Apple
# Silicon, native arm64) by build.sh, made cold by a `docker` wrapper that adds
# `--no-cache` to `docker build`: Docker 29.10.2, rustc 1.98.0, zstd 1.6.0.
# Both builds gave:
#     archive       675e9b6d4378a1a024cbf711e374e364b3c61d5e90ced21633d7721876cec065
#                   165,481,356 bytes
#     vmlinuz       9a2e391bedc400db518c981af74177c59afb6698bb64a9f4e4d6e6e4db0ca87d
#     initrd.img    dd48433adad0cab6d64456b5ece79e349cdcadf533ce06661ba7550837aaddb2
#     rootdisk.raw  83cccb97e472c43eed85cc16be0334abff5bffb5060d99c729aa920e90316e0e
# The recipe before it, the same day on the same Mac, gave two archives:
#     3aca7724f1a605826671da5328811aff58750a400b36a3c1a5187a0093579a78
#     f7da6c5749be51faf066c0bc9ee639ebae3aa2baf5639c363fa656c3ad8a484d
# All four builds hold the same 144 packages at the same versions. NOT shown:
# another Mac, builds on different days, or a CI build.
# (2026-12-22: this Mac gave the same archive again, and a CI build was
# compared: one file of the rootdisk differs, the entrypoint;
# owed/release-readiness/t9/02.)
#
# release-readiness Bun 1.4.4 (2026-11-19) — the guest images at
# `ad9a6a9a`: the Bun donor oven/bun:1.4.4-debian (`93d5032f…`), and no
# BUN_G3_EXCEPTION in assets/guest-trust-check.sh. The Firecracker
# builds (CI and Odin) and the Windows build logged `guest-trust-check: ok
# (node 24.22.1, bun 1.4.4)`, as did the macOS build; the Linux rootfs's own
# check line was not captured. Logs: results/transcripts/BunBump/ (release-
# readiness PRD).
#
#   * Firecracker guest (proxenos-firecracker-guest.tar.zst) — the CI artifact
#     of the head (`guest-image-firecracker`, run 44522949960; the guest that
#     run's `linux` lane booted for its live tier):
#       625b0b8d5983b8275bd4e14353584a6154092c41e00ad30c8f1b397e6b4f2f9c
#     vmlinux d3ecb779… = FCGUEST_VMLINUX_SHA256, the pin. An Odin
#     build of the head (podman; booted by the sandbox crate's live tier on
#     Odin) differs, cross-host as T9 measured: archive
#       1d9caccc058fe5b61b2d7a7d95778a5f0024d2584cb6d7e613ce2e113a36a5d0
#     132,482,190 bytes; rootdisk.ext4
#       66b44c2c56f5fee9d953515739d2caf3405443f752062735178086525a17663e
#
#   * Windows HCS guest (proxenos-windows-guest.tar.zst) — built on Odin by
#     build.sh from the head's tree. NOT booted:
#     owed/release-readiness/t9/79.
#       - rootdisk.raw (ext4)  sha256 = 5b2ec4d9d809a51789b33ed06a471e6ab5e6168465375be79577c96b5d9aac78
#         the anchor; NOT shipped.
#       - rootdisk.vhdx        sha256 = d07e7a1779692be37fcaa62b557432a654927ff16417558eba07a525c62eac48
#         486,539,264 bytes, PER-CAPTURE (qemu-img header GUIDs); the first
#         Odin run's.
#       - archive              sha256 = 3a202c2d07351193a52b2622d42ae6bbf07433f1293fd7c7559d77415c5b9be2
#         130,563,794 bytes, per-capture; the first Odin run's.
#     bzImage e224dcfb… = WINGUEST_BZIMAGE_SHA256.
#
#   * Linux rootfs (proxenos-base-image.tar.zst) — built on Odin by build.rs
#     from the head's tree; booted on Odin (live_happy_path_create_exec_destroy,
#     in-guest bun 1.4.4):
#       f05ecd06a86a1d6fd70e69024fa5ced073720bf7724f1ff77298d031dfa79519
#     125,990,978 bytes.
#
#   * macOS AVF guest (proxenos-macos-guest.tar.zst) — the build.rs OUT_DIR
#     artifact of the full gate (the same in four build dirs); the AVF live
#     test at `ce7dbd40`, whose assets/ and sandbox build.rs equal the
#     head's, printed in-guest bun 1.4.4:
#       6bb32b39e8c5c51f7a8ed2e8c3fbe3826c5d65fdd09f900d15685bce54e0743c
#
# release-readiness eMudhra distrust (2026-10-25) — the guest images of PR
# #718 at its CI-accepted head `68161e46`: the Node donor 24.22.1
# (`43b9ba11…`), ca-certificates 20250419+deb13u1 from trixie-security, and
# assets/guest-trust-check.sh in every shipped stage (a failing check fails
# the build). The Firecracker, Windows and emulated macOS builds logged
# `guest-trust-check: ok (node 24.22.1, bun 1.4.2)`; the native macOS build
# replayed a cached check layer, and the Linux rootfs's build.rs output was not
# kept. Each was booted by a live leg of record results/EmudhraGuest.jsonl
# (release-readiness PRD).
#
#   * Firecracker guest (proxenos-firecracker-guest.tar.zst) — the CI artifact
#     of the head (`guest-image-firecracker`, run 39729848923; the guest that
#     run's `linux` lane booted for its live tier):
#       b0a1086b320f62bb4e2d3b0133739b6f079dfe936336a295e7b0aa857ebca65f
#     120,943,483 bytes. vmlinux d3ecb779… = FCGUEST_VMLINUX_SHA256, the pin,
#     unchanged. An Odin build of the head (podman; the odin legs booted it)
#     differs, cross-host as T9 measured: archive
#       a1b47ff5a050ca748081a79beed71edfa22f0d1821011b00b3586f9c0b468d6b
#     120,948,940 bytes; rootdisk.ext4
#       2c52e33861c6797e68c9769f2a0478338d897aded1fe2b78c0a16e8d0c306433
#
#   * Windows HCS guest (proxenos-windows-guest.tar.zst) — built on x86_64
#     Odin by a standalone build.sh run from the head's tree (podman; no CI
#     build: guest-image-windows runs only on a `main` dispatch); booted on
#     mjolnir:
#       - rootdisk.raw (ext4)  sha256 = 365d24825915318a746c25838bc2d043a61186ab79ae36f500ac8abfea39904a
#         the anchor; NOT shipped.
#       - rootdisk.vhdx        sha256 = 1b88978ef3c6669dc909bef94524b1728efa584d55386d7c70cd49149d779f13
#         452,984,832 bytes, PER-CAPTURE (qemu-img header GUIDs).
#       - archive              sha256 = 2714a8f190e302d39f4f17d3db0eeb9722baf04301e482dbd930a383140f91c5
#         119,043,584 bytes, per-capture.
#     bzImage e224dcfb… = WINGUEST_BZIMAGE_SHA256, unchanged.
#
#   * Linux rootfs (proxenos-base-image.tar.zst) — built on x86_64 Odin by
#     build.rs from the head's tree (podman; zstd -12, the dev default):
#       233968edad662cb68c851ca55b585753fb41f0fe7ffdf1b0466152aeb8f0aced
#     113,426,038 bytes, identical in both sandbox build dirs.
#
#   * macOS AVF guest (proxenos-macos-guest.tar.zst) — no CI build
#     (guest-image-macos runs only on a `main` dispatch). Two builds of the
#     head's inputs, both booted on mac-dev:
#       - native arm64, Docker 29.9.2 on mac-dev (the build.rs OUT_DIR
#         artifact; its trust-check layer a cache replay):
#           4717583c3171afaf94094263b5ae5b5c6a518857ec57eaab069f18095ad0f5c4
#         153,794,296 bytes.
#       - arm64 under qemu on x86_64 Odin (CI's build.sh command line and
#         inputs, but rootless podman 5.8.9 through a `docker` shim, not CI's
#         Docker):
#           04391acdd304fcb3f1406d40ba5bab1acde57a15443b13c18c965f36e74b58d0
#         153,799,398 bytes.
#     Host-CPU-specific like every macOS baseline; the shipped CI build (Docker
#     under qemu on ubuntu-latest) is first made by the next `main` dispatch or
#     release. The runtime net is the .hash sentinel.
#
# release-readiness/T9 (2026-10-18) — the reproducibility fix (`98cbc0cc`,
# mkfs.ext4 -E no_copy_xattrs), captured from the PR #681 head `db2d4942`
# (image inputs as at `98cbc0cc`; later commits touch docs and comments only).
#
#   * Firecracker guest (proxenos-firecracker-guest.tar.zst) — the CI artifact
#     of the head (`guest-image-firecracker`, run 39108145507; the kernel
#     rebuilt from source on that run, = FCGUEST_VMLINUX_SHA256):
#       d869c867962c5138efba6caf3c7fcbcdeb133973627bfd3d5cebf8bd94f48a36
#     119,758,650 bytes. rootdisk.ext4, 486,539,264 bytes:
#       e870ca6e000dd65464d913a60a4d466af7b6b6481be66e27fd334cbb82a05f1d
#     The same archive sha as six CI runs on 2026-10-16 before the fix: the
#     flag is a no-op on the label-free CI stage. An Odin build of the head
#     differs (archive b987645f…, rootdisk 7fcba271…, identical in three
#     Odin builds): cross-host, owed/release-readiness/t9/03. Not booted
#     here; the head's `linux` lane boots this artifact.
#
#   * Windows HCS guest (proxenos-windows-guest.tar.zst) — BUILD-PROVEN on
#     x86_64 Odin by a standalone build.sh run at the head (podman; bzImage
#     pre-seeded at e224dcfb…):
#       - rootdisk.raw (ext4)  sha256 = b7d5cde3c2609cb8f31bb078074e889d28e6a8366abe5f27b0957ed379389c13
#         the anchor: identical in three Odin builds (two at `98cbc0cc`, one
#         at the head); NOT shipped.
#       - rootdisk.vhdx        sha256 = 07f9403894f1391514229ea06ce49a188f593d9646ba30001fe674a8789e446d
#         452,984,832 bytes, PER-CAPTURE (qemu-img header GUIDs).
#       - archive              sha256 = 3a771fad9ca6e097199b906c7340bbdec98e97993702b12d61e3ab222576adf3
#         117,799,309 bytes, per-capture.
#     NOT live-proven: the 2026-07-22 Mjolnir boot below is of an older image.
#     The live check is mjolnir's next update (the .hash sentinel re-unpacks).
#
#   * Linux rootfs (proxenos-base-image.tar.zst) — unchanged bytes; re-built
#     on Odin at the head (its build.sh changed in comments only):
#       b12da961aefd0c9aea4a99fe3ef6b81b02f242242add3e5d6cba0e59e3b218b4
#     112,718,401 bytes (zstd -12), identical to two builds at `36116b62`.
#
#   * macOS AVF guest — NOT re-captured: no input changed.
#
# gortyn/6.2 S-b (2026-10-05) — the agent-refusal notice's guests, built from
# the code head `37d533cb` (gortyn/6.2-vm-notice, PR #512). The image inputs
# are gortyn/phase-6's: the S-a entrypoint (`f79007d2`: the one hardened
# /run/proxenos writer and the tag-18 arm), the security review's run-dir
# size (`3d120b81`), and main's guest changes since the Bun entry below
# (`0ce002aa` tmux + ncurses-term in the macOS guest, `f3339742`,
# `b47050c8`, `52673727`), merged in by `ffa479c5`. S-b changed no image
# input.
#
#   * macOS AVF guest (proxenos-macos-guest.tar.zst) — CAPTURED 2026-10-05 on
#     Apple Silicon (mac-dev) by the cargo build.rs OUT_DIR artifact, built
#     deliberately (`cargo build -p proxenos-sandbox` with the prebuilt
#     override unset and Docker Desktop up; the build dir's `output` names
#     this tree):
#       05a57a649843726731be40b53a4a46c8878057928a19642e1801bcc7d68ee3c0
#     153,074,173 bytes (+1,039,400 over the Bun 1.4.2 entry 3ec2c66d…).
#     All four sandbox build dirs of the night held this exact hash, and a
#     rebuild after a spliced entrypoint (23ed652b…) came back to it on
#     restore. Validated in-guest by
#     ssh_e2e::g1_macos::notice_avf_refusal_is_read_in_the_guest_and_its_lag_measured
#     (the daemon logged `macOS guest image unpacked hash=05a57a64…`).
#     Host-CPU-specific like every macOS baseline; the runtime net is the
#     .hash sentinel.
#
#   * Firecracker guest (proxenos-firecracker-guest.tar.zst) — the CI artifact
#     of the code head (`guest-image-firecracker` in run 37282886953; the
#     guest that run's `linux` lane booted for its live tier):
#       93f9c7ce492bf263d36aef81ff77ade2f6ddcfe86aebc7b0b11e398ddc7cc2f5
#     119,747,907 bytes. vmlinux d3ecb779… = FCGUEST_VMLINUX_SHA256, the
#     pin, unchanged. rootdisk.ext4, 486,539,264 bytes:
#       cb5bffe9dbfc9a6b38a12f86e24ff7423355d1332a36fd8f881137333d54a10f
#     a RECORD, not a pin: the rootdisk is not byte-reproducible run to run
#     (future/0183; an odin build of the same tree that night gave archive
#     275f55f9…, rootdisk 109c3bfd…). [release-readiness/T9: that pair is
#     cross-host, and Odin then copied its SELinux label into every inode.] Validated in-guest by
#     firecracker::live_refusal_notice_reaches_the_guest_and_the_newest_wins
#     (CI) and
#     ssh_e2e::notice::notice_firecracker_refusal_is_read_in_the_guest_and_its_lag_measured
#     (odin, this archive embedded: `Firecracker guest image unpacked
#     hash=93f9c7ce…`).
#
# Bun 1.4.2 rebuild (2026-10-01) — the Bun donor moved 1.3.14 -> 1.4.2
# (`docker.io/oven/bun:1.4.2-debian@sha256:4f6e31d1…`); the other inputs
# are main at `b4330a17`. The bun binary is now 79,500,640 bytes on amd64
# (1.3.14: 91,802,480), and still needs only glibc.
#
#   * macOS AVF guest (proxenos-macos-guest.tar.zst) — CAPTURED 2026-10-01
#     on Apple Silicon (this Mac) by the cargo build.rs OUT_DIR artifact:
#       3ec2c66d5691bfcebe055de73974cc975ef3458f0d5463acc1bcdb3206f88c41
#     152,034,773 bytes. Two OUT_DIR builds in the same tree, and both the
#     short-name and the docker.io-qualified spelling of the FROM line,
#     produced this exact hash. Validated in-guest by
#     sandbox_live_e2e_macos::live_macos_happy_path_create_exec_destroy
#     (`/usr/local/bin/bun --version` -> 1.4.2). Host-CPU-specific like
#     every macOS baseline (zstd -T0); the runtime net is the .hash sentinel.
#
#   * Linux rootfs (proxenos-base-image.tar.zst) — CAPTURED 2026-10-01 on
#     x86_64 Odin by a standalone build.sh run (podman; zstd -12, the dev
#     default, not the release -22):
#       5f2bb740e07e8adfdeea5dd7d70df9820b7db27b816677d279a65572422ea968
#     111,679,619 bytes. Validated in-guest by
#     sandbox_live_e2e::live_happy_path_create_exec_destroy on the
#     container tier (`/usr/local/bin/bun --version` -> 1.4.2).
#
#   * Firecracker guest + Windows HCS guest — NOT re-captured at this bump
#     (both are built out of band on Odin). Their Bun donor is the same
#     amd64 manifest as the Linux rootfs above; the entries below predate
#     it.
#
# gortyn/3.4 close (2026-09-15) — the images the REAL FLEET ran for the M3.4
# collection. The gortyn/3.3 entries below predate the two entrypoint
# commits of the 3.3 codex round — `2b8bcf87` (reap idle relay workers after
# agent EOF) and `c652c338` — the only changes to an image input
# (proxenos-agent-entrypoint, assets/) between that capture and `9130ce21`,
# so those entries no longer name what shipped. These are the baselines the
# 3.4-branch bundles actually embedded:
#
#   * macOS AVF guest (proxenos-macos-guest.tar.zst) — RE-CAPTURED
#     2026-09-15 on Apple Silicon (thor) by the cargo build.rs OUT_DIR
#     artifact, at the 3.4 branch head:
#       0dc7b26ac4e039b3c62bc36505667d5a8597252f8cdadcbc871d21befb73225e
#     149,358,813 bytes (+4 over the 2026-09-09 gortyn/3.3 build
#     20fc39db…, 149,358,809 bytes — the guest binary is what moved, per
#     the two commits above; the 4-byte size delta is recorded, not
#     explained). This is the image thor's seat-built, Developer-ID-signed
#     `proxd-9130ce21` carried for the M3.4 AVF dogfood leg; SUPERSEDES the
#     20fc39db… baseline in the gortyn/3.3 block below for anything
#     comparing against what actually ran.
#
#   * Linux rootfs (proxenos-base-image.tar.zst) — CAPTURED 2026-09-15 on
#     x86_64 Odin, rebuilt from the tree at `b3f0c568` for the G3 rig:
#       a21f21ce011d6614a6810e8a3d114359d25c7d5c37617ec55f2a1edf3185c627
#     The first Linux rootfs baseline recorded since 2026-06-17
#     (05d3f2b7…, the Bun-bearing rebuild below); the intervening rebuilds
#     were never captured here. Byte count NOT captured at the collection —
#     the rig consumed the artifact on odin and this record carries the
#     hash only; a later rebuild that wants a size delta must re-measure.
#
#   * Linux rootfs as SHIPPED to the odin seat — the unattested
#     branch-bundle run 35024467810 at `9130ce21` embeds an image whose
#     .hash sentinel reads:
#       7311e240c98fb1fd5bec4e751256f138b6a73b74c3f895e68c0e023b6634de04
#     This is the CI-built artifact, not a local rebuild, which is why it
#     differs from the a21f21ce… above at a neighbouring commit: a
#     different builder, not a different recipe. odin's seat unpacks this
#     one. Byte count not captured; read from the seat's sentinel.
#
# gortyn/3.3 rebuild (P3-31) — the VM guests gain openssh-client, the
# /etc/ssh/ssh_config.d/proxenos.conf Include drop-in, and the
# /usr/local/bin/proxenos-agent-entrypoint -> /sbin/proxenos-agent-entrypoint
# symlink (so `ssh_plumbing::GUEST_ENTRYPOINT` and the injected stanza are
# byte-identical on every tier), with the S7 entrypoint (the agent relay arm
# + the SshClientFiles handler):
#
#   * macOS AVF guest (proxenos-macos-guest.tar.zst) — CAPTURED 2026-09-09 on
#     Apple Silicon (thor) by the cargo build.rs OUT_DIR artifact:
#       20fc39db6c7bae9e1b1884daf52c9d1eb99ebc18c23a92e5c397ef8b7144ef36
#     149,358,809 bytes (+1,374,004 over the 2026-09-08 pre-3.3 build
#     30d64dd9…, 147,984,805 bytes — the OpenSSH client). The /run/proxenos
#     mountpoint for the gortyn/3.3 run-dir tmpfs is made by the
#     /sbin/proxenos-init trampoline at boot, NOT baked into the rootdisk:
#     Debian's initramfs-tools mounts a tmpfs on /run and moves it into the
#     real root before switch_root, so a rootdisk /run/proxenos is shadowed
#     (observed: the entrypoint's prelude exit 64, `mount "tmpfs" ->
#     "/run/proxenos": No such file or directory`, on an image that baked
#     it). Validated by `scripts/gate.sh avf` (13 tests, the four VM-booting
#     ones green again after the S7b tmpfs token) and the G1 AVF rig
#     (`ssh_e2e::g1_macos`). Host-CPU-specific like every macOS baseline
#     (zstd -T0); the runtime net is the .hash sentinel.
#
#   * Firecracker guest rootdisk (rootdisk.ext4) — RE-CAPTURED 2026-09-09 on
#     x86_64 Odin (was 027a9ba2…, 2026-07-21):
#       7355ca6743fe3401d34c502164085d1a4bf6bbf74db5d1db7eaae79e45d77d03
#     486,539,264 bytes (unchanged size — the 16 MB-rounded ext4). The SHA
#     moved for the package set + the S7 entrypoint. /run/proxenos was
#     already baked (byzantion/8.2) and is the run-dir tmpfs mountpoint on
#     this tier (no initramfs: the kernel boots the rootdisk directly, so
#     the baked directory is what the guest sees).
#
#   * Firecracker guest archive (proxenos-firecracker-guest.tar.zst) —
#     RE-CAPTURED 2026-09-09 on x86_64 Odin (was 5dc990a2…, 2026-07-21):
#       f1b3f4df33e640b3caf2cbcaa69e08014436b78122d51abb7404955f08742313
#     115,760,318 bytes. vmlinux UNCHANGED (d3ecb779…, below) + the rootdisk
#     above. Staged at ~/fc-guest-out on Odin (the prebuilt hatch's input);
#     never embedded for gate runs (the ENOSPC trap, tools/fleet/fleet.env).
#
# Bun-bearing rebuild:
#
#   * macOS AVF guest (proxenos-macos-guest.tar.zst) — CAPTURED 2026-06-17
#     on Apple Silicon (this Mac):
#       64685afe2bed6691166bfe1579c33c6ba48503fb0a059bfb99482c26de302bad
#     147,954,725 bytes (+~26 MB over the pre-Bun 122 MB; the bun binary is
#     ~92 MB at /usr/local/bin/bun in the rootdisk). Byte-reproducible here:
#     the cargo build.rs OUT_DIR artifact and a standalone build.sh run both
#     produced this exact hash. Validated in-guest by
#     sandbox_live_e2e_macos::live_macos_happy_path_create_exec_destroy
#     (`/usr/local/bin/bun --version` -> 1.3.14). This SHA is host-CPU-specific
#     (zstd -T0 thread count varies by chip family — see the "Reproducibility"
#     note in assets/macos-guest/build.sh); a different Mac re-unpacks on first
#     daemon start via macos_guest_image::unpack_if_needed's .hash sentinel.
#     No committed code constant tracks it — a doc baseline only.
#
#   * Linux rootfs (proxenos-base-image.tar.zst) — CAPTURED 2026-06-17 on
#     x86_64 Aurora (this devbox):
#       05d3f2b742d423f02e9a6ea5be05380daac33ea6717b9faf4bc101dceff85b50
#     94,491,766 bytes (+~26 MB compressed; +26,105,237 bytes over the
#     pre-Bun PTY baseline a2a26622… below, 68,386,529 bytes). The bun
#     binary is ~92 MB uncompressed (91,802,480 bytes) at /usr/local/bin/bun;
#     zstd --ultra -22 packs it down to the ~26 MB .tar.zst delta. Byte-
#     reproducible here: the cargo build-profile and the gate's clippy/test-
#     profile proxenos-sandbox OUT_DIR artifacts (distinct fingerprints,
#     separate build.sh runs) both produced this exact hash. Validated
#     in-guest by sandbox_live_e2e::live_happy_path_create_exec_destroy
#     (`/usr/local/bin/bun --version` -> 1.3.14). The Node and Bun donor
#     digests match assets/macos-guest/Containerfile (bumped in lockstep);
#     the macOS AVF guest baseline is recorded above.
#
#   * Windows HCS guest (initrd.img) — RE-CAPTURED 2026-07-22 on x86_64 Odin
#     at the byzantion/9.8 re-pin (was 256f0b65…, 2026-06-30), via
#     assets/windows-guest/build.sh:
#       9992572642a56025c810c41f0d80601cf9b64d67a00311f84479f8d01f3ec6f2
#     147,743,051 bytes. The SHA moved because the embedded entrypoint moved
#     since 2026-06-30: the byzantion/9.4 `proxenos.mount9p` guest-mount
#     branch (the branch the 9.7 vp9fs share tokens target — REQUIRED for the
#     9.8 A1 mount; the Windows twin of the FC 9.4 rootdisk move below) plus
#     the byzantion/8.2 MAC-stack arming in the same crate. Still the M12.6
#     FAT flagship initramfs: a gzip-cpio (newc) image of the
#     Debian-trixie-slim rootfs + Node 24 + Bun + curl/git/ca-certificates +
#     the static x86_64-musl entrypoint + the /sbin/proxenos-init trampoline.
#     An initramfs is a writable tmpfs root (NOTE the RAM floor: it unpacks to
#     ~0.5 GiB and the rootfs tmpfs caps at RAM/2, so sandboxes need >= 2 GiB
#     — the 9.8 run-surfaced finding). The VHDX rootdisk LANDED at byzantion/9.9
#     (docs/future/0037 Resolved; A4 recorded, results/M9.9.jsonl) and the fat
#     initramfs's boot arm WAS REMOVED at byzantion/9.10 (VHDX-only boot) —
#     this baseline is HISTORICAL: no shipped code path consumes an initrd.img.
#     Supersedes 256f0b65… (147,702,108 bytes, 2026-06-30), the M12.5a
#     control-only initrd (7e0f45ac…, 30,255,870 bytes, NO Node/Bun), and the
#     pre-selftest M12.4 dcc659cb….
#
#   * Windows HCS guest kernel (bzImage) — REBUILT 2026-07-22 on x86_64 Odin
#     at byzantion/9.8 with the shares+rootdisk config delta (CONFIG_SCSI /
#     BLK_DEV_SD / HYPERV_STORAGE / EXT4_FS / NET_9P / NET_9P_FD / 9P_FS added
#     to the --enable list AND the FC-style mandatory-config assertion loop),
#     and found BYTE-IDENTICAL to the 2026-06-30 build:
#       e224dcfb02e50c3ce23c186dea69bc37ed41ab4f21b27cc69e754d57fbf6a8fc
#     13,067,264 bytes. All seven were ALREADY =y in the resolved config —
#     defconfig members (the FC 9.4 NET_9P/9P_FS finding's twin), with
#     HYPERV_STORAGE `default HYPERV` (on ever since the M12.5a delta enabled
#     CONFIG_HYPERV) and NET_9P_FD `default NET_9P` — so the 9.8 change is
#     assertion-only: it guards against a future defconfig silently dropping
#     shares (9.7/9.8) or VHDX-rootdisk (9.9) support; ONE kernel serves both
#     arcs. (Recast of the S2-era premise: the kernel was NEVER the shares
#     blocker — the pre-9.8 initrd's entrypoint, which predated the mount9p
#     branch, was.) linux-6.6.87, x86_64 defconfig + the hv_sock delta
#     (CONFIG_HYPERV / HYPERV_VSOCKETS / SERIAL_8250(_CONSOLE) / BLK_DEV_INITRD
#     + RD_GZIP / DEVTMPFS(_MOUNT)) — reproducing ADR 0013's Stage-B kernel so
#     the Windows tier is self-contained (its own kernel, NOT the host's WSL2
#     copy). byzantion/9.9's archive embeds bzImage + rootdisk.vhdx together as
#     proxenos-windows-guest.tar.zst via windows_guest_image.rs (M12.5a shipped
#     bzImage + initrd.img; mirroring the macOS embed; .hash-sentinel unpack + an
#     icacls S-1-5-83-0 RX grant), and build.rs consumes it through
#     PROXENOS_PREBUILT_WINDOWS_GUEST_IMAGE (the Linux kernel + ext4/VHDX rootdisk
#     are unbuildable on a Windows host). CI's guest-image-windows job caches
#     this bzImage keyed on build-kernel.sh's hash and verifies every restore
#     (and gates every save) against the sha above — a kernel repin moves every
#     copy ("A new kernel sum" above) in the same commit as this baseline.
#
#   * Windows HCS guest archive (proxenos-windows-guest.tar.zst) — RE-CAPTURED
#     2026-07-22 on x86_64 Odin via assets/windows-guest/build.sh at the
#     byzantion/9.9 VHDX cutover (was 896ce18c…, 158,775,437 bytes — the 9.8 FAT
#     initramfs archive):
#       4063af8b92cacbaf81a156965afda4f359ad647dff3626e310c9f8380a9f002b
#     114,778,039 bytes. bzImage (byte-identical, above) + a read-only
#     ext4-in-VHDX rootdisk packed together (zstd -19) — the artifact
#     windows_guest_image.rs embeds + unpacks; the guest boots initrd-less from
#     it (HCS attaches the VHDX over SCSI -> /dev/sda, root=/dev/sda ro). The
#     rootdisk is demand-paged (no RAM-resident initramfs unpack), so the Windows
#     tier's memory floor drops to 1 GiB (the 9.9 dividend over the 2 GiB floor).
#       - rootdisk.raw (ext4)  sha256 = 88e623c3268a3cdfcc9441668f93312ec999ca6aa7ff9e80edd71c3c680f7851
#         the BYTE-STABLE anchor: reproducible mkfs.ext4 -d output; NOT shipped.
#         (release-readiness/T9: this Odin capture predates no_copy_xattrs;
#         T9 measured that pre-fix Odin builds carry a per-run SELinux label,
#         so a rebuild is not expected to reproduce this sha (inferred: this
#         image itself was not re-checked). The raw ext4 is same-host
#         reproducible on Odin since 98cbc0cc.)
#       - rootdisk.vhdx        sha256 = 2faf766fe061cdcf29e594156da74cbf5bd68b602819c4b33f45830b4d4d72f0
#         461,373,440 bytes — PER-CAPTURE: qemu-img -O vhdx stamps random header
#         GUIDs, so the .vhdx and the archive that wraps it are NOT byte-stable;
#         the ext4 anchor above is what a rebuild reproduces.
#     LIVE-PROVEN on Mjolnir 2026-07-22 (results/M9.9.jsonl PASS, bare-backend
#     A4): boots from the VHDX at 1 GiB, /dev/sda ext4 RO, a write to / refused
#     (EROFS), /scratch tmpfs writable, clean COM0 console — and the legacy
#     initramfs archive (staged at …-legacy) still booted (archive-selects-boot;
#     that arm was REMOVED at byzantion/9.10). The brokered recipe-launch
#     flagship on the VHDX guest is RECORDED (results/M9.10.jsonl, Mjolnir
#     2026-07-22 — the phase-9 Windows merge gate). Supersedes the 9.8 FAT
#     archive (896ce18c…; its A1–A3 vp9fs-share detail now in git history). Doc
#     baselines only (the runtime net is the .hash sentinel).
#
#   * Firecracker guest kernel (vmlinux) — CAPTURED 2026-07-17 on x86_64 Odin
#     via assets/firecracker-guest/build-kernel.sh; UNCHANGED at byzantion/9.4:
#       d3ecb779914f2dedc5a90929ceaf77da3aab691cb240a861437fabdefccf2fd8
#     51,000,016 bytes. linux-6.6.87, x86_64 defconfig + the virtio delta
#     (VIRTIO_MMIO(+CMDLINE_DEVICES) / VIRTIO_BLK / VIRTIO_VSOCKETS) + the
#     in-guest-MAC delta (SECURITY_LANDLOCK / SECCOMP_FILTER / MEMCG) — the ELF
#     `vmlinux` (make vmlinux, NOT bzImage) Firecracker PUTs to /boot-source.
#     Unlike the AVF/HCS guests, this kernel carries the security options that
#     let the guest run the FULL in-guest MAC stack (ADR 0023 decision 5).
#     byzantion/9.4 added CONFIG_NET_9P + CONFIG_9P_FS to the build's --enable
#     list AND its mandatory-config assertion loop (for writable host Bind
#     shares, `trans=fd` is 9pnet core). Both are already `=y` in this
#     defconfig, so the addition is assertion-only (it guards against a future
#     defconfig silently dropping 9p) and the vmlinux SHA is UNCHANGED — the
#     rebuilt kernel is byte-identical (verified: `strings vmlinux` shows the
#     `9pnet_fd` trans=fd transport was already compiled in).
#     RE-CONFIRMED 2026-10-01 on Odin, byte-identical, after build-kernel.sh
#     pinned its two downloads: the build container by the Containerfile's
#     Debian digest, and linux-6.6.87.tar.xz by sha256 (8957e5c2…, from
#     kernel.org's signed sha256sums.asc). The toolchain that day was gcc
#     (Debian 14.2.0-19) and GNU ld 2.44. CI's guest-image-firecracker keys its
#     kernel cache on this sha and refuses to cache a kernel that does not
#     match it. A repin moves every copy ("A new kernel sum" above) in the same
#     commit as this baseline.
#
#   * Firecracker guest rootdisk (rootdisk.ext4) — RE-CAPTURED 2026-07-21 on
#     x86_64 Odin at the byzantion/9.4 re-pin (was 87b65e65…, 2026-07-17):
#       027a9ba264240d8b69952b55055c6eb8cddcfff022d0ef60d5a0da22bb247e48
#     486,539,264 bytes (unchanged — the ext4 is a fixed 16 MB-rounded size).
#     A read-only ext4 (mkfs.ext4 -d; EROFS-enforced) of the Debian-trixie-slim
#     rootfs + Node 24 + Bun + curl/git/ca-certificates + the static x86_64-musl
#     entrypoint + the /sbin/proxenos-init trampoline. The SHA moved because the
#     entrypoint gained the byzantion/9.4 `proxenos.mount9p` guest-mount branch
#     (the writable-Bind 9p share). Large on disk (64 MB headroom) but
#     demand-paged over virtio-block — not RAM-resident; the empty ext4 space
#     compresses to ~nothing in the archive.
#
#   * Firecracker guest archive (proxenos-firecracker-guest.tar.zst) —
#     RE-CAPTURED 2026-07-21 on x86_64 Odin via assets/firecracker-guest/build.sh
#     at the byzantion/9.4 re-pin (was 685a4599…, 2026-07-17):
#       5dc990a25cb12fdf34f37762188aa508aba44294e006a2f2ee77288d569b1aca
#     114,552,362 bytes. vmlinux (unchanged) + rootdisk.ext4 (the 9.4 mount9p
#     entrypoint) packed together (zstd -19) — the artifact
#     firecracker_guest_image.rs embeds + unpacks. LIVE-PROVEN on Odin
#     2026-07-21: a real Firecracker micro-VM with a writable host Bind served
#     as a 9p share round-trips both directions (guest writes /workspace ->
#     host observes; host writes -> guest reads) and execve's a binary out of
#     the cache=mmap 9p mount (the S8 probe: node v24.16.0 from the share; an
#     npm-installed esbuild was descoped from the test) — firecracker::live_fc_writable_bind_roundtrip.
#     The 2026-07-17 in-guest-MAC flagship (live_boot_handshake_exec_and_mac_stack)
#     stands unchanged. Doc baselines only (the runtime net is the .hash sentinel).
#
# PTY-attach baseline — captured 2026-06-14 on x86_64 Aurora at the
# v1.0/8.1 youki PTY live pass (the devbox close-out the 8.1 plan
# deferred here). Input delta over the inference-pump baseline: the
# entrypoint gained the PTY exec mode (openpty + the PTY frame handlers,
# v1.0/8.1) AND the youki PTY substrate fix landed this session — the
# agent's landlock ruleset now grants file-RW + device-ioctl on the
# /dev/pts devpts subtree (`DEFAULT_WRITABLE_DEVICES`, linux.rs). The
# paired devpts OCI mount is daemon-side (`oci_spec.rs`) and is NOT a
# base-image input, so it does not move this hash. Artifact 68 MB
# compressed (68,386,529 bytes; the PTY code + landlock grant are
# entrypoint code, not a new payload). Verified byte-reproducible: the
# cargo build-profile and clippy-profile proxenos-sandbox OUT_DIR
# artifacts both produced this hash.
#   $ sha256sum target/debug/build/proxenos-sandbox-*/out/proxenos-base-image.tar.zst
#   a2a26622e7425db54ed2ba6a8713a91bb90cfb03d08a1716225a74f9f9a1025e  proxenos-base-image.tar.zst
#
# Inference-pump baseline (bisect reference) — captured 2026-06-12 on
# x86_64 Aurora at the v1.0/7.4 youki pass. Same image as the 4.7
# baseline (trixie-slim + ca-certificates curl git wget bash + the
# node:24-trixie-slim donor payload, node v24.16.0, npm 11.13.0); the
# input delta was the entrypoint gaining the v1.0/phase-7 inference pump
# (`PROXENOS_INFERENCE_LISTEN` / `/run/proxenos/inference.sock`):
#   e80ba0b8f558944e91c99f37b6d91ae0a9053274f7f8358831f586511ce9704f  proxenos-base-image.tar.zst
#
# Node-bearing baseline (bisect reference) — captured 2026-06-09 on
# x86_64 Aurora at the v1.0/4.7 devbox pass, before the phase-7
# entrypoint pump. Artifact 68 MB compressed (pre-Node 35 MB; +33 MB
# is the Node payload) — well under the 200 MB ceiling, so
# future/0015 §1 stays deferred:
#   1057b33cc8afe3a11288d248786d2a49841c3a7c1a24731abe55117f78931dc4  proxenos-base-image.tar.zst
#
# Pre-Node baseline (bisect reference) — captured 2026-05-31 on x86_64
# Aurora, before the v1.0/4.4 Node donor stage:
#   ec85ee13afa073bebebd175cef2e45572998835450a6aab16bd6fad50f5509fd  proxenos-base-image.tar.zst
```

An image's hash changes with every input. The build is
byte-reproducible on one host within one mirror state (§Reproducibility; of the
Windows guest only `rootdisk.raw` and the kernel, not the archive), so
a recorded hash is a baseline future PRs can diff against: a same-host rebuild that
differs means one of the inputs (Containerfile digest, entrypoint sources,
package set, or a toolchain version) changed, or the mirror moved. A build on
another host can differ (`owed/release-readiness/t9/03`).

## Why this isn't committed to the repo

An archive lives in the build's output folder, not git. Tradeoffs we
considered:

- **Commit `.tar.zst` directly**: simplest, but every patch of an image
  adds a whole archive to git history (zstd blobs don't deltify).
- **Git LFS**: keeps history clean but adds operational overhead
  (LFS install on every contributor's machine + CI).
- **Generate at build time** (current choice): no binary in git,
  no LFS, source-of-truth is the inputs. Cost: a Mac's cargo build
  makes the macOS guest again after an input change, and CI has a job for
  each guest.

If churn becomes painful (CVE rebuilds every 2 weeks, e.g.), we can
revisit. The build pipeline stays the source of truth either way;
only the `include_bytes!` source path changes.

## Future maintenance ritual

At each phase close (4.10, 5.10, etc.) and any time a guest's
recipe changes:

1. Build the guest ("Building locally").
2. `sha256sum` the archive; record the hash and date in this doc
   under "Verifying a rebuild".
3. Start a `proxd` that embeds it, and check that the `.hash` file in the
   guest's folder of the state dir holds the new hash.
