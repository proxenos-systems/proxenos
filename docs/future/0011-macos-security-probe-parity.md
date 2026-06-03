# Future 0011 — macOS AVF security-test parity (and a writable guest fs)

> **Status:** Open — scheduled as an intermediate milestone *before* the Phase 4
> close-out (4.10). The approach is deliberately left undecided here; the options +
> trade-offs are laid out so the decision can be made with full context when we get
> there.
> **Severity:** Moderate. The AVF VM boundary is the primary isolation, so per-exec
> seccomp/landlock are defense-in-depth rather than the load-bearing boundary they
> are on Linux. But the test coverage is asymmetric and the writable-fs gap is a real
> usability limitation for harnesses.
> **First flagged:** 4.9 macOS live e2e (Phase 0c de-risk).
> **Owner:** founder

## Context

The Linux daemon-tier e2e (`crates/proxenos-daemon/tests/sandbox_live_e2e.rs`) proves
the flagship security boundaries with a static-musl `seccomp-probe` binary
**bind-mounted** into the container and driven through `SandboxExec`: landlock-escape
(`/etc/passwd` write → EACCES), seccomp-deny (`keyctl` → EPERM), cgroup-OOM (`memhog`
→ killed / `MemoryLimitExceeded`). On Linux the sandbox shares the host kernel, so
those mechanisms **are** the isolation.

The macOS AVF backend is structurally different, and Phase 0c of the macOS e2e
surfaced two concrete facts (probed from inside a live guest):

1. **No virtiofs — `BindMount` is silently no-op'd.** `SandboxCreate` accepts a
   `BindMount` spec but the host path never materializes in the VM (`/workspace` →
   "No such file or directory"). There is no host→VM shared-fs, so the seccomp-probe
   (or any host file) **cannot be mounted into the guest**.
2. **The guest filesystem is entirely read-only.** The rootdisk is mounted
   `root=/dev/vda ro` and the entrypoint mounts no writable tmpfs, so writes are
   denied with EROFS everywhere — `/etc` *and* `/tmp` alike (the dirs carry mode
   `1777`/`0755` from the image, but the mount is RO).

So on AVF the confinement model is **the hardware VM boundary + a read-only guest
fs**, not Linux's shared-kernel landlock + seccomp + cgroup. This contradicts the
4.9 handoff's assumption that "the seccomp-probe fixture works unchanged" — it can't,
because there is no way to get the probe into the guest, and (below) it is unclear
the guest even applies per-exec seccomp/landlock.

## What macOS DOES prove today (4.9 macOS half, all green)

VM create→boot→handshake→exec→destroy live through `proxd`; the credential-ordering
fix (`CredentialEnv` delivered before exec exposure); a fully read-only guest fs
(EROFS); wall-clock termination (`WallClockExceeded`); ownership opacity (multi-user
isolation); and daemon-restart orphan reconciliation (reason `daemon_restart`).

## What's missing (the parity gap)

- **seccomp-deny** (e.g. `keyctl`/`bpf` → EPERM) — no macOS analogue test.
- **landlock-escape** (EACCES specifically) — masked on AVF by the RO mount (writes
  are EROFS, not landlock EACCES).
- **cgroup-OOM → `MemoryLimitExceeded`** — the AVF VM has a fixed RAM size, so a
  memhog OOMs inside the guest, but there is no probe to drive it and the
  `MemoryLimitExceeded` classification path is untested on AVF.
- **A writable guest scratch fs** — a real harness needs *somewhere* to write; today
  the AVF guest has none.

## The deeper unknown to settle first

**Does the AVF guest apply per-exec seccomp/landlock at all?** There is no
libcontainer in the AVF path — the entrypoint runs the command directly in the VM.
The entrypoint *does* call `apply_landlock_from_env`, but the RO rootfs masks whether
landlock is actually engaged, and **nothing is known to apply a seccomp profile in
the AVF guest**. If it does not, the real question is architectural: should AVF apply
in-guest seccomp/landlock as defense-in-depth on top of the VM, or rely solely on the
VM boundary? Resolve this before choosing an option below — it changes what "parity"
even means.

## Options (decide at the milestone)

### A. Skip-as-shipped + document the model difference
Keep the macOS suite as the feasible set (lifecycle/credential/wall-clock/isolation/
orphan/RO-fs) and document that AVF's isolation is the VM boundary + RO guest fs.
- **Pros:** zero further work; honest (the VM *is* the isolation; per-exec confinement
  matters far less without a shared kernel); the RO-fs + VM-boundary tests cover the
  macOS model accurately.
- **Cons:** no in-guest seccomp/landlock proof on macOS; asymmetric coverage vs Linux;
  if a future AVF change comes to *rely* on in-guest confinement it would be untested;
  leaves the writable-scratch gap unaddressed.

### B. Bake the seccomp-probe into the guest image
Add the aarch64-musl probe to `assets/macos-guest/` at a fixed path so the macOS tests
exec it without a mount.
- **Pros:** enables landlock/seccomp/OOM tests in-VM (parity); no backend change.
- **Cons:** ships a TEST fixture inside the (otherwise production) guest image — a
  smell unless gated; requires a guest-image rebuild + digest bump; **and it only
  helps if the AVF guest actually applies seccomp/landlock** — if it does not, the
  tests would (correctly) fail, exposing that AVF has no in-guest confinement, which
  is option C/architecture territory anyway. Does nothing for the writable-fs gap.

### C. Implement virtiofs (+ a writable scratch fs) in the AVF backend
Add a `VZVirtioFileSystemDevice` so `BindMount` specs materialize in the guest, and a
writable tmpfs/overlay for scratch.
- **Pros:** the *right* long-term fix — makes the whole mount-based suite (workspace +
  probe) port, closes the silent-`BindMount`-drop footgun, and gives harnesses a place
  to write; aligns macOS mount semantics with Linux.
- **Cons:** a real backend feature, the largest scope; `arcbox-vz 0.1.6` may not expose
  a virtio-fs device (could need a vendored patch / upstream — like the dispatch-queue
  fix); sharing a host fs into a VM has its own security surface to reason about.

## Natural default (not a decision)

Option **A** is the conservative v1 path; option **C** is the proper end-state (it
also fixes the silent-`BindMount` footgun and the writable-scratch gap); option **B**
is a test-only middle ground that is only worthwhile *after* confirming the guest
applies seccomp/landlock at all. Settle the "deeper unknown" first.

## Cross-references

- `crates/proxenos-daemon/tests/sandbox_live_e2e_macos.rs` — the feasible macOS suite +
  the `live_macos_rootfs_readonly` confinement test.
- `crates/proxenos-sandbox/src/backend/native_macos_vm.rs` — `create()` (no mount
  translation for `BindMount`), the RO `root=/dev/vda ro` cmdline.
- `crates/proxenos-daemon/tests/sandbox_live_e2e.rs` — the Linux probe-based flagship
  tests this milestone seeks parity with.
