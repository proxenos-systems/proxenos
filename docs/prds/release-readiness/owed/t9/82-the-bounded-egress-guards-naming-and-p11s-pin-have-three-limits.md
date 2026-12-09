# owed/release-readiness/t9/82 — the bounded-egress guard's naming and P11's pin have three limits

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None (the arbiter's default; not an operator ruling, and the operator may set it)
> **Filed:** 2026-11-20 — guard-tree-entry, from #868's fourth review (findings 4642141239, 4642141256 and 4642141290), on the arbiter's triage of that review; number assigned by the orchestrator

Anchors: `release-readiness/beta-2` at `33271eb7`; `ios/tools/assert-bounded-egress.sh` and
`ios/tools/test-assert-bounded-egress.sh` as of #868's head.

## The gap

Three limits in check 3 of `ios/tools/assert-bounded-egress.sh` and its harness, none changing a verdict of the guard:

- **P11's must-print line has no `PASS  ` anchor.** It matches the substring `ceremony/signing files are
  byte-unchanged vs main (`, which the "… apart from N approved transition(s)" PASS line also contains. The harness
  checks a must line with `grep -qF`, so an exact match means changing its matcher.
- **A work-tree symlink's target is read through a command substitution.** `$(readlink …)` drops trailing newlines,
  so a retarget that only adds trailing newlines reads as the base's blob and is not named as a change. The base
  note still refuses it. `readlink -n "$1" | git hash-object --stdin` hashes the exact target: measured on macOS
  with git 2.54.0, it equals the blob git records for a target ending in a newline, and the command-substitution
  read does not. GNU `readlink -n` is unmeasured.
- **The "changed in <state>" name depends on the state.** It is given only where a state reads a blob. For a
  signing path that is a directory at the base, only the commit (HEAD) reads one (a tree hash); the index and the
  work tree read `040000 -`, so for a directory base, the "changed in" name is given only for the commit (HEAD). The verdict is a refusal while any state still holds the directory base.

## Bounds

- No verdict of the guard depends on any of the three.
- The first and third are reviewer-facing only (a pin's strength, a note's wording).

## Candidate fixes

- P11: a regex or exact must line, with the harness's must check changed to match it.
- The symlink read: `readlink -n`, after measuring GNU's behaviour; a harness case that adds only a trailing newline.
- The directory naming: compare a directory state's tree where one can be read, or state the HEAD-only naming as
  the rule.
