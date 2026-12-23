# owed/release-readiness/t7/35 — many captured execs at once have no limit together

> **Status:** Owed
> **Kind:** limitation
> **Severity:** low
> **Owed-because:** second-opinion
> **Blocking:** After 1.0 (the operator's pick of 2026-12-23).
> **Filed:** 2026-12-23 — the review of PR #1049; number assigned by the orchestrator

## The gap

proxd keeps up to one IPC frame less 64 KiB of an exec's captured output (`owed/release-readiness/t7/33`). That limit is for
each exec. Nothing limits their sum: `ControlHost::exec_in` (`crates/proxenos-sandbox/src/backend/control_host.rs`) takes any
number of execs at once, in one sandbox or in many. A hundred that all print without end hold about 1.7 GB of kept output in
proxd, and the memory behind it can be a few times as much.

A recipe's setup command is one of them. Its report is cut to 48 KiB only after the command has ended, so while it runs it
can hold a full frame too. A session may have 256 launches running as jobs.

## Bounds

- By reading, not run.
- Who can bring it about: a client with a `SandboxExec` capability, or one that may launch recipes. A program in a sandbox can
  fill the output of an exec that somebody else started; it cannot start one from outside.
- Each launch has a sandbox of its own, which costs far more memory than its output. Many execs in one sandbox do not.
- Before PR #1049 a single exec had no limit at all.

## Candidate fix

One budget for all captured output of a proxd, from which each exec takes what it keeps, with a small amount that every exec
always gets. Or a limit on the number of captured execs that run at once, with a typed refusal. For setup commands alone: hand
the capture their 48 KiB from the start.
