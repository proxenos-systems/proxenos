section: Fixed

- **The built-in Claude Code recipe now names a context window of 131,072
  tokens.** Before, Claude Code assumed 1,000,000 and would compact too late for a
  local model. Stored recipes do not change: add
  `CLAUDE_CODE_MAX_CONTEXT_TOKENS` under "Extra environment" yourself.
