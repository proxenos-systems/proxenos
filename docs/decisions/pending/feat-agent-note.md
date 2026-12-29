| Id | Date | Decision |
|---|---|---|
| rr-operator-3257 | 2026-12-28 | Operator: a recipe holds a note to its agent, and only the command that stands in the recipe puts it in place. [§](#rr-operator-3257--a-recipes-note-to-its-agent) |
| rr-operator-3456 | 2026-12-28 | Spent. Operator: approved two texts in `docs/architecture/invariants.md`: a failed note to the agent does not fail a launch, and a note that a user types is stored and shown as typed. |

### rr-operator-3257 — a recipe's note to its agent

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** An agent in a sandbox learns why it was refused only if somebody tells it where to look. `future/0214` planned a built-in briefing, but forbade writing it into a settings folder that may be the user's own. How should the text reach the agent?
- **Decision:** A recipe gets a permanent field with a note to the agent: a text, and the command that puts it in place at each launch, which the app shows. Without a text of the user's own, the launch uses the default text of the proxd that runs. The commands that we ship write a file or value of our own, never over the user's text and never in the workspace; a command that the user writes is theirs. `recipe.launched` says how the note ended. Built in two pull requests, the recipe editor in the second.
- **Why:** None given beyond the decision.
- **Supersedes:** none
