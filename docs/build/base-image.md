# Base image build

How `solenoid-base-image.tar.zst` — the rootfs every native sandbox
bind-mounts read-only — is produced. Maintainers reach this doc when
they need to:

- Bump the pinned Debian digest (security update, breaking package
  change).
- Bump the package set (e.g., add a tool that should always be in
  the rootfs).
- Verify a rebuild produces the same hash that's currently embedded
  in `solenoid-sandbox`.
- Diagnose a base-image build failure on a new host.

## Where the pieces live

| Path | Purpose |
|---|---|
| `assets/base-image/Containerfile` | OCI build recipe. Pinned base digest; cleanup; entrypoint COPY; `mkdir /run/solenoid`. |
| `assets/base-image/build.sh` | The build pipeline `solenoid-sandbox`'s `build.rs` invokes. Stages the entrypoint, runs `podman build`, exports the rootfs, re-tars deterministically, zstd-compresses. |
| `crates/solenoid-agent-entrypoint/` | The Rust binary that lives at `/usr/local/bin/solenoid-agent-entrypoint` inside the rootfs. Statically linked against musl. |
| `crates/solenoid-sandbox/build.rs` | Cargo build hook. On Linux: invokes `build.sh`, drops the artifact in `OUT_DIR`. On non-Linux: writes an empty placeholder. |
| `crates/solenoid-sandbox/src/base_image.rs` | Runtime side: `BASE_IMAGE_TARBALL` (the `include_bytes!` slot), `embedded_hash()`, `unpack_if_needed()`. |

## What's in the rootfs

The base image is a stripped Debian-slim: glibc, dpkg, apt, bash,
coreutils, ca-certificates, plus the entrypoint binary. The
cleanup pass removes documentation, man pages, info pages, all
locales except `en`/`en@boldquot`/`en@quot`/`en_US`/`en_US.UTF-8`,
and apt's package-list / archive caches.

Tenants can `apt update && apt install <package>` from inside their
sandbox at runtime; the rootfs ships with apt's bootstrap state
intact. Whether networking permits the install is governed by the
sandbox spec's `NetworkingMode`, not the rootfs.

## Why Debian Trixie

Trixie (Debian 13) shipped August 2025 and is current stable as of
May 2026. Reasoning for picking it over alternatives:

- **glibc 2.41**: matches what current prebuilt language tooling
  targets (`manylinux_2_34` Python wheels, modern Go cgo, etc.).
- **Full upstream security attention** through ~2030; Bookworm is
  oldstable and on LTS-pace fixes.
- **Reproducibility**: Debian's reproducible-builds infrastructure
  is the most mature of any general-purpose distro.
- **Tenant familiarity**: `apt-get install` is muscle memory.
  `python:slim`, `node:slim`, `golang:bookworm`, GHA Ubuntu
  runners, and the dominant agent-sandbox precedents (Daytona,
  Dagger, computer-use sandboxes) are all Debian/Ubuntu-derived.

Not Alpine: musl breaks too many prebuilt language binaries.
Not Fedora: ~3× larger and uncommon as a container base.
Not Distroless: forecloses tenant-driven `apt install` workflows.

## Pinned digest

Current pin (in `assets/base-image/Containerfile`):

```
FROM debian:trixie-slim@sha256:cedb1ef40439206b673ee8b33a46a03a0c9fa90bf3732f54704f99cb061d2c5a
```

Captured 2026-05-07 via `skopeo inspect docker://debian:trixie-slim`.

To bump:

```bash
skopeo inspect docker://debian:trixie-slim | jq -r .Digest
# Update the FROM line in Containerfile.
# Re-run a build (next `cargo build` of solenoid-sandbox does this).
# The artifact's hash changes -> the daemon's startup hash check
# triggers a re-unpack. Document the new hash below.
```

## Building locally

The build runs automatically as part of `cargo build -p solenoid-daemon`
or `cargo build -p solenoid-sandbox`. Cargo caches the artifact in
`target/<profile>/build/solenoid-sandbox-<hash>/out/` and only
re-runs `build.sh` when one of these inputs changes:

- `assets/base-image/Containerfile`
- `assets/base-image/build.sh`
- `crates/solenoid-agent-entrypoint/src/main.rs`
- `crates/solenoid-agent-entrypoint/Cargo.toml`

