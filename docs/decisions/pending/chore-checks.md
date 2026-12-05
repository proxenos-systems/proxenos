| Id | Date | Decision |
|---|---|---|
| rr-checks-secret-hit-2 | 2026-12-04 | Operator: a match of the disclosure scan's secret class is a real hit that the commit hook refuses, the fifth kind beside a home or scratch path, a uuid, a refused address and a desk id. [§](#rr-checks-secret-hit-2--a-secrets-form-is-a-real-hit-at-a-commit) |
| rr-checks-uuid-hit-2 | 2026-12-04 | Operator: a uuid outside the ruled nextest line is a real hit in a message or text, and in an added line, path name or binary whose path is outside `crates/`, `spikes/` and `app/`; under those three it is an advisory stop at a commit, and the final-head range still prints it as a stop. [§](#rr-checks-uuid-hit-2--where-a-uuid-is-a-real-hit-at-a-commit) |

### rr-checks-secret-hit-2 — a secret's form is a real hit at a commit

- **Date:** 2026-12-04
- **Decided by:** operator
- **Status:** in force
- **Question:** The slice 1 plan has the commit hook refuse four kinds of scan line (a home or scratch path, a session id, a refused address, a desk id) and makes every other line advisory, a secret's form included. Nothing else scans for secrets on push: no scanner in the pre-push hook, the workflows or `scripts/`. Should a secret's form block a commit?
- **Decision:** Yes. The secret class takes the rule `secret`, a stop marked as a real hit, so the commit hook refuses a commit with a match; the way out for a line that is not a secret is an answered-stop line a maintainer rules. This changes what the plan says the hook refuses, from four kinds to five.
- **Why:** A secret that reaches a commit on a branch that skips the final-head scan could otherwise be pushed. On `main`, one commit since 2026-11-01 adds a match.
- **Supersedes:** none

### rr-checks-uuid-hit-2 — where a uuid is a real hit at a commit

- **Date:** 2026-12-04
- **Decided by:** operator
- **Status:** in force
- **Question:** The plan makes a session id a real hit; the scan can only match it as a uuid outside the ruled nextest line. Of the 800 non-merge commits on `main` since 2026-11-01, 35 add such a uuid, 29 of them in test fixtures under `crates/` and `spikes/`, and none in a message. Refusing every one would hold about one commit in 23. Where is a uuid a real hit?
- **Decision:** In a message or a text to be posted, always. In an added line, a path name or a binary, by its path: a real hit outside `crates/`, `spikes/` and `app/`, an advisory stop under them. The final-head range prints every such uuid as a stop either way.
- **Why:** A session id leaks through pasted text and copied transcripts, not through Rust test fixtures.
- **Supersedes:** none
