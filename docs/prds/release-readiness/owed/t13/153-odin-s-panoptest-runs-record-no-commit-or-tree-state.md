# owed/release-readiness/t13/153 — Odin's panoptest runs record no commit or tree state

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Filed:** 2026-12-10 — the arbiter's ruling on the post checks of #920 and #921 (2026-12-09); number assigned by the orchestrator

## The gap

A panoptest run on odin runs in a directory synced over from a worktree, with no `.git`. Its run record
(`meta.json`) therefore carries no git head and no dirty flag. The post check's r13
(`scripts/checks.py`, `row_run_heads`) reads the head and tree state of every run a PR body cites, from
each worktree's `.panoptest/runs`, and so cannot place an odin run at a commit. r13 FAILed on every cited
odin run on both PRs that cited them so far, #920 (five) and #921 (two), and the run records copied back
from odin carry no head and no dirty flag. Each body then went up by hand, and the arbiter ruled r13 a form
on each PR, against the driver log and the sha256 checks.

## Bounds

- Until this is fixed, r13 on odin runs is ruled a form per PR.
- The drivers seen so far are lane files, in the repository only as record transcripts (T13zb's and
  T13zc's). Where the fix lands (a repository tool, panoptest, or a driver template) is open.

## Candidate fix

The odin driver, or panoptest itself, records in the run record the head the synced tree came from and a
check that the tree is clean apart from the splice, and the driver copies the record back into the
worktree's `.panoptest/runs`. Then r13 can read them the same way it reads a local run.
