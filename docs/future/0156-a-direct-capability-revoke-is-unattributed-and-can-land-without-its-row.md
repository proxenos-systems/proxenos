# future/0156 — A direct capability revoke is unattributed and can land without its row

> **Status:** Resolved
> **Resolved:** release-readiness T13e (2026-10-29) — attribution fixed; the atomicity half an accepted
> residual (rr-audit-attribution-7, confirmed by the operator); docs/prds/release-readiness/README.md,
> the T13e close texts.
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

## As built (release-readiness/T13, 2026-10-29)

**Attribution, fixed.** `CapabilityEngineImpl::revoke` names the requestor on
every `capability.revoked` row: `actor_user` is the revoked root's owner, read
from the row its `get_capability` pre-check already loads (outside the seal
lock; a row's owner never changes), and `actor_session` is the session argument
it used to ignore. No signature changed (arbiter ruling
rr-audit-attribution-3, 2026-10-29, the operator's pick of the fetch). The
owner is the requestor on every path that reaches it:
- `handle_revoke_capability` answers `not_found` unless the caller owns the
  capability, and passes the caller's session.
- `revoke_after_failed_create` revokes pre-issues minted for the launch's user
  and bound to its session, and passes that session.
- An attenuated child inherits its parent's owner.

`revoke_session_capabilities` adds `actor_user` (each root's owner) beside the
`actor_session` it already wrote. Pinned by
`a_revoke_rows_carry_the_owner_and_the_revoking_session`,
`a_session_close_rows_carry_the_owner_and_the_session` (capabilities
integration) and the IPC door's row in `capability_lifecycle_through_ipc`
(daemon integration).

**Atomicity, an accepted residual.** The order stays as it was: mark the
subtree revoked, then append its rows. A transaction that commits both or
neither was chosen first (rr-audit-attribution-4), then reversed on a corrected
premise (rr-audit-attribution-7: the arbiter's ruling while the operator was
away, confirmed by the operator on 2026-10-29). Under an audit-store fault
that transaction would leave the capability LIVE, which is the un-mark this
entry's fix was meant to avoid. So a revoke always takes effect, and the
revocation bump fires on the committed mark (owed/release-readiness/t13/04's
pin `a_failed_revoked_append_still_moves_the_generation`, unchanged).

A row whose append fails is logged at ERROR, naming the capability. The
remaining rows of the cascade are still appended, and the first error is
returned. Pinned by `a_failed_row_does_not_skip_the_rest_of_the_cascade`.

Residual: a revocation is unrecorded only under an audit-store fault, and the
ERROR log names it. No repair path re-appends a lost row. A session close's
failed walk moves the revocation generation before the mark, by
owed/release-readiness/t13/04's pinned order: a spurious re-check, never a
missed one.
