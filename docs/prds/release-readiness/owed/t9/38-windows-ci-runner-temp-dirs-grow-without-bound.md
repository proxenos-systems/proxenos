# owed/release-readiness/t9/38 — the Windows CI runner's temp folder grows without bound

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Blocking:** Undetermined (the arbiter's default; not an operator ruling, and the operator may
> set it) until a leftover is reproduced on Windows and its cause named. The product question is
> open: whether a real proxd on Windows leaves anything behind.
> **Filed:** 2026-11-16 — rr-docs-lane-f, from the arbiter's read-only inspection of saga on
> 2026-11-15 and the operator's rulings rr-saga-stopgap-1 and rr-t9-38-timing-1; number assigned
> by proxenos-cf

*Severity medium is the filer's proposal; the severity is the operator's call, pending.*

Anchors: origin/main `79b62f7e`.

## The gap

On 2026-11-15 the `windows` lane failed on two PRs at its own free-disk check: saga's `C:` had
fallen 1 GB under the 60 GB floor, which `docs/build/self-hosted-ci-runner-windows.md` §"Known
limits" names as the only backstop ("No disk eviction timer"; the sweep timer is a homelab-iac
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

**The cause is not established.** The arbiter's hypothesis, unverified: Windows refuses to delete
a folder while a file in it is open, `tempfile::TempDir`'s drop ignores that error, and a test's
store is still open when its folder drops (the `-shm`/`-wal` files fit a store open at drop). If so,
only tests leave the folders behind; whether a real proxd on Windows leaves anything behind is the
open product question.

## The operator's choices (2026-11-15)

No stopgap (no scheduled cleanup on saga, no CI-side change) while the cause is tracked and
investigated (rr-saga-stopgap-1). One small investigator session this week reproduces a leftover on
a Windows machine and reports the cause and a proposed fix; the fix is a separate decision
(rr-t9-38-timing-1).

## What is owed

The cause, reproduced on Windows; then a fix that leaves no folder behind on every exit path,
proved to discriminate on a Windows run; and the product question answered.

## Related

- `docs/build/self-hosted-ci-runner-windows.md` §"Known limits" (no disk eviction timer).
- `docs/build/self-hosted-ci-runner.md` (the Linux runner's note: a test killed by a signal leaves
  its `TempDir` behind).
- `owed/release-readiness/t9/40`: a test rig that leaves a proxd running after a panic; not shown
  to cause this growth.
