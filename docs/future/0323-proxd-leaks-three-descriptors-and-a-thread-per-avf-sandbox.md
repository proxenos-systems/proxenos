# future/0323 — proxd leaks three descriptors and a thread per AVF sandbox lifecycle (the vendored arcbox-vz console pipe ends never close)

> **Status:** Resolved
> **Kind:** defect
> **Severity:** moderate
> **Resolved:** release-readiness/T13i (2026-11-01) — PR #796, the option-D port (`future/0324`), by
> construction: `proxenos-avf` owns the console's guest-facing ends and closes them with the VM, and
> dropping `ActiveVm` aborts its accept loops, so no descriptor or thread of proxd's outlives a
> sandbox. Pinned live by `twenty_cycles_leave_no_descriptor_thread_or_crash_report`, red under a
> leaked VM reference (run `20261101-083119Z-88584-000000`, control `20261101-083039Z-87533-000000`),
> and hermetically by `console_ends_close_with_the_configuration`. One stated limit: macOS has no
> `pipe2`, so a child proxd spawns between `pipe()` and `FD_CLOEXEC` can hold the drainer short of EOF
> until that child exits (invariants.md, the `objc2-virtualization` bullet).
> **Blocking:** Not blocking a release by itself: the leak is 3 descriptors + 1 thread per SUCCESSFUL
> AVF sandbox create (2 descriptors per create that fails once the console exists) for the daemon's
> life, under a soft limit proxd raises toward `OPEN_MAX` (10,240) at startup, so a seat hits `EMFILE`
> within at most about 3,400 successful creates without a restart, fewer on a busy seat. The
> operator first chose (2026-10-30) to file it AND fix the vendor now; re-asked at the corrected cost
> (the fix is a retain-balancing change, not one line — #793's review), the operator TABLED the
> vendored-crate fix until the binding replacement is decided: the fix is deferred to the option-D
> port (`future/0324`) by the operator's decision of 2026-10-30.
> **Trigger:** the option-D port (`future/0324`), which closes this by construction; or a decision to
> un-table the vendored-patch fix (the corrected shape below) if the port slips; a seat whose `lsof -p <proxd> | grep -c PIPE` grows by three per AVF sandbox.
> **Related:** `third_party/arcbox-vz-queue-affinity.patch` (removed by #796; the one patch file the
> drift check admitted per vendored crate, where the fix would have ridden); `crates/proxenos-sandbox/src/backend/native_macos_vm.rs`
> (`own_console_endpoints`, removed by #796; the `proxenos-vm-console-{cid}` drainer); `docs/architecture/invariants.md`
> §Sandboxing (the `objc2-virtualization` pin is a security review); `future/0172` (a vendored crate is invisible
> to advisories); `future/0324` (the binding decision, which removes the vendor).

Filed 2026-10-30 (PDT) by the release-readiness AVF binding spike (session rr-avf-binding-spike,
Fable 5.1; ruled under arbiter entry rr-avf-binding-spike-2, Q6 (c)). The spike's report and run
logs are in the release-readiness coordinator's LOCAL archive (a gitignored `.claude/rr-archive/`
folder on the operator's primary checkout, not in the tree): `rr-avf-binding-spike-report.md` §6.6;
runs `spike-b/r1`, `spike-b/r2`, `spike-b/r3`, stamped in UTC `2026-10-31T01:5xZ`, which is
2026-10-30 18:5x PDT — the same evening as the filing. The spike's code (the binaries that took the
measurements) is bfe653bb, on the branch `release-readiness/avf-binding-spike`. That branch was retired on
2026-12-16, and its commits are kept in the operator's private archive. Reproducing the +3 per VM needs that
archived copy: `spikes/avf-binding/run.sh run spike-b r2 --iterations 20`.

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

- By where a create stops (native_macos_vm.rs; the console is built at :682-685, inside
  `build_vm_config`): a failure BEFORE the console (the plan's gates, the cmdline bound, the mount
  validation, and inside `build_vm_config` the config/platform/boot/disk/socket/entropy steps) leaks
  nothing; a failure INSIDE `virtio_console()` on its attachment path (serial.rs ~:60, the `?` after
  the handles exist) leaks all 4 pipe ends; a failure AFTER the console exists — inside
  `build_vm_config` (a share or validate error, :696-714) or after it (a start error or timeout) —
  drops `console_output`, so the host read end closes (pinned by
  `console_endpoints_close_before_failed_setup_returns`): 2 descriptors, 0 threads; a SUCCESSFUL
  create (the drainer spawns after `StartDisposition::Keep`, :1069-1077): 3 descriptors + 1 thread.
  The Linux, Firecracker and HCS backends do not use this code.
- The ceiling is an UPPER bound: proxd raises its soft `RLIMIT_NOFILE` at startup only TOWARD
  `MACOS_NOFILE_TARGET` (= `OPEN_MAX` = 10,240; best effort, a lower hard limit caps it,
  `proxenos-daemon/src/main.rs` ~:2380-2420), and the daemon's baseline descriptors (store, IPC and
  per-VM listeners, egress tunnels, live sandboxes) come off the same budget, so `EMFILE` arrives
  before 10,240 ÷ 3 ≈ 3,400 successful creates per daemon life — how much before depends on the
  seat. The thread count grows without a comparable bound (each drainer thread is parked in a
  blocking `read`).
