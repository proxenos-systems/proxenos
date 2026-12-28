| Id | Date | Decision |
|---|---|---|
| rr-operator-3264 | 2026-12-28 | Operator: the version in a built-in recipe is a minimum: the one that its launch was tested with. A newer one that is installed stays. [§](#rr-operator-3264--the-version-as-a-minimum) |

### rr-operator-3264 — the version as a minimum

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** The recipes of Pi and OpenCode installed one exact version, and a launch put it back over a newer one. Should our version be the only one or the lowest one?
- **Decision:** The lowest one: it is the version that the launch was tested with, and an installed newer one stays across launches. Not part of it: a way to update recipes that are already stored, and a limit for Claude Code, which stays on the newest version.
- **Why:** None given beyond the decision.
- **Supersedes:** none
