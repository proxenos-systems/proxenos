| Id | Date | Decision |
|---|---|---|
| rr-release-guest-hashes-1 | 2026-12-23 | Operator: a release's notes list the sha256 of the three guest archives and of the Firecracker guest's two files, with two approved sentences on how to rebuild the Firecracker guest and compare. No path remap for `rust-src`. [§](#rr-release-guest-hashes-1--what-a-release-says-about-its-guest-images) |
| rr-fc-version-line-2 | 2026-12-23 | Operator: the words for the move to Firecracker 1.19 are approved, upstream's own host seccomp filter is accepted as it ships, and a release PR reads Firecracker's release table. [§](#rr-fc-version-line-2--what-comes-with-firecracker-119) |

### rr-release-guest-hashes-1 — what a release says about its guest images

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** partly superseded by rr-t9-163-snapshot-2
- **Question:** The Debian mirror moves, so a later rebuild of a tagged guest gives other bytes (owed release-readiness/t9/03). Does a tag pin the package source, or does the release publish its hashes? And what about a toolchain with `rust-src`, which changes the entrypoint?
- **Decision:** The release's notes list the sha256 of the archives of the macOS guest, the Firecracker guest and the Linux base image, and carry two approved sentences: rebuild the Firecracker guest with podman and the pinned toolchain without `rust-src`, while the mirror still has the same versions; and where another `tar` or `zstd` gives another hash, compare the unpacked files, whose two hashes stand there too.
- **Why:** The operator gave no reason. The reasons shown: building a release from Debian's snapshot archive is slow, and the release would then ship something that no pull request had built; for `rust-src`, the other way was a change of four build scripts to read the compiler's version output, a hand-rolled parser change. The sentence first said 'a Linux guest'. The base image was taken out of it: a release packs that archive at another compression level than the script's default, and no two hosts' copies were ever compared. The second sentence came with the review of #1060: the script packs with the host's own `tar` and `zstd`.
- **Supersedes:** none

### rr-fc-version-line-2 — what comes with Firecracker 1.19

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** The move to v1.19 (rr-fc-version-line-1) changes what the daemon and the doctor say when they refuse a version, and two sentences in `invariants.md`. v1.19's host seccomp filter allows more system calls than v1.16.2's. And nobody was named to watch when a release line ends.
- **Decision:** The words are approved; the sentence on non-ASCII env text only after a measurement on v1.19.0, which passed on 2026-12-23. The wider filter is accepted as upstream ships it. Before each release PR, Firecracker's release table is read, and a line that ends within three months gets an owed item.
- **Why:** The operator gave no reason. Shown with the filter: a guest that had already taken over the VMM process gets more system calls than before; opening host files is not new, since v1.16.2 allows it already. The other way is a filter of our own, to be rechecked at every release.
- **Supersedes:** rr-fc-version-floor-1 (in part: the `v1.16.x` line, its floor v1.16.2 and the words of the invariants sentence; a pre-release at the floor is still refused)
