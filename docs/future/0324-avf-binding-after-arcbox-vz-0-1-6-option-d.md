# future/0324 — the AVF binding after arcbox-vz 0.1.6: option D (objc2-virtualization + our wrapper), the measured decision and the port's shape

> **Status:** Resolved
> **Kind:** design-input
> **Resolved:** release-readiness/T13i (2026-11-01) — PR #796 built option D: `proxenos-avf`, the
> daemon's one FFI edge to Virtualization.framework, over the registry crate `objc2-virtualization`
> `=0.3.2`. The measured decision below stands: upstream dropped the host-side listener and its ObjC
> layer, so no upstream release can carry the vendor's fixes. The three local fixes (queue affinity,
> the bounded owned backlog, the console ownership) are the crate's by construction, and the vendor
> and its patch left in `aa0c82f7`. By the operator's ruling of 2026-10-31, `proxenos-avf` is the
> allowed-`unsafe` list's fifth crate (invariants.md, the `objc2-virtualization` bullet; ADR 0013's
> dated note). The per-item proof is `results/transcripts/T13i/`.
> **Blocking:** Not blocking: the vendored `arcbox-vz` 0.1.6 + patch works today (with the leak
> `future/0323` records). This item is the WARRANT and the shape for the port that replaces the vendor
> — a later milestone with its own plan and a security review. The security review is this note's
> inference from the kickoff's rule, not the invariant's text: the `arcbox-vz` pin bullet in
> invariants.md says "Treat each bump as a security-sensitive review" and, NORMATIVELY, "TEMPORARY —
> drop the vendor and bump to the fixed upstream release when it ships", which this recommendation
> contradicts (upstream no longer ships the feature). The bullet's amendment is the OPERATOR's word:
> asked at this filing (arbiter entry rr-avf-binding-spike-4) and ruled — the bullet stands as
> written until the port's plan rewrites it; no normative text changes with this filing. `future/0244` (the pre-release dependency
> refresh) lists the `arcbox-vz` row this recommendation bears on: upstream 0.10.x is not a target.
> **Trigger:** the port's plan (an Opus 5.5 session per the spike's kickoff); or an `objc2-virtualization`
> release past 0.3.2 (the `frameworks v0.4.0` milestone carries a breaking `define_class!` ivars
> change — one site in the wrapper); or a change in the vendor's status quo (an advisory, an SDK that
> breaks a runtime-bound selector).
> **Related:** `third_party/arcbox-vz` + `third_party/arcbox-vz-queue-affinity.patch` (what the port
> removed, `aa0c82f7`); `crates/proxenos-sandbox/src/backend/native_macos_vm.rs`, `vm_supervisor_task.rs`,
> `windows_uvm_supervisor_task.rs` (the 28 `arcbox_vz` lines: 25 + 2 + 1 at 7db94a6c, the test
> module's included); `docs/architecture/invariants.md`
> §Sandboxing (the AVF bullets: the vsock port split, every accept loop's bound, the supervisor's
> observation rule, the pin review); `future/0172` (vendored crates are invisible to advisories — D
> ends that for this crate); `future/0323` (the leak D fixes by construction); CLAUDE.md "Code
> conventions" (the `unsafe` crate list — the port's one normative question).

Filed 2026-10-30 by the release-readiness AVF binding spike (session rr-avf-binding-spike, Fable 5.1;
kickoff `.claude/kickoff-rr-avf-binding-spike.md`; arbiter entries rr-avf-binding-spike-1, -1a, -2).
The full report (survey with a URL and read-date per fact, the run logs, the pristine control's crash
report) is in the release-readiness coordinator's LOCAL archive (a gitignored `.claude/rr-archive/` folder on
the operator's primary checkout, not in the tree): `rr-avf-binding-spike-report.md`,
`landscape-web-survey.md`, `runs/`, with a `git bundle` of the prototype's commit. The prototype is the spike folder
`spikes/avf-binding/` at **bfe653bb**, on the branch `release-readiness/avf-binding-spike` (no PR). That
branch was retired on 2026-12-16, and its commits are kept in the operator's private archive; reading or
running the prototype needs that archived copy. It is spike code, never lifted as-is, the port's starting point.

## The decision

**Replace the vendored `arcbox-vz` 0.1.6 with `objc2-virtualization` 0.3.2 (crates.io; Zlib OR
Apache-2.0 OR MIT; generated from Apple's headers) plus a thin wrapper of our own** that carries the
discipline the daemon needs: every framework call on the VM's serial dispatch queue (`state()`
included), per-VM completion handling, a `VZVirtioSocketListenerDelegate` that `dup()`s each
connection's descriptor into an `OwnedFd` and `try_send`s it on a bounded channel (a full channel
answers NO), and the error classification the supervisor reads (`sent` vs not sent).

