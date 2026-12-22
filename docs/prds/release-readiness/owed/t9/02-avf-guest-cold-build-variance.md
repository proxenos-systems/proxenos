# owed/release-readiness/t9/02 — The macOS AVF guest differs between two cold builds

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE (REL-5): A tagged release's macOS guest cannot be reproduced by a
> second cold build, so the tag's byte-honesty half stays open. REL-5's close text names this
> recipe fix as the operator's, with REL-5 left open
> (`docs/prds/release-readiness/README.md` Close texts, the REL-5 entry; lines 2279-2281 at
> 6926b8cf); the follow-ups doc says to fix the recipe
> before trusting a tag (`docs/release-engineering-followups.md:916-917`) (rr-owed-gates-1117-1).
> **Filed:** 2026-10-18 — release-readiness/T9 (the AVF `--no-cache` control)
> **Fixed:** PR #990 (2026-12-21) — shipped: the macOS guest's apt install runs with
> `SOURCE_DATE_EPOCH=1` (`assets/macos-guest/Containerfile`), and `assets/macos-guest/build.sh` takes
> `/etc/machine-id` out of the staged rootfs (c059d1e9). Two `--no-cache` builds on one Mac, within
> one apt mirror state (144 packages, equal versions), give one archive,
> `675e9b6d4378a1a024cbf711e374e364b3c61d5e90ced21633d7721876cec065`; the recipe without the change
> gives two, `3aca7724f1a605826671da5328811aff58750a400b36a3c1a5187a0093579a78` and
> `f7da6c5749be51faf066c0bc9ee639ebae3aa2baf5639c363fa656c3ad8a484d`. Beyond the item: the same
> setting takes the build day out of `/etc/shadow` (the systemd-network account's last-change field);
> deviation: `/etc/machine-id` is removed, where the item says emptied: nothing in the guest starts
> systemd, the only software in the image that reads it, and a program that looks for the file finds
> none, as in the Firecracker guest, and not an empty ID; not done: the Bounds ask for an emulated CI
> build compared with a native one after the fix, but CI builds this guest only on a dispatch on
> `main`, so that comparison stays open in `docs/release-engineering-followups.md`; a second Mac and
> builds on different days are not measured either; pin none: no CI lane builds this guest twice, and
> the check owed in t9/01 is for the Firecracker guest; run none

## The gap

Two back-to-back `docker build --no-cache` runs of `assets/macos-guest/build.sh`
on thor (native arm64, Docker Desktop 29.8.2, tree `36116b62`) differ in
`initrd.img` (`28622a15…` / `33e37c34…`) and `rootdisk.raw` (`5e78c7e6…` /
`0be6805a…`); `vmlinuz` is identical, and a cache-warm pair is identical
(`5746d072…`). CI builds this guest with an empty layer cache every time, so
every CI build differs, under emulation or not.

Measured causes:
- `/etc/machine-id` is the ONE differing rootdisk file (debugfs `rdump` +
  `diff -rq`; no xattrs). It is written at package install.
- The initrds unpack to identical trees and first differ at byte 11, the
  newc cpio header's inode number. initramfs-tools builds the initrd during
  the Containerfile's kernel install with `SOURCE_DATE_EPOCH` unset, and
  trixie's `mkinitramfs` (0.148.4) passes `cpio --reproducible` (and clamps
  mtimes) only when it is set.

## Bounds

The operator ruled Q5 on 2026-10-18 (paraphrased): release AVF images get
this recipe fix, not an arm64 runner, since native cold builds differ the
same way. After the fix, re-run the control and compare an emulated CI build
with a native one; if they still differ, the runner question returns with
that measurement. The per-merge bundles are unaffected in function: each
image is SHA-256-validated at unpack.

## Candidate fixes

- Set `SOURCE_DATE_EPOCH` for the kernel-install `RUN` in
  `assets/macos-guest/Containerfile` (an `ARG`/`ENV` line; no digest or apt
  source change), or regenerate the initrd in build.sh step 3 with
  `SOURCE_DATE_EPOCH=1 update-initramfs -u`.
- Empty `/etc/machine-id` in the staged rootfs (the scrub lever), after
  checking what in the guest reads it; the root is read-only, so systemd's
  first-boot write cannot run.
- Prove it the T9 way: two `--no-cache` builds identical, the change
  reverted → differ.
- With the fix, correct two comments in `assets/macos-guest/build.sh` that
  claim more than T9 measured (left untouched by T9's ruling that the script
  not change without its own cause): the header's "Two M-class Macs with the
  same chip family produce byte-identical output" (only a cache-warm rebuild
  on one Mac is measured; cross-Mac is unmeasured), and step 4's
  "rootdisk.raw is byte-stable" (only for a given staged rootfs; a cold
  build differs in `/etc/machine-id`).
