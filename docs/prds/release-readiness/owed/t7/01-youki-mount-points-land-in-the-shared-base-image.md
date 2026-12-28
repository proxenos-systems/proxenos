# owed/release-readiness/t7/01 — youki writes mount points into the shared base image
> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** after 1.0: A container-tier create (opt-in tier) whose guest path the image lacks
> leaves a permanent empty directory or file in the shared base image, and its name shows to every
> later sandbox on that seat; no content is written and a one-owner seat loses nothing
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-18 — release-readiness T7e builder (adversarial design read)
> **Fixed:** e05ac1bcb42b19b21cad10c457a4f9bdc2c60142 (2026-12-27) — shipped
> crates/proxenos-sandbox/src/registry_impl.rs::HOST_NATIVE_KIND; deviation by removal, not by a
> fix: the Linux container and libcontainer are gone (ADR 0039), and with them the base image that
> every container shared; pin none the code that had the fault is gone, so nothing is left that a
> test could reach; run none; applies when always

## The gap

Every container sandbox shares one base-image directory
(`<state_dir>/base-image`). For each OCI mount in a create's spec, libcontainer
0.6.0 makes the mount point first, on the writable self-bind of the rootfs:
`mkdir_all` for the parent, then `create_file(O_CREAT|O_EXCL, 0644)` for a file
bind or `mkdir_all(0755)` for a directory (`rootfs/mount.rs:597-626`). A guest
path that the image does not ship leaves a permanent empty directory or file in
the shared image. Every later sandbox sees it, and the path's name is visible
to every other sandbox owner.

0.7.0, which `owed/release-readiness/t7/03` pins, makes them the same way (read, not run).

## Bounds

- Who chooses the path: the create caller (a capability holder, or a recipe),
  never code inside a sandbox. T7e's read-only rootfs mount (future/0277) is
  applied after these creates, so it does not stop them.
- What is written: empty files and directories only, at modes 0644/0755. No
  content, and no change to an existing entry (`O_EXCL`; an existing directory
  is reused).
- Persistence: until the image is next re-unpacked (an image-hash change).

## Candidate fixes (unverified)

- Create the missing mount points in a per-sandbox overlay or a per-sandbox
  copy of the parent directory instead of the shared image.
- Refuse at create a guest mount path whose parent the image does not ship, so
  youki never needs to create one (a behaviour change for recipes).
- Re-unpack (or diff and clean) the image at daemon start.
