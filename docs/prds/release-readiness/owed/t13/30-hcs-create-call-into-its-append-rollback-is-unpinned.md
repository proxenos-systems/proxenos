# owed/release-readiness/t13/30 — HCS create's call into its append rollback is unpinned

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** None: Nothing today: `create` calls its rollback
> (`crates/proxenos-sandbox/src/backend/native_windows_vm.rs:1085`). The cost is a later
> regression there going unnoticed on the HCS tier, which only a live test on the Windows seat
> could catch (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-29 — #788's `/review` (high, fable), its finding at `native_windows_vm.rs:1076`; number reserved by proxenos-cf

## The gap

future/0155's HCS arm is `NativeWindowsVmBackend::roll_back_failed_append`. Its two pins
(`a_confirmed_create_rollback_closes_the_row_and_releases_egress`,
`an_unconfirmed_create_rollback_forfeits_the_handshake_before_its_shutdown`) drive that
method on a seeded live entry. They never call `create`. So nothing pins `create`'s own call
into the rollback, on its refused `sandbox.created` append (`native_windows_vm.rs` ~1075).

A regression to a bare `?` there would bring back future/0155's defect on HCS. That defect
is a UVM left running, with its harness image locked, until the wall clock. All tests would
stay green.

The AVF twin pins the same call live (`a_failed_created_append_stops_the_vm_and_releases_its_egress`,
proved by splice A1).

## Bounds

- **It needs a code change that drops the call.** Today the call is there (a code read; #701's arm,
  extracted at T13e).
- **No hermetic pin can reach it.** `create`'s HvSocket bind needs a real compute system
  (`WSAEADDRNOTAVAIL` on a fake `VmId`), so a hermetic `create` stops before the append.
- **CI cannot run it.** The Windows lane has no HCS.

## Candidate fixes (unverified)

- **A live HCS integration test.** Gate it on `PROXENOS_RUN_WINDOWS_HCS_TESTS`, the live HCS
  harness's gate. It runs `create` with an audit log that refuses only `sandbox.created`, against
  the real helper and guest image on mjolnir, and asserts `Err`, the row closed (or ACTIVE with
  the "may still be running" message), and egress released. Prove it with the A1-shaped splice.
- **A seam ahead of the bind,** letting a hermetic `create` reach the append with a fake
  listener. That is a larger change to a backend with no second implementer.

## Update (2026-11-03, the #786 review's F8)

F8 proposed one shared rollback helper (`roll_back_failed_append` /
`forfeit_pending_handshake`) across AVF and HCS. The operator ruled no change
(rr-main-findings-1 Q1): the copies diverged on purpose in #796 (AVF's is
generic over a `stop` closure with a three-way `Closed`; HCS's and
native-Linux's are not), and each reaches backend-specific state. Whoever fixes
this item, or `owed/release-readiness/t13/42` on the AVF twin, reconsiders
sharing then.
