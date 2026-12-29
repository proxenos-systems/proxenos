# future/0011 — The guest's system-call filter: Linux has one, macOS and Windows have none

> **Status:** Open
> **Kind:** hardening
> **Severity:** low
> **Blocking:** None: on all three platforms the virtual machine is the main
> wall. Open is whether the guests should be alike: a filter on macOS and
> Windows too, or none on Linux
> **First flagged:** 4.9 macOS live e2e (Phase 0c de-risk).
> **Owner:** founder

## Where the platforms differ today

| Guest | System-call filter | landlock |
|---|---|---|
| Linux (Firecracker) | an allow-list, armed by the start program; anything else fails with `EPERM`, only `clone3` with `ENOSYS` | yes |
| macOS (AVF) | none | none; read-only folders are read-only mounts |
| Windows (HCS) | none | none |

One sandbox is one virtual machine on every platform, and that is the main
wall. The filter stands behind it, and only on Linux.

**A user can notice the difference.** OpenCode 2.5.1 watches its files with
inotify. In the Linux guest the filter refused `inotify_init1`, OpenCode's
watcher waited without end, and the agent never answered; on a Mac the same
version answered. The four inotify calls are allowed since then. Any other call
that is missing from the list can do the same to another tool, and we learn of
it when the tool fails.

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

- **seccomp:** nothing applies a seccomp profile in the AVF path: the
  entrypoint arms its filter only in the Firecracker guest. The VM boundary is
  the syscall isolation.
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

1. **Should the guests be alike, and in which direction?** Both ways are open.
   - *A filter on macOS and Windows too.* For it: less of the guest's kernel is
     open to hostile code, which would have to break that kernel or the
     hypervisor to get out. Against it: more tools fail for a reason they do not
     name, and on a Mac the list needs its own numbers (arm64).
   - *No filter on Linux.* For it: a tool that works on a Mac works on Linux.
     Against it: it takes away a second wall that exists, and `keyctl`, `bpf`,
     `ptrace` and the like come within reach.
   - *What would help to decide:* a list of the calls that the coding tools
     really make on each platform. Nobody has made one.

   landlock on macOS is part of the same question: it would add something only if
   a future fault made a read-only share writable.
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
  arcbox-vz `0.1.6` vendored crate fully exposed virtio-fs, so no further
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
