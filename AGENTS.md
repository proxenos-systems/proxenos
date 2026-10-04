# Proxenos — Codex entrypoint

Read `CLAUDE.md` at session start: it is the shared operational guide and
index for both harnesses. Follow its links for the task at hand, particularly
`docs/plan-template.md` for non-trivial work. PRDs, accepted ADRs, and
`docs/architecture/invariants.md` remain the governing sources; verify status
against the current tree and Git history. Surface conflicts rather than
silently changing a normative rule.

## Context that Claude loads for you

- Read the `paths` declarations in `.claude/rules/*.md` and open the rules
  matching the files involved in the task. Do this for reviews, shell-only
  work, docs, and CI too; Codex does not automatically load Claude's rules.
- If `~/.agents/memory/proxenos/MEMORY.md` exists, read the index and open
  relevant entries. This is an optional link to the same private store Claude
  uses. Before updating it, resolve the link and read the store's parent
  `README.md` for its conventions. Update the existing fact files and index,
  preserving unrelated edits; memory Git synchronization is manual.
  Never copy private memory into
  this repository. If unavailable, mention it once and continue with the
  repository sources; do not create a replacement store.
- Existing kickoffs under `.claude/` are shared session artifacts. Follow the
  kickoff the user names, and preserve its path and handoff state across
  compaction. Do not assume ignored kickoffs exist in a fresh worktree.

## Harness differences

- `.agents/skills/` links to the maintained `.claude/skills/` directories.
  Use `$skill-name` in Codex where Claude uses `/skill-name`; run the skill's
  commands from this worktree's root. `testing` covers the acceptance gate.
- Claude tool names, bundled commands, and model choices describe Claude's
  interface. Use the available Codex tools and the selected Codex model for
  the equivalent work. Claude agent definitions are reference documents, not
  installed Codex agents; unattended builder/arbiter overrides do not apply.
- Preserve the shared plan and commit-review conventions, including explicit
  authorization already given in this session. A skill's draft-only operation
  does not cancel separate authorization to implement, commit, or open a PR.
- Repo hooks need one-time Codex trust before they run. Setup, coverage, and
  verification: `.agents/README.md`. Never work around a guard's refusal by
  changing tools, prefixing the command, or disabling the hook.
- For Git commands that change a working tree, name the tree with an absolute
  path in the command (`git -C /absolute/path …`), not in the shell tool's
  working-directory argument; the guard cannot see that argument.
