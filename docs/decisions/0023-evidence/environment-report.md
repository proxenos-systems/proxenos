<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Copyright 2026 Proxenos Systems PBC -->

# Environment report — Firecracker micro-VM spike (ADR 0023)

Recorded 2026-07-16. Read-only host probes plus the spike run itself; the only
host state created was the spike's own working directory (`~/fc-spike/`,
disposable). This is the host capability matrix the spike ran against — the
same box that will run the phase's recorded flagship (Odin, the permanent
Linux fleet seat and devbox).

## Host

| Property | Value |
|---|---|
| Machine | Odin — `192.168.1.107`, the Linux fleet seat (`tools/fleet` `FLEET_LINUX_HOST`) |
| CPU | AMD Ryzen 9 9950X3D, 16C/32T (`vmx|svm` flags present on all 32 threads) |
| RAM | 30 GiB |
| Arch | x86_64 |
| OS | Bazzite **44.20260629.0 (Kinoite)** — Fedora-Atomic family, the immutable-host posture the youki backend already runs on |
| Kernel | `7.0.9-ogc3.2.fc44.x86_64` |
| User | `dustin` (uid 1000) — groups `dustin`, `wheel`; **NOT in `kvm`**, no sudo used anywhere in the spike |

## Virtualization stack

| Component | State | Notes |
|---|---|---|
| `/dev/kvm` | `crw-rw-rw-. root kvm` (**mode 0666**) | world-RW via systemd's default udev rule (`/usr/lib/udev/rules.d/50-udev-default.rules`: `KERNEL=="kvm", GROUP="kvm", MODE="0666", OPTIONS+="static_node=kvm"`) — the Fedora-family **default**, not a host customization. Unprivileged KVM needs no group membership here; a `kvm`-group fallback remains the story for distros that ship 0660. |
| Firecracker | **not packaged** on the host | fetched as the pinned upstream release binary — see Toolchain |
| podman | 5.8.3 | the guest-build vehicle (same engine as `assets/*/build.sh`) |
| Nested virt concern | n/a | bare metal |

## Toolchain / spike artifacts

| Artifact | Value |
|---|---|
| Firecracker | **v1.16.1** (released 2026-07-02), `firecracker-v1.16.1-x86_64.tgz` fetched from the upstream GitHub release, **verified against the published `.sha256.txt`**; binary sha256 `2fd0171309af7e24cf8dafc8a6f921c1434c49b5f9349bb996b7ed0a4deb8aa7` |
| jailer | v1.16.1 (same archive) — exercised only by the informative S6 arm |
| Guest kernel | `vmlinux` (ELF, 50,893,840 bytes), **linux-6.6.87** — the same LTS pin ADR 0013 Stage B validated for the HCS guest — built in a `debian:trixie-slim` podman container by `spike/build-guest.sh`: `x86_64 defconfig` + the **virtio delta** (`VIRTIO_MMIO` + `VIRTIO_MMIO_CMDLINE_DEVICES` + `VIRTIO_BLK` + `VSOCKETS` + `VIRTIO_VSOCKETS`, plus 8250 console / DEVTMPFS / EXT4 / TMPFS defensively), deterministic-ish KBUILD env (`KBUILD_BUILD_TIMESTAMP=@0`, user/host `proxenos@proxenos-guest-build`). sha256 `350a7d99176c54f37d55e29e947a13dad3957bb4d4d1974089ac6972e3d0fac7` |
| Guest rootdisk | `rootdisk.ext4` (32 MiB), mounted **read-only** as `/dev/vda`; `/init` is the static spike PID-1 (`spike/guest-init.c`, gcc `-static`). sha256 `ab4fc68c113ce1586e3ec868080076109deee51a340e0fd80985e4cbc7f5a725` |
| Harness | `spike/{get-firecracker.sh,build-guest.sh,guest-init.c,run-spike.py}` (this directory) — fully re-runnable |

## Conclusion — feasibility

Everything the phase needs is present on the stock host with **zero privilege
changes and zero host configuration**: unprivileged `/dev/kvm` access is the
distro default, the VMM is a checksum-verified upstream release binary driven
over its Unix API socket, and the guest builds in the same podman +
Debian-trixie pipeline the existing guest images use. The one absent piece —
a packaged Firecracker — is the PRD's operator-installed, doctor-verified
dependency decision, not a host gap. The jailer is the exception: it fails
unprivileged at its first `unshare(CLONE_NEWNS)` (S6), so jailer adoption
would force a privileged helper the rootless posture (ADR 0008) exists to
avoid — recorded as evidence for the PRD's no-jailer-in-v1 decision.
