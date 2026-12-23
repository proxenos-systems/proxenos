# owed/release-readiness/t13/213 — a start that fails after the log is up leaves no reason in proxd.log

> **Status:** Owed
> **Kind:** hardening
> **Severity:** low
> **Owed-because:** fix-optimization
> **Blocking:** After 1.0.
> **Filed:** 2026-12-23 — the third review of PR #1030, findings 1 and 6; number assigned by the orchestrator

## The gap

With `--log-file`, proxd keeps the error that ends it in `proxd.last-error.log` (t13/208). `main` hands the error to
that file and to stderr, and not to the log. The case meant here is a start that fails after the log is up, on a
listener that cannot be bound for one: `proxd.log` then just ends. The last-error file holds one error only: a second,
different one replaces the first, and then the first reason is nowhere.

## Bounds

- By reading, not run.
- A running daemon that stops itself logs an ERROR first, so its reason is in the log.
- Under launchd a failing start is tried again, mostly with the same error, so the last-error file mostly still says it.

## Candidate fix

`keep_last_error` in `crates/proxenos-daemon/src/log_file.rs` also logs the error: the one that ends the daemon, not the
one that kept the log from opening, which has its own warning. A test: a real proxd with a bad
`ssh_agent_forward_seat`, which is refused after the log is up, has the reason in both files.

In the same change: `LogFile::with_files` is generic over a return value that neither of its two callers uses. The
parameter can go.
