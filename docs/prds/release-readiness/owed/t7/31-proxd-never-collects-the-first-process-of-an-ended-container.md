# owed/release-readiness/t7/31 — proxd never collects the first process of an ended container

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** After 1.0 (operator, 2026-12-23).
> **Filed:** 2026-12-23 — the libcontainer 0.7.0 bump (`owed/release-readiness/t7/03`), measured while a review finding of PR #1041 was fixed; number assigned by the orchestrator
> **Fixed:** e05ac1bcb42b19b21cad10c457a4f9bdc2c60142 (2026-12-27) — shipped
> crates/proxenos-sandbox/src/registry_impl.rs::HOST_NATIVE_KIND; deviation by removal, not by a
> fix: the Linux container and libcontainer are gone (ADR 0039); pin none the code that had the
> fault is gone, so nothing is left that a test could reach; run none; applies when always

## The gap

The first process of a container on the Linux container tier is proxd's own child, and nothing in proxd waits for it. So each container that ends leaves a zombie, one entry in the process table, until proxd stops. The process's exit status could be read, and is not used: the audit entry of an exit that nobody asked for carries `exit_code = -1`, and its reason is `graceful` also when the program failed.

**Measured** on native Linux, 2026-12-23, at 1294ec3021524fa6f308de5674f0008c95fbdb4c, with the test process in the place of proxd: the killed first process stayed a zombie, with the same start time and with the test process as its parent, until the test process ended. A `waitid(P_PID)` that looks and does not collect returned "killed, signal 9".

**Not measured:** a container that ran. The process measured was refused before its start. A started one is the same process, so the same is expected of it. `waitid(P_PIDFD)`, the form that the supervisor's text named until PR #1041, was not run either.

## Bounds

- Only the Linux container tier, which is off unless the owner turns it on.
- A zombie holds no memory, no file and no CPU time. A restart of proxd clears them all.
- `docs/future/0088` made the wait for a death see a zombie as dead, so a destroy is not slowed by it. It does not collect the process.
- The kill by pid of a container that create refuses rests on nobody collecting the process before that kill. A fix must keep that.

## Candidate fix

Collect the process where its end is observed: in the supervisor when its pidfd reports the exit, and in the paths that kill a container themselves. Then use the status: the exit code for the audit entry, and the signal for the reason. That changes what `invariants.md` says of `TerminationReason`, so it needs the operator's words.

The pin is a container whose program exits with 3: no zombie is left, and the entry carries 3.
