# owed/release-readiness/t11/04 — the Firecracker pidfd probe does not exercise `pidfd_send_signal` or a pidfd's readability
> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Filed:** 2026-10-26 — PR #762's docs-commit pre-check; operator ruling rr-t11-01-6 (X7, 2026-10-26); widened by #762's delta review (run 40390160077, finding 5; arbiter ruling rr-t11-01-9 D5); number claimed by proxenos-cf
> **Fixed:** PR #988 (2026-12-21) — shipped crates/proxenos-sandbox/src/backend/host_posture.rs::vmm_pidfd, which also sends SIGURG to proxd itself through the pidfd, so a host that blocks pidfd_send_signal gets no micro-VM tier, with the call named; deviation the pidfd's readability is not checked (rr-linux-sandbox-plan-2): that call is epoll_ctl, which tokio itself needs, so a host that blocks it cannot run proxd; pin crates/proxenos-sandbox::the_pidfd_probes_name_the_blocked_call, run 20261222-011257Z-3467878-000000 MET 0/1 for its pidfd_send_signal row, while its waitid row, probed before this change, has no splice of its own; applies when proxd offers the Firecracker tier

## The gap

The rule this touches is CLAUDE.md §Sandboxing: "A host missing a probed
prerequisite refuses create typed (`unavailable` + the fix), named in the
startup posture line".

Firecracker `destroy` signals the VMM with `pidfd_send_signal` and observes
its death through the pidfd's readability (`owed/release-readiness/t11/01`).
The startup probe, `probe_pidfd` in
`crates/proxenos-sandbox/src/backend/firecracker.rs`, checks
`pidfd_open(getpid(), PIDFD_NONBLOCK)` and a non-reaping `waitid(P_PIDFD)`,
but neither `pidfd_send_signal` nor the pidfd's readability (destroy watches
it through tokio's `AsyncFd`, i.e. `epoll_ctl` on the pidfd). A host whose
seccomp profile blocks only one of those passes the probe, so the posture
line offers the micro-VM tier, and then every `destroy` fails to signal or to
observe, waits out `DESTROY_KILL_BOUND` (or fails at once to register the
watch) and returns the unconfirmed `Err`.

## Bounds

- Fail-safe: an unconfirmed destroy claims nothing, so the row stays ACTIVE
  and the entry and its pidfd are kept for the retry (invariants.md
  §Sandboxing, the Firecracker reap split).
- The VMM still dies at its wall-clock: that arm kills the process group with
  `killpg`, which needs no pidfd, and the supervisor then records the exit.
- The gap is the missing posture-line reason and a destroy that cannot
  succeed on such a host. A profile that allows `pidfd_open` and `waitid` but
  blocks `pidfd_send_signal`, or `epoll_ctl` on a pidfd, has not been seen;
  none has been looked for.

## Candidate fixes

- Extend `probe_pidfd` to send a harmless signal through the pidfd it opens
  on proxd itself (one with no effect on proxd, or the null signal if the
  binding admits it), and to register that pidfd for readability the way
  destroy does, so the tier is absent with a named reason.
- Or leave the probe as it is and state the residual in the posture-line
  docs; smaller, but it leaves the posture-line half of the rule open.
