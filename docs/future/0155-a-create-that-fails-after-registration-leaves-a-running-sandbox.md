# future/0155 — A create that fails after registration leaves a running sandbox

> **Status:** Open
> **Kind:** defect
> **Severity:** minor
> **Blocking:** **Gate RELEASE** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06). Every backend's
> `create` registers the sandbox's egress entry and starts its supervisor (in
> either order) BEFORE the fallible `sandbox.created` audit append, and on that
> append's error returns `Err` with no unregister and no teardown: the sandbox
> keeps running, its `sandboxes` row stays active, no `sandbox.created` row
> exists, and the caller never learns its id. Since gortyn/5.3 (its security
> review's U2) `recipe_launch` revokes its pre-issues on a failed create, so a
> recipe launch's orphan holds no live `NetworkPolicy` or `SshDial`; a raw
> create's orphan still holds the caller's. A persistent audit fault fails
> closed anyway (every capability check appends first); only a transient one
> opens the gap.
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
