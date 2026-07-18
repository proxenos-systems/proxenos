<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Copyright 2026 Proxenos Systems PBC -->

# Findings / decision memo — Firecracker micro-VM viability (the third VM twin)

Recorded 2026-07-16 on the host in `environment-report.md` (Odin). This is the
artifact that feeds ADR 0023. It states the go/no-go on the recorded evidence
(`results.jsonl`, `console-s2.log`, both from one clean run of
`spike/run-spike.py`), the validated mechanics, and the two facts that shape
the PRD's reconcile and jailer decisions.

## Decision: **GO** (5/5 gating arms)

> An **unprivileged user on a stock Fedora-family host** boots a kernel we
> compiled (linux-6.6.87 + the virtio delta) from a **read-only ext4 rootdisk**
> under Firecracker v1.16.1, and the guest's PID-1 dials `AF_VSOCK` CID 2 port
> 52000 — the exact direction and port of the sandbox control channel — with
> the host accepting on the hybrid-vsock UDS mux (`<uds>_52000`) and
> round-tripping a control-frame-sized payload. Boot-to-init: **0.68 s**.

Firecracker is therefore a viable Linux micro-VM VMM at the AVF altitude: the
backend is a VMM-lifecycle swap behind the existing `SandboxRegistry`, with
the control half riding the vsock attribution path the AVF backend already
uses. The sketch's reuse thesis held without qualification.

## Evidence (one clean run; raw JSON in `results.jsonl`)

| Arm | Question | Result | Verdict |
|---|---|---|---|
| S1 | Does a non-root user (uid 1000, **no** `kvm` group, no sudo) open `/dev/kvm` RW and run `firecracker`? | open OK (`/dev/kvm` mode 0666, the systemd-udev default); Firecracker v1.16.1 runs | **GO** |
| S2 | Does the tuned guest (our vmlinux + RO rootdisk) boot to our `/init` inside the 2 s budget? | `boot_to_init_s=0.68` (guest `/proc/uptime`); host `InstanceStart`→VMM-exit **0.88 s** for the whole run (boot + probes + echo + shutdown); kernel `Run /init as init process` at 0.76 s console time | **GO** |
| S3 | Does a guest-initiated `AF_VSOCK` dial to CID 2 port 52000 reach a host listener on `<uds>_52000` and round-trip a 61-byte payload? | guest `s3=OK` (echo verified bytewise); host accepted on `fc-vsock.sock_52000`, echoed 61 bytes | **GO** |
| S4 | Is the RO rootdisk enforced, with tmpfs writable? | `/` write → `EROFS`; tmpfs mount + write → OK | **GO** |
| S5 | Does the `firecracker` child survive its spawner's SIGKILL, and does a process-group-scoped kill reap it? | survived (`/proc/<pid>` alive after spawner SIGKILL); `killpg` reaped it | **GO** |
| S6 | (Informative) Does `jailer` run unprivileged? | **No** — fails at `unshare(CLONE_NEWNS)`: `Operation not permitted` | INFORMATIVE |

A passing S3 requires the guest to have booted our kernel, mounted the RO
rootdisk, run our static PID-1, opened `AF_VSOCK`, connected out, sent, and
verified the echo — i.e. end-to-end boot + userspace + bidirectional
transport, the same "arbitrariness proof" shape as ADR 0013's Stage B.

## Validated mechanics (the concrete contract for the milestone)

**Firecracker API over its Unix socket** (all safe-Rust territory — JSON over
a UDS; the spike used `curl --unix-socket`):

```
PUT /machine-config  {"vcpu_count": 1, "mem_size_mib": 128}
PUT /boot-source     {"kernel_image_path": <vmlinux>, "boot_args":
                      "console=ttyS0 reboot=k panic=1 pci=off root=/dev/vda ro init=/init"}
PUT /drives/rootfs   {"drive_id": "rootfs", "path_on_host": <rootdisk>,
                      "is_root_device": true, "is_read_only": true}
PUT /vsock           {"guest_cid": <cid>=3, "uds_path": <uds>}
PUT /actions         {"action_type": "InstanceStart"}
```

- **Hybrid-vsock mux naming confirmed:** a guest connection to host port `P`
  surfaces as a Firecracker-initiated connection to the host UDS `<uds>_P`.
  The daemon binds `<uds>_52000` / `_52001` / `_52002` **before**
  `InstanceStart` (the HCS bind-before-start posture — no post-start accept
  race), and the guest CID is **host-assigned** in the `/vsock` PUT, so
  `Attribution::register_vsock(cid, sandbox_id)` at create + wrapping the
  accepted `UnixStream` with the existing vsock-tagged `Connection` path
  reuses the AVF attribution mechanism verbatim.
- **Boot format:** the uncompressed ELF `vmlinux` boots directly; the virtio
  devices arrive over MMIO announced via kernel cmdline
  (`VIRTIO_MMIO_CMDLINE_DEVICES`), with `pci=off`.
- **Guest shutdown:** PID-1's `reboot(RB_AUTOBOOT)` cleanly exits the VMM
  process — a clean end-of-VM signal the supervisor can `wait()` on (a real
  exit signal, unlike the HCS wall-clock-only stub).
- **Deterministic guest build:** the `debian:trixie-slim` + pinned-version +
  `KBUILD_BUILD_TIMESTAMP=@0` recipe from `assets/windows-guest/build-kernel.sh`
  ports to the virtio delta unchanged (`spike/build-guest.sh`); artifact
  SHA-256s in `environment-report.md`.

## The two facts that shape PRD decisions

1. **Orphan survival is real (S5).** A `firecracker` child outlives its
   spawner — unlike AVF's in-process VMs, which die with the daemon. Pure
   metadata orphaning (`orphan_active_rows`) is therefore insufficient on
   this backend: reconcile must **kill scoped** (the process group the
   backend spawns the VMM into; identity-checked via PID + start-time), then
   orphan the rows. S5 also validated the kill mechanism itself: `killpg`
   reaps the survivor.
2. **The jailer wants privilege (S6).** Its first move unprivileged is a
   failed `unshare(CLONE_NEWNS)`. Adopting it would force an HCS-style
   privileged helper that Linux otherwise does not need — evidence for
   no-jailer-in-v1 (the daemon already cgroup-bounds the VMM process; the
   guest holds no host resources beyond the API socket and image fds).

## Friction (non-blocking)

- The first S6 attempt failed for a trivial harness reason (missing
  `--chroot-base-dir`); the harness was fixed and the **entire** run
  repeated cleanly — the recorded `results.jsonl` is from the single clean
  run. (First-run gating numbers were equivalent: 0.70 s boot, 5/5 GO.)
- Firecracker is not packaged on Bazzite/Fedora-Atomic; the release-binary +
  published-checksum flow used here is the shape of the PRD's
  operator-installed, doctor-verified dependency decision.
- `console-s2.log` captures the full guest kernel log over `ttyS0` on the
  VMM's stdout — serial capture worked first try (contrast: the ADR 0013
  spike never got COM0 bytes), so the production supervisor gets a free
  boot-diagnostics channel.
