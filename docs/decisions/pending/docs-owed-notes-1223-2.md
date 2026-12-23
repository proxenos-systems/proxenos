| Id | Date | Decision |
|---|---|---|
| rr-slow-boot-1 | 2026-12-23 | Operator: the cause of the two slow Firecracker tests, t13/199 and t13/201, is found before 1.0. [§](#rr-slow-boot-1--the-cause-of-the-slow-firecracker-tests-is-due-before-10) |

### rr-slow-boot-1 — the cause of the slow Firecracker tests is due before 1.0

- **Date:** 2026-12-23
- **Decided by:** operator
- **Status:** in force
- **Question:** On the CI machines a Firecracker guest is sometimes too slow for a live test: its boot (t13/199), or the process-limit test's fork
  loop (t13/201). No cause is known, and neither item blocked anything. Is the cause found before 1.0?
- **Decision:** Yes, for both items. The gate of a fix is set when the cause is known.
- **Why:** The operator gave no reason.
- **Supersedes:** none
