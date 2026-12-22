# owed/release-readiness/t9/97 — the pre-push address check skips a range with no base, messages included

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None by the arbiter's default; the operator may set it
> **Filed:** 2026-11-26 — the tooling lane, from #882's second local review round; number assigned
> by the orchestrator

## The gap

The pre-push hook's address lane (`.githooks/pre-push` at 48e9c2d7) checks each pushed range: the
diff for a private or denylisted address literal, then the message of each of the push's own
commits. When a range has no base to diff against, it prints "SKIPPED the address check" and moves
to the next range, before the message loop. So that push's commit messages are not read either. A
range has no base when the pushed ref is new and no merge-base with `origin/main` is found: an
unfetched or missing `origin/main`, or an unrelated history.

#882 made the range that changes no file still read its messages; the no-base case was on main
before it and is unchanged there.

Added 2026-12-22, from the check of old review findings (#956, finding 1): the same hook's refusals (the
address check, for the diff and for commit messages, the Windows cross-check, the evidence check, the
launchd tripwire and the AVF suite) offer `--no-verify` as a way out. That flag skips every check in the
hook, not only the one that failed.

## What closes it

A push whose range has no base still has the messages of its own commits read, or is blocked
with a message that says why, and a pre-push table row pins it.

The hook's refusals say what to fix and no longer offer `--no-verify`.
