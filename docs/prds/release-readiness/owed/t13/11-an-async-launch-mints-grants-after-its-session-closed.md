# owed/release-readiness/t13/11 — an async launch mints live grants after its session closed

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Filed:** 2026-10-20 — release-readiness exec-lifecycle builder (the adversarial plan read for t13/03, finding 9; confirmed by the coordinator's read-only verifier at `main` 3ccd586d); filed on the operator's ruling the same day (paraphrased: file it now, Gate RELEASE, fix it in a later session with a separate builder, not in t13/03's PR)

## Shipped (the item stays Owed)

2de60827, 5446a721 and the docs commit after them on `release-readiness/t13-11-async-launch-session` (2026-10-29) — the capability engine seals a session in `revoke_session_capabilities` before its `list_by_session` snapshot (a daemon-wide `tokio::sync::RwLock` over a set of sealed ids, write side), and `issue`, `issue_from_template` and `attenuate` (`instantiate_session_capabilities` mints through `issue_from_template`) hold the read side across the seal check, the store insert and the `capability.issued`/`capability.attenuated` row, refusing the existing `CapabilityError::NotAuthorized` (wire `permission_denied`) when the binding is a sealed session or `issued_by` is one, so each mint either landed before the snapshot and is revoked by the cascade or is refused, with no re-sweep (candidate (i)); and the async launch door registers its job's `ExecStop`, which `JobRegistry::drop_session` (teardown step 8a, before the revoke) fires with `ClientDisconnected` on running jobs, so a setup command or ready wait in flight ends as the sync door's does since t13/03 (a signal-only slice of candidate (ii); the create is never aborted); no new audit kind, `capability.denied` reason, tag or code; deviations: the refusal reuses `NotAuthorized` rather than a new variant (arbiter ruling rr-t13-11-1 Q2 (a): `CapabilityError` is spelled in the foundation/phase-2 spec), the sealed set is never pruned (rr-t13-11-1 Q3 (a); owed/release-readiness/t13/17), and invariants.md's async-jobs bullet plus a new §Capabilities bullet and CLAUDE.md checklist line state the seal (operator ruling rr-t13-11-2 (a)); pinned by `session_seal_table.rs` (the 18-row per-path refusal table, `sealing_an_empty_session_still_refuses_its_mints`, and the four `*_holds_the_seal_off_until_its_row` tests, which park a mint inside its audit row and assert the session's revoke cannot finish until it lands), `session_seal_proptest.rs` (mints racing closes on a multi-thread runtime), the wire tests `an_async_launch_mints_nothing_after_its_client_is_gone` (the window above: the job past its `RecipeManage` check, parked at its first pre-issue, the client gone, the session closed; released, the mint is refused, nothing bound to the session is live, no sandbox is created) and `an_async_launch_setup_command_stops_when_its_client_is_gone`, and the unit test `drop_session_stops_only_its_running_jobs`, each red under a hand splice (no seal insert: all seven engine tests and the window test; the lock released after the check in `issue`, `issue_from_template` or `attenuate`: that path's hold test, and for `issue` the proptest too; `issue` releasing it after the insert, before its row: its hold test; no `issued_by` arm: the table; `drop_session` firing no stop: the unit and setup-stop tests; the door handing its job a fresh stop: the setup-stop test; stops fired on finished jobs too: the unit test); measured (rr-t13-11-4) on this Mac (Apple M5 Max, macOS 27.2, APFS), a file-backed SQLite store in a tempdir with the real audit log, release build, `session_seal_measure.rs`, three runs: a mint alone holds the lock p50 164-179 µs, p99 939-956 µs, max 1.05-1.07 ms; under 8 concurrent minters p99 16.8-17.4 ms, max 68-157 ms; the longest mint that started while a close was pending took 128-246 ms (p99 68-85 ms), and the same loaded workload with the lock spliced out (three runs of the instrument before its one-minter phase was added) showed 130-355 ms (p99 38-68 ms), so at that load the new-mint stall is not separable from SQLite's single-writer contention; a close (wait, seal, revoke of 7 grants) took max 125-195 ms with the lock against 56-95 ms without; residuals: a close waits for every mint in flight daemon-wide and, the lock being write-preferring, every new mint in every session waits behind a pending close (bounded by the longest mint hold above); a close mid-create leaves a running sandbox with no live authority (future/0073's accepted state for the sync door), destroyable from a later owner session by a code read (`handle_sandbox_destroy`: owner load plus that session's seeded `SandboxLifecycle`), not pinned here; a cascade that stops at a root's error still leaves later mints refused, the stopped roots live being owed/release-readiness/t13/15's; a shutdown abort still skips the teardown (owed/release-readiness/t13/10).

## The gap

A recipe launch submitted through the async door (`SubmitLaunchRecipe`, tag
92) keeps running after its client disconnects, and the grants it issues
after the session's revocation stay live, presented by the sandbox under the
dead session's id.

- **The job outlives the session.** `handle_submit_launch_recipe` runs the
  launch in a bare `tokio::spawn` and drops the `JoinHandle`
  (`crates/proxenos-kernel/src/dispatch/jobs.rs` ~137-148).
  `JobRegistry::drop_session` removes only the bookkeeping
  (`crates/proxenos-kernel/src/jobs.rs` ~216-222). The comments saying a
  launch's products "are session-bound and cascade with the session anyway"
  (`jobs.rs` ~17-19, `dispatch/mod.rs` ~364-369) do not hold for grants
  issued after the cascade ran.
- **Revocation is a one-time snapshot.** `revoke_session_capabilities` reads
  `list_by_session` once, at entry
  (`crates/proxenos-capabilities/src/engine.rs` ~524). `issue` (~243-256)
  never checks that the session is still open, and `check` tests status,
  expiry and the binding, where `check_binding` compares ids only (~777-789);
  nothing asks whether the bound session is live.
- **The launch's pre-issues can land after that snapshot**, each bound to the
  session (`crates/proxenos-kernel/src/recipe_launch.rs`): lifecycle ~372-377,
  network policy ~386-388, SSH dial ~412-416, agent ~435-439, agent forward
  ~458-462, credential use ~502-504, its credential handle ~527-533, exec
  ~588-594.
- **The sandbox presents them with the creating session's id**, so each check
  passes: egress CONNECT (`crates/proxenos-sandbox/src/egress/proxy.rs`
  ~216-229), the `.mesh` dial (~632-643), SSH-agent brokering
  (`crates/proxenos-daemon/src/agent.rs` ~733-781), and credential use
  (`crates/proxenos-credentials/src/broker.rs` ~1024-1032).

So network, mesh-dial, agent and credential authority outlive the client
that asked for them. The lifecycle and exec grants are bound to the dead
session, so destroying that sandbox through the capability path is likely
unreachable (UNVERIFIED). The inference gate is not traced.

Contrast: the sync door (`LaunchRecipe`, tag 84) runs inline on the
connection, so its grants are revoked at the disconnect (future/0073's
accepted state: a running sandbox without egress).

## Bounds

- Window: the disconnect lands after the job's `RecipeManage` check
  (`dispatch/jobs.rs` ~50-62) and before the pre-issues (the recipe fetch,
  `recipe_launch.rs` ~256, and `managed_harness`, ~289). A later disconnect,
  mid-create, revokes the pre-issues already made but can leave a running
  sandbox with no authority.
- Trigger: any owner-session client that submits tag 92 and disconnects, a
  crash included; the app launches this way. No attacker is needed.
- No authority beyond what the recipe declared and the owner already
  authorized is gained; what is wrong is that it outlives its holder, with no
  `capability.revoked` row for the late grants.

## Gate

RELEASE (the public release), on the operator's ruling.

## Candidate fixes (unverified)

- (i) `issue` refuses a session-bound grant for a closed session, plus a
  re-sweep after the teardown to catch an issue racing the close.
- (ii) The teardown aborts or awaits the session's jobs before it revokes;
  an abort must be cleanup-safe in the middle of a VM create.
- The choice between them is the fixing builder's plan question.
