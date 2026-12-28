# owed/release-readiness/t11/18 — The record of a failed create names no user, session or task

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** Gate RELEASE (operator, 2026-12-27; rr-failed-create-names-1): before the first public release. It was after 1.0 while it was a part of `t7/28` (rr-container-tier-1).
> **Filed:** 2026-12-27 — `owed/release-readiness/t7/28`, which closed with the Linux container (ADR 0039)
> **Fixed:** ffc19bad95cec1ff37028d63ee70d67c554f843d (2026-12-27) — shipped
> crates/proxenos-sandbox/src/backend/mod.rs::CreateActor; deviation none; pin
> proxenos-sandbox::a_failed_creates_entry_names_who_asked; run
> 20261228-062847Z-17726-000000 MET 0/1; applies when always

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

Shipped so. Each pin fails with the old line put back. On macOS and on Windows it is
`a_failed_creates_entry_names_who_asked`, which needs no VM (`20261228-062847Z-17726-000000` and
`20261228-064120Z-15480-000000`). On Linux it is
`a_vmm_that_never_answers_fails_the_create_at_the_deadline` (`20261228-064014Z-227834-000000`),
which also fails with only the task left out (`20261228-064021Z-229086-000000`).
