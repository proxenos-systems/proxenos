# owed/release-readiness/t7/11 — The HCS wall-clock arm closes a row on an unconfirmed shutdown
> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** later-phase
> **Filed:** 2026-10-20 — the harness-image build's adversarial plan read (finding F-2), filed on the operator's D17 ruling the same day (paraphrased: file it owed; the build stops the image lock and ACE from following it)

## The gap

The Windows HCS supervisor's wall-clock arm asks the helper to shut the UVM down and ignores the
result (`crates/proxenos-sandbox/src/backend/windows_uvm_supervisor_task.rs:143`), then walks back
the sandbox's state and closes its row as `WallClockExceeded`. A failed shutdown is not an
observation: the UVM may still run while its row says terminated. CLAUDE.md's termination
invariant names `destroy()` and the native-Linux wall-clock arm as observation-based; the HCS arm
is outside its letter, so this is a coverage gap rather than a breach.

## Bounds

- Needs the helper's shutdown to fail at the wall clock (helper down, or HCS refusing).
- Reconcile at the next start shuts helper-owned survivors down before orphaning.
- The harness-image build (PR A) already keeps the image's lock and the per-VM ACE held until an
  observed stop, so a closed-but-live row cannot hand the image to a second VM.

## Candidate fix (unverified)

Keep the row ACTIVE on a failed shutdown and retry (the `destroy()` shape), WARN once.

## Fixed in code, not yet proved (2026-11-17)

Re-read at main 024850cb by the owed triage's verify lane. The item stays Owed, and its proof joins
the next mjolnir batch (the arbiter, 2026-11-17).

- **The fix:** 2bdee031 (2026-10-21), which also resolved future/0118.
  - `crates/proxenos-sandbox/src/backend/windows_uvm_supervisor_task.rs`: a failed `shutdown_uvm`
    returns `Enforcement::Unconfirmed` before any walk-back or row close.
  - The supervisor loop WARNs and retries on a backoff. That is a WARN per attempt, not once as the
    candidate said: a deviation to state at the close.
- **The pin:** `backend::native_windows_vm::tests::an_unconfirmed_hcs_wall_clock_stop_keeps_the_sandbox_active`
  (`native_windows_vm.rs`, from :4031).
  - It covers three failures: a refusal, a close without a reply and a connect failure. Each keeps
    the row ACTIVE with its entry, attribution, nonce, egress and image lock, and records no
    terminal event. A confirmed retry then releases the sandbox once (`WallClockExceeded`).
  - It is `#[cfg(target_os = "windows")]`, so it runs in CI's Windows lane and on a Windows seat,
    and never on mac-dev or odin. No splice has been run against it.
- **The proposed splice:** the wall-clock arm ignores the helper's error instead of returning
  `Unconfirmed`. The predicted first failure is the fake helper's 20 s wait for a retry request
  (`hold_next`, "the supervisor must retry an unconfirmed stop", :4053). A timeout-shaped first
  failure, so it is read with that in mind.
