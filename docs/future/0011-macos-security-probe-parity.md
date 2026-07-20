# future/0011 — macOS AVF in-guest defense-in-depth (seccomp/landlock)

> **Status:** Open
> **Kind:** hardening
> **Severity:** low
> **Blocking:** Partially resolved; AVF VM boundary is the primary isolation.
> In-guest seccomp/landlock parity is a deferred defense-in-depth decision
> **Note:** Partially resolved. The virtio-fs + writable-scratch work (and the
> silent-`BindMount` footgun) shipped in the intermediate milestone before the
> Phase 4 close-out (`feat(sandbox): AVF virtio-fs mounts + writable tmpfs
> scratch`, 2026-06-03). The "deeper unknown" below is **settled**: the AVF
> guest applies no in-guest seccomp, and landlock would be redundant behind
> the read-only mounts. What remains open is the *architectural* question —
> whether to add in-guest seccomp/landlock as defense-in-depth on top of the
> VM boundary — plus a cgroup/OOM-classification test that depends on it. The
> AVF VM boundary is the primary isolation, so per-exec seccomp/landlock are
> defense-in-depth rather than the load-bearing boundary they are on Linux.
> The usability gaps (no mounts, no writable fs) are now closed.
> **First flagged:** 4.9 macOS live e2e (Phase 0c de-risk).
> **Owner:** founder

## What shipped (resolving the bulk of this note)

The intermediate milestone implemented option **C** (below) for mounts:

- **virtio-fs `Bind` mounts** — each `Mount::Bind` becomes a
  `VirtioFileSystemDeviceConfiguration` share (RO binds attached `read_only`);
  the silent-`BindMount`-no-op footgun is closed. The Linux happy-path's
  `cat /workspace/...` read now ports (`live_macos_happy_path…` asserts the exact
  bytes; `live_macos_mount_enforcement` asserts a RO bind denies writes with
  `EROFS` while serving reads).
- **writable tmpfs scratch** — `Mount::Tmpfs` becomes a guest tmpfs
  (`live_macos_writable_scratch` writes + reads back `/scratch`). Harnesses now
  have somewhere to write.
- See `docs/architecture/sandboxing.md` ("Filesystem mounts") and
  `docs/architecture/invariants.md` (the AVF mount-mapping invariant) for the
  shipped model.

## The deeper unknown — now settled

**Does the AVF guest apply per-exec seccomp/landlock?** No.

- **seccomp:** nothing applies a seccomp profile in the AVF path — there is no
  libcontainer (which is what loads the profile on Linux), and the entrypoint
  applies none. The VM boundary is the syscall isolation.
- **landlock:** the entrypoint *would* call `apply_landlock_from_env`, but the
  AVF backend deliberately leaves `PROXENOS_LANDLOCK_{RO,RW}_PATHS` unset, so it
  is a no-op — **and that is correct**: landlock would be redundant. Every
  write-denial surface on AVF is already read-only at a lower layer (the rootdisk
  is mounted `ro` → `EROFS`; RO virtio-fs shares reject writes host-side), and
  `landlock::compute_paths` keeps `/` in the readable set, so a landlock ruleset
  would add neither write nor read confinement.

Consequence: **seccomp/landlock *test* parity with Linux is moot** — there is no
in-guest denial to probe, so baking a probe into the image (old option B) would
prove nothing. The honest macOS analogue of the Linux landlock-escape test is the
`EROFS` mount-enforcement test, which shipped.

## What remains open

1. **Should AVF apply in-guest seccomp + landlock as defense-in-depth?** A
   belt-and-suspenders layer *behind* the VM boundary: if a future bug made a
   virtio-fs share writable when it should be RO, an in-guest landlock RO rule
   would still deny; a guest seccomp profile would narrow the syscall surface a
   VM-escape attacker reaches. Costs: landlock needs the AVF backend to set the
   env (cheap, but only meaningful once it restricts the *writable* areas a real
   workload uses); seccomp needs new entrypoint code to load a profile (there is
   none today) plus a channel to ship it. Weigh against: a VM escape is a
   hypervisor break, far harder than a container seccomp/landlock bypass, so the
   marginal value is low. This pairs naturally with a Windows-native isolation
   decision if/when that lands.
2. **cgroup/OOM classification on AVF.** The AVF VM has a fixed RAM size, so a
   memhog OOMs *inside* the guest rather than tripping a host cgroup
   `memory.events`; the `MemoryLimitExceeded` classification path is Linux-only
   and untested on AVF. A macOS analogue (observe the guest OOM and classify)
   would need a probe and is lower priority than (1).
   *Linux arm DISCHARGED (byzantion/8.4):* the Firecracker micro-VM tier now
   classifies a real guest-kernel ceiling kill as `memory_limit_exceeded`
   live (`live_vm_oom_classified_memory_limit_exceeded`; the per-VMM cgroup
   scope + the supervisor's `memory.events` read) — so VM-tier OOM
   classification is proven on Linux, and this item narrows to the macOS
   (AVF) analogue only.

## Original options (for the record)

- **A. Skip + document** — taken for the seccomp/landlock *tests* (moot, per
  above); the model difference is now documented in `sandboxing.md`.
- **B. Bake the probe into the guest image** — dead: with no in-guest
  seccomp/landlock, there is nothing for the probe to observe.
- **C. virtio-fs + writable scratch** — **done** (the shipped milestone). The
  arcbox-vz `0.1.6` vendored crate fully exposes virtio-fs, so no further
  arcbox-vz patch was needed.

## Cross-references

- `crates/proxenos-daemon/tests/integration/sandbox_live_e2e_macos.rs` — `live_macos_mount_enforcement`
  (RO rootdisk + RO virtio-fs bind, EROFS) + `live_macos_writable_scratch`.
- `crates/proxenos-sandbox/src/backend/native_macos_vm.rs` — `create()` mount
  translation + `build_vm_config` virtio-fs devices.
- `crates/proxenos-agent-entrypoint/src/linux.rs` — `mount_shares_from_cmdline`
  (guest-side mount) + the landlock no-op note.
- `crates/proxenos-daemon/tests/integration/sandbox_live_e2e.rs` — the Linux probe-based
  flagship tests (the seccomp/landlock/OOM coverage AVF does not mirror).
