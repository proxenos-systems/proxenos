# future/0163 — `remote-gate` from a sandbox needs a fleet.env and a staged rsync

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking; gortyn/5.4 ran `remote-gate fast` from an AVF
> sandbox to odin-dev and it PASSED. It took three hand steps that the
> sandbox → mesh SSH docs cannot yet avoid. (1) `tools/fleet/remote-gate`
> exits 2 unless `tools/fleet/fleet.env` EXISTS, because it sources the file
> before reading `FLEET_LINUX_HOST`, so `FLEET_LINUX_HOST=dustin@<uuid>.mesh`
> alone is not enough. (2) The AVF guest image carries no `rsync`. (3) The
> guest has no `$USER` and no hostname, so the lock holder reads
> `gate fast (?@(none))`.
> **Trigger:** the next change to `tools/fleet/remote-gate`, or a second
> sandbox user of it.
> **Related:** `docs/architecture/harness-recipes.md` §"Declaring a fleet
> seat", `docs/prds/gortyn/results/M5.4-real-fleet.md` (the cap, measured),
> [future/0151](0151-the-avf-guest-has-no-writable-tmpfs-for-sockets.md).

## The three steps, as run

1. **A `fleet.env` written by hand** in the sandbox's clone, holding
   `FLEET_LINUX_HOST=dustin@c41d6486-….mesh`, the remote stable directory,
   the toolchain env and the base image path. An env-only mode, reading
   `FLEET_LINUX_HOST` from the environment when the file is absent, would
   let the documented one-liner stand alone.
2. **rsync staged into the harness folder.** The host staged Debian
   trixie's arm64 `rsync` 3.5.0 at `/harness/opt/rsync/rsync`. Of its
   libraries, only `libpopt.so.0` was missing from the guest, so only it was
   bundled (the operator's Q12 ruling; `M5.4-a-guest-rsync-*`). Installing
   rsync into the harness folder through pixi was the other candidate, and
   it stays unverified.
3. **The lock blurb.** The line is
   `${USER:-?}@$(hostname -s 2>/dev/null || echo mac)`, and in the guest it
   prints `?@(none)`. This is cosmetic, but a fleet lock's holder is what an
   operator reads to decide whether to wait.

## Options

- **Step 1:** an env-only mode in `remote-gate`, or a documented
  `fleet.env` template for sandboxes.
- **Step 2:** ship `rsync` in the brokered guest image (a size and
  maintenance question for the digest-pinned image), or keep the staged
  route and document it (P5-5 does, for now).
- **Step 3:** use the sandbox id or the recipe name when `$USER` is unset.
