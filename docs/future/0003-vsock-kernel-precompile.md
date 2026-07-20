# future/0003 — Precompile vsock kernel modules into macOS guest image

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** Not blocking any release; only worth doing if guest image is
> being rebuilt for other reasons
> **Note:** Optimization — performance/operational nicety. Not blocking
> anything. Current trampoline approach works reliably.
> **First flagged:** May 2026 code review.
> **Owner:** founder
> **Tracking:** not addressed in v1.0; defer until macOS guest image is being
> rebuilt for other reasons (e.g., v1.0/phase-4 harness recipes which add
> Node.js to the guest).

## Summary

The macOS AVF guest image uses `linux-image-cloud-arm64` from Debian. This kernel does not auto-load vsock modules; the daemon's `/sbin/proxenos-init` trampoline must `modprobe -q vsock` and `modprobe -q vmw_vsock_virtio_transport` before exec'ing the agent entrypoint (per commit `9b94706`'s body).

The trampoline works reliably (~440ms vsock handshake completion after `vm.start()` returns, well under the PRD's 3-second deadline). The only "cost" is the modprobe steps themselves, which add a small amount of time and an extra layer of indirection in the boot sequence.

## The optimization

Instead of relying on modprobe at boot, build the guest kernel with vsock support compiled-in (not as a module). This eliminates the modprobe step entirely; vsock is available the moment userspace starts.

## Why this is "do later, if ever"

- **Current path works.** No correctness issue. The boot sequence is fast enough. The trampoline is short and well-understood.
- **Building a custom kernel adds significant operational burden.** Either we maintain a Debian kernel package fork (with all the security-update tracking that implies) or we ship a custom-built kernel binary (with no upstream security-update path at all). Both options expand the v1.0 supply-chain story significantly.
- **The benefit is small.** Maybe 10-50ms of boot time. Maybe one less component to debug if vsock initialization fails for an unexpected reason.

## When this might become worth doing

- **If the macOS guest image needs to be rebuilt for other reasons that already require custom kernel work.** E.g., if a future Linux kernel security CVE requires a hotfix that hasn't reached Debian stable yet, and we'd be doing custom kernel builds anyway.
- **If sandbox-create latency becomes a user-facing problem** — currently dominated by VM boot time, of which modprobe is a small fraction. If we ever care about sub-100ms sandbox spawn for some use case, this becomes one of several optimizations worth investigating.
- **If a Debian kernel update breaks vsock loading via modprobe** for some reason and the trampoline approach becomes unreliable.

## What "addressed" looks like

- macOS guest image built with `CONFIG_VSOCKETS=y` and `CONFIG_VIRTIO_VSOCKETS=y` (not `=m`).
- `/sbin/proxenos-init` simplified to just exec the entrypoint (no modprobe).
- Boot time measurements confirm the optimization landed.
- Supply-chain story updated to reflect the custom kernel — security-update process documented.

## Cross-references

- Commit `9b94706` (HEAD at code review): "Fix AVF vsock handshake: modprobe trampoline + guest console capture"
- `crates/proxenos-sandbox/src/backend/native_macos_vm.rs` — vsock-related code
- `assets/macos-guest/Containerfile` — guest image build pipeline
