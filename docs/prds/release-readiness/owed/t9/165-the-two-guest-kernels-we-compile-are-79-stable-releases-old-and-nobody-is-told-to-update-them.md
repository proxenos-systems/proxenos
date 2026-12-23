# owed/release-readiness/t9/165 — the two guest kernels we compile are 79 stable releases old, and nobody is told to update them

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None
> **Filed:** 2026-12-23 — orchestrator, from the operator's question why we do not compile the kernel on all three platforms
> **Fixed:** PR #1033 (2026-12-23) — shipped assets/windows-guest/build-kernel.sh::KERNEL_VERSION; deviation both kernels moved to 6.18.70 and not inside the 6.6 line (operator ruling rr-guest-kernel-618-1), and before the change that makes a release's guest images rebuildable, not after it; pin none a kernel's version is a build input, so a test could only repeat the pin, and whether it is current is read at kernel.org by a person; run none; applies when always

## The gap

Before #1033, `assets/firecracker-guest/build-kernel.sh` and `assets/windows-guest/build-kernel.sh` both built Linux
6.6.87, which kernel.org published on 2025-04-10. On 2026-12-19 the same line stood at 6.6.166. The releases between
them hold security fixes; nobody matched those to our two configurations.

No text said who moves the version, or when. `docs/future/0007` only waited for "the next guest-image/kernel bump". The
macOS guest had no such gap: it installs Debian's `linux-image-cloud-arm64`, so each new image build takes the kernel
that Debian has that day.

## Bounds

- **What an old kernel costs:** code in a sandbox that takes over the guest kernel gets past the layers inside
  the guest. On Firecracker those are landlock, seccomp and the cgroup limits; the Windows guest does not run
  that stack. The VM boundary does not rest on the guest's kernel, nor do the host's egress checks.
- **Not proved:** the archive of the two Linux guests, `source-linux-guests`, whose package lists changed with the
  Debian image. It was not run. It is made only by a bundle run by hand or a release, and there a missing source stops
  the run before the guest is uploaded.

## Candidate fix

Done in #1033: both scripts build 6.18.70, the tarball and both results pinned by sha256, and `docs/build/release.md`
has a step before a release PR: a person reads kernel.org's newest release of the line, and moves both or says why not.
- **Firecracker:** CI run 51271634942, at 731b8d0d9240d9337c0cfe2caa17707cd85af00d, built `vmlinux` to the pinned hash
  and passed the live tier, 16 of 16. One of them, the git clone over egress, skips itself there: CI does not set
  `PROXENOS_LIVE_INTERNET_TESTS`.
- **Windows:** all nine live tests of `native_windows_vm.rs` passed on the new `bzImage` on one Windows machine, two
  on 2026-12-22 and seven on 2026-12-23; `docs/build/base-image.md` names them and says why one was made stricter.
- **Sources:** on a Mac, 2026-12-22, same commit, `source-archive.sh` made and checked `source-windows-guest` (144
  Debian packages, `linux-6.18.70.tar.xz`) and `source-runtimes` (`node-v24.24.0.tar.xz`, Bun's sources).
