# owed/release-readiness/t9/146 — The disclosure scan rules a line ok when a tracked repository-relative path into the Claude folder sits beside a non-relative one

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None
> **Filed:** 2026-12-20 — #975's Fable review (finding 1, pre-existing), owed by the operator's pick; number assigned by the orchestrator

## The gap

The P4-path class's `tracked-path` rule (`judge_line`, `scripts/check-disclosure.py`)
collects a line's repository-relative Claude-folder paths with `CLAUDE_REL` and
rules the line ok when each is tracked. `CLAUDE_REL`'s lookbehind skips a path
after `~`, `/` or a word character, so a home-relative path to a session
transcript beside a tracked path is not collected, and the line is ok: `staged`,
`range` and `post` do not list it. Such a transcript's folder name can carry the
account name, and `HOME_OR_SCRATCH` does not match a path that starts with a tilde.

A probe at #975's head (0a010710): both paths on one line, `M ok - P4-path
tracked-path`; the home-relative path alone, `M stop advisory`. origin/main's
scanner and class file (1bdf8ae8) give the same two verdicts.

## Bounds

- Older than #975: `CLAUDE_REL` and the rule's ok test are unchanged by it.
- A line with the home-relative path alone is still a stop, listed by every
  check; only the mixed line passes.
- An absolute home or scratch path is still a real hit (`HOME_OR_SCRATCH`).

## Candidate fix

A line holding a non-relative Claude-folder path is never ruled ok by the
tracked-path rule; the fix decides stop or real hit. It changes the hand-written
scanner's matching, so its plan asks the operator's approval first (CLAUDE.md,
"Code conventions"). `check-disclosure.py --test` gains the mixed line's case
and a control.
