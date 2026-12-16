# owed/release-readiness/t9/137 — the review session's posture is claude_args flags, not a managed policy

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** None
> **Filed:** 2026-12-15 — the review-port lane (the action bump to v1.0.298), on the plan's ruling

## The gap

The review session's tool posture is three `claude_args` flags (`--allowedTools`,
`--disallowedTools`, `--settings`) plus `--permission-mode default`. A flag narrows what it
names and nothing else. Three things stay outside it:
- **MCP servers and plugins from main's configuration.** The action restores main's `.mcp.json`
  and `.claude/settings.json` into the session and sets `enableAllProjectMcpServers`
  (base-action/src/setup-claude-code-settings.ts:62-64 at the pin), so main's `panoptest`
  server is started if its command exists on the runner (it does not today), and
  `enabledPlugins` names plugins that are not installed there. Untested in a session.
- **Auto mode.** It is off only because the flag is last; no setting refuses it.
- **Allow rules from other settings sources** (main's restored settings, the runner's user
  settings): today none add an allow rule; nothing refuses one.

## Bounds

Every source above is main's or the runner's, not the PR's; a change to main's `.mcp.json` or
`.claude/settings.json` runs the probe lane, which copies them into its fixture.

## Candidate fix

- A managed policy (`/etc/claude-code/managed-settings.json`: `allowManagedPermissionRulesOnly`,
  `disableAutoMode`, `allowManagedMcpServersOnly` with an empty list,
  `strictPluginOnlyCustomization`), kept as a tracked JSON file fetched from the default branch as
  report.py is, and read by the probe with `json.load`; the probe's CLI run under it in CI.
- Before any reader of workflow text is added or widened: the operator's approval (no new hand
  parser), with an off-the-shelf reader named.
