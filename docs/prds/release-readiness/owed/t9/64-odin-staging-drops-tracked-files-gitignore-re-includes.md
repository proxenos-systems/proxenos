# owed/release-readiness/t9/64 — odin's staging drops the tracked files `.gitignore` re-includes

> **Status:** Owed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set it).
> **Filed:** 2026-11-17 — rr-owed-verify, from #865's odin tree check and its `/review medium
> opus` (review 5949833184, finding at `odin_tree_check-v2.sh:26`), on the arbiter's terms; number
> reserved and assigned by proxenos-cf

*Severity moderate is the filer's proposal; the severity is the operator's call, pending.*

## The gap

Odin's trees are staged by rsync with `--filter=':- .gitignore'` (`tools/fleet/remote-gate`'s
staging, and `run_odin-v2.sh`, which copies it for proof runs). `.gitignore` excludes `.claude/*`
and `/.codex/*`, then re-includes some paths under them with `!` (lines 46 to 57 at 024850cb).
Git honours those re-includes, so those paths are tracked. The staged tree on odin holds none of
them.

#865 measured this once. A read-only tree check of t11/07's proof tree on odin, by mode and
`git hash-object --no-filters` blob against `git ls-tree -r 024850cb`
(`results/transcripts/T13s/odin/treecheck/`), read MISSING 33, EXTRA 0, DIFFER 0. The 33 are every
tracked path under `.claude/` (hooks 5, rules 7, skills 16, `settings.json` 1) and `.codex/`
(`hooks.json` 1, hooks 3). The cause was found by reading, not measured: how rsync reads the `!`
re-includes in a `:-` merge file was not tested.

## Bounds

- The same staging serves the odin gate (`remote-gate`), so those files are never present there.
  Neither is the suite that reads them: panoptest's hook self-test (`panoptest.toml`, the
  `git-guard-self-test` suite), which CI runs in agent-hooks on its own.
- No Rust source, build script or manifest at 024850cb reads the tracked `.claude/` or `.codex/`
  files, so a cargo build or test on the staged tree is unchanged by their absence. A tracked file
  a later change makes a build input, under a re-included path, would be missing silently.
- A run on odin records no head (the staged tree has no `.git`), so nothing in a run's own record
  shows which tree it ran on.

## Until it lands

Every odin proof carries the tree comparison: the staged tree against `git ls-tree -r <head>` by
mode and `--no-filters` blob, MISSING, EXTRA and DIFFER stated as measured, and the proof's claim
narrowed to the paths that matched.

## Closing it

Stage from what git tracks, not from rsync's reading of `.gitignore`: `git ls-files` as rsync's
file list, or a `git archive` of the head. Then check a manifest of the staged tree against
`git ls-tree -r <head>` before and after each run, so a tree that differs is refused, not run.
