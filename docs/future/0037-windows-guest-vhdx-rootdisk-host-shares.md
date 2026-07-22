# future/0037 — Windows guest: VHDX rootdisk + host-visible workspace shares (the fat-initramfs follow-up)

> **Status:** Resolved
> **Kind:** deferred-feature
> **Resolved:** byzantion/9.7–9.10 (2026-07-22) — in full: the vp9fs Plan9
> share plane (9.7/9.8, `results/M9.8.jsonl`), the VHDX read-only rootdisk
> (9.9, `results/M9.9.jsonl` — the memory floor fell 2 GiB → 1 GiB), and the
> recorded workspace-share brokered flagship + the fat-initramfs boot-arm
> removal (9.10, `results/M9.10.jsonl`; VHDX-only).
> **Blocking:** A production-hardening migration deferred out of v1.0/phase-12
> M12.6. The fat flagship guest ships as a fat gzip-cpio initramfs (a writable
> tmpfs root → the recipe's harness writes need no host-share; reuses the
> proven M12.4 boot), accepting per-UVM RAM (whole-image-resident, no
> demand-paging / shared host page cache). Migrate to a VHDX rootdisk + a
> Plan9/virtio-fs host-share device (host-visible workspace mounts + a
> read-only-root posture) before offering the native-Windows tier at production
> fleet density.
> **Note:** Deferred feature — a production-hardening migration (trigger:
> production fleet density / a read-only-root posture requirement). **Deferred**
> out of v1.0/phase-12 M12.6 per the founder decision. The M12.6 fat flagship
> guest ships as a fat gzip-cpio **initramfs**; this stub tracks the migration
> to a VHDX rootdisk + host-visible workspace shares for a production Windows
> posture.

## The gap

The M12.6 fat flagship guest (the real Debian-trixie userland that runs Claude
Code — Node 24 + Bun + curl/git) is delivered as a fat **initramfs**, grown onto
the disk-less `LinuxKernelDirect` contract (ADR 0013 §3 — HCS loads the gzip-cpio
into guest memory). This was the right call for the merge gate:

- An initramfs is a **writable tmpfs root**, so the seeded `claude-code` recipe's
  harness writes (`npm install -g`, the npm cache, `TMPDIR`, `~/.claude` — all
  redirected to `/harness` because the rootfs is read-only on the other backends)
  just work, with NO separate writable mount and NO host-share device.
- It **reuses the M12.4 boot** already proven on Mjolnir (`rdinit`, the trampoline
  self-mounting `/proc`+`/dev`+`/sys`, no `switch_root`), avoiding the highest-risk
  unknown (VHDX/storvsc enumeration + `switch_root` on Hyper-V, debugged through
  the spike's empty serial console).
- It needs the **least new sandbox code**: no storage device in
  `proxenos-hcs::document`, no kernel storage config, no cmdline pivot.

Two costs are deferred, not paid:

1. **Per-UVM RAM.** An initramfs is loaded *whole* into guest RAM at boot and is
   resident, uncompressed, per sandbox — the entire userland plus the runtime
   `npm install` of Claude Code. There is no demand-paging and no host page cache
   shared across UVMs. A read-only VHDX rootdisk, by contrast, is demand-paged
   (the guest holds only its working set) and the host file cache is shared across
   every UVM attaching the same disk — materially cheaper at production fleet
   density (many concurrent UVMs). This is the durable advantage of the VHDX.
2. **Read-only-root posture + host-visible workspace shares.** The initramfs root
   is read-write (a divergence from the read-only-rootfs the macOS/Linux backends
   enforce via EROFS; mitigated because the VM boundary is the isolation, per the
   AVF posture — `docs/future/0011`). And the Windows backend still drops
   `Mount::Bind` (the worktree-into-guest share is not wired): the fat initramfs
   gives writable *scratch*, sufficient for the brokered `claude -p` flagship,
   but not a host-visible **workspace** mount (Claude Code on the operator's real
   project directory).

## What to do

1. **Add a VHDX rootdisk to the guest pipeline.** Mirror `assets/macos-guest/`:
   build the fat Debian-trixie rootfs as a read-only ext4 image and convert it to
   a VHDX (`qemu-img convert -O vhdx`), SHA-pinned in `docs/build/base-image.md`
   like the current artifacts. Add a `rootdisk` member to `WindowsGuestPaths`
   (`crates/proxenos-sandbox/src/windows_guest_image.rs`).
2. **Teach `proxenos-hcs::document` a storage device.** It stops at HvSocket +
   ComPorts today (no storage). Add a `Scsi` device with an `Attachments` map of
   `{ Type: "VirtualDisk", Path: "…rootdisk.vhdx", ReadOnly: true }` under
   `VirtualMachine.Devices`, plus a `.storage(vhdx)` builder method, mirroring the
   existing PascalCase serde structs.
3. **Flip the boot.** In `native_windows_vm.rs::create`, attach the VHDX and
   change the kernel cmdline from `rdinit=/sbin/proxenos-init` (initramfs-only) to
   `root=/dev/sda ro init=/sbin/proxenos-init`, letting the stock Debian
   initramfs `switch_root` into the rootdisk (the macOS approach — `root=/dev/vda
   ro init=…`). The kernel then needs SCSI/`sd` + the Hyper-V synthetic-storage
   driver (storvsc, `CONFIG_HYPERV_STORAGE`) + `ext4` built in (extend
   `assets/windows-guest/build-kernel.sh` or switch to a Hyper-V-capable Debian
   cloud kernel).
4. **Wire host-visible workspace shares.** Un-defer the `Mount::Bind` arm in
   `native_windows_vm.rs` (a no-op today) with an HCS host-share device
   (Plan9 9p or virtio-fs over the UVM) and branch
   `proxenos-agent-entrypoint`'s `mount_shares_from_cmdline` from the hardcoded
   `virtiofs` to the chosen transport (`9p` with `trans=`/`aname=` if Plan9).
   Re-establish the read-only-rootfs posture (the rootdisk RO; writable scratch as
   tmpfs or a writable host share).

## Trigger / revisit

Before the native-Windows tier is offered as a production posture at fleet scale —
when per-UVM RAM (the whole-image-resident initramfs) becomes a density cost, or a
read-only-root posture / a host-visible workspace mount becomes a requirement.
Until then the fat initramfs is the lower-risk, fully-functional flagship vehicle.

## References

- `docs/prds/v1.0/phase-12-windows-native-sandbox-prd.md` — M12.6 (the fat-guest
  decision + the as-built).
- ADR `docs/decisions/0013-windows-native-hcs-uvm-backend.md` §3 (the disk-less
  `LinuxKernelDirect` contract the initramfs grows) and the windows-guest scaffold
  §4 (`docs/architecture/strong-isolation-windows-milestone-scaffold.md` — "a VHDX
  rootdisk is the additive path if a richer guest is later needed").
- `assets/macos-guest/` (the read-only ext4 rootdisk pipeline to mirror);
  `assets/windows-guest/` (the current fat-initramfs build).
- `crates/proxenos-hcs/src/document.rs` (the storage-device gap);
  `crates/proxenos-sandbox/src/backend/native_windows_vm.rs` (the dropped
  `Mount::Bind` arm + the cmdline pivot); `crates/proxenos-sandbox/src/windows_guest_image.rs`.
