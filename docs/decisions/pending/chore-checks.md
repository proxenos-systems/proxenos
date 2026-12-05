| Id | Date | Decision |
|---|---|---|
| rr-checks-slice1-plan-clear-1 | 2026-12-04 | Arbiter: the checks command's slice 1 is built on its plan; the tracked change-text check is ported from the form that takes a two- or three-digit owed id; and `evidence.mjs` gains the `export` keyword on four constants, `TEST_ATTR`, `FN_LINE`, `TRAILER` and `HOW`, and no other change, its self-test passing unchanged. [§](#rr-checks-slice1-plan-clear-1--the-checks-command-is-built-and-evidencemjs-exports-four-patterns) |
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

### rr-checks-slice1-plan-clear-1 — the checks command is built, and evidence.mjs exports four patterns

- **Date:** 2026-12-04
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The checks command judges a `Re-verified:` trailer by the grammar `evidence.mjs touched` uses, and lists a test fn the range adds by the patterns `evidence.mjs` reads a test fn with. Those four patterns were private constants, and a standing hold allows no edit of that file without a ruling. The change-text check also had two local forms, one of which read a three-digit owed id as a path. How is the command built?
- **Decision:** It is built on its plan. The change-text check is ported from the form that takes a two- or three-digit owed id. `tools/evidence/evidence.mjs` gains the `export` keyword on `TEST_ATTR`, `FN_LINE`, `TRAILER` and `HOW`, and nothing else on those lines or in the file; its self-test passes unchanged. The command reads the patterns from the merge's own `evidence.mjs`, so it judges a trailer as `touched` will.
- **Why:** One source for the grammar, so the command cannot pass a trailer `touched` refuses.
- **Supersedes:** none
