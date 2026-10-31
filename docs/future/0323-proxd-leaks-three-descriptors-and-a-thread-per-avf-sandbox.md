# future/0323 — proxd leaks three descriptors and a thread per AVF sandbox lifecycle (the vendored arcbox-vz console pipe ends never close)

> **Status:** Open
> **Kind:** defect
> **Severity:** moderate
> **Blocking:** Not blocking a release by itself: the leak is 3 descriptors + 1 thread per AVF
> sandbox CREATE for the daemon's life, under the soft limit proxd raises to `OPEN_MAX` (10,240) at
> startup, so a seat reaches it after roughly 3,400 AVF creates without a restart. The operator chose
> (2026-10-30) to file it AND fix the vendor now, ahead of the binding port (`future/0324`).
> **Trigger:** the vendored-patch fix session — a separate small session with its own kickoff, which the
> release-readiness coordinator is writing (the fix route the operator chose) — or the binding port,
> whichever lands first; a seat whose `lsof -p <proxd> | grep -c PIPE` grows by three per AVF sandbox.
> **Related:** `third_party/arcbox-vz-queue-affinity.patch` (the one patch file the drift check admits
> per vendored crate; the fix rides there); `crates/proxenos-sandbox/src/backend/native_macos_vm.rs`
> (`own_console_endpoints`, the `proxenos-vm-console-{cid}` drainer); `docs/architecture/invariants.md`
> §Sandboxing (the `arcbox-vz` pin is a security review); `future/0172` (a vendored crate is invisible
> to advisories); `future/0324` (the binding decision, which removes the vendor).

Filed 2026-10-30 (PDT) by the release-readiness AVF binding spike (session rr-avf-binding-spike,
Fable 5.1; ruled under arbiter entry rr-avf-binding-spike-2, Q6 (c)). The spike's report and run
logs are in the coordinator's archive (`.claude/rr-archive/rr-avf-binding-spike/`:
`rr-avf-binding-spike-report.md` §6.6; runs `spike-b/r1`, `spike-b/r2`, `spike-b/r3`, stamped in
UTC `2026-10-31T01:5xZ`, which is 2026-10-30 18:5x PDT — the same evening as the filing).

## The gap

Every AVF sandbox the macOS backend creates leaves three descriptors and one thread behind in proxd
when it is destroyed. Nothing frees them until the daemon restarts.

**Measured** (mac-dev, macOS 27.2, 2026-10-30/31, head 7db94a6c + the spike commit bfe653bb; the
vendored, patched `arcbox-vz` 0.1.6 linked by path, exactly the bytes proxd links; the dogfood guest
image, read-only copy):

- R1 (one VM: boot, accept the entrypoint's control connect, stop from a tokio worker, drop
  everything): process descriptors 7 before → **10 after** (+3).
- R2 (100 VMs: boot → `Running` → `stop()` → drop, a fresh VM each): descriptors 7 → 37, 67, 97, …
  **307** at iterations 10, 20, 30, … 100 (+3 per VM); an `lsof -p` snapshot during a 40-iteration
  run showed 83 `PIPE` descriptors and 36 threads at about iteration 27.
- R3 (one VM with a listener and a 200-connect burst): +3 after the VM stopped, the listener's own
  descriptors having returned to zero.
- The same runs on the option-D prototype (objc2-virtualization + a wrapper that passes
  `closeOnDealloc: true`) return to the process baseline (7) every time.

