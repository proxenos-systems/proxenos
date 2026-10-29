# future/0155 — A create that fails after registration leaves a running sandbox

> **Status:** Open
> **Kind:** defect
> **Severity:** minor
> **Blocking:** **Gate RELEASE** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). The native-Linux and Firecracker
> arms are fixed (T7a, 2026-10-12; see the as-built at the end). Still open, owner the
> release-readiness coordinator: the AVF (`native_macos_vm.rs`) and HCS
> (`native_windows_vm.rs`) arms, which append `sandbox.created` with `?` after spawning the
> supervisor and registering egress. Residuals of the fixed arms: a rollback that closes the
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
