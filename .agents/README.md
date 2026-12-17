# Claude Code and Codex in Proxenos

The existing guide, scoped rules, skills, PRDs, and private memory remain the
maintained sources. `AGENTS.md` supplies Codex's entrypoint. No second set of
product rules, planning templates, or memory facts is generated.

## Local setup

Open this checkout or a worktree in the local Codex app, or start `codex` in
it. The adapter targets macOS and Linux. Native Windows installation, cloud
provisioning, and unattended builder/arbiter orchestration are outside this
setup. Use the existing `testing` skill for platform validation of Proxenos.

1. In a new session, ask Codex to identify its repository guide and the rules
   for the files you plan to change. It should read `CLAUDE.md`, then the
   relevant `.claude/rules/` files. Claude still loads its original guide.
2. Check the skill picker (`/skills` in the CLI). All ten repository skills
   should be available. Their relative directory links work in fresh clones
   and worktrees; edit the originals under `.claude/skills/`.
3. Open `/hooks` in the CLI and review/trust the repository hook definition.
   Codex skips untrusted hooks; a new or changed definition needs review
   again. Merely trusting the repository or reading `AGENTS.md` does not
   activate these guards. In the app, inspect hook status in the connected
   local session; use the CLI hook browser if that client lacks the control.
4. For private memory, use the private store's `bootstrap-codex.py` with the
   **live** memory directory as its argument. This installs
   `~/.agents/memory/proxenos`; do not point it at a temporary branch copy.
   The bootstrap's `--check` verifies the link without changing anything.

Codex 0.160.0 loads hook definitions for linked worktrees from the **primary
checkout**, even when the worktree has its own `.codex/hooks.json`. Land this
registration in that checkout before expecting `/hooks` to list it in linked
worktrees. The registered command runs its launcher in `sh`, prefers the
active worktree's readable adapter, and falls back to the primary checkout's
copy, so a worktree on an older branch is guarded by the primary checkout's
version of the adapter and shared guard scripts. Keep the primary checkout
on a branch that carries them: where neither checkout has a readable adapter
the command exits quietly and nothing is guarded, although `/hooks` still
lists the hook. It exits quietly because Codex blocks the tool call when a
hook exits with status 2, which is what
`python3` returns for a missing or unreadable script. The definition lookup
is pinned by Codex's
[linked-worktree hook test](https://github.com/openai/codex/blob/main/codex-rs/app-server/tests/suite/v2/hooks_list.rs).

The memory link is optional and contains no memory itself. The store's parent
README defines index, fact, and archive conventions. Codex reads and updates
that same store; pulling, committing, and pushing memory remain manual. An
absent link produces a notice, not a replacement memory database. A stale
memory fact cannot establish current code or override a governing spec.

For CLI sessions using workspace-write, grant only the resolved memory
directory in addition to the checkout:

```sh
codex --add-dir "$(python3 -c 'from pathlib import Path; print((Path.home() / ".agents/memory/proxenos").resolve(strict=True))')"
```

The app uses its normal folder-access approval flow when writing outside the
workspace. Keep machine paths and access grants in local settings. The link
itself grants no filesystem permission. Setup does not change models,
credentials, network policy, or the chosen approval mode.

## Skills and commands

| Skill | Invocation | Shared behavior |
|---|---|---|
| `testing` | Automatic or explicit | Select test lanes and report their actual coverage |
| `local-draft` | Automatic or explicit | Draft commit/PR prose through existing offload tooling |
| `local-summarize` | Automatic or explicit | Digest large inputs through existing offload tooling |
| `draft-commit` | Explicit | Draft the staged diff for review |
| `draft-pr` | Explicit | Draft against the supplied base, default `main` |
| `draft-critic` | Explicit | Compare drafts; default task `draft-commit` |
| `gate` | Explicit | Run the full acceptance gate |
| `selfhost` | Explicit | Requested daemon lifecycle verb, default `status` |
| `review-round` | Automatic or explicit | The local review round before a push; optional lens |
| `flush-state` | Explicit | Write the session's pre-compact state block (`/flushcompact`, the queued `/compact` and its hook are Claude's) |

