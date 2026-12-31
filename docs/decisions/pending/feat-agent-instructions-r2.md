| Id | Date | Decision |
|---|---|---|
| rr-operator-3505 | 2026-12-29 | Spent. Operator: approved, word for word, the command with which the built-in Hermes recipe puts its note in place. A new text is saved in a second file before Hermes's value is set. |
| rr-operator-3514 | 2026-12-29 | Partly superseded by rr-operator-3529. Operator: approved, word for word, the names and texts of "Agent instructions": the section of the recipe editor with Default, Custom and None, the warning sign, the four install commands with their new names, the password warning, the changelog entry and the changed lines of the rules. With None, the recipe keeps the install command and shows it as not run. |
| rr-operator-3529 | 2026-12-29 | Spent. Operator: `agent_note` is renamed to `agent_instructions` everywhere, in stored recipes, raw JSON, the audit log and the code, with the changed lines of the rules approved word for word. The third choice in the recipe editor is Off, not None. Off is the stored field `off`: a launch does not run the install command, and the recipe keeps it and the custom text, grayed out, until the person clears them. |
| rr-operator-3626 | 2026-12-30 | Spent. Operator: approved, word for word, the first paragraph under Status in `CLAUDE.md`, which names release readiness as the open track, and the removal of one sentence about the file's own history from `.claude/rules/app-frontend.md`. |
| rr-operator-3481 | 2026-12-29 | Operator: a harmless advisory stop of the disclosure scan is answered without asking each time, if the line names only the product's own path or name, a public product or protocol, or a made-up example. [§](#rr-operator-3481--harmless-stops-of-the-disclosure-scan) |

### rr-operator-3481 — harmless stops of the disclosure scan

- **Date:** 2026-12-29
- **Decided by:** operator
- **Status:** in force
- **Question:** The disclosure scan also stops at lines that reveal nothing, for example the path of a file that a shipped command writes in the sandbox's home folder. Is each such stop asked about?
- **Decision:** No, if the stop is advisory and the matched text is one of the product's own paths or names, the name of a public product or protocol, or a made-up example. Such a line is answered by its hash in the branch's own file under `docs/decisions/answered/`, for that branch alone. Every other stop is still asked about, and so is every doubt. The scan is not changed.
- **Why:** None given beyond the decision.
- **Supersedes:** none
