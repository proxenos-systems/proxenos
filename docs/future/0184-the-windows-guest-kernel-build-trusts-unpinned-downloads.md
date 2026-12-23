# future/0184 — The Windows guest kernel build trusts unpinned downloads

> **Status:** Resolved
> **Kind:** hardening
> **Blocking:** **Track release-engineering (T9)** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06).
> `assets/windows-guest/build-kernel.sh` runs its kernel build in
> `debian:trixie-slim` by TAG and extracts the `linux-6.6.87.tar.xz` it
> downloads from cdn.kernel.org with no checksum. CI's `guest-image-windows`
> checks only the OUTPUT: a bzImage that misses `WINGUEST_BZIMAGE_SHA256` is not
> cached, but it still ships in the Windows proxd bundle, with a warning. The
> Firecracker kernel build had the same two gaps and pinned both on 2026-10-01;
> this is its twin. Read from the code.
> **First flagged:** the Firecracker guest-in-bundles work
> (`ci/firecracker-guest-in-bundles`, 2026-10-01), when the Firecracker twin
> was pinned.
> **Trigger:** the next Windows guest kernel change, or before the first
> tagged release that ships a Windows bundle.
> **Owner:** founder.
> **Resolved:** 2026-12-22, with owed release-readiness t13/72: the build
> container is pinned by digest and the tarball is sha256-checked before it is
> unpacked. The kernel built with both pins is `WINGUEST_BZIMAGE_SHA256`. The
> optional last step below was not taken.

## What the code does

`assets/windows-guest/build-kernel.sh`:

- `"$ENGINE" run … debian:trixie-slim bash -c '…'`: the build container by
  tag, so a Docker Hub tag move changes the build environment silently.
- `curl -fsSL -o linux.tar.xz "https://cdn.kernel.org/pub/linux/kernel/${SERIES}/linux-${V}.tar.xz"`
  and then `tar -xf linux.tar.xz`: no checksum between the download and the
  build.

`.github/workflows/ci.yml` `guest-image-windows` (and its
`branch-bundles.yml` copy):

- On a cache hit it verifies the restored bzImage against
  `WINGUEST_BZIMAGE_SHA256` and rebuilds on a mismatch.
- On a fresh build it caches the bzImage only if it matches. A mismatch
  warns ("not caching it") and the job goes on to upload the image, which
  `proxd-artifact-windows` embeds. So an unexpected kernel reaches a bundle
  with nothing but a warning in the image job's log.

## What it costs

TLS covers the transport, so the exposure is a compromised or wrong upstream
object, not a network attacker: a moved `debian:trixie-slim` tag, or a
tarball on the CDN that is not the one kernel.org signed. Either would build
a kernel that ships in an attested Windows bundle. The attestation proves
which workflow built it, not which kernel source went in.

## What it would take

The same change as the Firecracker twin (`assets/firecracker-guest/build-kernel.sh`):

1. Run the build in `debian:trixie-slim@sha256:<digest>`, the digest
   `assets/windows-guest/Containerfile` already pins, and add the file to the
   lockstep list in `docs/build/base-image.md`.
2. `sha256sum -c` the tarball inside the container before extracting it.
   linux-6.6.87.tar.xz is
   `8957e5c2dacdbc47a16dbf1f6303ca7088409be6197a3881f752313275357ac6`, from
   kernel.org's `sha256sums.asc`. Its signature verifies against the
   "Kernel.org checksum autosigner" key (fetched over kernel.org WKD).
   Require `KERNEL_TARBALL_SHA256` when `KERNEL_VERSION` is overridden.
3. Cost: the edit changes `build-kernel.sh`, so the `winguest-kernel` cache
   key moves and the next `main` run rebuilds the kernel once (~17 min on the
   hosted runner). The inputs do not change, so the bzImage should still
   match `e224dcfb…`, as the Firecracker vmlinux still matched `d3ecb779…`.

Optionally, make a fresh bzImage that misses the baseline FAIL the image job
instead of warning. That is a policy call: it trades a loud warning for a
blocked bundle whenever Debian's toolchain moves the bytes.

## Resolution

Steps 1 and 2 are done as written, in `assets/windows-guest/build-kernel.sh`.
"What the code does" above describes the script before them.

Measured 2026-12-22 on a Mac (Docker, x86_64 emulated):

- With both pins, the script built a bzImage of 13,067,264 bytes, sha256
  `e224dcfb02e50c3ce23c186dea69bc37ed41ab4f21b27cc69e754d57fbf6a8fc`, which is
  `WINGUEST_BZIMAGE_SHA256`. CI has not built it yet: `guest-image-windows`
  runs only on a dispatch.
- With a wrong `KERNEL_TARBALL_SHA256` it stops at the check, before unpacking.
- With another `KERNEL_VERSION` and no checksum it stops before the download.

Not done: a fresh bzImage that misses the baseline still only warns, and still
ships in the Windows bundle. Making it fail is the operator's policy call.
