# owed/release-readiness/t9/38 — the Windows CI runner's temp folder grows without bound

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** No (the arbiter's default, set after the investigator's report, rr-t9-38-report-1;
> not an operator ruling, and the operator may set it): it does not block Gate BETA. The runner's
> disk refilling is a CI-operations failure (the Windows lane fails at its free-disk check, and
> since the required `ci-gate` job needs that lane, no PR can merge until a hand cleanup), not a
> Gate BETA criterion. The product question it first carried (does a real proxd on Windows leave
> anything behind) moved to `owed/release-readiness/t9/46`. (kept by rr-owed-bulk-1117-1)
> **Filed:** 2026-11-16 — rr-docs-lane-f, from the arbiter's read-only inspection of saga on
> 2026-11-15 and the operator's rulings rr-saga-stopgap-1 and rr-t9-38-timing-1; number assigned
> by proxenos-cf. Updated the same day from the investigator session's report and the operator's
> ruling rr-t9-38-fix-1.

*Severity medium is the filer's proposal; the severity is the operator's call, pending.*

Anchors: origin/main `79b62f7e`.

## The gap

On 2026-11-15 the `windows` lane failed on two PRs at its own free-disk check: saga's `C:` had
fallen 1 GB under the 60 GB floor, which `docs/build/self-hosted-ci-runner-windows.md` §"Known
limits" names as the only backstop ("No disk eviction timer"; the sweep timer is an infra repo
follow-on). With the floor failing, no PR could merge.

The operator reported the disk's use under the temp folder of the account the runner runs as
(NETWORK SERVICE, per that doc). A read-only inspection that day found only tempfile-shaped folders
(`.tmpXXXXXX`): more than 524,000 counted before the count was stopped, about 10,000 a day since
the runner went live on 2026-09-21 (by last-write month: 48,216 in September, 335,109 in October,
141,347 in November to the 15th). One folder in 400 was opened (1,311 folders, about 1.1 GB, about
840 KB each; scaled to the folders counted, about 440 GB: an estimate, and not the folder's whole
size, since the count was stopped). How much of the drive's use the folder accounts for was not
measured. Each opened folder held a daemon store (`state.db`, with or without its `-shm`/`-wal`
files and a `daemon.lock`), except 24 of other shapes, of which 23 also held a store (a few with a
mesh key or snapshot) and one held only `relay-events.jsonl`.

The operator freed about 100 GB by hand the same evening, and the lane passed again. Nothing stops
the folder refilling.

## The cause, shown as a mechanism in one run

A file still open inside a `tempfile::TempDir` when it drops makes Windows' `remove_dir_all` stop at
that file; the folder and everything not yet removed stay behind, and the drop discards the error.

Read in the code, not run: `TempDir`'s drop ignores the removal's result; the standard library's
Windows `remove_dir_all` returns at the first file it cannot delete, after a bounded number of
retries; the store's `daemon.lock` is held with no sharing
(`crates/proxenos-store/src/lib.rs:117-131`); and SQLite opens its files without delete sharing.

Measured on 2026-11-16 in one run on a Windows test machine, 20 times per case:

- A folder dropped before its store: 20 of 20 left behind, holding `daemon.lock` and `state.db`.
- A store dropped first, without closing: 20 of 20 left behind, holding `state.db` only.
- **The store closed first** (`Store::close`, then the drop): **20 of 20 still left behind**,
  holding `state.db`.
  Closing first is not enough. Why the files are still open after `close` returns is not
  established (`owed/release-readiness/t9/46`).
- No store at all: none left behind.

The runner's sample matches these shapes: the classes with `daemon.lock` fit a folder dropped
first, and the classes without it fit a store dropped first or released late. It is matched by
shape only; nothing was reproduced on the runner itself.

