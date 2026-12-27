# owed/release-readiness/t9/163 — Someone else cannot rebuild a release's guest images to the same bytes

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE (REL-5): the first release waits for it (operator, 2026-12-24).
> **Filed:** 2026-12-24 — the lane that plans the rebuild of the guest images

## The gap

Someone who checks out a tag and builds a guest image can get other bytes than the release has, though nothing is
wrong. Three things move them:
- **The guest's own program** is compiled outside the container. The compiler's platform and its `rust-src` component
  change it, so a macOS guest built on a Mac differs from CI's in that one file (t9/02).
- **Debian's packages** come from the live mirror, so a build on another day can hold other versions (t9/03).
- **Packing:** another version of `tar` or `zstd` can make another archive from the same files.

So an outsider can check only the Firecracker guest, with podman, a toolchain without `rust-src`, and while Debian's
mirror still has the same versions (t9/03). For the others nobody outside can check that our build machine added
nothing; an attestation says only which workflow built a file. Once a release is out, this cannot be repaired for it.
The job `guest-image-macos-again` compares two builds of CI's own, on a dispatch only.

## Bounds

- No sandbox works worse for it. It matters to someone who wants to check a release.
- Measured on 2026-12-22 with a draft of the fix, Docker on both sides and one package date: the macOS guest came out
  equal on a Mac and on a hosted arm64 runner, and the Linux and Windows guests on a Mac and on a hosted x86_64 runner.
  For those the Mac reused Debian layers that it had built earlier that day.
- With podman 5.7.0 three images differed, so the promise names Docker. Not measured: a second Mac, and, but
  for the macOS guest (equal after three days on the same Mac), a build days later with the same package date.
- For Windows the kernel and the raw disk are compared: the finished `.vhdx` carries random ids and never matches. No
  release ships that guest yet.
- A rebuild works only as long as its downloads are served, and nobody promises that for all of them.
- Not covered: the signed macOS app, `proxd` and every other binary.
- The release text needs no line on a differing Mac build: no release is made before this is done. Its two sentences on a
  rebuild stand until this item's PR changes them with the operator's words (rr-release-guest-hashes-1 stays in force).

## Candidate fix

Plan approved by the operator on 2026-12-22, for the macOS, Firecracker and Windows guests since 2026-12-26
(`rr-operator-guest-rebuild-three-1`).
**Shipped so far:** the switch and the command, with their refusals under test (`docs/build/base-image.md`, "Rebuilding
a guest image"). No release uses them yet. Left: the release's jobs, its list of hashes, and what keeps it true.

- **One switch** for the three build scripts, `PROXENOS_GUEST_RELEASE=1`: the guest's program is compiled and the image
  packed in one container that we define, with packages from snapshot.debian.org at one committed date. Without the
  switch a build stays as it is.
- **One command,** `scripts/rebuild-guest-image.sh`, which a tag's jobs and an outsider both run. The release lists the
  hashes in `guest-images.sha256`.
- **What keeps it true:** no draft unless the guests it ships were rebuilt equal on fresh machines; a weekly run; and
  before each release is published, the macOS guest rebuilt on a Mac, equal to the draft's, and booted.

Related: `owed/release-readiness/t9/01`, `owed/release-readiness/t9/02`, `owed/release-readiness/t9/03`.
