# owed/release-readiness/t6/04 — An unconfirmed HCS stop is reported as stopped
> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** fix-optimization
> **Blocking:** after 1.0: On a Windows seat, when both HCS stop calls fail on a VM that is still
> running, the helper reports it stopped: the harness image's lock and ACE are released and the
> row closes. The VM worker's own exclusive open still blocks a second attach. Not observed
> (terminate succeeded on every running VM measured) (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-20 — the harness-image build (PR A), its local review round 2; filed on the release-readiness arbiter's away-mode ruling the same day, not the operator's (paraphrased: keep the forced terminate, reply stopped when it fails too, and owe the classification; its code is the operator's call)

## The gap

`do_shutdown` in `crates/proxenos-hcs-helper/src/server.rs` answers the daemon's stop request. Its
`Ok` is the daemon's observed stop: on it `close_uvm`, the wall-clock arm and
`stop_after_failed_create` release the harness image's lock and the VM's ACE (invariants.md: never
before an observed VM stop). A failed `HcsShutDownComputeSystem` (or its 30 s timeout) is now
followed by `HcsTerminateComputeSystem`, waited on its operation. When that fails too, the helper
still replies `Ok` with a WARN, so the stop is unconfirmed and the image is released while the
VM may, in principle, still be running.

The review tried the strict shape first (rr-hib-16 (a), the arbiter's away-mode ruling): reply
`Err` and keep the handle when both calls fail. The next pass found that this strands for ever a
VM that stopped on its own (PID 1 exited, a reset) or was created and never started: both calls
fail on it, every retry fails the same way, `destroy` errs with the row ACTIVE, and the image stays
locked until proxd exits. Under the review-fix rules (rule F: a delta that finds our own fix ⇒
simplify) it was simplified to the shape above (rr-hib-18).

## Bounds

- The residual is only the case where the VM is still running after both calls fail.
- vmwp opens the image without write sharing, so a second VM's attach still fails while the old
  worker holds it, and the pre-start reset delete's exclusive reopen fails and leaves the file.
- Related: `owed/release-readiness/t7/11` (the wall-clock arm and an unconfirmed shutdown).

## Measured (mjolnir, 2026-10-20, the harness-image build's HCS legs)

| UVM state | `HcsShutDownComputeSystem` | `HcsTerminateComputeSystem` |
|---|---|---|
| running | `0x80070032` (not supported) | OK |
| created, never started | `0x80370105` (invalid state) | OK |
| start failed, or stopped on its own (a guest reset) | `0x80370110` (not running) | `0x80370110` |

So the graceful arm never succeeds on a running UVM: every stop is a terminate, and the guest's
data safety rests on the pre-stop flush (R1). `0x80370110` is the already-stopped result.

## Candidate fix (unverified)

Classify HCS's results: measure on mjolnir the HRESULTs `HcsShutDownComputeSystem` and
`HcsTerminateComputeSystem` return for (i) a VM that stopped on its own and (ii) a created,
never-started VM; reply `Ok` for exactly those (or for a properties query reporting `Stopped`), and
`Err` with the handle kept for anything else.
