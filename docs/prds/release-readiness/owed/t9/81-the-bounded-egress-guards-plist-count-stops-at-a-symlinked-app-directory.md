# owed/release-readiness/t9/81 — the bounded-egress guard's plist search stops at a symlinked app directory

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set it)
> **Filed:** 2026-11-20 — guard-tree-entry, from #868's delta review (finding 4622966437), on the arbiter's triage of that review, carried by the operator's rr-arb12-answer-1; number assigned by the orchestrator

Anchors: `ios/tools/assert-bounded-egress.sh` as of #999, which committed the first plist under `ios/ProxenosRoot` and
changed how check 2 counts them. The item was filed against `release-readiness/beta-2` at `33271eb7`.

## The gap

Check 2 of `ios/tools/assert-bounded-egress.sh` (no App Transport Security exception) searches the project file by name,
and every plist under the app directory with a recursive grep, `grep -r … ios/ProxenosRoot --include='*.plist'`.

When `ios/ProxenosRoot` is a symlink in the work tree, macOS's grep does not descend through it, so it reads no plist
(measured on macOS in a scratch repository). The number on the check's PASS line comes from git's index since #999, so it
still counts the plist that the grep did not read.

One plist is committed there today, the Settings bundle's `Root.plist`, so the count reads 1.

A symlink at `ios/ProxenosRoot` in the work tree is refused by check 3, so such a run fails as a whole.
The gap is the work tree on a hand run. It predates #868: check 2's code came before the tree-entry change, and
#868's harness case M74 (a symlinked leading directory in the work tree alone) is where it was seen.

## Bounds

- Check 2 on its own can print PASS on such a tree with an exception in a plist that it did not read. The script still
  fails, on check 3.
- In the commit `ios/ProxenosRoot` is a directory, not a symlink.

## Candidate fixes

- Refuse a symlinked `ios/ProxenosRoot` in check 2 by name, as check 3 does for a leading directory.
- Or name the directory with a trailing slash in the grep, which makes macOS's grep follow it (measured). That changes a
  grep of this check, which is the operator's decision by name.
