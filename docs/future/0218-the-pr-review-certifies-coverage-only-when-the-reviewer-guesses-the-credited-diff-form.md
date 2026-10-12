# future/0218 — The PR review certifies coverage only when the reviewer guesses the credited diff form

> **Status:** Open
> **Kind:** defect
> **Severity:** minor
> **Blocking:** none. An uncertified run says so in its status comment and
> names the unread files, so nothing passes as reviewed that was not; the cost
> is files that go unreviewed and a manual triage per round.
> **Related:** `.github/workflows/claude-code-review.yml` (the appended
> prompt), `tools/review/report.py` (coverage by provenance; its header
> already plans the fix below), `docs/build/review-process.md`.

## What happens

The on-demand `/review` certifies a file as reviewed only when its
`diff --git` header appears in the output of a plain `git diff`/`gh pr diff`
command, or in a Read of the exact file the CLI saved that output to. The
reviewer has to choose that form itself, and it often does not. Of the six
reviews run on 2026-10-11/12 (release-readiness wave 1, #584/#585/#586), five
ended uncertified:

- unquoted globs in the path (`git diff <range> -- docs/beta/*.toml`) and
  `git -C <dir> diff` were refused by the CLI as needing approval, and the
  reviewer fell back to reading the working tree;
- `R=<range>; git diff $R -- …` produced a real diff that `report.py` does not
  credit (no `$` in a credited segment), by design;
- `cat`/`sed -n` reads of the files, which are never credited;
- one delta diffed only `crates` and `changelog.d` and never read its two
  `docs/future/` files.

The run that certified (Fable, high) used the plain form and read the saved
output back. All six ran the same action pin and CLI; an Opus run at high
effort failed too, so neither the pin nor the effort explains it.

Findings still anchor on files the session never credited, because the
Report step anchors against the pinned diff it computes itself. So a run can
show "0 of 22 read" next to inline findings. The code findings were sound
(the reviewer saw the change or the whole new file); files it never diffed,
mostly docs, went effectively unreviewed.

## A prompt-only fix does not work (measured, not shipped)

On 2026-10-12 the appended system prompt was tightened to name the refused
and uncredited forms and to require `git diff --name-only` first and a plain
per-file diff of every listed file. A local replay with the pinned CLI
(2.1.293) and the workflow's `claude_args` verbatim, on #584's and #586's
whole-PR ranges (Opus 5.5, medium), certified 2 of 10 and 7 of 23 files. The
`/code-review` skill hands the review to one forked agent whose prompt is the
skill's recipe; the appended system prompt did not reach it (inferred from
its commands: no `--name-only`, globs, `git -C`, `cat`/`sed`/`head`). So the
change was not committed.

The replay also found a `report.py` defect: a `cd` the CLI REFUSED (it never
ran) still set the moved-directory flag, withholding credit from every later
diff. On #584 that cost two files whose headers a plain diff had printed.

## The fix

1. **The workflow writes the diffs.** Before the session starts, it writes
   one diff file per changed file of the pinned range into a fresh directory
   in the checkout (`./.review-diffs/`, say), first removing any directory
   of that name the PR committed.
2. **The request points at them.** The `prompt:` input, the `/code-review`
   request, names that directory and asks for a Read of every file in it.
   The forked agent sees that request (it used the exact range, which only
   the request carries), unlike the appended system prompt.
3. **`report.py` credits a Read of a workflow-written file** only when the
   content read matches what the workflow wrote. It can check that because
   it computes the pinned diff itself, so a PR's fake headers never count.
   It also stops counting a refused command (it never ran) toward the
   moved-directory rule, and it can drop its leading-diff clause, as its
   header plans.

Do not loosen `report.py` to credit shell variables or `git -C`: those are
the provenance rules, not the defect. If the request text does not reach the
forked agent either, the fallback is to drop the built-in skill for the
workflow's own review prompt, owning the recipe. The change touches the
fork-head posture, so it gets its own reviewed session. The local replay
harness (the pinned CLI, the workflow's arguments, scored with `report.py`)
proves a fix on #584's and #586's ranges before it merges.

Proof for the close: one `/review` on a PR that changes docs, configuration
and new files certifies every file, on the fixed workflow.
