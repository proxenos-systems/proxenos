# owed/release-readiness/t9/187 — The Linux guest refuses `timer_create`

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** later-phase
> **Blocking:** None: the one program that was seen to call it goes on without it.
> **Filed:** 2026-12-28 — found while OpenCode was looked at in the Linux guest

## The gap

The Linux guest's system-call list (`SECCOMP_ALLOWLIST`,
`crates/proxenos-agent-entrypoint/src/lib.rs`) does not hold `timer_create`. The
`timeout` command there prints "timer_create: Operation not permitted" and goes
on: in the runs of 2026-12-28 it still ended a command at its limit. The list
holds `setitimer`, `alarm` and `timerfd_create`.

## Bounds

- Not known: whether another tool needs the call, and what it does without it.
- The guests on macOS and Windows have no such list (`docs/future/0011`).
- Adding a call is a security review of its own; nothing is proposed here.