Why not the others (the eight-point contract of the kickoff plus point 9, per-VM completion):

- **A — keep the vendor and upstream the two fixes:** dead. Upstream `arcboxlabs/arcbox` removed its
  hand-written ObjC interop and PRUNED the host-side listener as dead code on 2026-07-17 (commits
  `459f41d5`, `68f0a6f2`, PR #413) in favour of a Swift shim; there is nothing to upstream a listener
  fix into, and no issue there asks for one.
- **B — fork and own 0.1.6:** keeps 7,341 lines with 216 hand-rolled `unsafe` sites (`class_addMethod`,
  transmuted `objc_msgSend`), invisible to `cargo deny` (`future/0172`), with three measured defects:
  the per-lifecycle leak (`future/0323`), ONE process-global completion slot for `start` (`vm.rs:142`
  `RESULT_TX`; proxd serializes starts around it, `spawn_serialized_start`, R23), and an off-queue
  `state()` read that Apple's header does not permit ("Other properties or function calls on the
  VZVirtualMachine must happen on this queue", `VZVirtualMachine.h:111`, MacOSX 27.2 SDK). SDK drift is
  NOT its cost: the headers added 2 symbols at macos(26) and 42 at macos(27) since 0.1.6 shipped, none
  used by proxd, and 0.1.6 binds selectors at runtime — zero SDK-driven changes would have been needed.
- **C — upstream 0.10.5 plus a contributed listener:** imports `swiftc` and the Xcode Command Line
  Tools into every proxd build (`build.rs` asserts it; SwiftPM's deprecated `--build-system native`),
  rewrites the 28 `arcbox_vz` lines onto a renamed API, and depends on a contribution upstream has shown no
  appetite for. Fails contract point 6.
- **E — our own Swift shim:** the fewest Rust `unsafe` lines, but the same `swiftc` prerequisite as C
  and a second language in the daemon build and its security review. Not prototyped; its design
  reference, if ever wanted, is `apple/containerization`'s `VZVirtualMachineInstance.listen(port)`.
- **F — a Swift/ObjC library through a shim:** none passes. `apple/containerization` (Apache-2.0,
  Apple, 0.54.0 on 2026-10-28) has a host-side listener (unbounded `AsyncStream`) but needs Swift 6.2 /
  Xcode 26 at build time and is invisible to `cargo deny`; vfkit is a Go CLI; lume and UTM have no
  listener; Tart is FSL-1.1-ALv2 since 2026-06-05.
- **G — `libkrun` (Hypervisor.framework):** a different stack (entitlement
  `com.apple.security.hypervisor`, a dylib runtime dependency, guest ports bridged to host unix
  sockets); wider than a binding swap. Screened, not prototyped.
- **H — `microsoft/openvmm` (Hypervisor.framework; screened at the operator's request, not
  prototyped):** MIT, Microsoft-maintained, pushed 2026-10-31 (read 2026-10-30 PDT); platforms per
  `Guide/src/user_guide/openvmm.md`: Windows WHP, Linux KVM/MSHV, macOS Aarch64 via
  Hypervisor.framework (`build_support/macos/entitlements.xml` carries
  `com.apple.security.hypervisor`, not the virtualization entitlement); devices
  `vm/devices/virtio/virtio_vsock`, `support/hybrid_vsock` (Firecracker-style vsock over Unix
  sockets), `vm/devices/virtio/virtiofs` with `vm/devices/support/fs/fuse`; Linux direct boot with `--kernel` and
  `--cmdline`. Not on crates.io (a monorepo of internal crates behind the VMM binary), so the
  integration would be out-of-process like the Firecracker backend, with a git or vendored-build pin.
  Same class as G: it replaces Virtualization.framework and changes the entitlement, the device model
  and the integration shape, and macOS is its least-used platform; fails contract 8 as a non-crates.io
  dependency; wider than this spike's warrant. The measurable next step, if the operator widens the
  warrant: boot our guest image under its HVF backend with virtio-fs and a vsock listener on this Mac,
  timed against AVF.
- **Other Rust crates (30 screened on crates.io, 2026-10-30):** the only binding crate with a listener
  is `objc2-virtualization`; the four wrappers over it that implement the delegate (vfrust, vmette,
  firkin-vmm, boma) are one application's internal crate each, one maintainer, one release (boma is
  EUPL) — prior art for D's shape, not dependencies.

Cost and risk of D, stated: `objc2` is one maintainer's project (374 of 387 commits in the last 12
months; the 0.4/0.7 milestones due 2026-09-30 slipped), but the family is already in the root lock
through tauri (objc2 0.6.4, objc2-foundation 0.3.2, block2 0.6.2, dispatch2 0.3.1) and the generated
bindings are mechanical; the wrapper is ours to maintain (~800 lines estimated from the 526-line
prototype); the review of each `objc2-virtualization` bump is the selector/type correctness of the
~25 methods we call.

