# future/0155 — A create that fails after registration leaves a running sandbox

> **Status:** Resolved
> **Resolved:** release-readiness T13e (2026-10-29) — the AVF and HCS arms, each pin proved
> to discriminate (docs/prds/release-readiness/README.md, the T13e close texts); native Linux
> and Firecracker at T7a (2026-10-12).
> **Kind:** defect
> **Severity:** minor
> **Blocking:** **Gate RELEASE** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). The native-Linux and Firecracker
> arms are fixed (T7a, 2026-10-12), and the AVF and HCS arms (release-readiness T13,
> 2026-10-29; HCS's rollback shipped with #701, `8dcdca26`); see the as-builts at the end. Residuals of the fixed arms: a rollback that closes the
> row itself leaves no audit trace (no audit change, ruled 2026-10-12; it reopens on
> future/0087's triggers: the first multi-user seat, or any audit consumer outside the
> operator's seats), while one the
> supervisor wins, or an Unconfirmed one it later observes, leaves a
> `sandbox.unexpected_termination` with no `sandbox.created`; and an
> Unconfirmed rollback stop leaves a live sandbox with an ACTIVE row, no `sandbox.created` and
> no egress policy until its supervisor observes or its wall clock stops it.
> **Trigger:** a create-path atomicity pass, or a report of an unlisted
> running sandbox after an audit-store fault.
> **Related:** [future/0073](0073-session-bound-network-policy-outlives-nothing.md),
> [future/0156](0156-a-direct-capability-revoke-is-unattributed-and-can-land-without-its-row.md),
> `docs/prds/gortyn/phase-5-code-security-review.md` (U2),
> `crates/proxenos-kernel/src/recipe_launch.rs` (`revoke_after_failed_create`).

## The shape

On all four backends the `sandboxes` row and the active entry are inserted,
the egress policy is registered (with the recipe's `SshDial` id and a fresh
stream cap) and the supervisor is spawned before `sandbox.created` is
appended with `?`. Native Linux and HCS register before they spawn; AVF and
Firecracker spawn first. The supervisor-before-append order dates from
foundation/4.4a (`1d5a9e35`), the egress entry from v1.0/phase-3
(`a85f9245`, the Linux wiring); gortyn/phase-5 only added the `SshDial` id to
the entry that leaks.

## The fix it wants

Handle the append's error arm in each backend: unregister the egress entry,
then run the same stop/cleanup path `destroy()` uses under the per-sandbox
`ExitGate`, so the supervisor-vs-destroy ownership claim holds and the row
closes on an observation. Moving the append before registration instead
would record a created row for a sandbox that may still fail to start. A red
run needs a Linux devbox: the privileged create tests cfg-out on macOS.

## As-built: native Linux and Firecracker (release-readiness T7a, 2026-10-12)

Each backend's gated close moved out of `destroy()` into one private method
(`NativeLinuxBackend::close_with_stop`, `FirecrackerBackend::close_vm`);
`destroy()` calls it and then appends `sandbox.destroyed` as before.
`create`'s append-error arm unregisters the egress entry, runs that close with
the production stop (Dead ⇒ `Killed { 9 }`; Unaddressable, an outcome only
native Linux has ⇒ since 2026-10-29 the row stays ACTIVE with its entry,
`owed/release-readiness/t11/07`, and `Orphaned` before;
Unconfirmed ⇒ the row stays ACTIVE with one WARN naming the id; a row write
that fails after the stop was observed leaves the sandbox stopped, its pid
and state released, and the row ACTIVE until the next start's reconcile
orphans it, with the same WARN), appends no
audit event itself, and returns the original audit error (on native Linux since
2026-10-29, with a suffix naming the sandbox while its entry survives,
t11/07), so `recipe_launch` still
revokes its pre-issues. Firecracker keeps its identity check before claiming
and its reap outside the gate. Ruling P3 (arbiter, operator `away`) is listed
for the operator's veto. The operator ruled on 2026-10-12 that a rollback
leaves no audit trace for now: it reopens on future/0087's triggers. Two paths do leave one, from the supervisor rather than the rollback:
a sandbox whose init exits between the supervisor's spawn and the refused
append (the supervisor wins the gate; the close reads no entry), and an
Unconfirmed rollback whose sandbox the supervisor later observes die (or
Firecracker's "VMM already reaped" arm). Each appends
`sandbox.unexpected_termination` for a sandbox with no `sandbox.created`.
Since 2026-10-29 (`owed/release-readiness/t11/07`) a native-Linux
Unaddressable rollback is a third: its kept entry is closed later by the
supervisor or the wall-clock arm (`sandbox.unexpected_termination`) or by an
operator destroy (`sandbox.destroyed`), again with no `sandbox.created`.
On native Linux the arm's body is `roll_back_failed_append` (2026-10-29, #773):
before the stop it unregisters the egress entry and forfeits the pending
handshake (nonce and credentials), so a hello after that cannot complete; a
hello that took the nonce earlier keeps its channel
(`owed/release-readiness/t11/10`). The AVF and HCS arms still owed here
should forfeit the same way, before their stop.

Pinned by `firecracker::a_failed_created_append_tears_the_sandbox_down`
(hermetic fake VMM: `Err`, VMM dead and reaped, row closed,
`assert_torn_down`, no leaked tasks, no `sandbox.*` terminal event) and
`native_linux::a_failed_created_append_tears_the_container_down` (live
container on odin). Both use an `AuditLog` that refuses only
`sandbox.created`. Proved to discriminate on odin by hand splice: the rollback
call dropped ⇒ each red.

## As-built: AVF (release-readiness T13, 2026-10-29)

`destroy()`'s gated close moved into `NativeMacOsVmBackend::close_vm_with`
(the T7a shape; `destroy()` calls it with the production `stop_vm_async`, then
appends `sandbox.destroyed` as before). `create`'s bare `?` became
`roll_back_failed_append` (arbiter-relayed operator ruling
rr-audit-attribution-2, 2026-10-29). Before any stop it unregisters the egress
policy and forfeits the pending handshake, then runs that close and returns
the original audit error, appending nothing.

This tier holds four pending maps per sandbox, and the forfeit drops all four:
the nonce, credentials, client files and notices. All three post-hello
deliveries are forfeited with the nonce; the container tier holds only the
first two.

How the stop maps:
- **An observed stop:** the row closes `Killed { 9 }`, and the entry, the
  supervisor and the accept loops go.
- **A failed or timed-out `stop()`:** this is not an observation, so it claims
  nothing. The row and entry stay ACTIVE for the supervisor, the wall clock
  and destroy, and the caller's error says the sandbox may still be running.
  Egress is already unregistered and the handshake forfeited, but
  unregistering refuses only NEW connections. An egress tunnel spliced in the
  window between the egress registration and the refused append stays open,
  and so do the VM's control, egress, inference and agent accept loops, until
  one of the supervisor, the wall clock or destroy observes the stop.
- **An observed stop whose row write then fails** (two faults: the audit log
  refuses the append, then the sandbox store refuses the row write):
  the close has already released the entry, so the row stays ACTIVE with no
  entry until the next start's reconcile, and the caller reads the bare audit
  error. This is the T7a twins' shape, unchanged.

The T7a residuals carry over unchanged: no audit trace for a rollback that
closes the row, and a `sandbox.unexpected_termination` with no
`sandbox.created` when the supervisor wins or later observes an Unconfirmed
one.

Pinned live (`PROXENOS_LIVE_AVF_TESTS`, a signed test binary) in
`native_macos_vm::tests`:
- `a_failed_created_append_stops_the_vm_and_releases_its_egress`: `create` with
  an audit log refusing only `sandbox.created`, against a real VM;
- `the_create_rollback_forfeits_the_handshake_before_its_stop`: the stop seam
  records the four maps at the stop;
- `an_unconfirmed_create_rollback_keeps_the_vm_for_its_supervisor`.

## As-built: HCS (release-readiness T13, 2026-10-29)

The rollback itself shipped with #701 (`8dcdca26`, 2026-10-21): on a refused
`sandbox.created` the append-error arm unregistered egress, ran `close_uvm`
(`destroy()`'s gated close: flush, shutdown, release only on the helper's
confirmation) and returned the original audit error. It had no pin and no
forfeit. T13 extracts the arm into `NativeWindowsVmBackend::roll_back_failed_append`
(native Linux's shape) and adds `forfeit_pending_handshake` before the close
(arbiter-relayed operator ruling rr-audit-attribution-2, 2026-10-29). The
forfeit drops the nonce and the credentials, the two pending maps this tier
fills; client files and notices are never filled on HCS. When the close is
unconfirmed, the caller's error now says the sandbox may still be running.

How the stop maps:
- **A confirmed shutdown:** the row closes `Killed { 9 }`, and the entry, the
  harness image's lock and ACE, the supervisor and the accept loops go.
- **A shutdown the helper does not confirm:** it claims nothing. The row and
  entry stay ACTIVE, and egress is already unregistered and the handshake
  forfeited. This tier's supervisor is wall-clock-only: there is no
  spontaneous-exit arm (`windows_uvm_supervisor_task.rs`). So the row stays
  ACTIVE until the wall clock closes it, an explicit destroy, or the next
  start's reconcile. As on AVF, unregistering egress refuses only new
  connections: an egress tunnel spliced before the refused append, and the
  UVM's control, egress and inference accept loops (this tier has no agent
  door), stay up until then.

The T7a residuals carry over unchanged.

Pinned hermetically (cfg(windows), CI's Windows lane and mjolnir) in
`native_windows_vm::tests`, on a seeded live entry with a helper that parks
the shutdown:
- `a_confirmed_create_rollback_closes_the_row_and_releases_egress`;
- `an_unconfirmed_create_rollback_forfeits_the_handshake_before_its_shutdown`:
  both maps were empty when the helper was asked to stop.

A confirmed shutdown whose row write then fails leaves the row ACTIVE with no
entry until the next start's reconcile, as on AVF.

A hermetic `create` cannot reach the append, because the HvSocket bind needs a
real compute system. So `create`'s call into the rollback has no pin; it is
`owed/release-readiness/t13/30`.