**Limits of the run:** one run, on one machine, in an elevated session (the CI runner is not
elevated); each store sat one level below its temp folder, because the elevated session's temp
folders fail the store's custody check, so main's own rigs, where the temp folder is the state
dir, were not run; the real test suite did not run. How many folders one CI run leaves is
unmeasured. Many test rigs keep a store in a temp folder, in both drop orders, so any of them is
at risk on Windows.

Read in the code, not run: proxd itself writes nothing to the temp folder. Whether a real proxd
leaves anything behind anywhere is not established and is carried by `owed/release-readiness/t9/46`.

## The operator's choices

On 2026-11-15: no stopgap (no scheduled cleanup on saga, no CI-side change) while the cause is
tracked and investigated (rr-saga-stopgap-1); one small investigator session this week reproduces a
leftover on a Windows machine and reports the cause and a proposed fix, the fix being a separate
decision (rr-t9-38-timing-1).

On 2026-11-16, after that report: the fix is built later and tracked here, once this week's gating
work is through (rr-t9-38-fix-1).

## The proposed fix (a proposal, not built)

A test-only owner for a temporary state dir. Its teardown, run at the end of each test and from
`Drop` as a fallback, closes what the test hands it, retries the removal for a short, measured time
while the error is a sharing violation, and fails the test loudly (or logs a warning from the
fallback) if the folder remains, instead of discarding the error. The rigs that keep a store in a
temp folder move to it; no product code changes. Its pin is the closed-store case above made
permanent and gated to Windows, proved to discriminate (it fails on today's rigs and passes with
the helper) on a Windows session that is not elevated.

It depends on `owed/release-readiness/t9/46`. If `close` does not release the files within a bounded
time, the retry cannot succeed and the teardown would fail every such Windows test instead of
leaking a folder. So the retry's length is measured first, and the fix is built after t9/46's
answer or with it.

A run on a Windows machine is ordered by the operator. On 2026-11-16 the operator chose to leave
these runs (the retry-length measurement and t9/46's product run) unscheduled for now, because the
leak is slow, provided the items carry the whole picture (rr-t9-46-run-1). Until a run, the
runner's disk keeps refilling and a hand cleanup recovers it.

## What is owed

A fix that leaves no temp folder behind on every exit path of the test rigs, proved to
discriminate on a Windows session that is not elevated; and, with it, a measured count of the
folders one CI run left before the fix.

## Related

- `docs/build/self-hosted-ci-runner-windows.md` §"Known limits" (no disk eviction timer).
- `docs/build/self-hosted-ci-runner.md` (the Linux runner's note: a test killed by a signal leaves
  its `TempDir` behind).
- `owed/release-readiness/t9/40`: a test rig that leaves a proxd running after a panic; not shown
  to cause this growth (only one Windows CI test starts a proxd).
- `owed/release-readiness/t9/46`: whether `Store::close` keeps its promise on Windows, and whether
  a real proxd leaves anything behind.
- Operator rulings rr-saga-stopgap-1, rr-t9-38-timing-1, rr-t9-38-fix-1 and rr-t9-46-run-1 (the
  rulings ledger).

## Update, 2026-12-21: nextest no longer fills this folder, for now

- Since #981 the self-hosted Windows lane's nextest step writes its temp files to a folder of its own that the lane empties before each run. That
  replaces the "no CI change" part of rr-saga-stopgap-1; its "no scheduled cleanup" stands. The change was made for t13/156, not for this item.
- So "Nothing stops the folder refilling" (above) no longer holds for nextest. Other steps, the doctests among them, still use the service account's
  temp folder, and what is there still needs a hand cleanup.
- **Two CI runs' counts, which this item lacked:** #981's windows jobs left 785 entries behind (run 50930889606) and then 783 (run 50938335921); 3580
  tests passed in each. The second run emptied the folder first, without a warning, so the two did not add up.
- The leftovers themselves are not fixed: the test rigs still leave them, in another folder.
- Since #1006 the folder is `test-tmp` in the runner's own temp folder, no longer inside `target\`. It is still emptied before each self-hosted run.
