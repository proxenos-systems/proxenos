| Id | Date | Decision |
|---|---|---|
| rr-operator-3661 | 2026-12-30 | Operator: a tunnel ends with its sandbox, at the latest 5 seconds after proxd has seen the sandbox's end. The words for the invariants are approved. [§](#rr-operator-3661--a-tunnel-ends-with-its-sandbox) |
| rr-operator-3671 | 2026-12-30 | Operator: the invariants no longer say that a sandbox's row waits for the removal of its cgroup on Linux. [§](#rr-operator-3671--the-row-does-not-wait-for-the-cgroup) |

### rr-operator-3661 — a tunnel ends with its sandbox

- **Date:** 2026-12-30
- **Decided by:** operator
- **Status:** in force
- **Question:** When does an open network tunnel end once its sandbox has ended, and what do the invariants say about it?
- **Decision:** A tunnel that is still open 5 seconds after proxd has seen the sandbox's end is cut, one to a silent server too. The words for `docs/architecture/invariants.md` are approved.
- **Why:** No reason was given. Shown with it: in the 5 seconds a tunnel whose server closes too ends by itself, so that the record keeps its byte counts; the number is a choice, and nothing was measured for it. On Windows, proxd sees a virtual machine that stops by itself only at the sandbox's time limit or at a destroy (`owed/release-readiness/t7/16`), and a tunnel that neither side closes lasts until then too.
- **Supersedes:** none

### rr-operator-3671 — the row does not wait for the cgroup

- **Date:** 2026-12-30
- **Decided by:** operator
- **Status:** in force
- **Question:** On Linux, may `docs/architecture/invariants.md` still name the removal of the virtual machine's cgroup as something that a sandbox's row can wait for after a destroy?
- **Decision:** No. The two words that name it are struck from the sentence on a destroy that finds the virtual machine already ended.
- **Why:** No reason was given. Shown with it: proxd now closes the row first and asks systemd to remove the cgroup after that, so that a systemd that does not answer holds up neither the row nor the end of the sandbox's connections.
- **Supersedes:** none
