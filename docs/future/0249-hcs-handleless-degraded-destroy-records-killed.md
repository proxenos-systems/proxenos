# future/0249 — An HCS degraded row with no VM handle is destroyed as `Killed` without a stop

> **Status:** Open
> **Kind:** defect
> **Severity:** medium
> **Blocking:** the phase-8 Windows-parity / HCS successor (the release-readiness
> coordinator's ledger, 2026-10-13).
> **First flagged:** release-readiness 0141 B plan review round 2 (Codex GPT-6,
> read-only), 2026-10-13; confirmed by read and filed by the rr-0141b builder.
> **Owner:** the release-readiness coordinator
> **Related:** `future/0118` (the wall-clock supervisors' ignored stop result —
> a different arm), `future/0250` (the durable harness-folder lease, which would
> trust a terminal row), `docs/architecture/invariants.md` §Sandboxing (the
> observation-based `TerminationReason`).

## What happens

At startup the Windows HCS backend keeps a degraded row — malformed or with no
handle — as a survivor with `vm_id: None`
(`crates/proxenos-sandbox/src/backend/native_windows_vm.rs` ~:1140-1156). A
later `destroy` of that survivor skips the helper call when `vm_id` is `None`,
then writes `TerminationReason::Killed { signal: 9 }` anyway (~:1021-1031).
Nothing was stopped and nothing was observed.

That contradicts the sandboxing invariant that a terminal reason is an
observation, and in particular that an unaddressable target is recorded as
`Orphaned`, never `Killed` (`invariants.md` §Sandboxing, the native-Linux
**Unaddressable** arm, ~:1245-1246; CLAUDE.md's checklist: "unaddressable destroy
is `Orphaned`, never `Killed`").

## Why it matters

Every reader of a terminal row trusts `Killed` as "proxd saw it die". Today that
is the audit trail and the operator's sandbox list. A row closed this way while
the UVM is in fact still running (a helper-owned UVM survives a daemon restart)
reads as dead. B-lite's per-daemon harness-folder map does not consult such a
row (its map starts empty after a restart), but `future/0250`'s durable lease
would, and would hand the folder to a second sandbox.

## The fix, in outline

Record `Orphaned` (reconcile's `backend_unreachable` meaning) when `vm_id` is
`None`, with one WARN naming the id and "no stop issued", matching the native
Linux Unaddressable arm. Pin it with a table test over the degraded survivor's
two shapes (malformed, handleless). The behaviour proof needs mjolnir.