## What was measured (mac-dev, macOS 27.2, 2026-10-30/31; the product's guest image and boot parameters)

| Run | D (prototype) | B (vendored baseline) | Control (pristine crates.io 0.1.6) |
|---|---|---|---|
| R1 accept on 52000 through a depth-1 listener | PASS: the entrypoint's connect admitted 389 ms after start, Hello head read; `stop()` from a tokio worker 1 ms; descriptors back to baseline | PASS; stop 102 ms (0.1.6 polls `state` at 100 ms); +3 descriptors | — |
| R2 `stop()` from a tokio worker ×100 | PASS 100/100, worst 81 ms, 0 crash reports | PASS 100/100, worst 198 ms, descriptors 7 → 307 | DIES on iteration 0: SIGTRAP, `EXC_BREAKPOINT`, `dispatch_assert_queue` ← `-[VZVirtualMachine canStop]` on `tokio-rt-worker` |
| R3 200-connect burst, backlog 4, host not draining | admitted 4 / refused 196 (guest: 196 `ECONNRESET` in 13 ms); +4 descriptors queued → +0 after the listener dropped | same tally; +3 after stop | — |
| R3 `--unbounded` (0.1.6's original shape) | admitted 200; +200 descriptors, still +200 after the listener dropped (fix 2's leak reproduced) | n/a | — |
| R4 two concurrent starts (point 9) | 2/2 Running, completions interleaved at the same millisecond | n/a: one process-global completion slot | — |
| `state()` read cost on the queue | mean < 1 µs, max 2 µs over 1,000 reads | off-queue: 0 µs | — |

## The port's shape (for its plan)

