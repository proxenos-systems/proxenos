# owed/release-readiness/t11/18 — The record of a failed create names no user, session or task

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** Gate RELEASE (operator, 2026-12-27; rr-failed-create-names-1): before the first public release. It was after 1.0 while it was a part of `t7/28` (rr-container-tier-1).
> **Filed:** 2026-12-27 — `owed/release-readiness/t7/28`, which closed with the Linux container (ADR 0039)

## The gap

A create that is allowed and then fails while its VM is being set up leaves a
`sandbox.create_failed` audit entry. The Firecracker, macOS and Windows backends build it with
`build_event(payload, None, None, None, None)` (`audit_create_failed`), so it names no user, no
session and no task. `sandbox.created` names the user, the session and, if there is one, the task,
and `docs/architecture/invariants.md` requires a requestor on every consequential entry, so this
breaks a written rule. Read in the code, not run.

## Bounds

- The entry does carry the capability that allowed the create, and that capability's row names its
  owner and the session that issued it.
- Audit entries are never changed, so an entry written before the fix stays without the names.
- After a recipe launch, the entries of the grants that it revokes name the failed create.

## Candidate fix

Hand the owner, the session and the task to `audit_create_failed` in the three backends. The pin is
a create that fails on each, and it asserts the entry, its reason and the three names. No audit kind
and no reason is added.
