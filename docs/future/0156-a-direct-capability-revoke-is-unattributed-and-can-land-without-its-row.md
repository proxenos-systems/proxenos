# future/0156 — A direct capability revoke is unattributed and can land without its row

> **Status:** Open
> **Kind:** defect
> **Severity:** minor
> **Blocking:** **Gate RELEASE** of the release-readiness PRD
> (docs/prds/release-readiness/README.md, hoisted 2026-10-06).
> `CapabilityEngineImpl::revoke` takes the revoking session but ignores it: each
> `capability.revoked` row it writes carries no actor at all
> (`build_event(payload, None, None, None, None)`), against "every consequential
> audit event carries a requestor". It also commits the revocation
> (`mark_descendants_revoked`) BEFORE it appends the rows, so an append that
> fails leaves the capability revoked with no `capability.revoked` row, and a
> later session close skips it as already revoked. The session-close path
> (`revoke_session_capabilities`) attributes its rows to the session. Both
> shapes predate gortyn/phase-5; its security review's U2 made them matter a
> little more, because a failed recipe create's pre-issues are now revoked
> through `revoke` (unattributed) rather than at session close (attributed).
> **Trigger:** any consumer that attributes revocations (the app's Grants
> pane, an evidence validator), or the next change to the engine's revoke.
> **Related:** [future/0040](0040-typed-requestor-and-delegation-attribution.md),
> [future/0150](0150-grant-denied-rows-carry-no-actor-sandbox.md),
> [future/0155](0155-a-create-that-fails-after-registration-leaves-a-running-sandbox.md),
> `docs/prds/gortyn/phase-5-code-security-review.md` (the light pass).

## The fix it wants

Thread `actor_session` (and the owner, fetched or passed) into the rows'
`build_event`, and append each row inside the store transaction that marks
the revocation, or re-read and re-append on failure, so a revocation and
its row land together. Both touch every revoke, the owner's
`RevokeCapability` door included, so each needs its own proof that the
attributed and the atomic shapes discriminate.
