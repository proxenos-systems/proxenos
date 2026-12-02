# owed/release-readiness/t9/92 — every worktree runs the primary checkout's git hooks

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set it)
> **Filed:** 2026-11-26 — the tooling lane, from a side note the operator passed on and the arbiter's
> reads (rr-tooling-guard-reach-1); number assigned by the orchestrator

## The gap

The repo's docs set the hooks with a relative path: `git config core.hooksPath .githooks`
(`.githooks/pre-push:60`, `.githooks/commit-msg:4`, `.agents/README.md:115`). On mac-dev the shared
`.git/config` holds the ABSOLUTE path of the primary checkout's `.githooks` instead. Every linked
worktree shares that config, so every worktree's commits and pushes run the primary checkout's
hooks, not its own branch's.

Measured 2026-11-26 in a throwaway repo with one linked worktree (git 2.54.0;
`results/transcripts/T13y/hookspath-abs-vs-rel.txt`): with the absolute path, a commit in the
worktree ran the primary's `pre-commit`; with the relative `.githooks`, it ran the worktree's own.

What follows, while the primary checkout's local `main` is behind `origin/main`:

- **A hook change on `main` is not live in any worktree** until the primary checkout is updated.
  At 2026-11-26 the primary's `.githooks/commit-msg` differs from `origin/main`'s: it predates
  #877's four hook commits (`aade1ad4`, `ce88b4dd`, `4d5e5c74`, `3c416e31`), whose rule refuses a
  `Ruling:` line git does not read as a trailer. CI's trailer check still reads every pushed
  message.
- **A branch's own hook change is not exercised by its own commits and pushes.** Its table tests
  run the branch's copy; the installed hook is the primary's.
- **A branch can meet an older hook that calls its newer scripts.** The pre-push hook finds the
  address check in the pushing worktree (`git rev-parse --show-toplevel`). A branch that holds the
  address check's empty-input refusal, pushed through a primary whose pre-push still pipes an
  empty diff for a range that changes no file, is refused on that push ("nothing was checked")
  until the primary is updated. It fails closed.

The same holds for Claude Code's project hooks in a different way: a session loads
`.claude/settings.json` from the checkout it runs in. A hook wired on `main` reaches sessions in
the primary checkout only when that checkout is updated. A running session picks up a newly wired
hook without a relaunch: measured 2026-11-26 (Claude Code 2.1.332, headless;
`results/transcripts/T13y/hook-reload.txt`), a `Write` after the wiring fired the new hook and one
before it did not. An interactive session was not measured.

## Candidate fixes (not chosen)

- Set `core.hooksPath` to the relative `.githooks` in the shared config, as the docs say, so each
  checkout runs its own branch's hooks. This is the operator's act: the config is local, not in the
  repo.
- Keep the absolute path, and update the primary checkout whenever `main` changes a hook (the step
  the operator takes after a hooks PR merges).
- A pre-push and commit-msg line that names which checkout's hook is running, so a mismatch is
  visible.

## What closes it

A run shows a worktree's commit and push using that worktree's own `.githooks`, or the absolute path
is kept by ruling with the update step written where hook changes are merged.
