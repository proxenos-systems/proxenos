| Id | Date | Decision |
|---|---|---|
| rr-operator-recipe-secrets-1 | 2026-12-24 | Operator: Principles 3 and 8 say that the owner may choose to put a secret in a sandbox, by naming it in a recipe, and ADR 0027 notes that its rule on the harness role is retired. [§](#rr-operator-recipe-secrets-1--a-secret-in-a-recipe-is-the-owners-choice) |

### rr-operator-recipe-secrets-1 — a secret in a recipe is the owner's choice

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** Principles 3 and 8 say that agents never see secret material. A recipe can name a credential whose value the sandbox then gets, and an
  owner can type a key into a recipe. May the two principles say so, in the words shown? And may ADR 0027 say that its rule "the harness role stays
  guest tmpfs always" is retired since ADR 0026's decision 6 was amended?
- **Decision:** Yes to all, in the words shown. Whether Proxenos should refuse or warn about a secret in a recipe is an open question, tracked, and it
  blocks nothing.
- **Why:** The operator: putting a secret in a recipe is the owner's decision, like pasting it into the sandbox's terminal. So the words name a choice,
  not an exception.
- **Supersedes:** none
