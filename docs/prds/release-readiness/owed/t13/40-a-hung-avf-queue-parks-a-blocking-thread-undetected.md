# owed/release-readiness/t13/40 — A hung AVF queue parks a blocking thread undetected

> **Status:** Owed
> **Kind:** limitation
> **Owed-because:** cost
> **Blocking:** after 1.0: If Apple's VM queue ever hangs, a Mac user's create or drop parks a
> daemon worker thread with no log line, metric or audit row naming it, and a late stop can be
> labelled the guest's. No live run has shown a hung queue (slowest read measured 23 µs)
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-11-01 — the option-D port (#796, S2 commit 3), ruled by rr-avf-port-s1-1 and rr-avf-port-s1-7; number reserved by proxenos-cf

## The gap

`proxenos-avf`'s `Vm::state`, `request_stop`, `listen` and `drop` each block the calling thread for one
round trip on the VM's serial queue (`dispatch_sync`). The sandbox backend keeps them off the tokio
workers: the supervisor's poll reads `state()` through `SerialReads` (one in-flight `spawn_blocking` per
sandbox; an abandoned read is the next read's answer, `vm_supervisor_task.rs`), and the stop's dispatch
runs on `spawn_blocking` under the shared 12 s budget (`stop_vm_classified`, `native_macos_vm.rs`).

If the framework's queue hangs, nothing detects it:

- **The poll parks one blocking thread per hung VM** for as long as the queue is stuck, by design
  (s1-1's bound). The wall clock still fires and each retry's stop dispatch parks one more blocking thread
  (one per attempt, on the 10 s doubling to 300 s backoff). Two round trips still run on tokio WORKERS,
  unbounded: the listener installs in `create` (`spawn_blocking(vm.listen(..)).await` has no budget, so a
  create parks with its CID, nonce, pending maps and drainer registered), and every `Listener` or `Vm` drop
  that is not on a blocking thread — the aborted accept loops, `create`'s failure returns and
  `close_vm_with`'s `drop(active)` — each a `dispatch_sync` on the worker that drops it. No metric, log line
  or audit row says "this VM's queue has not answered in N seconds".
- **A late dispatch can mislabel the daemon's own stop as the guest's.** A stop whose dispatch did not
  return within the budget is `DispatchTimedOut` (`sent` false). If the block returns `Ok` afterwards,
  `late_upgrade` sets the attempt's flag — the supervisor's `late_sent`, or `destroy()`'s
  `ExitGate::destroy_signalled` hint (#796's third delta, finding 1) — which the supervisor loads at each close
  (`exit_reason`). The window: the block runs (the queue un-stuck), the VM force-stops, and the poll's
  read behind it on the same queue returns `Stopped`; if the supervisor's load of `late_sent` at that close
  runs before the late task's store (the store follows the block's return through a `JoinHandle` on a
  tokio task; since #796's fourth delta it takes the cleanup mutex first, `store_under_gate`, so it is serialized
  after a close that is already queued or holding — a FIFO mutex — where before it could land during the close
  ahead of the load: the window is not closed, and the odds shift toward the close, i.e. toward the mislabel; the
  invariant's "stored under the mutex" is what that buys, at that cost), the row
  closes `Graceful` though the daemon's stop — the wall clock's or destroy's — caused it. Ruled
  acceptable in s1-7: `sent` means dispatched only. Hermetic pins script the flag, so the wiring from
  `spawn` (one `late_sent` shared by `stop_vm_classified` and the loop) is pinned by no test: it takes a
  hung queue to drive live. The same standing for `stop_vm_classified`'s own arm that routes a real
  `Refused { Stopped }` through `classify_stop_error` into the loop (the table pins the map, the rig pins
  the loop's arm with a scripted answer; the wiring between them takes a guest that stops itself inside the
  guard's window).
  **Note (2026-12-22):** since PR #1028 the same late store also carries the destroy's capability and reason
  (`mark_late_destroy_signalled`, `native_macos_vm.rs`). When it lands after the supervisor's close, both are
  lost with the hint, and the event is `sandbox.unexpected_termination`.
- **A caller dropped mid-dispatch records nothing.** A destroy future cancelled while its dispatch is on the
  blocking thread orphans it: the stop goes out, no `late_upgrade` is spawned, and a later `Stopped` reads
  `Graceful` (`stop_vm_classified`'s doc).

## Bounds

- **It takes a hung framework queue.** No live run has shown one; every `state()` round trip measured by
  `twenty_cycles_leave_no_descriptor_thread_or_crash_report` (200 reads per run) is milliseconds. The
  slowest read of the first run under the mac-dev lock is the measurement S3's T13i record attaches here.
  **Note (2026-11-02):** that measurement: slowest `Vm::state()` 23 µs over 200 reads, on a healthy queue
  (`results/transcripts/T13i/evidence/s2-live-pins-commit3.log`, 2026-11-01 00:52:57–00:53:26 PDT, the T13i record). So
  microseconds, where the sentence above says milliseconds; it measures no hung queue.
- **The mislabel needs the stop to dispatch late AND the guest to stop in that window;** the row closes
  either way (an observation is an observation), only its reason differs.
- **The blocking pool is bounded** (tokio's default 512), so parked threads are a slow exhaustion, not a
  crash; a daemon with hundreds of hung VMs has a bigger problem.

## Candidate fixes (unverified)

- **A queue-health instrument:** record the age of the in-flight read in `SerialReads` and WARN once
  when it passes a stated bound (seconds, measured), with the sandbox id. Cheap; names the condition
  without changing the bound.
- **A `dispatch_sync` with a deadline** in the crate (`dispatch_group_wait` or a semaphore with a timeout
  around the block), returning `DispatchTimedOut` to every caller, so no thread parks indefinitely. Costs
  a `Vm` that may still be released on its queue later (the OnQueue ownership rule), and changes the
  crate's API contract.
- **Bound `create`'s listener installs** the way the stop is bounded (#796's third delta, finding 5): each
  `vm.listen(..)` round trip under `timeout_at` on a shared budget, the join handle parked in a task of its own,
  a timeout returning the typed `avf_listener_install` failure and running `rollback_started_vm`. Bounds the
  caller's wait and audits `sandbox.create_failed`; un-hangs nothing — the rollback's own stop then times out on
  the same queue, the started VM survives until proxd exits, and the blocking thread stays parked. A hermetic
  pin needs a hang seam the current `fail_listener_install_for_tests` (which substitutes the answer after the
  await) does not give. Ruled owed here, not fixed in the round (rr-avf-port-s2-8).
- **Close the mislabel window:** make the late upgrade reclassify a row closed `Graceful` in the window
  (an audit correction, not a rewrite). Design question; a new audit shape is normative.
