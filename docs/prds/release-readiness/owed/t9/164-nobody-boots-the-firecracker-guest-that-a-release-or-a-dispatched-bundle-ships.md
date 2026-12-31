# owed/release-readiness/t9/164 — Nobody boots the Firecracker guest that a release or a dispatched bundle ships

> **Status:** Fixed
> **Kind:** hardening
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** **Gate RELEASE**: before the first release that ships a Linux bundle (operator, 2026-12-22).
> **Filed:** 2026-12-22 — release-licences, from #1019's first review
> **Fixed:** PR #1060 (2026-12-24) — shipped docs/build/release.md::PROXENOS_FIRECRACKER_GUEST_ROOTDISK; deviation only the first way is built, so a dispatched bundle is still not booted by any job; pin none it is a step that a person runs before a release is published; run none; applies when a release draft holds a Linux bundle

## The gap

A Linux bundle and the AppImage carry a Firecracker guest image that a hosted job builds in the same run:
on a dispatch in `ci.yml` and `branch-bundles.yml`, and at a release tag in `release.yml`. No job boots that
image. The hosted jobs do not try: our texts say that a hosted runner has no `/dev/kvm`, and nobody has measured
that lately.

(Note 2026-12-27: measured since. A hosted runner has a `/dev/kvm` that a job can open, and the live Firecracker
tests passed there: rr-operator-hosted-fc-1, PR #1115. So `release.yml` could boot the guest it has just built, one
of the "three more ways" under "Candidate fix"; the choice stays the operator's.)

The self-hosted `linux` lane boots a guest on every pull request and queue run. Until #1019 that was the hosted
build of the same run; since then it is the lane's own build of the same commit. In run 51184347895 the two were
the same bytes (sha256 `e1f1ae3a…`). They can differ when Debian publishes a package between two builds, and
owed t9/03 names two more causes between hosts.

So a defect that only the shipped build has would reach a user before anyone sees it.

## Bounds

- The same source is booted and tested on each pull request and in the merge queue.
- The build checks its own image: the kernel's options, the trust store, the tools it runs.
- The macOS app's guest is not this item.

## Candidate fix

A step of the release procedure (the operator's pick): before a release is published, the Firecracker live tests
run on a Linux machine with KVM, with the draft's own archive.

That leaves the dispatched bundle. Three more ways, none needed for the gate:

- `release.yml` boots the guest it has just built before it makes the draft, now that a hosted runner is known to offer
  `/dev/kvm` (the note above). No person and no machine of ours is needed. The choice is the operator's.
- On a dispatch, a job on a KVM runner that reads the uploaded image and boots it. It would be the first job there
  that runs what a dispatch on main made.
- On pull requests, the two archives' sums compared, with a warning when they differ. An early sign only: it says
  nothing about a dispatched or released image.

**Shipped in PR #1060:** check 5 of section 2 in `docs/build/release.md` (check 6 since #1136, which put a check of the macOS guest before it). The bundle's own `proxd` unpacks its guest, and the live Firecracker tests run on that guest and on the bundle's own VMM. A rehearsal's draft gets the check too.

**Tried once,** on 2026-12-23 on a Linux machine with KVM, with a dispatched bundle that still carried v1.16.2: 15 of 15 live tests passed. The step as then written differed from that run in three things: the run set `TMPDIR`, and it gave nextest `--retries 0` and `--no-fail-fast`. The step then picked 16 live tests, one more than that run had. No test skipped itself; the word "skipping" stood in four lines of that log, all from the guest's kernel ("skipping orphan cleanup").

**Not shown:** the step on a real draft. The AppImage's own `proxd` is not started by it. **Broken by #1112:** since then `proxd` unpacks its guest later than the place where the step let it stop, so the step left no guest for the tests. It now lets `proxd` stop where it makes its socket. **Tried again,** on 2026-12-31 on a Linux machine with KVM, with the changed words and a dispatched bundle of `7bdafc17`, which carries v1.19.0. `proxd` unpacked its guest and ended by itself, the kernel had its pinned sha256, and 22 of 22 live tests passed in 52 seconds. Another daemon of the same user ran on there: its process, service and socket and the user's `proxenos.slice` were the same before and after; the micro-VMs' slices were not compared. A script ran the step's commands, with time limits, with the tests built beforehand, and from an exported tree in place of a checkout. Two things of the step were different: that older commit still needed an empty base image for the build, and there was no `guest-images.sha256` to compare the archive with.
