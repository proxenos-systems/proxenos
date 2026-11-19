# owed/release-readiness/t9/56 — the bounded-egress guard reads a guarded path through a symlink

> **Status:** Fixed
> **Kind:** hardening
> **Owed-because:** second-opinion
> **Blocking:** Gate RELEASE — the arbiter's default: a hole in the guard that the signing-file approval rule rests on, and the public release widens who can open a pull request
> **Filed:** 2026-11-17 — rr-relay-inputs, from the cross-model review of #862 (its finding 9), on the arbiter's ruling rr-862-triage-1; number assigned by proxenos-cf
> **Fixed:** #868 (19ba420b, 4ee79db4) (2026-11-18) — `ios/tools/assert-bounded-egress.sh` check 3 judges each of the nine signing paths by its tree entry, mode and blob, in the commit (HEAD), the index and the work tree (by lstat, never through a link, the path's own or a leading directory's; the executable bit as git records it, the owner's), and judges an approved entry's cited commit by its tree entry too: a symlink, a symlinked leading directory in the work tree, a mode change, a gitlink or directory, or an unmerged index entry is refused by name, so is a signing path that is not a regular file at the base, and an unapproved blob or a missing entry gets a note naming its state (rr-guard-tree-entry-1; the leading directory, the base and the owner's bit from #868's first review, rr-868-r1-triage-1). Pinned by the harness's M64 to M75 (`ios/tools/test-assert-bounded-egress.sh`): a symlink and a mode change in all three states (M64, M65) and in each state alone (M66 to M71), a cited commit holding the approved blob as a symlink (M72), a gitlink staged over the file (M73), a symlinked leading directory in the work tree alone (M74), and a symlink committed at a signing path on the base (M75). Proved to discriminate through the `bounded-egress-table` panoptest suite (rr-guard-tree-entry-suite-1): `20261118-213011Z-63017-000000` VIOLATED at 33271eb7 plus 19ba420b's harness cases and suite entry, with the guard unchanged, as a patch of sha256 d4d7b517… (the old guard: M64 to M73 MISS, each with the guard exiting 0; the other 77 lines ok; M0 reports all 19 check-3 cases missed), and `20261118-225744Z-62616-000000` MET at 19ba420b (87 ok, M0 all 19); then `20261118-235001Z-50337-000000` VIOLATED at 3b7c0651 plus the harness's M74 and M75, with the guard unchanged (M74 MISS with the guard exiting 0; M75 MISS with the guard exiting 1 for another reason, the work tree's symlink; the other 87 lines ok), and `20261119-002742Z-38469-000000` MET at 4ee79db4 (89 lines ok, M0 all 21). Read, not pinned: the unmerged-index form of the not-a-regular-file refusal; the owner's-bit read (a hand measurement on macOS: a 0755 file under an ACL that denies this user execute reads 100644 by `test -x`, and 100755 by the new read and in git's index), with the stated limit that a mount marking every file executable makes a hand run refuse every signing file; and the stop on a failing git in the entry helpers (checked by hand with a stand-in `git` failing only the base's `ls-tree`, then only `ls-files -s`: exit 1 at check 3, no check-3 PASS). The run-1 prediction listed the case lines, not the guard's notes the harness echoes under each MISS, and the new cases print in table order, between M46 and M47. M73's prediction rests on a plain-git measurement in a throwaway scratch repository.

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