**Attributed by code.** `third_party/arcbox-vz/src/device/serial.rs` `virtio_console()` opens two
pipes (guest input, guest output) and wraps the guest-facing ends — `input_pipe[0]` (read) and
`output_pipe[1]` (write) — in `NSFileHandle`s created by
`third_party/arcbox-vz/src/ffi/foundation.rs:140` `file_handle_for_fd`, which calls
`initWithFileDescriptor:closeOnDealloc:` with **`false`** ("prevents NSFileHandle from closing the
fd"). The ObjC objects are never released either: the two handles come from `alloc`/`init` (+1) and
the `VZFileHandleSerialPortAttachment` (+1) is never released after `setAttachment:`; on the
product path `config.add_serial_port(serial)` calls `into_ptr()`, which `mem::forget`s the port
configuration, so `SerialPortConfiguration::drop` never runs (and it closes no descriptor by
design, "they may still be in use"), and `VirtualMachineConfiguration::drop` (vm_config.rs:283)
releases only its own object, none of the pushed device pointers. Nothing else owns those two ends,
so they survive the VM:
that is two of the three. Because the guest-output write end never closes, the host's read end never
reaches EOF, so the product's console drainer thread — `native_macos_vm.rs` `create()`,
`std::thread::Builder::new().name(format!("proxenos-vm-console-{cid}"))`, `for line in
reader.lines()` — never exits and keeps `output_pipe[0]` open: the third descriptor and the thread.
The product adopts the two host ends exactly as the spike does (`own_console_endpoints`: the read end
into a `File` for the drainer, the unused write end into an `OwnedFd` that closes at once), so the
leak is proxd's as shipped. No live daemon was running on the measuring Mac, so the production
counter was not observed; a long-running dogfood seat will show it as `PIPE` descriptors and
`proxenos-vm-console-*` threads growing with its AVF create count.

## Bounds

- Per SUCCESSFUL AVF sandbox create: 3 descriptors + 1 thread (the drainer is spawned after
  `StartDisposition::Keep`, native_macos_vm.rs ~1069-1077). A create that fails AFTER
  `build_vm_config` (a share or validate error, a start error or timeout) drops `console_output`, so
  the host read end closes (pinned by `console_endpoints_close_before_failed_setup_returns`): 2
  descriptors, 0 threads. A create that fails BEFORE `build_vm_config` (the plan's gates, the
  cmdline bound, the mount validation) leaks nothing. The Linux, Firecracker and HCS backends do not
  use this code.
- The soft `NOFILE` limit proxd sets at startup (`MACOS_NOFILE_TARGET` = `OPEN_MAX` = 10,240,
  `proxenos-daemon/src/main.rs`) bounds the damage at about 3,400 successful creates per daemon life
  (about 5,100 if every create failed after the build); the thread count grows without a comparable
  bound (each drainer thread is parked in a blocking `read`).
- The leaked pipe ends carry no data after the VM dies; this is a resource leak, not a data exposure.

## Relation to the gortyn/3.3 record

Commit `7316ada6` (`fix(avf): own exported console descriptors across create`, gortyn/3.3's codex
re-review) and the review record `docs/prds/gortyn/phase-3-code-security-review.md` (~:860-866)
settled the ownership of the two HOST endpoints: the unused input writer is closed at once and the
output reader is carried as a `File` into the drainer thread, pinned by
`console_endpoints_close_before_failed_setup_returns`, which proves the FAILED-setup path (both
host ends closed when create fails after the build). That claim stands. The record even notes that
"the vendored serial configuration never closes either" of its own ends. What this item adds, and the
record does not say, is the consequence on every SUCCESSFUL create: the two guest-facing ends never
close, so the adopted output reader never reaches EOF and the drainer thread and its descriptor live
for the daemon's life. The record is not edited by this item (a closed phase record); the fix PR
carries the `Re-verified:` note for the cited pin if it touches it, and may annotate the record then.

## Candidate fixes

1. **In the vendored patch (the operator's choice, a separate small session).** Flipping
   `closeOnDealloc` alone closes NOTHING, because the vendor never releases the handles (above): the
   fix has to balance the retains AND make the handles close on dealloc. Shape: (a) a serial-specific
   handle constructor with `closeOnDealloc: true` — `file_handle_for_fd` is shared with
   `device/network.rs:32`, whose descriptor is the caller's, so the shared helper keeps `false`;
   (b) release the two handles once the attachment holds them, release the attachment once
   `setAttachment:` holds it, and release each device object once the configuration's setter has
   retained it (`apply_devices`), so the VZ configuration/VM graph is the LAST owner and its dealloc
   closes the two guest-facing ends; (c) the never-applied path (`SerialPortConfiguration::drop`
   without `into_ptr`) then closes them too. The drainer's `read` sees EOF when the VM goes away and
   the thread exits, releasing the third descriptor; the product side needs no change beyond,
   possibly, a comment at `own_console_endpoints`. The change moves
   `third_party/arcbox-vz-queue-affinity.patch` (its header gains a fourth section) and is a
   security review by the vendored-crate rule; the drift check (`scripts/check-third-party-drift.sh`)
   must still see exactly one patch file. Verify, not assume: that `VZVirtualMachine` releases its
   configuration copy on dealloc (Apple copies the configuration at init) — the live pin below is
   the proof.
   **Pins:** (live, `PROXENOS_LIVE_AVF_TESTS`) create and destroy an AVF sandbox and assert the
   process descriptor count and the `proxenos-vm-console-*` thread count return to their pre-create
   values; (VM-free) build `virtio_console()`, read its two guest-facing descriptors, DROP the
   configuration unapplied, and assert both answer `EBADF` to `fcntl(F_GETFD)` — red today (the
   handles leak), green only once (b) and (c) hold.
2. **By the binding port (`future/0324`):** the option-D wrapper owns the console pipe and passes
   `closeOnDealloc: true`; measured to return to baseline in every spike run. Lands with the port.

Both were chosen (Q6 (c)): fix 1 now, fix 2 removes the vendor later.
