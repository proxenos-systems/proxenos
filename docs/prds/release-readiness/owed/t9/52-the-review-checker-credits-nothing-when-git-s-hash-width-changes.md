# owed/release-readiness/t9/52 — The PR review's coverage check credits nothing when git's hash width changes between writing and checking

> **Status:** Fixed
> **Kind:** defect
> **Severity:** moderate
> **Owed-because:** cost
> **Blocking:** No release gate (the arbiter's default; not an operator ruling, and the operator may set one). #859's merge waits on this fix, by the operator's decision: #859 needs one certified `/review` delta, run after this fix is on main.
> **Filed:** 2026-11-17 — rr-review-cert-fix, from two `/review delta` runs on #859; filed in the fixing PR on the arbiter's ruling; number assigned by proxenos-cf
> **Fixed:** PR #861, 10a77610 and 03c3e9b5 (2026-11-17) — `pinned_parts` diffs with `--full-index`, so the parts written and the parts recomputed are byte-identical whatever the object count; a log-only, numbers-only diagnostic printed to stderr right after the credit step: `part NNNN-K: first mismatching line N` for each Read part not covered and `file NNNN: K of P parts never Read` for a file no channel credited whose per-file diff had a Read, and on every run `N Reads of .review-diffs seen (D of P parts), M files credited by them`; deviation: that summary line is not this item's text ("by them", the arbiter's wording, since M counts only the per-file channel; "(D of P parts)" and the counted never-Read line, from #861's first review); pinned by `test_parts_written_at_one_hash_width_credit_when_recomputed_at_another`, the two diagnostic tests and the per-file credit tests, proved to discriminate by the T9c batch at 03c3e9b5 (control MET, S1–S10 each VIOLATED at its predicted failing tests, both frozen copies matched; release-readiness README, T9c's close text); the replay of #859's two runs credits 0 and 0 raw (no retro-certification) and 3 and 4 on the SYNTHESIZED copy; the first live proof, #859's certified `/review` delta, has not run when this closes.

## The gap

The review workflow's Report step (`tools/review/report.py`) credits a
changed file through the per-file diffs only when the session's Reads
returned every line of every part, each equal to the line `report.py`
recomputes. The writer (`--write-diffs`, before the session) and the check
(the Report step, after it) both call `pinned_parts`. They run the default
branch's copy, in the same job, at different times.

Until #861, `pinned_parts` ran `git diff` with no `--full-index` and no `--abbrev`. A
part's `index <a>..<b>` line therefore took the abbreviation width git picks
at that moment, and git picks it from the repository's object count. If the
count crosses a width boundary between the write and the check, every part
that holds that line differs there (`index 426a084..` written and read,
`index 426a084f..` recomputed), and the per-file channel credits no file
whose expected `index` line changed, whatever the session read. Not every
part holds one: a later part of a split file carries no header, creation and
rename headers move the line, and mode-only and identical-rename diffs have
none; and the header channel credits on its own. The check fails closed:
nothing is certified that was not read. The cost is a review that certifies
less than was read, or nothing.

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

## Severity

`moderate` is the filer's proposal; the severity is the operator's call, still pending.
