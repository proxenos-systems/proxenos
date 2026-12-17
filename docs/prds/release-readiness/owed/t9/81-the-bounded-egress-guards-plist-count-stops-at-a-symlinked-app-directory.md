# owed/release-readiness/t9/81 — the bounded-egress guard's plist count stops at a symlinked app directory

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set it)
> **Filed:** 2026-11-20 — guard-tree-entry, from #868's delta review (finding 4622966437), on the arbiter's triage of that review, carried by the operator's rr-arb12-answer-1; number assigned by the orchestrator

Anchors: `release-readiness/beta-2` at `33271eb7`; `ios/tools/assert-bounded-egress.sh` as of #868's head.

## The gap

Check 2 of `ios/tools/assert-bounded-egress.sh` (no App Transport Security exception) has two arms that read
`ios/ProxenosRoot`:
- the plist count, `find ios/ProxenosRoot -name '*.plist'`, run without `-H` or `-L`;
- the recursive grep, `grep -r … ios/ProxenosRoot --include='*.plist'`.

When `ios/ProxenosRoot` is a symlink in the work tree, `find` starts AT the link and does not descend through
it, so it counts no plists (measured in the harness's fixture).

Today no plist is committed under `ios/ProxenosRoot`, so the count reads 0.

A symlink at `ios/ProxenosRoot` in the work tree is refused by check 3.
The gap is the work tree on a hand run. It predates #868: check 2's code came before the tree-entry change, and
#868's harness case M74 (a symlinked leading directory in the work tree alone) is where it was seen.

## Bounds

- Check 2's verdict is not affected today: the pbxproj arm is the whole check while no plist is committed.
- At `33271eb7` and at `2fc11131`, `ios/ProxenosRoot` is a directory in the tree, not a symlink.

## Candidate fixes

- Refuse a symlinked `ios/ProxenosRoot` in check 2 by name, as check 3 does for a leading directory.
- Or `find -H` (follow the named root only).
