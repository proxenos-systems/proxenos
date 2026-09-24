# future/0123 — session scratch is unversioned and per-worktree, so it diverges and can be deleted

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** Not blocking, and no code depends on it — but it loses WORK,
> which is worse than a defect that loses time. **Preferred shape (operator,
> 2026-09-19): the session scratch becomes its own PRIVATE repo**, symlinked
> in — see "The shape that would work". Kickoffs, plans, recon reports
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

## The shape that would work — a separate private repo (preferred)

**The session scratch becomes its own private git repo, living OUTSIDE the
proxenos tree** (e.g. `~/workspace/proxenos-sessions`, which reads as a real
project rather than worktree clutter), symlinked in as `.claude/scratch`. The
harness assets that are tracked today — `skills/`, `rules/`, `agents/`,
`hooks/`, `settings.json` — stay in the main repo, where they belong.

This dissolves both blockers above rather than working around them: the
symlink's target is not inside `.claude/`, so nothing recurses, and it never
collides with the 19 tracked files. It also fixes what the copy ritual never
addressed:

- **History for the thing that currently has none.** Nothing recovers an
  overwrite today. A repo answers "what did this handoff say before it was
  amended, and when" with `git log`, which is a question that has already
  come up.
- **A real backup**, via a remote, instead of a dated folder under
  `~/.claude/backups/`.
- **~160 files of process ephemera stay out of the main repo's history**,
  which matters because that history is headed somewhere public and this
  material is internal by nature — fleet host names, topology, review
  transcripts, planning. A private repo is the correct home for it, not a
  compromise.

A weaker variant — `.claude/scratch/` as a plain directory inside this repo,
symlinked between worktrees — was considered first and is strictly worse: it
keeps the ephemera in a public-bound history and still has no version
control. It is recorded only so the reasoning is not repeated.

Automating the link needs no harness change: `EnterWorktree` is a Claude Code
tool and not ours, but a `SessionStart` hook can detect that the cwd is under
`.claude/worktrees/` and create the symlink, and this repo already ships
`.claude/hooks/`.

## What to weigh before doing it

- **Cross-repo references stop being checkable, and this is the real cost.**
  Kickoffs cite `crates/...` paths, test names and commit shas;
  `tracker.mjs cite` verifies citations within ONE tree and cannot follow
  them across a repo boundary. Today a kickoff's stale test name is at least
  discoverable; afterwards two trees drift with nothing watching. Decide
  whether the sessions repo carries its own light citation check or whether
  drift is accepted for ephemera.
- **It relocates a convention.** ~160 files sit at `.claude/` root today, and
  kickoffs, CLAUDE.md and prior session records reference `.claude/kickoff-*.md`
  paths. The move leaves dangling references unless they are swept, and
  CLAUDE.md needs a pointer so a fresh session can still find them.
- **It reintroduces shared mutable state between concurrent agents**, which is
  precisely what one-worktree-and-one-branch-per-agent exists to prevent. For
  handoff documents that is the point; for a close-text file two sessions
  append to, it is a collision — though a repo at least makes the collision
  visible and recoverable rather than silent. A per-session scratch file plus
  a SHARED handoff directory may still be the right internal split.
- Nothing on the fleet reads a kickoff, so the boxes need no clone.

## The interim, which costs one step

Until this is built: **sync the worktree's `.claude/*.md` back to the main
checkout before deleting the worktree**, and take a dated backup outside the
repo first (`~/.claude/backups/proxenos/<timestamp>/`). The 4.3 close did
both; doing it from memory each time is exactly the kind of ritual this item
exists to delete. The 2026-09-19 backup is the corpus to seed the new repo
from, since it captured both locations before they were reconciled.
