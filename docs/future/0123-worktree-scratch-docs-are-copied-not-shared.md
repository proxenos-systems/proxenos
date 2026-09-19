# future/0123 — a worktree's `.claude/` scratch is COPIED, so session docs diverge and can be deleted

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** Not blocking, and no code depends on it — but it loses WORK,
> which is worse than a defect that loses time. Kickoffs, plans, recon reports
> and close-text scratch live at `.claude/` root and are gitignored
> (`.gitignore`'s `.claude/*`). A worktree session gets them by an explicit
> `cp` from the main checkout, edits its copy, and the two silently diverge;
> when the worktree is deleted at the session close, anything written only
> there is gone. Raised 2026-09-19 at the gortyn/4.3 close, where both failure
> modes had already happened and were caught by backing the files up before
> deleting the worktree.
> **Related:** `.gitignore` (the `.claude/*` + negations block),
> `.claude/hooks/`, the memory rule on worktrees-by-default.

## What actually happened

At the gortyn/4.3 close, comparing the worktree's `.claude/` against the main
checkout's found:

- **`close-texts-gortyn-4.3.md`, 787 lines, existed ONLY in the worktree.** It
  is the source the PRD's 43 per-item close texts were assembled from.
  Deleting the worktree — which the session's own kickoff instructs — would
  have destroyed it. It survives because it was backed up first.
- **`kickoff-gortyn-4.3-s4c.md` had diverged**: 273 lines in the worktree (the
  slot-filled handoff the previous session wrote) against 181 in the main
  checkout (the stale pre-handoff draft). The CANONICAL location held the
  older file for the whole session, and a session that had read the canonical
  copy would have worked from an out-of-date brief.

A third, related symptom: a session looking for `kickoff-gortyn-4.4.md` in its
worktree concluded the file did not exist and wrote a parallel one, while the
real 400-line kickoff — with its own handoff slots — sat in the main checkout.

## Why the obvious fix does not work

Symlinking the worktree's `.claude/` at the main checkout's is the natural
idea and it cannot be done:

- **`.claude/` is not purely scratch.** The ignore is `.claude/*` with
  negations, and **19 files are tracked**: `skills/`, `rules/`, `agents/`,
  `hooks/`, `settings.json`. Replacing the directory with a link makes git
  report all 19 deleted in that worktree, and `.claude/rules/*.md` is what
  feeds path-scoped rules to every session working there.
- **`.claude/worktrees/` lives inside `.claude/`.** A worktree whose
  `.claude` points at the main checkout's `.claude` points at a directory
  containing that worktree. Recursive — and `rm -rf` against it is dangerous.

## The shape that would work

Move the ignored scratch into `.claude/scratch/` and symlink THAT directory
into each worktree. It is untracked, it contains no worktrees, and it gives
the synchronized-filesystem behaviour the copy ritual is imitating: a kickoff
edited in a worktree writes through to the canonical file, with no copy-in and
no copy-back.

Automating it is plausible without harness changes: `EnterWorktree` is a
Claude Code tool and not ours, but a `SessionStart` hook can detect that the
cwd is under `.claude/worktrees/` and create the link, and this repo already
ships `.claude/hooks/`.

## What to weigh before doing it

- **It relocates a convention.** ~160 files sit at `.claude/` root today, and
  kickoffs, CLAUDE.md and prior session records reference `.claude/kickoff-*.md`
  paths. The rename leaves dangling references unless they are swept.
- **It reintroduces shared mutable state between concurrent agents**, which is
  precisely what one-worktree-and-one-branch-per-agent exists to prevent. For
  handoff documents that is the point; for a close-text file two sessions
  append to, it is a collision. A per-session scratch file plus a SHARED
  handoff directory may be the right split rather than sharing everything.
- The scratch is unversioned by design (it is session ephemera, not repo
  content), so nothing recovers a bad overwrite except a backup. Whatever
  lands should keep the backup step rather than assume the link makes it
  unnecessary.

## The interim, which costs one step

Until this is built: **sync the worktree's `.claude/*.md` back to the main
checkout before deleting the worktree**, and take a dated backup outside the
repo first (`~/.claude/backups/proxenos/<timestamp>/`). The 4.3 close did
both; doing it from memory each time is exactly the kind of ritual this item
exists to delete.
