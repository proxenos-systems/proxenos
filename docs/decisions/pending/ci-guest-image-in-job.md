| Id | Date | Decision |
|---|---|---|
| rr-t9-164-gate-1 | 2026-12-22 | Operator: before the first release that ships a Linux bundle, a step of the release procedure boots the draft's own Firecracker guest on a Linux machine with KVM (owed t9/164). [§](#rr-t9-164-gate-1--when-owed-t9164-is-due) |

### rr-t9-164-gate-1 — when owed t9/164 is due

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** No CI job boots the Firecracker guest image that a release or a dispatched bundle carries. Must that change
  before a release, and how?
- **Decision:** Yes, before the first release that ships a Linux bundle: before the draft is published, the Firecracker live
  tests run on a Linux machine with KVM, with the draft's own archive.
- **Why:** The operator took the recommendation and gave no reasons of their own. On record: a fault that only the shipped
  build has would otherwise reach a user first. Whether a hosted runner could boot the guest instead was not measured then.
- **Supersedes:** none
