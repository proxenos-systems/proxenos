| Id | Date | Decision |
|---|---|---|
| rr-disclosure-cutback-1 | 2026-12-20 | Operator: with the repository public, the disclosure scan keeps the checks that stop outside harm; the ruling-id, role-word and desk-id classes leave the class file, the desk-id row leaves the checks, and a uuid is listed, never refused. [§](#rr-disclosure-cutback-1--the-disclosure-scan-once-the-repository-is-public) |

### rr-disclosure-cutback-1 — the disclosure scan once the repository is public

- **Date:** 2026-12-20
- **Decided by:** operator
- **Status:** in force
- **Question:** The per-commit and per-pull-request disclosure scan was built to protect a private history that would be published in one step. The repository is now public. Which of its checks still protect against harm from outside, and which only guard the project's own workflow?
- **Decision:** Keep the address check, and the secret, address, home-path, email and infrastructure-state classes with their rules. Remove three classes from `scripts/disclosure-classes.tsv`: ruling ids, the role word and desk ids (their rule code stays, tested by the scanner's own self-test). Remove the desk-id row from `scripts/checks.py`. A uuid is listed and never refused, in files, path names, commit messages and pull-request texts. The contributor docs and the hook header name the real hits that are left.
- **Why:** The removed checks stopped no outside harm and cost review time on every change, and every attachment link GitHub makes carries a uuid.
- **Supersedes:** rr-checks-uuid-hit-2
