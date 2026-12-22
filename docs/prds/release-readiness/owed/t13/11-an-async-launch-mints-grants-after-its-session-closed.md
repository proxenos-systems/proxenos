# owed/release-readiness/t13/11 — an async launch mints live grants after its session closed

> **Status:** Fixed
> **Kind:** defect
> **Severity:** medium
> **Owed-because:** cost
> **Filed:** 2026-10-20 — release-readiness exec-lifecycle builder (the adversarial plan read for t13/03, finding 9; confirmed by the coordinator's read-only verifier at `main` 3ccd586d); filed on the operator's ruling the same day (paraphrased: file it now, Gate RELEASE, fix it in a later session with a separate builder, not in t13/03's PR)
> **Fixed:** PR #778, 2de60827 and the commits after it (2026-10-29) — merged 0d3a7218; candidate (i), as the Shipped section below states: the close seals the session before its snapshot, every mint path refuses a sealed session under the same lock, and the teardown fires a running async job's stop; deviations as stated there (`NotAuthorized` reused; the sealed set never pruned, owed/release-readiness/t13/17). Pinned by the wire test `recipe_dispatch::an_async_launch_mints_nothing_after_its_client_is_gone` and `session_seal_table::a_sealed_session_mints_nothing_on_any_path`, proved to discriminate at main 024850cb (record T13s): splice 11-A (`282b63a5a1a2dfc7`, the close no longer seals) discriminate `20261118-001815Z-51980-000000` MET (the window test, at `recipe_dispatch.rs:1020`: the parked mint lands) and `20261118-001822Z-53638-000000` MET (the table, at `session_seal_table.rs:217`); splice 11-B (`6a17b87f63394c09`, `issue` without its seal check) `20261118-001825Z-53838-000000` MET (at `recipe_dispatch.rs:1020`); each 1 selected / 1 failed; controls `20261118-001529Z-16753-000000` (5 selected / 5 passed) and `20261118-001649Z-32809-000000` (3 / 3) VIOLATED. The other two mint paths and the job registry's stop, also pinned (#865's review round): splice 11-C (`7f911ec46c1c521d`, `issue_from_template` without its seal check) `20261118-022506Z-34782-000000` MET and 11-D (`fca7d19b347094a9`, `attenuate` without its seal check) `20261118-022508Z-34926-000000` MET, both on the table at `session_seal_table.rs:217` (row 6, IssueFromTemplate, and row 10, Attenuate: "refused NotAuthorized, got Ok(())"); splice 11-E (`05820ea3be94797f`, `JobRegistry::drop_session` fires no stop) `20261118-022510Z-35105-000000` MET on `jobs::tests::drop_session_stops_only_its_running_jobs` (`proxenos-kernel`) at `jobs.rs:405`; each 1 selected / 1 failed; controls `20261118-022456Z-34286-000000` (the table) and `20261118-022459Z-34470-000000` (the jobs test) VIOLATED, 1 / 1 each. And the teardown's call to it (#865's delta review): splice 11-F (`cf21949984a88e36`: the session teardown no longer calls `drop_session`, `dispatch/mod.rs:388`) `20261118-031901Z-85897-000000` MET, 1 selected / 1 failed, on `recipe_dispatch::an_async_launch_setup_command_stops_when_its_client_is_gone` at `recipe_dispatch.rs:1068` ("the setup command's stop fired", its 5 s wait, so re-run in the quiet class: `20261118-031909Z-86345-000000`, the same); control `20261118-031857Z-85656-000000` VIOLATED, 1 / 1. The seal's hold, proved in part (#865, after its delta review): splices 11-G (`5e5de722ab8484ca`, `issue` drops the seal's hold after its store insert, before its audit row), 11-H (`4cc5172fed9eb1ed`, the same in `issue_from_template`, which `instantiate_session_capabilities` mints through) and 11-I (`59716443f66a09ff`, the same in `attenuate`), at c8bb1532 (no Rust changed from 024850cb), in the quiet class: `20261118-081540Z-63465-000000` MET (11-G, on `session_seal_table::issue_holds_the_seal_off_until_its_row`), `20261118-081542Z-63593-000000` MET and `20261118-081544Z-63765-000000` MET (11-H, on `session_seal_table::issue_from_template_holds_the_seal_off_until_its_row` and `session_seal_table::instantiate_holds_the_seal_off_until_its_row`), `20261118-081546Z-63887-000000` MET (11-I, on `session_seal_table::attenuate_holds_the_seal_off_until_its_row`); each 1 selected / 1 failed at `session_seal_table.rs:358` (the revoke finished while the mint was parked in its audit row); control `20261118-081527Z-62468-000000` VIOLATED, 4 selected / 4 passed. Proved by these runs: on the four mint paths (`issue`, `issue_from_template`, `instantiate_session_capabilities` through it, and `attenuate`), the seal's hold lasts through the audit row. Inferred, not a run result: each splice releases the hold at its latest point, so a release anywhere earlier would also leave the row outside the hold. Read in the code, not pinned by a test: the seal check reads the same hold as the insert; a change that checked under one hold, or before taking it, and inserted under another would pass all four tests. So the "same lock" clause is proved for the hold's extent only, not whole. Instantiate's refusal and the seal before the snapshot (#865, round 4), at 7cc3d2ea, which changes only `session_seal_table.rs` (no production Rust changed from 024850cb), in the quiet class: the seal table now runs every row and names each failing one, at `session_seal_table.rs:240`, and a new test, `session_seal_table::a_close_whose_snapshot_read_fails_still_seals_its_session`, fails the close's snapshot read by renaming the `capabilities` table across the close, restores it, shows a live session still mints, then asserts each mint path refuses the closed session. On the table: 11-A `20261118-213304Z-98949-000000` MET (all 12 refused rows), 11-C `20261118-213306Z-99048-000000` MET (rows 6, 7 and 8, IssueFromTemplate, and row 16, Instantiate), 11-D `20261118-213309Z-99155-000000` MET (rows 10, 11, 12 and 14, Attenuate); on the new test, splice 11-J (`0e0567ea214db609`, the close seals after its snapshot read) `20261118-213311Z-99252-000000` MET at `session_seal_table.rs:315` ("Issue: the failed close left its session sealed, got Ok(())"); each 1 selected / 1 failed; controls `20261118-213251Z-97927-000000` (the table) and `20261118-213303Z-98889-000000` (the new test) VIOLATED, 1 / 1 each. Proved by these runs: `instantiate_session_capabilities` refuses a sealed session (11-C, row 16); and the close seals before its snapshot in the one case where the order shows, a failed snapshot read, which leaves the session sealed. Inside the close's write guard the order is otherwise not observable, so it is proved for the failed-read case only. The seal check reading the same hold as the insert stays read, not pinned; the operator accepted it as checked by reading for #865 (rr-owed-verify-seal-rows-1), and the by-construction fix is owed/release-readiness/t9/71. Residuals: each the Shipped section lists is owed elsewhere (t13/10, t13/15, t13/17, t13/18, t13/19, t13/21) or accepted as measured; a close mid-create leaving a running sandbox with no live authority is future/0073's accepted state, not pinned.

## Shipped

2de60827, 5446a721, 11ced473, b4934af8, 7113a0c7, 27a35d1e, 1b7d1e46, 06b517d5, 599434e3, 43562b8a and the commit after them on `release-readiness/t13-11-async-launch-session` (2026-10-29) — the capability engine seals a session in `revoke_session_capabilities` before its `list_by_session` snapshot (a daemon-wide `tokio::sync::RwLock` over a set of sealed ids), and `issue`, `issue_from_template` and `attenuate` (`instantiate_session_capabilities` mints through `issue_from_template`) hold the read side across the seal check, the store insert and the `capability.issued`/`capability.attenuated` row (`attenuate` from its parent load), refusing the existing `CapabilityError::NotAuthorized` (wire `permission_denied`) when the binding is a sealed session or `issued_by` is one, so each mint either landed before the snapshot or is refused, with no re-sweep (candidate (i)); both revoke paths, `revoke` and the close, hold the write side across their subtree walk and `capability.revoked` rows (the close from its seal on), so an attenuation lands wholly before a walk and is revoked with it, or wholly after and is refused `Revoked`, whether the parent goes by its session's close or by id (7113a0c7; the adversarial read's F1, the general fix on the operator's ruling rr-t13-11-7, 2026-10-29); and the async launch door registers its job's `ExecStop`, which `JobRegistry::drop_session` (teardown step 8a, before the revoke) fires while the job runs (`complete` clears it) with `DaemonShutdown` whenever a shutdown is under way, relays included, else `ClientDisconnected`, which for an async job means its session ended from the client's side (a frame during a different, sync exec included: that exec's own row says `request_during_exec`); the teardown chooses once, so a client gone just before a shutdown began is labelled `DaemonShutdown` (the two local pre-checks' and #778's review findings), so a setup command or ready wait in flight ends as the sync door's does since t13/03 (a signal-only slice of candidate (ii); the create is never aborted); no new audit kind, `capability.denied` reason, tag or code; deviations: the refusal reuses `NotAuthorized` rather than a new variant (arbiter ruling rr-t13-11-1 Q2 (a): `CapabilityError` is spelled in the foundation/phase-2 spec), the sealed set is never pruned (rr-t13-11-1 Q3 (a); owed/release-readiness/t13/17), and invariants.md's async-jobs bullet plus a new §Capabilities bullet and CLAUDE.md checklist line state the seal, for capabilities only (the operator's rulings rr-t13-11-2 and rr-t13-11-9, 2026-10-29); pinned by `session_seal_table.rs` (the 18-row per-path refusal table, `sealing_an_empty_session_still_refuses_its_mints`, the four `*_holds_the_seal_off_until_its_row` tests, which park a mint inside its audit row and assert the session's revoke cannot finish until it lands, and the four revoke/attenuate ordering tests, by id and by close, each order), `session_seal_proptest.rs` (mints racing closes on a multi-thread runtime), the wire tests `an_async_launch_mints_nothing_after_its_client_is_gone` (the window above: the job past its `RecipeManage` check, parked at its first pre-issue, the client gone, the session closed; released, the mint is refused, nothing bound to the session is live, no sandbox is created) and `an_async_launch_setup_command_stops_when_its_client_is_gone`, and the unit test `drop_session_stops_only_its_running_jobs`, each red under a hand splice (no seal insert: all seven seal tests of the first commit and the window test; the read side released after the check in `issue`, `issue_from_template` or `attenuate`: that path's hold test, and for `issue` the proptest too; `issue` releasing it after the insert, before its row: its hold test; no `issued_by` arm: the table, and since #778's review the race proptest too; `revoke` without the write side: both by-id ordering tests; the close releasing it after its seal: the close ordering test; `drop_session` firing no stop: the unit and setup-stop tests; the shutdown flag ignored: `an_async_launch_setup_command_stops_with_daemon_shutdown_on_shutdown`; the door handing its job a fresh stop: the setup-stop test; stops fired on finished jobs too: the unit test); measured (rr-t13-11-4) on an Apple M5 Max (macOS 27.2, APFS), a file-backed SQLite store in a tempdir with the real audit log, release build, `session_seal_measure.rs`, three runs each, on 7113a0c7's code: a mint alone holds the lock p50 165-173 µs, p99 856-964 µs, max 0.95-1.18 ms; 8 concurrent minters with no close take p99 15.3-16.9 ms, max 106-205 ms (SQLite's single writer); with a session (7 grants) closing every 20 ms, a mint that started while a close was pending waits for the close's walk, p50 20.2-22.1 ms, p99 87.6-111 ms, max 110-137 ms, and a close (its wait, seal and walk) takes p50 20.0-21.1 ms, max 68-78 ms; one close of N grants under the same load (`seal_lock_costs_of_a_large_close`, added in 599434e3 and run on that tree, whose engine is unchanged since 7113a0c7; every row here was taken with the instrument as of 599434e3, before a later commit moved its setup loops into shared helpers without changing the measured operations) takes 15-19 ms for 50 grants, 57-112 ms for 200 and 122-136 ms for 400 (about 0.3 ms per grant), and the longest mint stalled during it 64-136, 130-184 and 164-277 ms (those maxima include the minters' own SQLite contention, max 106-205 ms with no close); before the walk was under the lock (11ced473's code) the same pending-close mints showed p50 0.47-7.5 ms, p99 68-85 ms, max 128-246 ms, and closes max 125-195 ms (the walk then competed with the mints' writes); no threshold is claimed; residuals: every revoke, by id or by close, pauses every mint in every session for its whole walk, after waiting out the mints in flight (the figures above; the operator accepted it as measured, rr-t13-11-15, and the narrower lock is owed/release-readiness/t13/21); a close mid-create leaves a running sandbox with no live authority (future/0073's accepted state for the sync door), destroyable from a later owner session by a code read (`handle_sandbox_destroy`: owner load plus that session's seeded `SandboxLifecycle`), not pinned here; a launch did not consult its fired stop before its pre-issues or its create, so a narrow gap before the seal could still start such a create (owed/release-readiness/t13/22; since #782 the launch checks its stop before its first pre-issue and before its create, and only a stop that fires after that last check still gets a create; see that item's Shipped text); a close whose snapshot read or a root's walk fails leaves grants bound to the session live, later mints still refused (owed/release-readiness/t13/15, widened to the snapshot exit); a shutdown abort still skips the teardown (owed/release-readiness/t13/10); `issue_handle` still mints an unusable credential handle from a pass whose capability the close revoked (owed/release-readiness/t13/19); an async `pool_calibrate` job, which mints nothing and has no stop, keeps resolving its backend's credential and benchmarking after its session closed (owed/release-readiness/t13/18).

**Where the check is now (2026-12-21, #983).** The seal check moved from `refuse_sealed` into
`SessionSeal::admit` (`crates/proxenos-capabilities/src/seal.rs`), and the insert takes its permit. So
splices 11-B, 11-C, 11-D, 11-G, 11-H and 11-I no longer apply to the current tree; they stand as run,
at their own heads. On the new code the same two weakenings are `admit` without its refusal
(`20261222-004146Z-82951-000000` MET, 0/1) and a permit that holds no lock
(`20261222-004140Z-81899-000000` MET, 0/4), both at b47311c3.

**One case the engine alone does not cover (2026-12-21).** If the caller drops a mint while its insert
runs, the insert can still finish after the seal's hold is gone. So "landed before the snapshot or is
refused" holds for proxd's own call paths, none of which does this, and not for every possible caller of
the engine. The trace is in owed/release-readiness/t13/10.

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

## Later (2026-12-21, PR #998)

The texts above name `list_by_session` as the close's snapshot. The close now
reads its live rows with a query of its own (t13/15). The seal still comes
before that read. Splices 11-A and 11-J name the replaced line, so their
patches no longer apply; both were cut again for this code and repeated, and
the runs are in t13/15, "Shipped (the snapshot exit)". The residual on
`issue_handle` (t13/19) is closed by the same PR.
