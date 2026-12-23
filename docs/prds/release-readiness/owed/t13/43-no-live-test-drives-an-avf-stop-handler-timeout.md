# owed/release-readiness/t13/43 — No live test drives an AVF stop-handler timeout end to end

> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** None: Nothing. The stop-timeout chain is pinned piece by piece and no test joins
> the pieces. Whether any guest can hold the stop past the 12 s budget is unmeasured, so the test
> may not be buildable at all (rr-owed-bulk-1117-1).
> **Filed:** 2026-11-02 — #796's commit 6, the operator's ruling rr-avf-port-s3-13 (residual plus an owed item); number assigned by proxenos-cf

## The gap

No test drives a real AVF stop whose handler does not answer inside `STOP_BUDGET` (12 s, shared with
the dispatch; `stop_vm_classified`, `crates/proxenos-sandbox/src/backend/native_macos_vm.rs`). The
live pin nearest it, `a_stop_whose_handle_is_dropped_unsettled_is_observed_and_released`, calls
`request_stop`, drops the handle and returns a synthetic `Err`: it proves the row stays active and the
VM is released, but no timeout fires.

## What is pinned piecewise

- `AvfError::HandlerTimedOut` is sent: `stop_classification_table` in `crates/proxenos-avf/src/pins.rs`,
  red under `sent-handler-timeout-false` (T13i's `splices/BATCH.md` rows 21 and 131).
- `classify_stop_error` keeps that: `classify_stop_error_table`, by its "handler timed out" row. No
  splice has turned that row red.
- A sent failure stores the hint: `record_destroy_stop_table` (row 56).
- A set hint closes the row `Killed { 9 }`: `a_destroys_sent_stop_labels_the_vm_it_then_stops_killed`
  (row 87). The rig scripts `destroy_signalled`.
- A dispatch returning after its timeout labels the stop the wall clock's:
  `a_dispatch_returning_after_its_timeout_labels_the_stopped_vm_the_wall_clocks` (row 86). That is the
  dispatch half, and the rig scripts `late_sent`.
- The destroy's record (`owed/release-readiness/t11/06`), from the stop on: `record_destroy_stop_table`
  and `a_late_destroy_dispatch_leaves_the_destroys_record`. Nothing pins that `destroy()` gives its
  record to `stop_vm_async`, or that this passes it on.

Nothing joins them: `stop_vm_classified`'s `Err(_) => classify_stop_error(AvfError::HandlerTimedOut)` arm
is reached by no test, hermetic or live.

## What the test would be

Live, under `PROXENOS_LIVE_AVF_TESTS`, with a guest fixture that refuses to stop inside the budget:

1. Create a sandbox over the fixture and wait for the handshake.
2. Call `destroy`, and let the 12 s budget lapse with the handler unanswered. `destroy` returns the
   unconfirmed error, the row stays ACTIVE and `destroy_signalled` is set.
3. Let the fixture stop. The supervisor observes `Stopped` and closes the row `Killed { 9 }`. The event is
   `sandbox.destroyed`, with that destroy's capability and reason.
4. Settle to the descriptor and `proxenos-vm-console-*` thread baseline, with no crash report.

A wall-clock variant reads `WallClockExceeded` at step 3. A splice on the timer arm then proves the test
discriminates.

## The fixture is the open part

Unmeasured: whether any guest can hold `stopWithCompletionHandler:`'s answer past the budget at all. The
SDK header (`VZVirtualMachine.h`) calls that stop "a destructive operation" that "stops the virtual machine
without giving the guest a chance to stop cleanly", so the guest may have no say in it. If no guest can, the
ruling's fixture does not exist, and the choice between a seam in the handler's path and leaving this as a
stated residual goes back to the operator.
