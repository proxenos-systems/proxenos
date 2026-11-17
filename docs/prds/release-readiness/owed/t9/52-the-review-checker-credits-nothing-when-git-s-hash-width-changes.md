# owed/release-readiness/t9/52 — The PR review's coverage check credits nothing when git's hash width changes between writing and checking

> **Status:** Owed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** cost
> **Blocking:** No release gate (the arbiter's default; not an operator ruling, and the operator may set one). #859's merge waits on this fix, by the operator's decision: #859 needs one certified `/review` delta, run after this fix is on main.
> **Filed:** 2026-11-17 — rr-review-cert-fix, from two `/review delta` runs on #859; filed in the fixing PR on the arbiter's ruling; number assigned by proxenos-cf

## The gap

The review workflow's Report step (`tools/review/report.py`) credits a
changed file through the per-file diffs only when the session's Reads
returned every line of every part, each equal to the line `report.py`
recomputes. The writer (`--write-diffs`, before the session) and the check
(the Report step, after it) both call `pinned_parts`. They run the default
branch's copy, in the same job, at different times.

`pinned_parts` runs `git diff` with no `--full-index` and no `--abbrev`. Each
part's `index <a>..<b>` line therefore takes the abbreviation width git picks
at that moment, and git picks it from the repository's object count. If the
count crosses a width boundary between the write and the check, line 2 of every
part differs (`index 426a084..` written and read, `index 426a084f..`
recomputed). Every file is then uncredited, whatever the session read. The
check fails closed: nothing is certified that was not read. The cost is a
review that certifies nothing.

Two delta runs on #859 ended this way: "Review not certified (… changed files
24, unread: 24)" (run 43989830766, `7833d813..b95a15fd`) and "(… 26, unread:
26)" (run 44002451472, `7833d813..fdbd137a`). A replay of both runs' logged
messages through main's `report.py` found:

- The written parts were 7 characters wide. The logged byte totals ("Wrote 24
  file(s), 110523 bytes" and "26 file(s), 130181 bytes") match a 7-wide
  rebuild exactly; an 8-wide rebuild gives 110571 and 130233.
- With 8-wide recomputed parts, the check credits nothing. Every Read part
  fails only at its index line.
- With 7-wide recomputed parts, the logged Reads credit 3 files (run 1) and
  4 files (run 2).

**The runner's cause is NOT established.** A simulation shows the mechanism: a
shallow PR fetch gives width 7, and fetching main afterwards gives width 8. The
action logs `[new branch] main` after the write step. A background pack merge
could undo that. What happened on the runner was not observed, and the run
kept no artifact that could show it.

**The sessions' full read set is unknown.** The console log holds only the
first 18 messages of each session. The status comments say the sessions
concluded, and the execution file was not kept. So it is not known how many
files either session read, nor whether this fix alone would have certified
either run.

**The fix cannot retro-certify those runs.** Their Reads returned 7-wide
`index` lines. A checker with the fix recomputes full-width ones, so both
runs' logged messages credit 0 files through it.

## What is owed

Make the parts written and the parts recomputed byte-identical whatever the
object count (`--full-index` in `pinned_parts`' flags). Add a log-only
diagnostic, never in a posted comment, so the next uncredited run shows
where a partial cover failed without leaking the PR's text:

- when Reads cover some of a file's parts but not all, the part's index and
  its first mismatching line number, with no path and no diff text;
- on every run, the line "N Reads of .review-diffs seen, M files credited".

Close with a pin proved to discriminate: parts written at one width and
recomputed at another are credited after the fix and not before. The first
live proof is #859's certified delta, run after the fix merges.

## Related

- future/0218 (the reviewer had to guess the credited diff form; the per-file
  diffs were its fix, and this item is a defect in that channel).
- #608, which added `pinned_parts` and the per-file diffs.
- #859's two uncertified delta runs, 43989830766 and 44002451472.
