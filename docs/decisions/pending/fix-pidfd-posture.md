| Id | Date | Decision |
|---|---|---|
| rr-linux-sandbox-plan-2 | 2026-12-21 | Operator: a Linux host that cannot open a pidfd is refused the container tier up front; the micro-VM check also sends a signal, and the doctor runs the same checks. [§](#rr-linux-sandbox-plan-2--the-pidfd-prerequisite-on-both-linux-tiers) |

### rr-linux-sandbox-plan-2 — the pidfd prerequisite on both Linux tiers

- **Date:** 2026-12-21
- **Decided by:** operator (the refusal, the wording and the dependencies); arbiter (no epoll check)
- **Status:** partly superseded by rr-container-tier-removed-1
- **Question:** proxd watches every Linux sandbox through a pidfd. The container tier never checked that the host allows one, the micro-VM tier's check left out sending a signal, and the doctor checked neither (owed/release-readiness/t11/03, t11/04, t11/05). Should such a host be refused before anything starts, with what texts, and should the micro-VM check also register the pidfd with epoll, as t11/04 asked?
- **Decision:**
  1. A container create on a host that cannot open a non-blocking pidfd refuses `unavailable` with the fix, in both modes, and the posture line and `proxenos-doctor sandbox` name it.
  2. The micro-VM check also sends a harmless signal through the pidfd, its text names that call, and `proxenos-doctor virtualization` runs the same check.
  3. invariants.md, ADR 0008 and linux-packaging.md say so. `rustix` becomes a dependency of `proxenos-doctor`, and `seccompiler` a test-only one of `proxenos-sandbox`; both were already in the workspace.
  4. No epoll check.
- **Why:** Without the check, each create on such a host starts a container, fails with a raw error and rolls back. tokio itself needs `epoll_ctl`, so a host that blocks it cannot run proxd, and an epoll check could never fail there.
- **Supersedes:** none
