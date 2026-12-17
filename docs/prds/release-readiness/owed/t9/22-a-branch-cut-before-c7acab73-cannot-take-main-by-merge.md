# owed/release-readiness/t9/22 — a branch cut before `c7acab73` cannot take main by merge
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Blocking:** None: Nothing for a user or tester. It costs a developer a new branch name and PR
> number when an old branch must take `main`; branches cut after `c7acab73` never hit it
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-25 — the release-readiness coordinator, after #704's refresh push was refused (operator ruling rr-704-9, 2026-10-25)

## The gap

Ruleset `25714354` ("all branches — signed commits",
[`docs/release-engineering-followups.md`](../../../../release-engineering-followups.md)) judges the
commits a push makes new to the pushed ref, over the ref's own `old..new`. `main`'s history holds
two unsigned commits that reached it in #619's merge `c7acab73`: `78f0907f` and `519c1dca` (the
audit note in [t9/21](./21-a-plumbing-rewrite-skips-commit-signing-and-the-commit-msg-hook.md)).
Every other commit on `main` since 2026-07-09 is signed, or GitHub-signed for web-flow and queue
merge commits.

So a branch whose history lacks `519c1dca`, meaning one cut before `c7acab73`, cannot take `main`
by merge:
- A signed local merge of `main`, pushed to the branch, adds the pair to the ref's `old..new`. The
  push is refused: "GH013 … Commits must have verified signatures".
- A refresh sub-PR into the branch (the #684/#689/#694 shape for the beta branch) is the same
  push, made by GitHub's merge button, and fails the same way.
- Rebasing does not help either. It copies the branch's commits and leaves `main`'s alone, and the
  branch's next merge of `main` still adds the pair.

Measured on 2026-10-25:
- #704's branch `release-readiness/t11-decision-recheck` (cut before `c7acab73`) took a signed merge
  of `main` at `5b3ff413` (`423ecdf5`). The push was refused GH013, naming the pair.
- The same commits, pushed onto a ref CREATED through the API at `5b3ff413`, were ACCEPTED: 8
  commits, all signed, the same SHAs. That ref's `old..new` holds only the branch's own commits plus
  the merge. That became replacement PR #757 (merged `d0e88927`), and #704 was closed as superseded.
- The merge queue is not affected. #756 and #757 merged under the ruleset: the queue's merge commit
  is GitHub-signed, and its temporary ref is cut from `main`.

Branches on GitHub lacking `519c1dca` on 2026-10-25, each of which hits this at its next merge of `main`.
The filter: every head that `git ls-remote --heads origin` lists, tested with `git merge-base
--is-ancestor 519c1dca`. Local remote-tracking refs are not used, because a stale clone also lists
branches already deleted on GitHub.
- `release-readiness/beta` (#587). Its refresh is running as wave-2 slot B6, on the path below.
- `release-readiness/harness-image-build-avf`: pushed with no PR, on a security-review hold.
- `release-readiness/harness-image-r2`
- `release-readiness/kickoffs-t7cd-t9`
- `release-readiness/kickoffs-wave4`
- `release-readiness/t9-smappservice`
- `advisories/bun-autofix`
- `drill/advisories-2026-10-21c`

*Dated note (2026-11-04, release-readiness/T13k):* `release-readiness/harness-image-build-avf`
(`efe14429`) was retired on 2026-11-04. It was deleted on GitHub and locally and kept as a bundle in
the operator's archive; its work was re-authored on a branch cut from `main` and merged as #804
(`f0f634b4`). The same filter, re-run on 2026-11-04: `release-readiness/beta`,
`release-readiness/harness-image-build-avf` and `release-readiness/t9-smappservice` no longer exist.
Of the 8 heads GitHub then listed, `release-readiness/harness-image-r2`,
`release-readiness/kickoffs-t7cd-t9`, `release-readiness/kickoffs-wave4`, `advisories/bun-autofix`
and `drill/advisories-2026-10-21c` still lack `519c1dca`; no other head lacks it. The list above stands as recorded.

*Dated note (2026-12-16):* `release-readiness/harness-image-r2` (`318b95a3`) was retired on
2026-12-16: deleted on GitHub, its commits kept in the operator's private archive. The list and the
note above stand as recorded.

## The path that works (until fixed)

1. Merge `main` into the branch locally, as a signed `git merge` (porcelain only, per t9/21).
2. Create a NEW ref at `main`'s tip through the API:
   `gh api repos/proxenos-systems/proxenos/git/refs -f ref=refs/heads/<branch>-2 -f sha=<main>`.
3. Push the merge onto it. That's a fast-forward from `main`, and only the branch's commits plus the
   merge are new to the ref.
4. Open a replacement PR that names the old one, then close the old one with a link. Review threads
   stay on the old PR.

The cost is a new PR number and branch name per refresh, plus a sweep of anything that names the
old branch. Never merge `main` into an older branch in place: the push is refused, and a session
may reach for a bypass.

## Candidate fixes

Owner: release-readiness T9 (release triage).

- **Accept it and retire the old branches.** Branches cut after `c7acab73` never hit this. Use the
  path above for the few that must live on, and delete the rest after their work lands. This needs
  no settings change.
- **A one-time exclusion.** The operator excludes a named long-lived branch from the ruleset for one
  refresh, then restores it. That opens a window where that branch takes unsigned pushes, and it
  repeats for every old branch.
- **A history rewrite of `main`.** Rejected on 2026-10-23 (t9/21's audit note): 137 descendants on
  the phase branch, plus evidence records citing later revisions.

The release triage picks one and records it. This item closes when that pick is applied, or when
no branch lacking `519c1dca` remains.