- **Home of the FFI `unsafe` — the operator's open question, to be DECIDED AT THE PORT'S PLAN** (ruled
  2026-10-30): either a module `crates/proxenos-sandbox/src/backend/avf/{vm,listener,config,error}.rs`
  (`proxenos-sandbox` is already on the CLAUDE.md `unsafe` list; ~25 `unsafe` call sites with SAFETY
  comments; not reusable outside the daemon) or a new crate `crates/proxenos-vz` (a normative change
  to the `unsafe` list plus a `Cargo.toml` registry pin with the review comment the vendor carries
  today; the security review's boundary becomes a crate boundary; reusable). The plan proposes one with
  these two costings.
- **API shape** (the prototype's): `Vm::new(VmSpec)`, `start()`/`stop()` with per-call completion,
  `state()`/`can_stop()` on the queue, `listen(port, Backlog) -> Listener`, `Listener::accept() ->
  OwnedFd`, drop releases on the queue. `stop()` runs the `canStop` guard and
  `stopWithCompletionHandler:` inside ONE queue block, so any thread may call it.
- **The admit decision as a VM-free function** (`fn admit(sink, OwnedFd) -> Admit`) so the three
  listener pins (`avf_listener_backlog_is_bounded_and_queued_descriptors_close`,
  `avf_listener_backlog_per_port_is_the_consumers_admission_depth`,
  `avf_listener_refusal_is_logged_once_and_outside_the_registry_lock`) are rewritten over it; the
  registry-lock pin loses its object (no global registry in D) and is restated or retired with a reason.
- **Pins that change:** the three above; `avf_control_handshake_future_owns_its_connection_until_polled`
  (built on the vendor's `IncomingConnection`); `SendFuture`, `start_vm_async`, `stop_vm_classified`
  (the `VZError::Timeout ⇒ sent` rule becomes the wrapper's error enum, `AvfError::sent` in
  `crates/proxenos-avf/src/error.rs`: a refusal before dispatch = not sent, a framework error after
  dispatch = sent, and the stop is two halves whose timeouts each say which half they interrupted — a
  timeout around the dispatch (`request_stop`) is not known to be sent (`sent` false; the block may
  still run, so the caller keeps the join handle), a timeout around the wait (`settled`) is sent);
  `build_vm_config_validates_with_minimal_inputs` (live);
  `console_endpoints_close_before_failed_setup_returns` (:2195, calls the vendor's
  `SerialPortConfiguration::virtio_console()` directly and is a pin the gortyn/3.3 record cites —
  `evidence.mjs touched` will name it; rewritten over the wrapper's console, keeping its claim that
  both host ends close when create fails after the build); the supervisor's `polled.state()` closure
  (`vm_supervisor_task.rs`) becomes the on-queue read at the same 100 ms cadence;
  `windows_uvm_supervisor_task.rs:16` is a doc comment. `node tools/evidence/evidence.mjs touched` on
  the port PR names any record pin among them.
  *Note (2026-12-25): `avf_control_handshake_future_owns_its_connection_until_polled`
  went with the function it tested. The control loop now takes the accepted connection
  itself; `aborting_the_control_loop_closes_the_connection_it_serves`
  (`crates/proxenos-sandbox/src/backend/control_host.rs`) pins that it closes with the
  loop.*
- **Q8 for the plan:** R23's serialized starts (`spawn_serialized_start` and its pin
  `timed_out_start_holds_slot_through_completion_and_rollback`, native_macos_vm.rs:2303) lose their cause once completions
  are per-VM: keep serialization as a stated resource policy, or retire the shim.
- **Unchanged:** the create plan, cmdline assembly and mount tokens, the listener-set table, the
  egress/inference/agent accept loops (they consume descriptors after accept), the audit kinds, the
  supervisor's observation rule, the guest image and its SHA-256 validation.
- **Security review scope:** the wrapper (every `unsafe` block's SAFETY argument: queue affinity,
  `Retained` lifetime across the queue, `dup()` ownership, completion-block lifetime); the selector and
  argument types of the ~25 generated methods called, compared against the SDK header; the
  `objc2-virtualization` pin (`=0.3.2`, each bump reviewed as the vendor bullet says today); the
  drift check loses a vendored-crate entry; `future/0172`'s manual advisory check for `arcbox-vz` ends.
- **Test plan:** table pins for the admit function and the error classification; a live R2-shaped pin
  (`stop` from a worker ×N, no crash) and a live R4-shaped pin if R23 is retired, both under
  `PROXENOS_LIVE_AVF_TESTS`; the existing live suite unchanged; a panoptest splice proof of the admit
  function on mac-dev.

## Contract the port must satisfy (the kickoff's eight points as ruled, plus the ninth)

1. Host-side listeners per VM on the four ports, bounded backlog, owned descriptors, a VM-free pin.
2. Every framework call on the VM's queue, `state()` included, via a queue-synchronous read (ruled
   2026-10-30 after the SDK header read; the supervisor's off-queue poll is the reliance replaced).
3. Direct Linux boot with the R24 cmdline tokens, virtio-fs, the virtio console, the SHA-256-validated
   read-only image.
4. State observation for `TerminationReason`.
5. `unsafe` only in the listed crates (the open question above).
6. Build prerequisites unchanged (Rust + SDK) — D satisfies this; the objc2 family is already resolved.
7. MIT/Apache-compatible with attribution; nothing Fair Source.
8. A crates.io dependency, visible to `cargo deny` advisories.
9. Per-VM completion handling: concurrent start/stop without a shared slot (R4).
