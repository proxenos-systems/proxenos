| Id | Date | Decision |
|---|---|---|
| rr-posture-rows-8 | 2026-12-22 | Operator: in the security posture statement, `future/0007`'s row names only the kernel controls still unused, and `future/0184`'s row goes. [§](#rr-posture-rows-8--two-rows-of-the-posture-statement-follow-the-kernel-update) |
| rr-guest-capability-words-1 | 2026-12-22 | Operator: three clauses of invariants.md no longer say that a program in a Firecracker sandbox keeps every capability. [§](#rr-guest-capability-words-1--a-firecracker-exec-holds-no-capability) |
| rr-guest-node-2424-1 | 2026-12-22 | Operator: the guests' Node.js moves from 24.22.1 to 24.24.0 with the kernel update. [§](#rr-guest-node-2424-1--the-guests-nodejs-moves-to-24240) |
| rr-guest-debian-image-1 | 2026-12-22 | Operator: the pinned Debian image of the four guests moves to a current one with the kernel update, and invariants.md no longer spells its digest. [§](#rr-guest-debian-image-1--the-guests-debian-image-moves-to-a-current-one) |
| rr-guest-kernel-618-1 | 2026-12-22 | Operator: the two kernels we build for guests, Firecracker's and Windows's, move from 6.6.87 to kernel.org's 6.18 line, with 6.6.166 as the fallback. [§](#rr-guest-kernel-618-1--the-self-built-guest-kernels-move-to-linux-618) |

### rr-posture-rows-8 — two rows of the posture statement follow the kernel update

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** Two rows of docs/security-posture.md are out of date. The one for `future/0007` says that newer kernel controls come with the next guest-kernel bump, which this pull request is. The one for `future/0184` names an item that #1025 resolved. Are both corrected here?
- **Decision:** Yes. `future/0007`'s row names what is still unused: landlock's rules for TCP ports, signals and abstract sockets. `future/0184`'s row goes, and the count of its table falls by one.
- **Why:** The operator gave no reason. Facts at the time: landlock's limit on device ioctls is in force in the Firecracker guest with the new kernel, and a live test pins it. The Windows guest's kernel build pins its container by digest and checks the kernel source against its sha256.
- **Supersedes:** none

### rr-guest-capability-words-1 — a Firecracker exec holds no capability

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** invariants.md gave, in three places, a reason that stopped being true on 2026-10-13 (future/0182): that a program in a Firecracker sandbox keeps every capability. The kernel bump rewrites one of the three. Are all three corrected with it?
- **Decision:** Yes. On the terminal ioctls the text now says, twice, that a Firecracker exec holds no capability either; on the `clone` namespace flags the reason is dropped. No rule changes: the seccomp filter refuses the same calls as before. Five code comments that said the same are corrected in the same commit.
- **Why:** The operator gave no reason. Facts at the time: the guest agent drops every capability before it serves, and a live test on the Firecracker tier reads all five sets as empty.
- **Supersedes:** rr-seccomp-12 (in part: in point 2, the reason that an exec in the guest keeps every capability)

### rr-guest-node-2424-1 — the guests' Node.js moves to 24.24.0

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** The guests ship Node.js 24.22.1. Does it move to 24.24.0 in the pull request of the guest kernels' update?
- **Decision:** Yes.
- **Why:** The operator gave no reason. Facts at the time: the notes of the releases 24.22.3 and 24.24.0 list security fixes; whether one of them reaches our use was not established.
- **Supersedes:** none

### rr-guest-debian-image-1 — the guests' Debian image moves to a current one

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** The guests are built on a Debian image pinned in May, and no guest build upgrades the packages that come with it. Does the image move to a current one now?
- **Decision:** Yes, in the pull request of the guest kernels' update. The macOS guest's rule in invariants.md says that the image is pinned by index digest and no longer spells the digest, so a later move does not change the rule.
- **Why:** The operator gave no reason. Facts at the time: of the macOS guest's 144 packages, 28 were older than Debian's of 2026-12-15, the C library among them.
- **Supersedes:** none

### rr-guest-kernel-618-1 — the self-built guest kernels move to Linux 6.18

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** The kernels that we build for the Firecracker and Windows guests were at 6.6.87, many fix releases behind their line. Do they move to the newest 6.6, or to a newer line?
- **Decision:** Both move to the 6.18 line in one update. If either guest fails its build, its boot or its tests on 6.18, both take 6.6.166 instead, and 6.18 becomes an item of its own.
- **Why:** The operator gave no reason. Facts at the time: kernel.org ends 6.6 in December 2027 and 6.18 in December 2028, and 6.6's landlock is too old to restrict ioctls on devices in the Firecracker guest.
- **Supersedes:** none
