# future/0128 — an idle pre-handshake connection holds graceful shutdown for the full drain

> **Status:** Open
> **Kind:** defect
> **Severity:** minor
> **Blocking:** Not blocking. The drain timeout is the backstop, so shutdown always completes and no state is lost; the cost is that a single connection which never sends its first frame delays every `proxd` stop by the full drain window (30 s measured), which an operator feels most on a restart.
> **First flagged:** gortyn/4.4, 2026-09-20 — observed by a build session when `shutdown_and_open_audit` timed out against a rig connection that never handshakes, and REPRODUCED in the independent correctness review of PR #348 the same day.
> **Owner:** founder

## What was measured

`crates/proxenos-kernel/src/dispatch/mod.rs:190` awaits a connection's first
handshake frame without a shutdown-cancellation arm. A connection that opens
and then sends nothing therefore keeps its dispatch task alive through the
whole graceful drain.

Reproduced on a disposable memory-backend daemon with exactly one idle
connection (macOS, `0.26.0`). From the transcript in
`.claude/codex-348-idle-shutdown.log` (session-local, not committed):

```
23:09:38.844723Z  INFO proxd: shutdown requested
23:10:08.846539Z  WARN proxd: drain timeout; aborting remaining tasks
23:10:08.850568Z  INFO proxd: shutdown complete
```

30.002 s from the shutdown request to the drain timeout, then a clean exit.
The daemon does stop, and it reports why.

## Why it is filed rather than fixed

It is outside the door-admission change that surfaced it, and the fix is a
change to the shared dispatch loop that every plane uses — the kind of edit
that wants its own measurement of what else awaits on that path, not a
drive-by during a milestone close.

## The shape of a fix

Give the pre-handshake read a shutdown arm, so a connection with no first
frame is dropped when the drain begins instead of at its end. The care is in
the ordering: the arm must not drop a connection whose frame has already
arrived but is not yet parsed, and the drain timeout must stay as the
backstop for anything else that fails to finish.

## Triggers

- A restart policy where a 30 s stop is a real cost (a supervised unit with a
  short restart interval; a seat that restarts proxd in a loop).
- Any work that touches the dispatch handshake path for another reason —
  fold this in rather than measuring the same loop twice.