Claude's explicit-only frontmatter is paired with Codex's
`agents/openai.yaml` policy in the same skill directory. Keep both policies in
step. Arguments come from the invocation; placeholder names in command
examples are not shell variables to execute literally. Existing explicit
acknowledgments, such as selfhost's unattested-bundle acknowledgment, still
apply. Built-in Claude commands and personal agents are not ported by linking
repository skills.

## Guard coverage

`.codex/hooks.json` invokes a small adapter that calls the existing checks in
`.claude/hooks/`; Claude continues using its existing settings.

| Codex event | Shared check | Result |
|---|---|---|
| `PreToolUse`, `Bash` (including unified exec) | destructive Git | Deny commands that would discard work |
| `PreToolUse`, `Bash` | wrap-blind prose search | Warning with the existing sweep tool |
| `PreToolUse`, `apply_patch` | running shell scripts | Deny an affected script while it runs |

Patch checks include every add/update/delete path and both ends of a rename.
An intentional destructive operation is for the human to run in a separate
terminal after inspecting the refusal; the agent must not retry around it.
For a running script, wait or write a new file and invoke that.

These remain fail-open guardrails, not a sandbox boundary. Existing parsing
limits still apply: shell scripts or nested interpreters can hide commands;
shell-based file writes are not patch events; process inspection can fail.
Codex's later `write_stdin` calls do not repeat `PreToolUse`. Codex hands a
hook the session directory and the command text only, so a command run
through the shell tool's `workdir` argument is checked against the session
directory, not the one it runs in: destructive Git aimed at another worktree
that way can pass unchecked, or be refused for the session tree's changes.
Use `git -C /absolute/path` or `cd /absolute/path && …`: relative paths
still resolve against the session directory in the guard
([future/0193](../docs/future/0193-a-codex-hook-cannot-see-the-directory-a-command-runs-in.md)).
Errors or missing hook trust do not imply protection. The existing Git
commit/pre-push hooks are independent of either harness
(`git config core.hooksPath .githooks` for a fresh clone).

## Verification

```sh
python3 .codex/hooks/test_pre_tool_use.py
python3 .codex/hooks/test_patch_parser.py
python3 .claude/hooks/prose-grep-warn.py --test
python3 .claude/hooks/git-destructive-guard.py --test
python3 .claude/hooks/running-script-guard.py --test
python3 .claude/hooks/orphan-process-report.py --test
python3 .claude/hooks/compact-handoff.py --test
bun test ./.claude/hooks/flushcompact-guard.test.ts
claude plugin test .claude/skills/flush-state   # local only: CI has no claude binary
.githooks/commit-msg --test
bun tools/tracker/tracker.mjs lint
scripts/gate.sh
```

The adapter tests run in the existing `agent-hooks` CI job. The parser
comparison uses the installed native Codex binary on disposable files,
without a model session. It prints a SKIP if Codex is absent or is a launcher
script; `PROXENOS_CODEX_BINARY` can name the native executable in that case.
Run it without a skip after client upgrades. For client acceptance, use
disposable fixtures to confirm dirty Git denial, running script denial,
and a prose warning; also confirm an ordinary read still
works. Check guide/rule selection from the root, a subdirectory, and a
worktree, skill discovery and argument defaults in both harnesses, and memory
read/write through the same store. Record client versions, revision, and
which probes actually ran. Keep private probe output outside this repo.
See [the acceptance procedure](verification.md) for prompts and the evidence
to inspect, including the separate activation step.

Rollback: remove the Codex entrypoint, skill links, and hook registration,
and unlink the local memory alias. No memory content needs moving.

## Published guidance used

- [OpenAI: repository instructions](https://learn.chatgpt.com/docs/agent-configuration/agents-md)
  explains instruction discovery and precedence.
- [OpenAI: skills](https://learn.chatgpt.com/docs/build-skills) documents
  progressive loading, directory symlinks, and invocation metadata.
- [OpenAI: hooks](https://learn.chatgpt.com/docs/hooks) specifies trust,
  canonical tool payloads, and coverage limitations.
- [Anthropic: shared instructions](https://code.claude.com/docs/en/memory#share-one-file-with-other-coding-tools)
  documents keeping one instruction source across tools.
- [OpenAI: revisiting instructions](https://developers.openai.com/blog/rethinking-skills-and-prompts-for-gpt-6-astra)
  recommends task-relevant pointers and focused skills rather than loading
  every specification for every edit.
