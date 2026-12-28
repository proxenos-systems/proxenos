# owed/release-readiness/t7/28 — The Linux container tier never writes `sandbox.create_failed`

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** After 1.0 (operator, 2026-12-23).
> **Filed:** 2026-12-23 — the libcontainer 0.7.0 bump (`owed/release-readiness/t7/03`), found while reading what a failed create records; number assigned by the orchestrator
> **Fixed:** e05ac1bcb42b19b21cad10c457a4f9bdc2c60142 (2026-12-27) — shipped
> crates/proxenos-sandbox/src/registry_impl.rs::HOST_NATIVE_KIND; deviation by removal, not by a
> fix: the Linux container and libcontainer are gone (ADR 0039), and what this item says of the
> entry of the other backends, that it names no user, session or task, is
> owed/release-readiness/t11/18 now; pin none the code that had the fault is gone, so nothing is
> left that a test could reach; run none; applies when always

## The gap

A create that fails after its request was accepted is meant to leave a `sandbox.create_failed` audit entry (`docs/foundation/phase-4-sandboxing-substrate.md`, the audit table; `docs/architecture/invariants.md`, the reason list). The Firecracker, macOS and Windows backends write it. `native_linux.rs` never builds that payload, so on the Linux container tier no such entry exists, whatever failed.

The reasons `libcontainer_create` and `libcontainer_start` stand in `invariants.md` and in the comment of `proto/audit_events.proto`, and no code writes them. This comes from reading the code; it was not run.

## Bounds

- What is left today: the caller gets an error, and proxd's log one warning, `internal sandbox error`, with the cause (or, under the AppArmor restriction, a warning of its own). A recipe launch also revokes the grants it made, and those entries name the failed create.
- After a failure inside libcontainer no `sandboxes` row remains. What is missing is the record of the attempt.
- The entry of the other three backends names no user, session or task: each builds it with `build_event(payload, None, None, None, None)`, while `sandbox.created` names all three. It does carry the authorizing capability. Read, not run. `invariants.md` wants a requestor on every consequential entry.
- A request refused as malformed writes no entry on any tier, by design (`validate_guest_mount_paths`).
- The tier is off unless the owner turns it on.

## Candidate fix

Write the entry in `NativeLinuxBackend::create` where the create is rolled back, with the reasons that are already listed, and with the owner, the session and the task. The same change gives those three to the entry of the other three backends. The pin is a create that fails for a missing base image, and it asserts the entry, its reason and the requestor. No audit kind and no reason is added.
