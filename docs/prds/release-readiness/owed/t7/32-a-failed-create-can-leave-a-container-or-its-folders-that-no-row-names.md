# owed/release-readiness/t7/32 — A failed create can leave a container, or its folders, that no row names

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** After 1.0 (operator, 2026-12-23).
> **Filed:** 2026-12-23 — the libcontainer 0.7.0 bump (`owed/release-readiness/t7/03`), the second review of PR #1041; number assigned by the orchestrator
> **Fixed:** e05ac1bcb42b19b21cad10c457a4f9bdc2c60142 (2026-12-27) — shipped
> crates/proxenos-sandbox/src/registry_impl.rs::HOST_NATIVE_KIND; deviation by removal, not by a
> fix: the Linux container and libcontainer are gone (ADR 0039); pin none the code that had the
> fault is gone, so nothing is left that a test could reach; run none; applies when always

## The gap

On the Linux container tier the `sandboxes` row is written after the container has started. When a create fails before that, proxd kills the container's first process and removes its folders. In four cases something can stay, and no row names it, so neither a destroy nor the next start of proxd finds it. All four were read in the code, not run.

1. **The start fails, and the process is not seen to die within 5 s,** on a failing disk for example. SIGKILL has been sent to proxd's own child, so the process runs none of its program any more and ends when the kernel lets it. `discard_container` still removes its state and `create` its folders, so nothing confirms the end later.
2. **The row cannot be written, and proxd has no free file descriptor at that moment.** The container runs by then. That path of `create` loads the container's state again and kills through libcontainer, and it ignores both results. Both need a file descriptor, so no signal is sent. The container runs on without a supervisor, which means without its time limit. Its memory, CPU and task limits hold. This is older than PR #1041.
3. **proxd has no free file descriptor for more than 5 s.** A refused container's process is killed, but the one attempt to remove its state fails. Its folders stay, and in root mode its cgroup.
4. **libcontainer's `build()` fails in that same state.** Its own cleanup stops the process only by removing its cgroup, and with either cgroup driver that needs a file descriptor. So the process can stay.

What a client reads: `internal error` in cases 1, 2 and 4, or the AppArmor advice on a host with that restriction. In case 1 proxd's log names the process and the sandbox. In case 2 nothing says that the container still runs.

## Bounds

- Only the Linux container tier, which is off unless the owner turns it on. The other tiers write their row in another way and were not looked at for this.
- Each case needs a proxd that is in trouble at one short moment. A sandbox cannot bring that about by itself.
- On `main` before PR #1041 a failed start sent no kill at all.

## Candidate fix

- For case 2: `start_container` hands the container object back, and the failed insert goes through `discard_container`, which kills by pid and needs no file descriptor.
- For cases 1, 3 and 4: at start, look for state folders that no row names, and stop and remove what they describe. That is a new mechanism with a rule of its own: it must not touch a container of another proxd.
- Tell the client when a process may be left. That needs a variant of `SandboxError` that reaches it.

The pins: a failed insert with no free file descriptor leaves no process, and a state folder without a row is gone after a start.