Cold build (first time, or after touching one of those inputs):
3–5 minutes. Every cached build after that: milliseconds.

### Prerequisites

The build host needs:

- `podman` or `docker` on `PATH`. Aurora/Fedora ship podman by
  default; Debian/Ubuntu hosts: `sudo apt install podman` or
  `docker.io`.
- The `x86_64-unknown-linux-musl` rust-std target. Install with
  `rustup target add x86_64-unknown-linux-musl`.
- `tar`, `zstd`, `bash` (universally present).

`build.rs` checks for podman/docker and the musl target before
invoking the script and panics with a friendly install hint if
either is missing.

### Manual run (debugging)

To run the pipeline outside cargo:

```bash
OUT_DIR=$(mktemp -d) \
WORKSPACE_DIR=/path/to/project-solenoid \
bash assets/base-image/build.sh
ls -la $OUT_DIR/solenoid-base-image.tar.zst
sha256sum $OUT_DIR/solenoid-base-image.tar.zst
```

To inspect the resulting rootfs:

```bash
tar -I zstd -tvf $OUT_DIR/solenoid-base-image.tar.zst | head -20
mkdir /tmp/rootfs && tar -I zstd -xf $OUT_DIR/solenoid-base-image.tar.zst -C /tmp/rootfs
du -sh /tmp/rootfs
ls -la /tmp/rootfs/usr/local/bin/solenoid-agent-entrypoint
/tmp/rootfs/usr/local/bin/solenoid-agent-entrypoint /bin/echo it-runs
```

## Reproducibility

The pipeline produces byte-identical output across machines as long
as: same Containerfile (same digest pin), same `build.sh`, same
entrypoint sources. Reproducibility levers:

- **Pinned base digest** — `debian:trixie-slim@sha256:...` resolves
  to the same image regardless of when you pull.
- **`SOURCE_DATE_EPOCH=1`** — fixes mtimes in the deterministic
  re-tar step.
- **`tar --sort=name --owner=0 --group=0 --numeric-owner`** —
  byte-stable directory ordering, no host-uid metadata.
- **PAX header tweak** (`exthdr.name=...delete=atime,delete=ctime`)
  — deletes access/change times that vary across rebuilds.
- **`zstd --ultra -22 --long=27`** — deterministic given identical
  input.

The daemon's startup hash check is the regression net: if a future
rebuild produces a different artifact, the embedded hash changes,
the on-disk `.hash` mismatches, and the daemon re-unpacks. Drift
surfaces immediately on next daemon start.

### Verifying a rebuild

The current artifact's expected SHA-256 (refresh whenever the inputs
change):

```
# Captured 2026-05-07 on Aurora:
#   $ sha256sum target/debug/build/solenoid-sandbox-*/out/solenoid-base-image.tar.zst
#   <pasted hash>  solenoid-base-image.tar.zst
```

(The hash is regenerated on every input change; Phase 4.10 — the
documentation pass — locks in a known-good baseline for future
PRs to compare against.)

## Why this isn't committed to the repo

The artifact lives in the cargo build cache, not git. Tradeoffs we
considered:

- **Commit `.tar.zst` directly**: simplest, but every base-image
  patch adds ~20 MB to git history (zstd blobs don't deltify).
- **Git LFS**: keeps history clean but adds operational overhead
  (LFS install on every contributor's machine + CI).
- **Generate at build time** (current choice): no binary in git,
  no LFS, source-of-truth is the inputs. Cost: cold build pays
  ~3–5 min once per input change. CI pays this on a fresh runner
  but caches across pushes via `Swatinem/rust-cache@v2`.

If churn becomes painful (CVE rebuilds every 2 weeks, e.g.), we can
revisit. The build pipeline stays the source of truth either way;
only the `include_bytes!` source path changes.

## Future maintenance ritual

At each phase close (4.10, 5.10, etc.) and any time the rootfs
recipe changes:

1. Run `cargo build -p solenoid-sandbox` to materialize the
   artifact.
2. `sha256sum` the artifact; record the hash and date in this doc
   under "Verifying a rebuild".
3. Test that the daemon boots, logs `base image unpacked` with the
   new hash, and the unpacked tree contains the updated content.
4. If the underlying Debian-slim digest moved (security update),
   announce it in the milestone-close commit message body so
   downstream operators know they'll see a re-unpack on next
   daemon start.
