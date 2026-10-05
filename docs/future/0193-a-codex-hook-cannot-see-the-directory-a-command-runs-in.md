# future/0193 — A Codex hook cannot see the directory a command runs in

> **Status:** Open
> **Kind:** limitation
> **Blocking:** Not blocking. Codex 0.160.0 gives a `PreToolUse` hook the
> command text and the session directory, and drops the shell tool's `workdir`
> argument, so the shared Git guard inspects the session tree instead of the
> tree the command runs in. Absolute paths in `git -C` or `cd` identify the
> target; relative paths are still checked against the session directory.
> **Date:** 2026-10-04.
> **First flagged:** PR #497's Fable 5.1 review (Q1). The operator ruled the
> limit documented and tracked, not held for an adapter change.
> **Trigger:** a Codex release whose hook payload carries the command's
> working directory, or a destructive Git miss traced to this.
> **Related:** `.codex/hooks/pre_tool_use.py`; `.agents/README.md` (guard
> coverage); `.claude/hooks/git-destructive-guard.py` (`check` reads `cwd`).

The destructive-Git guard decides from two inputs: the command text and a
directory. It tracks `cd` and `git -C` inside the text, and checks the
resulting tree for work that would be lost. In Claude Code the directory in
the hook payload is the Bash tool's own, so the guard looks at the tree the
command will touch.

The explicit directory must be absolute if the tool's hidden `workdir`
differs from the session directory. For example, `git -C . reset --hard`
still checks the session tree while the command acts in `workdir`; use
`git -C /absolute/target/path` or `cd /absolute/target/path && …` instead.

Codex's shell tool takes the directory as a separate `workdir` argument. At tag
`rust-v0.160.0` the hook payload for that tool is `{"command": <cmd>}`
(`codex-rs/core/src/tools/handlers/unified_exec/exec_command.rs`,
`pre_tool_use_payload`), and the payload's `cwd` is the session's local
directory (`codex-rs/core/src/hook_runtime.rs`, `tool_hook_cwd`). The `workdir`
value reaches the command but not the hook.

Two wrong outcomes follow when `workdir` names a tree other than the session's:

- Session tree clean, target tree dirty: `git reset --hard` passes unchecked
  and the target's uncommitted work is lost.
- Session tree dirty, target tree clean: the command is refused, and the
  refusal lists the session tree's files.

This was read from Codex's source, not observed in a live session; the
recorded acceptance probe addressed its fixture with `git -C`, which the guard
does see.

What bounds it today: `AGENTS.md` tells Codex to name the tree with an absolute
path in the command for Git operations that change a working tree, and
`.agents/README.md` states the limit beside the coverage table. Both are
instructions and documentation, not enforcement. The guard remains a tripwire
against a habit, as its own header says.

Why the adapter does not close it: the argument is not in the payload. The
payload does carry `transcript_path` and `tool_use_id`, so the adapter could
look the call up in the session transcript, but that would make a guard depend
on a second file format the shared checks do not use.

Revisit when Codex delivers the command's directory to hooks: pass it through
as `cwd` in the adapter and add a fixture for it.
