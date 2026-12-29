| Id | Date | Decision |
|---|---|---|
| rr-claude-window-1 | 2026-12-29 | Operator: the built-in Claude Code recipe sets `CLAUDE_CODE_MAX_CONTEXT_TOKENS` to `131072`, as a line that the user sees in the recipe itself. [§](#rr-claude-window-1--the-built-in-claude-code-recipe-names-a-context-window) |
| rr-claude-window-2 | 2026-12-29 | Arbiter, under the operator's standing word: the disclosure scan's stops on six lines that name public products are answered for this branch. [§](#rr-claude-window-2--the-scans-stops-on-product-names) |

### rr-claude-window-1 — The built-in Claude Code recipe names a context window

- **Date:** 2026-12-29
- **Decided by:** operator
- **Status:** in force
- **Question:** Claude Code does not know the name `proxenos/default` and assumes a window of 1,000,000 tokens for it. The local model that was measured has 131,072. May the built-in recipe set `CLAUDE_CODE_MAX_CONTEXT_TOKENS` to `131072`, in the first release?
- **Decision:** Yes, on the condition that it stands visibly in the recipe itself, under "Extra environment". That one fixed number is a poor experience is tracked in `future/0343`.
- **Why:** The reasons shown: Claude Code would compact a long conversation far too late for a local model, and the setting is documented. The price was shown: for a smaller model the number is still too high, for a larger one Claude Code compacts too early, and stored recipes do not change. That proxd sets the number out of sight at each launch was not proposed.
- **Supersedes:** none

### rr-claude-window-2 — the scan's stops on product names

- **Date:** 2026-12-29
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The new part of `docs/architecture/harness-recipes.md` and `future/0343` name two model servers that Proxenos supports. The disclosure scan stops at each such line. May they stay?
- **Decision:** Yes, for this branch only: six lines, each by its hash. They are answered in the local checks' own file and not under `docs/decisions/answered/`, because the class that stops them is a private one (t9/129). Any other line, or a changed one, still stops. The scan itself is not changed.
- **Why:** The names are public product names that the docs use already. By the operator's standing word the arbiter settles stops of this kind after reading each line.
- **Supersedes:** none
