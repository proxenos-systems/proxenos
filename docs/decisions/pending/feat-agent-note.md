| Id | Date | Decision |
|---|---|---|
| rr-operator-3480 | 2026-12-29 | Operator: the disclosure scan's stops on the approved Claude Code command are answered for this branch; the line in `CLAUDE.md` for the rule on a failed note, and the close of t9/184. [§](#rr-operator-3480--the-scans-stops-on-the-claude-code-command) |
| rr-operator-3257 | 2026-12-28 | Operator: a recipe holds a note to its agent, and only the command that stands in the recipe puts it in place. [§](#rr-operator-3257--a-recipes-note-to-its-agent) |
| rr-operator-3456 | 2026-12-28 | Spent. Operator: approved two texts in `docs/architecture/invariants.md`: a failed note to the agent does not fail a launch, and a note that a user types is stored and shown as typed. |

### rr-operator-3480 — the scan's stops on the Claude Code command

- **Date:** 2026-12-29
- **Decided by:** operator
- **Status:** in force
- **Question:** The built-in Claude Code recipe puts its note in a rules file under the sandbox's home folder. The disclosure scan stops at each line of that command, because it names a path in Claude Code's own settings folder that is not in the repository, and it reads every commit again at each push. Is each push asked about, or are these lines answered once? Asked with it: a line in `CLAUDE.md` for the rule that a failed note does not fail a launch, and the close of t9/184.
- **Decision:** They are answered once, for this branch only, in `docs/decisions/answered/feat-agent-note-r4.tsv`: four lines of `crates/proxenos-recipes/src/agent_note.rs`, each by its hash. Any other line, or a changed one, still stops. The scan itself is not changed. The line in `CLAUDE.md` is approved, and t9/184 closes with the run of the Windows guest.
- **Why:** What was shown: the command was approved word for word before, its lines are public already, and the scan stops at them again at every push.
- **Supersedes:** none

### rr-operator-3257 — a recipe's note to its agent

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** An agent in a sandbox learns why it was refused only if somebody tells it where to look. `future/0214` planned a built-in briefing, but forbade writing it into a settings folder that may be the user's own. How should the text reach the agent?
- **Decision:** A recipe gets a permanent field with a note to the agent: a text, and the command that puts it in place at each launch, which the app shows. Without a text of the user's own, the launch uses the default text of the proxd that runs. The commands that we ship write a file or value of our own, never over the user's text and never in the workspace; a command that the user writes is theirs. `recipe.launched` says how the note ended. Built in two pull requests, the recipe editor in the second.
- **Why:** None given beyond the decision.
- **Supersedes:** none
