# owed/release-readiness/t9/55 — The review's Report step depends on the default branch's checker and git settings, and three log details from #861 are loose

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None (the operator's ruling, 2026-11-17).
> **Filed:** 2026-11-26 — the tooling lane, from proxenos-cf's draft of 2026-11-17, from #861's outside review (its question 1) and #861's delta `/review` (run 44069147322, findings at `tools/review/report.py:191`, `:467`, `:474` and `:980` at 90fba970); number assigned by proxenos-cf

## The gap

The operator ruled the severity and the Blocking line on 2026-11-17.

**1. The checker comes from the default branch, fetched twice.** The review workflow fetches
`tools/review/report.py` from the default branch twice in one job: once for the write step
(`--write-diffs`, before the session) and once for the Report step (after it). If a change to that
file merges between the two fetches, the two steps run different copies.

#861 is one such change: it made the per-file diffs carry full `index` hashes. A run in flight
while #861 merges writes abbreviated `index` lines with the old copy and recomputes full ones with
the new copy. The per-file channel then credits no file whose expected `index` line changed. The
run fails closed: it reads not certified, and nothing unread is certified.

Both steps also inherit the runner's git configuration and version. Settings such as
`diff.context`, `diff.orderFile` and the diff algorithm, global or system attributes, and the git
version are not pinned. A change to any of them between the two steps changes the recomputed parts.

For #861's own merge, the arbiter ruled a process rule: enqueue only with no review job in flight
on any PR, and post no `/review` on any PR until it is on main. It held: #861 was enqueued at
2026-11-17 11:07:19Z and merged at 11:46:14Z. The last review run before the enqueue (44069147322)
ended at 10:57:53Z, and the next (44077033158) started at 11:46:33Z, after the merge.

**2. The "never Read" count includes parts that were Read but returned no lines.** The diagnostic
line `file NNNN: K of P parts never Read` counts every part with no numbered lines read. That
includes a part whose Read returned nothing. This is consistent with the summary line's D, which
counts only parts whose Reads returned lines, but the label says "never Read". The diagnostic is
log-only, and crediting is unaffected.

**3. A code comment cites a review label.** The comment at `report.py:478` (at 90fba970) says "the
test F5's count uses". "F5" is #861's review-round label and means nothing in the code base.

**4. The notes go to stderr; the step's other output goes to stdout.** In the Actions log the two
streams can interleave out of order, because stdout is block-buffered when piped. Nothing parses
the log. Stderr was chosen so that a raise on the posting path cannot lose the notes.

## Candidate fix

- **For 1:** fetch the checker once per job, at a pinned commit, and use that copy for both steps.
  Pin the git options that shape the parts, or record them in the parts and refuse a mismatch.
  This is a workflow change, so it needs its own warrant and review.
- **For 2:** relabel the line as "no lines read".
- **For 3:** reword the comment without the label.
- **For 4:** flush stdout before printing the notes.

Items 2-4 are one-line changes under `tools/review/`. They were left out of #861 because a
`tools/` change after its one delta review was off plan. The operator decided to fix them in the
same change that fixes item 1, not in a separate one.

## Close

A future fix closes item 1 with a test that runs both steps against one pinned copy. Items 2-4
close with their one-line changes and an existing diagnostic test updated to pin the new label.