- The leaked pipe ends carry no data after the VM dies; this is a resource leak, not a data exposure.

## Relation to the gortyn/3.3 record

Commit `7316ada6` (`fix(avf): own exported console descriptors across create`, gortyn/3.3's codex
re-review) and the review record `docs/prds/gortyn/phase-3-code-security-review.md` (~:860-866)
settled the ownership of the two HOST endpoints: the unused input writer is closed at once (the record
at :862 notes the vendor "never closes" that host writer "either") and the output reader is carried
as a `File` into the drainer thread, pinned by `console_endpoints_close_before_failed_setup_returns`,
which proves the FAILED-setup path (both host ends closed when create fails after the console
exists). That claim stands. The record ALSO already scopes this item's subject out, as a limit the
maintainer kept (:891-892): "the vendored serial port's opposite, guest-facing endpoints are outside
the console fix's scope". So the gortyn/3.3 review did not miss the guest-facing ends; it named them
and left them. What this item adds is the measured consequence of that limit on every SUCCESSFUL
create: the two guest-facing ends never close, so the adopted output reader never reaches EOF and the
drainer thread and its descriptor live for the daemon's life. The record is not edited by this item (a closed phase record); the port's PR carries the
`Re-verified:` note for the cited pin when it rewrites it, and may annotate the record then.

## The fix: cost class and status

The fix is NOT a one-line `closeOnDealloc` flip. The vendored crate never releases the ObjC
objects that hold the two guest-facing pipe ends — the handles (+1 from `alloc`/`init`), the
attachment (+1, kept after `setAttachment:`) and the serial-port device (+1 from `new`) — on
EITHER path: the built path (`into_ptr` forgets the port configuration; `apply_devices` hands the
pointers to the VZ configuration without releasing the crate's own retains) and the never-built
path (a `VirtualMachineConfiguration` dropped before `build()`, as on a share or validate error,
releases only its own object, vm_config.rs:283-288, so every pushed device pointer leaks with its
handles). A correct fix balances those retains across handle, attachment and device on BOTH paths,
makes the serial handles close on dealloc (the shared `file_handle_for_fd` also serves
`device/network.rs:32`, whose descriptor is the caller's), and lets the drainer see EOF. Any pin that
observes the guest-facing ends needs a mechanism the fix adds (the crate exposes only the host ends,
`read_fd`/`write_fd`); a guessed descriptor number is not one.

**Status (operator, 2026-10-30, re-asked at this corrected cost): TABLED — the vendored-crate fix is
deferred to the option-D port (`future/0324`), whose wrapper owns the console pipe and returned to
the process baseline in every spike run. The port's plan designs the fix and its pins.**
