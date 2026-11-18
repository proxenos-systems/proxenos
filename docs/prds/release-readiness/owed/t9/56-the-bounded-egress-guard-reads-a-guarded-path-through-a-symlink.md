# owed/release-readiness/t9/56 — the bounded-egress guard reads a guarded path through a symlink

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** second-opinion
> **Blocking:** Gate RELEASE — the arbiter's default: a hole in the guard that the signing-file approval rule rests on, and the public release widens who can open a pull request
> **Filed:** 2026-11-17 — rr-relay-inputs, from the cross-model review of #862 (its finding 9), on the arbiter's ruling rr-862-triage-1; number assigned by proxenos-cf

Anchors: `release-readiness/beta-2` at `9fafe50d`; `ios/tools/assert-bounded-egress.sh` as of
#862's head.

## The gap

Check 3 of `ios/tools/assert-bounded-egress.sh` passes a change to one of the nine ceremony and
signing files only as a listed, exact transition: the file's blob at the merge base, its blob now,
and a commit that holds the new blob. It reads "its blob now" from the WORK TREE: a `[ -f "$f" ]`
test, then `git hash-object "$f"`. Both follow a symlink. So a guarded path committed as a
symlink to a file holding an approved blob's bytes passes, although git records a symlink blob
(mode 120000) at that path, not the approved file.

The check came in `49d11d24` (2026-10-29, rr-t9-23-2), merged to beta-2 in #775. It predates
#862, whose three new entries are exact and were checked blob for blob.

## The fix, proposed

Compare each guarded path's TREE entry, mode and blob, not its work-tree bytes: `git ls-tree` at
HEAD for a committed tree, and the index entry for a dirty one. A symlink or any mode change on a
guarded path refuses by name. The harness `ios/tools/test-assert-bounded-egress.sh` gains a case
for each, proved to fail before the fix.
