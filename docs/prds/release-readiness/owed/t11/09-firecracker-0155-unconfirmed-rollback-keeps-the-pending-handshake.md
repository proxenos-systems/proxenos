# owed/release-readiness/t11/09 — Firecracker's future/0155 Unconfirmed create rollback keeps the sandbox's pending handshake
> **Status:** Fixed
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
> **Fixed:** PR #889, 51c40ff3 (2026-11-28) and 16402cc0 (2026-11-29) — the item's first candidate fix: create's
> future/0155 arm becomes `roll_back_failed_append`, which unregisters egress and forfeits the pending
> handshake BEFORE `close_vm`, through one `forfeit_pending_handshake` that `close_vm`'s claimed path and the
> pre-start rollback also call, with no behaviour change there; when the close fails and the entry survives it, the
> caller's error adds the other three tiers' "may still be running" words, and a VM confirmed gone keeps the
> bare audit error; deviation: the forfeit drops five maps, not the four named here (the egress refusal-notice
> map was added after the item was filed), and the caller's suffix is new (rr-k3-t11-09-plan-1). Pinned by
> `backend::firecracker::tests::an_unconfirmed_create_rollback_forfeits_the_handshake_before_its_close` (the
> close held at its gate: the five maps and the egress policy gone, a real hello refused, then the suffix, the
> ACTIVE row and the kept entry) and
> `backend::firecracker::tests::an_unconfirmed_created_append_forfeits_the_handshake_through_create` (`create`'s
> body, `create_with_placement`, with the fake VMM and an audit log that refuses only `sandbox.created` and makes the close
> Unconfirmed, after asserting the nonce is pending there; no production hook, rr-889-review1-1,
> rr-889-delta1-1), both `proxenos-sandbox`, `cfg(target_os = "linux")`,
> proved to discriminate on odin by panoptest 0.6.0-dev's `discriminate` suite, one test per run, at 16402cc0
> but for the second pin's runs, re-run at 9f80c9a8 after the local review rounds edited its kill guard and
> #889's first delta review added its premise assert,
> each first failure read in the run's `stderr.log` at its line in the spliced file: splice r2-S1
> (`692014561cf5fc89`, the forfeit after `close_vm`) `20261129-065241Z-56233-000000` MET, 1 selected / 1
> failed, at `firecracker.rs:3230` (the nonce not forfeited while the close is held); r2-S2
> (`902e086b27544c2f`, only the nonce and credentials dropped) `20261129-065332Z-65852-000000` MET, 1 / 1
> failed, at `:3227` (client files, notices and egress notices pending); r2-S3 (`759d472698874e89`, the egress
> notices left out) `20261129-065357Z-72449-000000` MET, 1 / 1 failed, at `:3237`; r2-S4
> (`c4bce145e11ba531`, the suffix's entry check inverted) `20261129-065421Z-80049-000000` MET, 1 / 1 failed, at
> `:3273` (the bare error); r2-S5 (`6ebca98b1f5e0a8f`, `create`'s arm restored to the base's inline body)
> `20261129-230001Z-4048167-000000` MET, 1 / 1 failed, at `:3518` (the nonce pending once `create` returns);
> r3-P1 (`4a40752f93a72039`, `create`'s nonce insert removed) `20261129-230117Z-4058957-000000` MET, 1 / 1
> failed, at `:3318` (the nonce not pending at the refused append);
> r2-S6 (`d5ffda25b3297151`, the egress unregister moved after `close_vm`) `20261129-065515Z-94249-000000` MET,
> 1 / 1 failed, at `:3243` (the policy registered while the close is held); controls
> `20261129-065204Z-52729-000000` (the first pin) and `20261129-225904Z-4044125-000000` (the second) VIOLATED, 1
> selected / 1 passed. The odin tree has no `.git`, so no run records a head or a dirty flag: each is tied to
> Form 1's clean head before its sync and to the file's sha256 after the apply and after the reverse. The first
> pin was first proved at 51c40ff3, before it registered egress: S1 to S4 (`f9bc9019c6348aba`,
> `56f9fb7d46338602`, `e72084d7874dc99f`, `83c6962788598caf`) `20261129-052652Z-3636988-000000`,
> `20261129-053157Z-3661188-000000`, `20261129-053241Z-3669823-000000` and `20261129-053313Z-3677435-000000`
> MET, each 1 / 1 failed; control `20261129-052608Z-3633089-000000` VIOLATED, 1 / 1 passed. Residuals: a hello
> that took the nonce before the forfeit keeps its channel (t11/10); the five-map list and the rollback order
> are repeated across tiers (t11/12).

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
