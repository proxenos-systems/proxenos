| Id | Date | Decision |
|---|---|---|
| rr-operator-sandbox-rows-1 | 2026-12-25 | Operator: a new sandbox's row holds no literal environment variable, neither its name nor its value, and one sentence in `invariants.md` says so, approved word for word. Rows from before stay as they are. The merge comes back to the operator. [§](#rr-operator-sandbox-rows-1--new-sandbox-rows-without-literal-variables) |

### rr-operator-sandbox-rows-1 — new sandbox rows without literal variables

- **Date:** 2026-12-25
- **Decided by:** operator
- **Status:** in force
- **Question:** A sandbox's row in the database keeps the literal environment variables it was started with, a recipe's extra environment among them. Shall new rows leave them out, with the sentence in `docs/architecture/invariants.md` as shown, and shall the first start of the new version also clean the older rows and rebuild the database file?
- **Decision:** New rows leave them out, and the sentence is approved word for word. The cleaning and the rebuild were first approved too, and dropped by the operator the same day: rows from before keep what they hold. The merge comes back to the operator.
- **Why:** The reasons shown: nothing reads the variables back, yet every row kept a plain-text copy for good, and the running sandbox still gets them. Shown as the cost of the cleaning: one slower start and free disk space of about twice the database's size.
- **Supersedes:** none
