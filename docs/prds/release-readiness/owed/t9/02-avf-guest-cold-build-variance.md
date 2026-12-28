# owed/release-readiness/t9/02 — The macOS AVF guest differs between two cold builds

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE (REL-5), until 2026-12-24 (rr-owed-gates-1117-1).
> **Filed:** 2026-10-18 — release-readiness/T9 (the AVF `--no-cache` control)
> **Fixed:** PR #990 (2026-12-21) — shipped assets/macos-guest/Containerfile::SOURCE_DATE_EPOCH; deviation `/etc/machine-id` is removed, where the item says emptied, and a build on a Mac still differs from CI's in the entrypoint; pin none two cold builds of a guest are no test's work, a CI job compares them on a dispatch; run none; applies when CI builds the macOS guest twice from one commit while the package mirror holds the same versions

## What shipped (2026-12-21, PR #990)

The macOS guest's apt install runs with `SOURCE_DATE_EPOCH=1` (`assets/macos-guest/Containerfile`),
and `assets/macos-guest/build.sh` takes `/etc/machine-id` out of the staged rootfs (c059d1e9). Two
`--no-cache` builds on one Mac, within one apt mirror state (144 packages, equal versions), give one
archive, `675e9b6d4378a1a024cbf711e374e364b3c61d5e90ced21633d7721876cec065`; the recipe without the
change gives two, `3aca7724f1a605826671da5328811aff58750a400b36a3c1a5187a0093579a78` and
`f7da6c5749be51faf066c0bc9ee639ebae3aa2baf5639c363fa656c3ad8a484d`. Beyond the item: the same
setting takes the build day out of `/etc/shadow` (the systemd-network account's last-change field);
deviation: `/etc/machine-id` is removed, where the item says emptied: nothing in the guest starts
systemd, the only software in the image that reads it, and a program that looks for the file finds
none, as in the Firecracker guest, and not an empty ID. The comparison of an emulated CI build with
a native one ran on 2026-12-22 (the note in the Bounds). A second Mac, and a build after the package
mirror has moved, are not measured.

**The check (2026-12-24, PR #1060).** On a dispatch on `main`, `guest-image-macos-again` in `ci.yml` builds the
guest a second time on a runner of its own, with an empty layer cache, and compares the two archives unpacked:
two runners can have two versions of zstd. When only the archives themselves differ, it warns and stays green.
If the package lists differ, it warns and compares nothing.

**What closed this item (2026-12-24).** Dispatch run 51673918832 on `main`, at
0bb3ffb3219033c67217f2fecb54ccfbf0bbc28d. The log of its job `guest-image-macos-again` (159744163123) shows that the
two package lists are equal and that the unpacked contents of the two archives were compared and are equal:
`ba21c8a0b7e33487c48df235b42b34eee81828e0de939c173ab6c23095064e36`, twice. The archives are equal too:
`023ff3765ec3245c268da9e5fee421013422562223aea01f5f3226c4c1a8db11`. These are two emulated builds with an empty layer
cache, on two hosted runners of one run. That is one pair, on one day. That a build on a Mac equals the one a release
ships is not shown by it, and is `owed/release-readiness/t9/163`.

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
carries its own image.

**2026-12-27:** a release builds the macOS guest on an arm64 runner after all,
approved by the operator with the plan for rebuildable guests
(`rr-253-answer-1`, `owed/release-readiness/t9/163`). The recipe fix stays.

**2026-12-22: the comparison has run.** At
b4fb577cae7114d4e1d6d35cb7806c2d0e316ce8, with the same 144 packages, CI's
emulated build (run 50997787774) and a `--no-cache` build on thor have
byte-identical `vmlinuz` and `initrd.img`. In the rootdisk one file differs,
`/usr/sbin/proxenos-agent-entrypoint`:
- CI: `d5c1cbc2dbc7a72b518a8033601ad810ea2bf960b14a86e8212e9e816e5f9ee7`
- thor: `77871e29fb3919d916621cd00c7f7b4d9682ee488f3d705cc8e6ba377247311e`

Each side compiles that file outside the container, so emulation does not
touch it. The compile hosts differ (x86_64 Linux, a Mac). thor's archive is
`675e9b6d…` again, so three cold native builds agree.

**The cause, measured the same day** on a Mac, at the same commit, with
`build.sh`'s own compile step and rustc 1.98.0:

| The compiler runs on | `rust-src` | The file |
|---|---|---|
| macOS, arm64 | installed | `77871e29fb3919d916621cd00c7f7b4d9682ee488f3d705cc8e6ba377247311e`, as on thor |
| macOS, arm64 | absent | `c7832a2c2aacfa5fb90e1e333a90e863f21882a3ce60f198365f7c7651bce74b` |
| Linux, arm64, in two containers | absent | `18f7b59ed897e90fc124d123ef41631f05ea7715a1ef4f162cf669edd83b2d59`, twice |

So two things change the file: the `rust-src` component, as owed t9/03 has it
for the Linux guests, and the platform that the compiler runs on. Not shown:
CI's own file was not made again, whether CI had `rust-src` was not read, and
the platform's effect is shown on two arm64 hosts, not on CI's x86_64.

**For anyone who checks an image:** an archive CI builds and one built on a
Mac cannot be compared by one hash. Compare their files, and expect the
entrypoint to differ. (2026-12-27, #1118: so it stays for ordinary builds; a
release-mode build is compared by one hash, `owed/release-readiness/t9/163`.)

Not shown by that comparison: that two emulated builds agree (shown on 2026-12-24, above), the own times of
1,835 symlinks, extended attributes, hard links, special files and the ext4
layout.

The archives still differ, so the runner question is back with the operator,
with this measurement. The operator has since approved a plan for how the
guests are built (2026-12-22): `owed/release-readiness/t9/163`. Its first part,
the release mode and the command that rebuilds a guest, came with #1118
(2026-12-27); releases use it since #1136.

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
