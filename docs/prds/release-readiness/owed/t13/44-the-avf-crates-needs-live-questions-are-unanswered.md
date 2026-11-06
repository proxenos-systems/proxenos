# owed/release-readiness/t13/44 — The AVF crate's `needs live` questions are unanswered

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Filed:** 2026-11-02 — #796's commit 6, ruling rr-avf-port-s3-15; number assigned by proxenos-cf

## The gap

S1's security pass over `crates/proxenos-avf` listed behaviours only a live run can settle, and S2's kickoff asked that each be answered or filed. One was answered: console EOF after a real stop, by `twenty_cycles_leave_no_descriptor_thread_or_crash_report`. No record answers these eight, so this item files them.

1. Whether a guest can produce a -1 descriptor by connecting and closing at once, and whether that close can race between `fileDescriptor` and the `dup`. The arm keeps its once-per-listener WARN until this is measured (ruled in S2's kickoff); a race, if one exists, is raised for a ruling.
2. Whether stop can throw. Try a stop racing a guest poweroff. The catch stays assumed until then.
3. Whether `settled`'s single `state()` read sees `Stopped` in that race. The vendor polled up to 10 s; a read of `Stopping` returns the error.
4. `removeSocketListenerForPort:` after the VM stopped, and a `Listener` outliving its `Vm`.
5. Releasing a still-running VM: a failed stop, then drop.
6. A long-lived stream on a dup'd descriptor after the connection object goes.
7. `FD_CLOEXEC` on the framework's own connection descriptor (`fcntl(raw, F_GETFD)` in the delegate). If it is unset, a concurrent spawn can inherit the descriptor.
8. Dropping an `Arc<Vm>` on a blocking thread. No record establishes whether a live run has dropped the LAST reference there.

## What the test would be

Each is a short live probe under `PROXENOS_LIVE_AVF_TESTS`, kept as a pin where its answer is a claim the code relies on. A wrong answer on 1 or 7 is a finding of its own, not just a measurement.
