| Id | Date | Decision |
|---|---|---|
| rr-onepush-1 | 2026-11-28 | Operator: a docs-only texts commit and the evidence record built at it are pushed together once the evidence tool checks a docs-only marker; until that tool change merges, two pushes stand. [§](#rr-onepush-1--one-push-for-a-docs-only-texts-commit-and-its-record) |

### rr-onepush-1 — one push for a docs-only texts commit and its record

- **Date:** 2026-11-28
- **Decided by:** operator, choosing the option recommended to them
- **Status:** in force
- **Question:** When a record's close texts land in a docs commit after the code head CI accepted, the texts and the record are pushed one after the other, each with its own CI round. May the record be built at the docs commit and pushed with it, in one round?
- **Decision:** Adopted, narrowly. When every commit since the last CI-accepted head touches only `docs/` and `changelog.d/`, the record is built at the docs commit and both are pushed together. The record's `ci_run` names the accepted head's run with a docs-only marker, which `evidence.mjs validate` checks. A small tooling change teaches `validate` the marker; until it merges, two pushes stand. CI still runs on the pushed head before any merge.
- **Why:** The operator picked the recommended option and gave no reason of their own. The reason shown with it: one CI round is saved for each docs-only record round.
- **Supersedes:** none
