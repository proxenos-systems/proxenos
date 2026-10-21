# owed/release-readiness/t13/11 — an async launch mints live grants after its session closed

> **Status:** Owed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Filed:** 2026-10-20 — release-readiness exec-lifecycle builder (the adversarial plan read for t13/03, finding 9; confirmed by the coordinator's read-only verifier at `main` 3ccd586d); filed on the operator's ruling the same day (paraphrased: file it now, Gate RELEASE, fix it in a later session with a separate builder, not in t13/03's PR)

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
