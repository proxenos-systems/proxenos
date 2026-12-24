| Id | Date | Decision |
|---|---|---|
| rr-fc-version-line-2 | 2026-12-23 | Operator: the words for the move to Firecracker 1.19 are approved, upstream's own host seccomp filter is accepted as it ships, and a release PR reads Firecracker's release table. [§](#rr-fc-version-line-2--what-comes-with-firecracker-119) |

### rr-fc-version-line-2 — what comes with Firecracker 1.19

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** The move to v1.19 (rr-fc-version-line-1) changes what the daemon and the doctor say when they refuse a version, and two sentences in `invariants.md`. v1.19's host seccomp filter allows more system calls than v1.16.2's. And nobody was named to watch when a release line ends.
- **Decision:** The words are approved; the sentence on non-ASCII env text only after a measurement on v1.19.0, which passed on 2026-12-23. The wider filter is accepted as upstream ships it. Before each release PR, Firecracker's release table is read, and a line that ends within three months gets an owed item.
- **Why:** The operator gave no reason. Shown with the filter: a guest that had already taken over the VMM process gets more system calls than before; opening host files is not new, since v1.16.2 allows it already. The other way is a filter of our own, to be rechecked at every release.
- **Supersedes:** none
