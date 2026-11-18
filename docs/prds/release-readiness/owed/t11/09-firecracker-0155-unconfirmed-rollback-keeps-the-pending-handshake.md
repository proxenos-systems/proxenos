# owed/release-readiness/t11/09 — Firecracker's future/0155 Unconfirmed create rollback keeps the sandbox's pending handshake
> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** later-phase
> **Blocking:** Gate RELEASE (T13, future/0155's rollback on the Firecracker arm): On Firecracker
> alone, a VM whose create was reported failed (the append failed and the kill was not confirmed)
> can still complete its handshake and be sent its credential and SSH client frames. It has no
> egress and its grants are revoked, so the reach is narrow; the other three backends forfeit the
> pending handshake at the rollback, which leaves only the short window t11/10 states
> (rr-owed-gates-1117-1).
> **Filed:** 2026-10-29 — PR #773's `/review high fable` (run 40939116507, finding at native_linux.rs:1419) raised it for native Linux, fixed there; this is the Firecracker twin, out of #773's scope; arbiter ruling rr-t11-07-6; number claimed by proxenos-cf

## The gap

`FirecrackerBackend::create` rolls back through `close_vm` when its
`sandbox.created` append fails (future/0155, the arm that follows the append
in `create`). On an Unconfirmed stop, `close_vm` claims nothing. The sandbox
stays ACTIVE with its entry, for its supervisor and wall clock. `create`
returns the audit error, and `recipe_launch` revokes its pre-issued grants.

The VM's pending handshake state is left in the control host's maps:
- the nonce (`pending_nonces`);
- the credentials (`pending_credentials`);
- the SSH client files (`pending_client_files`);
- the refusal-notice slot (`pending_notices`).

So a guest whose create was reported failed can still complete its
handshake. It is then sent its `CredentialEnv` and `SshClientFiles` frames,
and the channel is exposed to `exec_in`.

#773 closed the same shape on native Linux. Its future/0155 rollback
(`roll_back_failed_append`) drops the pending nonce and credentials, the two
maps the container tier uses, BEFORE the stop. Dropping them after the stop
would leave the stop's ≤5 s observation window open to a hello (#773's
delta review).

## Bounds

- Reaching it needs two faults at once:
  - the `sandbox.created` append fails;
  - the VMM's death is not observed within the destroy bound.
- The guest stays confined throughout. Its egress policy is unregistered
  before the close.
- Credential resolution at the handshake goes through
  `use_handle_from_sandbox`, which re-validates the handle's authorizing
  capability. Whether `recipe_launch`'s revocation covers that capability is
  assumed, not checked here.
- A handshake that completed before the append failed is unaffected. That
  window is on every future/0155 path.

## Candidate fixes

- In `create`'s future/0155 arm, drop the VM's four pending maps before
  `close_vm` runs. That is native Linux's shape, extended to the two VM-only
  maps.
- Or record the residual in future/0155's as-built.
