# proxenos-avf

The daemon's one FFI edge to Apple's Virtualization.framework: a wrapper over the
`objc2-virtualization` bindings that carries the discipline the framework documents and
the daemon relies on (`future/0324`).

> Defining property: **proxd reaches Virtualization.framework only through this crate.**
> Every `unsafe` block carries a `// SAFETY:` comment; the generated API is entirely
> `unsafe fn`, so the crate's job is to make each call's precondition true.

The crate compiles to nothing off macOS, so it is a normal workspace member on every
platform and pulls no dependency there.

## What it guarantees

- **Queue affinity.** Every framework call on a VM runs on that VM's serial dispatch queue,
  `state()` and `canStop` included (`VZVirtualMachine.h`: "Every operation on the virtual
  machine must be done on that queue"). Any thread may call any method except the VM's own
  queue, a delegate callback or a completion block, where `dispatch_sync` would deadlock. `request_stop` runs
  its `canStop` guard and `stopWithCompletionHandler:` in ONE queue block.
- **Per-call completion.** Each start and stop owns its completion block and its channel;
  nothing is process-global, so starts and stops of different VMs never share a slot.
- **A bounded, owning accept path.** The listener delegate `dup()`s each guest connection
  into an `OwnedFd` and admits it on a channel of the consumer's depth. A full channel
  answers NO (the guest sees `ECONNRESET`); a dropped listener closes what it queued.
- **A console that closes.** The console pipes' guest-facing ends are owned by the framework
  objects (`closeOnDealloc: true`) and close with the VM, so the host reader reaches EOF and
  no descriptor or drainer thread outlives a sandbox (`future/0323`). The VM is released once
  the `Vm` AND every `Listener` and `StopHandle` of it have gone (each holds a strong
  reference), and the EOF follows when the framework's service has exited, so no Rust drop
  is synchronous with the EOF: a caller that needs it observed polls to a bound. One bounded
  limit: macOS has no `pipe2`, so a child spawned in the gap between `pipe()` and
  `FD_CLOEXEC` can hold these ends until it exits (`attach_console`'s doc).
- **A stop classification.** `AvfError::sent` true means the stop's queue block ran and the
  call returned; false means not known to have. Dispatch (`request_stop`, which blocks) and the
  wait (`StopHandle::settled`, which does not) are separate so a caller's timeout says which one
  it interrupted: around the wait the stop was dispatched; around the dispatch the block may
  have run or may still run, so the caller keeps the join handle. A
  dispatched stop whose handler fails on a VM that then reads `Stopped` is `Ok`: a guest that
  stops first fails the handler, and the VM is stopped either way. A stop refused before
  dispatch stays `Refused`, even on a stopped VM.
- **Named disk modes.** Every disk (the read-only root disk and the read-write harness
  image) attaches through the one initializer that takes a caching mode and a
  synchronization mode, and `DiskImage` has no defaults: `SyncMode` and `CachingMode` hold
  only `Full` and `Automatic`, so a non-`Full` mode cannot be attached until owed
  `release-readiness/t4/09`'s host-crash test runs. The no-mode initializer reads back the
  same two values (measured, macOS 27); `a_named_mode_reads_back` uses other modes, so it can
  tell the two initializers apart.

## Layout

- `config.rs`: `VmSpec`, `DiskImage` and its modes, the configuration build, the console
  (`ConsoleOutput`).
- `vm.rs`: `Vm` (`new`, `start`, `request_stop`, `state`, `can_stop`, `listen`), `StopHandle`,
  `VmState`.
- `listener.rs`: `Backlog`, `Listener`, the delegate, the VM-free `admit` decision.
- `error.rs`: `AvfError`.
- `pins.rs`: the hermetic pins (test-only).

## Testing

`pins.rs` runs in the normal gate in an unsigned test binary: no VM boots, because the
framework refuses to validate a configuration without the
`com.apple.security.virtualization` entitlement. The pins that need a real VM live with the
backend's live AVF suite in `proxenos-sandbox`, behind `PROXENOS_LIVE_AVF_TESTS`
(`scripts/gate.sh avf`).

## Bumping `objc2-virtualization`

The pin is exact (`=0.3.2`; the root `Cargo.toml` says why). A bump is a security-sensitive
review: re-read every generated method this crate calls against the SDK header (selector,
argument types, ownership), then re-run the live AVF suite and the leak pin.
