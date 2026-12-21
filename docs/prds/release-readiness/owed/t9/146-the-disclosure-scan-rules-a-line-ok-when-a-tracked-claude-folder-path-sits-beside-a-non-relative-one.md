# owed/release-readiness/t9/146 — The disclosure scan rules a line ok when a tracked repository-relative path into the Claude folder sits beside a non-relative one

> **Status:** Accepted
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None
> **Filed:** 2026-12-20 — #975's Fable review (finding 1, pre-existing), owed by the operator's pick; number assigned by the orchestrator
> **Accepted:** the `tracked-path` rule's description in `scripts/check-disclosure.py` — the operator's decision, 2026-12-21 (rr-parser-by-name-1): the gap is documented there, and the scanner's matching stays as it is

## The gap

The `tracked-path` rule of the P4-path class (`scripts/check-disclosure.py`) collects a line's
repository-relative Claude-folder paths with `CLAUDE_REL` and rules the line ok when each is
tracked. `CLAUDE_REL`'s lookbehind skips a path after `~`, `/` or a word character, so a
home-relative path to a session transcript beside a tracked path is not collected; its folder name
can carry the account name. The line is then ruled ok. When the home-relative path holds no uuid (a
folder, or a file not named by a session id), `staged`, `range` and `post` do not list it. When the
file is named by its session uuid, P2-uuid lists the line as JUDGE: since #975 it is listed, never
refused; on origin/main it was a real hit.

A probe at #975's head (0a010710), and with origin/main's scanner and class file (1bdf8ae8): both
paths on one line, `M ok - P4-path tracked-path` on both; the home-relative path alone,
`M stop advisory` on both; both paths with a uuid-named transcript, `M ok - P4-path` and
`M judge advisory P2-uuid` at the head, `M ok - P4-path` and `M stop real P2-uuid` on origin/main.

## Bounds

- Older than #975 for a line with no uuid. For a uuid-named transcript, #975 turned a refusal into
  a JUDGE line: the uuid change it makes on purpose.
- A line with the home-relative path alone is still a stop, listed by every
  check; only the mixed line passes.
- An absolute home or scratch path is still a real hit (`HOME_OR_SCRATCH`, which does not match a
  path that starts with a tilde).

## Candidate fix

Not taken (rr-parser-by-name-1).

A line holding a non-relative Claude-folder path is never ruled ok by the
tracked-path rule; the fix decides stop or real hit. It changes the hand-written
scanner's matching, so its plan asks the operator's approval first (CLAUDE.md,
"Code conventions"). `check-disclosure.py --test` gains the mixed line's case
and a control.
