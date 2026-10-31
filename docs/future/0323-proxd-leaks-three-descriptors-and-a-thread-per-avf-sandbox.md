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

Filed 2026-10-30 by the release-readiness AVF binding spike (session rr-avf-binding-spike, Fable 5.1;
ruled under arbiter entry rr-avf-binding-spike-2, Q6 (c)). The spike's report and run logs are in
the coordinator's archive (`rr-avf-binding-spike-report.md` §6.6, runs `spike-b/r1`, `spike-b/r2`,
`spike-b/r3` of 2026-10-31T01:5xZ).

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
fd"). `SerialPortConfiguration`'s `Drop` releases the ObjC object and deliberately closes no
descriptor ("they may still be in use"). Nothing else owns those two ends, so they survive the VM:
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

- Per AVF sandbox create (every create reaches `build_vm_config`, which builds the console), whether
  or not the create succeeds; the Linux, Firecracker and HCS backends do not use this code.
- 3 descriptors + 1 thread each; the soft `NOFILE` limit proxd sets at startup (`OPEN_MAX`,
  10,240 on macOS) bounds the damage at about 3,400 creates per daemon life; the thread count grows
  without a comparable bound (each drainer thread is parked in a blocking `read`).
- The leaked pipe ends carry no data after the VM dies; this is a resource leak, not a data exposure.

## Candidate fixes

1. **In the vendored patch (the operator's choice, a separate small session):** `file_handle_for_fd`
   takes `closeOnDealloc: true` for the two guest-facing ends (the `NSFileHandle`s die with the VZ
   configuration/VM objects, closing the ends), so the drainer's `read` sees EOF and the thread exits
   on its own, releasing the third descriptor. The product side needs no change beyond, possibly, a
   comment at `own_console_endpoints`. The change moves `third_party/arcbox-vz-queue-affinity.patch`
   (its header gains a fourth section) and is a security review by the vendored-crate rule; the drift
   check (`scripts/check-third-party-drift.sh`) must still see exactly one patch file.
   **Pin:** a test that creates and destroys an AVF sandbox (live, `PROXENOS_LIVE_AVF_TESTS`) and
   asserts the process descriptor count and the `proxenos-vm-console-*` thread count return to their
   pre-create values, plus a VM-free pin that `virtio_console()`'s guest-facing handles close on
   release (observe the two descriptors with `fcntl(F_GETFD)` after dropping the configuration).
2. **By the binding port (`future/0324`):** the option-D wrapper owns the console pipe and passes
   `closeOnDealloc: true`; measured to return to baseline in every spike run. Lands with the port.

Both were chosen (Q6 (c)): fix 1 now, fix 2 removes the vendor later.
