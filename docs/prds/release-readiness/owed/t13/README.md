# owed/release-readiness/t13 — owed items
> **Phase:** Open

<!-- tracker:index:begin -->

**[01](./01-carry-the-frozen-door-in-the-dial-hook.md)** carry the frozen `IdentityAgent` door in the `dial` hook line — Owed · hardening · cost.

**[02](./02-the-mesh-does-not-reconnect-after-a-network-move.md)** the mesh does not reconnect after a network move — Owed · defect · medium · cost.

**[03](./03-a-dead-clients-session-waits-on-its-in-flight-exec.md)** a dead client's session waits on its in-flight exec — Fixed · defect · moderate · cost. Fixed: PR #699, 47ea9c0d and f3f63eb6 (2026-10-20) — merged 13436cb0 (2026-10-21); candidate (b) at both sync doors: `await_watching_client` watches the connection while the exec door's exec or a sync launch's setup command runs and, on EOF, a frame mid-exec or shutdown, stops that exec through the sibling `SandboxRegistry::exec_in_until` (`exec_in` unchanged), after which the session closes and its grants are revoked; the full close text, its deviations and its residuals are T13c's (README); the async door is owed/release-readiness/t13/11's. Pinned by `sandbox::a_client_gone_mid_exec_stops_it_and_closes_the_session` and `recipe_dispatch::a_client_gone_during_the_setup_command_stops_it_and_closes_the_session` (`proxenos-kernel::integration`), proved to discriminate at main 024850cb (record T13s): splice 03-B (`c91332d877578476`, the EOF arm awaits the exec unwatched) discriminate `20261118-001759Z-47947-000000` and `20261118-001807Z-49841-000000` MET, 1 selected / 1 failed each, first at `sandbox.rs:1512` and `recipe_dispatch.rs:716` (each the stop's 5 s wait, so re-run in the quiet class: `20261118-002139Z-72210-000000` and `20261118-002150Z-72568-000000`, the same); control `20261118-001529Z-16753-000000` VIOLATED, 5 selected / 5 passed. Deviation: none beyond T13c's.

**[04](./04-a-revoke-does-not-end-an-open-egress-tunnel.md)** a revoke does not end an open egress tunnel — Fixed · defect · medium · cost. Fixed: 56818343, 99efad29, 3e69bb43, 56b67e6e, e27a676c, #761 (2026-10-26) — every egress tunnel, TCP and `.mesh` on all four backends, now re-judges the authority it was admitted under for its whole life: the capability engine keeps a revocation generation (a `watch` counter) that both writers of `revoked_at` (`revoke`, `revoke_session_capabilities`) move once per revocation (each root of a cascade), after its store write and its `capability.revoked` rows, on every exit (a drop guard), exposed as the new trait method `CapabilityEngine::revocations` (operator ruling, 2026-10-25); the proxy subscribes before the CONNECT's check, and on a move, or once the wall clock passes the earliest capability expiry, re-runs `check` on the `NetworkPolicy` and the seat's `SshDial`, cutting the tunnel on a refusal as an unclean `network.connection_closed` after the engine's `capability.denied` (`revoked` or `expired`) and the existing once-per-capability WARN, with no new kind, reason or field; deviations: the expiry arm is folded in (arbiter ruling); the expiry is read from the CONNECT's own passes, the new getter `CapabilityCheckPass::expires_at` (operator ruling, 2026-10-25), never a second read; a move during the dial or connect is judged before the `200` (403 after `allowed`); the expiry wait sleeps in ≤ 1 s slices and re-reads the wall clock, because on macOS and Linux tokio's timer stops across a host suspend (cited: `proxenos-daemon`'s `host_clock`, which relies on that gap; on Windows `Instant` counts sleep, `docs/future/0154`, so there the slices are only redundant; the suspend arm was measured on Linux only (macOS unmeasured) 2026-10-26, by a throwaway test outside the tree (odin, Linux 7.2.11-200.fc44.x86_64, S3 `deep`, an in-process test rig (egress proxy, engine and audit log in one process; client an in-process duplex), a ~242 s suspend with the expiry 165 s into it: the cut landed on resume, 0.48 s before `PM: suspend exit` (journald's mapped kernel stamps put it 4 ms before `Waking up` and 32 ms before `Restarting tasks`, which a frozen process cannot do, so that mapping is off by tens of ms), while the connection's monotonic duration read 14.8 s across 257 s of wall clock (owed/release-readiness/t13/16); the no-suspend control cut 2.5 ms after the expiry; with vLLM holding 92.7 GiB (94,895 MiB) of VRAM, odin's pre-freeze stall ran 82-88 s and once was still unfrozen at 639 s (rebooted), cause assumed, so the measured run had the GPU empty, after a fresh boot, stall 5.3 s; macOS: a full-sleep figure is unmeasured — the one lid-sleep attempt (thor, macOS 27.0.1) fell in a network DarkWake, so the process was running at expiry and cut +3.7 ms; the monotonic clock read 116.0 s of 120.0 s wall)); pinned by seven tests in `egress/mesh_tests.rs` (`a_live_tcp_tunnel_is_cut_when_its_network_policy_is_revoked`, `a_live_mesh_tunnel_is_cut_when_its_ssh_dial_is_revoked`, `a_session_close_cuts_tcp_and_mesh_tunnels`, `a_revoke_elsewhere_leaves_a_live_tunnel_up`, `a_live_tunnel_is_cut_when_its_network_policy_expires`, `a_revoke_during_the_dial_refuses_before_the_200`, `revoking_the_parent_of_the_held_capability_cuts_the_tunnel`) and the engine's `the_revocation_generation_moves_on_both_revoke_paths`, `the_revocation_generation_moves_after_the_revoked_rows` and `a_failed_revoked_append_still_moves_the_generation`, each red under a splice (the cut arm made `pending()`: 5 of 5; the bump a no-op: every egress test but the expiry one, and all three engine tests; the pre-200 re-check off: the dial test alone; the pass's expiry dropped: the expiry test; the bump before a revocation's rows, in `revoke` or in a cascade root, or once per whole cascade: the after-the-rows test; no bump on the error exit, or two moves for one revoke: the failed-append test), the inflight permit and mesh slot asserted released on the cut and on the pre-`200` refusal; residuals: a cut tunnel records 0/0 bytes like the shutdown and copy-error closes (owed/release-readiness/t13/13); a cut closes the streams with FIN, not a reset, so bytes already handed to the kernel may still arrive; the subscribe-before-check order, constant-traffic fairness, the streams dropped before the close audit on every exit, and the one-poll back-off after an expiry wake whose re-check passes are argued, not tested; only the egress route is fixed: the host's tag-102 ssh door still checks once (owed/release-readiness/t13/14).

**[05](./05-no-revisions-table-for-a-launched-recipes-values.md)** no revisions table for a launched recipe's values — Owed · deferred-feature · later-phase.

**[06](./06-recipe-updated-is-appended-after-the-update-commits.md)** `recipe.updated` is appended after the update commits — Owed · hardening · cost.

**[07](./07-the-collection-refusal-is-lexical.md)** the collection refusal is lexical — Owed · hardening · later-phase.

<!-- owed/release-readiness/t13/08: unfiled -->

**[09](./09-the-apps-cached-lifecycle-cap-can-be-a-launchs.md)** the app's cached lifecycle capability can be a launch's — Owed · defect · low · cost.

**[10](./10-a-shutdown-abort-skips-the-session-teardown.md)** a shutdown abort skips the session teardown — Owed · defect · low · cost.

**[11](./11-an-async-launch-mints-grants-after-its-session-closed.md)** an async launch mints live grants after its session closed — Fixed · defect · medium · cost. Fixed: PR #778, 2de60827 and the commits after it (2026-10-29) — merged 0d3a7218; candidate (i), as the Shipped section below states: the close seals the session before its snapshot, every mint path refuses a sealed session under the same lock, and the teardown fires a running async job's stop; deviations as stated there (`NotAuthorized` reused; the sealed set never pruned, owed/release-readiness/t13/17). Pinned by the wire test `recipe_dispatch::an_async_launch_mints_nothing_after_its_client_is_gone` and `session_seal_table::a_sealed_session_mints_nothing_on_any_path`, proved to discriminate at main 024850cb (record T13s): splice 11-A (`282b63a5a1a2dfc7`, the close no longer seals) discriminate `20261118-001815Z-51980-000000` MET (the window test, at `recipe_dispatch.rs:1020`: the parked mint lands) and `20261118-001822Z-53638-000000` MET (the table, at `session_seal_table.rs:217`); splice 11-B (`6a17b87f63394c09`, `issue` without its seal check) `20261118-001825Z-53838-000000` MET (at `recipe_dispatch.rs:1020`); each 1 selected / 1 failed; controls `20261118-001529Z-16753-000000` (5 selected / 5 passed) and `20261118-001649Z-32809-000000` (3 / 3) VIOLATED. The other two mint paths and the job registry's stop, also pinned (#865's review round): splice 11-C (`7f911ec46c1c521d`, `issue_from_template` without its seal check) `20261118-022506Z-34782-000000` MET and 11-D (`fca7d19b347094a9`, `attenuate` without its seal check) `20261118-022508Z-34926-000000` MET, both on the table at `session_seal_table.rs:217` (row 6, IssueFromTemplate, and row 10, Attenuate: "refused NotAuthorized, got Ok(())"); splice 11-E (`05820ea3be94797f`, `JobRegistry::drop_session` fires no stop) `20261118-022510Z-35105-000000` MET on `jobs::tests::drop_session_stops_only_its_running_jobs` (`proxenos-kernel`) at `jobs.rs:405`; each 1 selected / 1 failed; controls `20261118-022456Z-34286-000000` (the table) and `20261118-022459Z-34470-000000` (the jobs test) VIOLATED, 1 / 1 each. And the teardown's call to it (#865's delta review): splice 11-F (`cf21949984a88e36`: the session teardown no longer calls `drop_session`, `dispatch/mod.rs:388`) `20261118-031901Z-85897-000000` MET, 1 selected / 1 failed, on `recipe_dispatch::an_async_launch_setup_command_stops_when_its_client_is_gone` at `recipe_dispatch.rs:1068` ("the setup command's stop fired", its 5 s wait, so re-run in the quiet class: `20261118-031909Z-86345-000000`, the same); control `20261118-031857Z-85656-000000` VIOLATED, 1 / 1. The seal's hold, proved in part (#865, after its delta review): splices 11-G (`5e5de722ab8484ca`, `issue` drops the seal's hold after its store insert, before its audit row), 11-H (`4cc5172fed9eb1ed`, the same in `issue_from_template`, which `instantiate_session_capabilities` mints through) and 11-I (`59716443f66a09ff`, the same in `attenuate`), at c8bb1532 (no Rust changed from 024850cb), in the quiet class: `20261118-081540Z-63465-000000` MET (11-G, on `session_seal_table::issue_holds_the_seal_off_until_its_row`), `20261118-081542Z-63593-000000` MET and `20261118-081544Z-63765-000000` MET (11-H, on `session_seal_table::issue_from_template_holds_the_seal_off_until_its_row` and `session_seal_table::instantiate_holds_the_seal_off_until_its_row`), `20261118-081546Z-63887-000000` MET (11-I, on `session_seal_table::attenuate_holds_the_seal_off_until_its_row`); each 1 selected / 1 failed at `session_seal_table.rs:358` (the revoke finished while the mint was parked in its audit row); control `20261118-081527Z-62468-000000` VIOLATED, 4 selected / 4 passed. Proved by these runs: on the four mint paths (`issue`, `issue_from_template`, `instantiate_session_capabilities` through it, and `attenuate`), the seal's hold lasts through the audit row. Inferred, not a run result: each splice releases the hold at its latest point, so a release anywhere earlier would also leave the row outside the hold. Read in the code, not pinned by a test: the seal check reads the same hold as the insert; a change that checked under one hold, or before taking it, and inserted under another would pass all four tests. So the "same lock" clause is proved for the hold's extent only, not whole. Instantiate's refusal and the seal before the snapshot (#865, round 4), at 7cc3d2ea, which changes only `session_seal_table.rs` (no production Rust changed from 024850cb), in the quiet class: the seal table now runs every row and names each failing one, at `session_seal_table.rs:240`, and a new test, `session_seal_table::a_close_whose_snapshot_read_fails_still_seals_its_session`, fails the close's snapshot read by renaming the `capabilities` table across the close, restores it, shows a live session still mints, then asserts each mint path refuses the closed session. On the table: 11-A `20261118-213304Z-98949-000000` MET (all 12 refused rows), 11-C `20261118-213306Z-99048-000000` MET (rows 6, 7 and 8, IssueFromTemplate, and row 16, Instantiate), 11-D `20261118-213309Z-99155-000000` MET (rows 10, 11, 12 and 14, Attenuate); on the new test, splice 11-J (`0e0567ea214db609`, the close seals after its snapshot read) `20261118-213311Z-99252-000000` MET at `session_seal_table.rs:315` ("Issue: the failed close left its session sealed, got Ok(())"); each 1 selected / 1 failed; controls `20261118-213251Z-97927-000000` (the table) and `20261118-213303Z-98889-000000` (the new test) VIOLATED, 1 / 1 each. Proved by these runs: `instantiate_session_capabilities` refuses a sealed session (11-C, row 16); and the close seals before its snapshot in the one case where the order shows, a failed snapshot read, which leaves the session sealed. Inside the close's write guard the order is otherwise not observable, so it is proved for the failed-read case only. The seal check reading the same hold as the insert stays read, not pinned; the operator accepted it as checked by reading for #865 (rr-owed-verify-seal-rows-1), and the by-construction fix is owed/release-readiness/t9/71. Residuals: each the Shipped section lists is owed elsewhere (t13/10, t13/15, t13/17, t13/18, t13/19, t13/21) or accepted as measured; a close mid-create leaving a running sandbox with no live authority is future/0073's accepted state, not pinned.

**[12](./12-a-pre-move-ssh-connection-wedges-new-dials.md)** a pre-move ssh connection wedges new dials — Fixed · defect · moderate · cost. Fixed: PR #779, 056f4e6d, d33ac9e4, 13aebf0e and 625d097b (2026-10-29) — merged 85286b1a (2026-10-30); a cached connection that opens a stream but stays silent for `CACHED_ANSWER_TIMEOUT` (10 s) is abandoned and the same request falls through to a fresh dial, and a host sleep past QUIC's idle timeout retires the cached ssh and agent connections at wake; the close text and its residuals are T13d's (README). The awake network move the item asks for did not reproduce (T13d arm 1, 31 of 31 dials fine); the wedge reproduced after the A6 lid sleep on the pre-fix build (arm 1b); the silence test alone was MIXED (arm 2); and the fix dialed in 0.2-2.3 s after a 184 s sleep (arm 3d, macOS only). So the close rests on S2 and D2 together; no new live repro (rr-owed-verify-plan-1). Pinned by `ssh::dial_tests::a_cached_conn_without_a_decision_is_abandoned_at_the_cached_bound` and `supervisor::tests::a_host_sleep_past_the_quic_idle_timeout_retires_only_the_dial_caches` (`proxenos-mesh`, feature `mesh`), proved to discriminate at main 024850cb (record T13s): splice S2 (`a9bc0439415786a7`, a silent exchange answers "timed out" instead of falling through) discriminate `20261118-001909Z-61619-000000` MET at `ssh.rs:2635`; splice D2 (`de0ff75936db0603`, the after-sleep retire never fires) `20261118-001917Z-62156-000000` MET at `supervisor.rs:13775`; each 1 selected / 1 failed; control `20261118-001720Z-38725-000000` VIOLATED, 2 selected / 2 passed. The pin shows the fresh dial attempted in the same request, not completed; a completed fresh dial is pinned for the open-failure shape only. Deviations: D2 retires the caches at the wake, not at first use (rr-t13-12-12; the operator saw it and did not veto it, rr-owed-verify-fates-1); the awake network-move repro was not reproduced (arm 1). Dated (2026-11-17): the operator, told that the awake move was not reproduced, kept the fate and will reactivate the item if the wedge recurs.

**[13](./13-an-unclean-tunnel-close-records-zero-bytes.md)** an unclean tunnel close records zero bytes — Owed · defect · low · fix-optimization.

**[14](./14-a-host-ssh-relay-outlives-a-revoke-from-another-session.md)** a host ssh relay outlives a revoke from another session — Fixed · defect · medium · later-phase. Fixed: 4d818649, 8797106e (2026-11-28), a3cfe5c4, dc2c176b (2026-11-29) — a host ssh session opened through the tag-102 dial door now holds its `SshDial` for the session's whole life, by owed/release-readiness/t13/04's revocation generation: the door subscribes to `CapabilityEngine::revocations()` before its capability check and keeps the pass's id and expiry; a revocation or the pass's expiry that lands during the dial is judged before the switch, with the existing `revoked` code and the dialed stream dropped pre-splice; after the switch the relay re-runs the same check on every generation move and at the expiry (wall-clock slices of at most 1 s, as the egress proxy waits across a host suspend), and closes `capability_revoked` or `capability_expired` on a refusal of that kind (two new `SshClosed.reason` strings, the operator's pick) and `error` on any other, beside the guard's `clean = false` `ssh.stream_closed` row, with no new audit kind, field, tag or error code; deviations: the expiry arm is folded in (the operator's pick); a dial that the pre-switch re-check refuses keeps a first-seen host-key pin, because the pin rung comes first so that a revoke landing during it is still judged (the pin is a trust record about the target, not authority); the revoke-elsewhere pin was strengthened (8797106e), because as first committed it passed without any re-check; the normative texts that list the reasons and the ladder (`docs/architecture/invariants.md`, the comment in `proto/ipc.proto`) are edited in the same change, in wording the operator approved; pinned by six tests in `crates/proxenos-kernel/tests/integration/ssh.rs` (`a_live_ssh_relay_is_cut_when_its_dial_capability_is_revoked_from_another_session`, `a_revoke_during_the_dial_refuses_before_the_switch`, `a_revoke_elsewhere_leaves_a_live_ssh_relay_up`, `a_live_ssh_relay_is_cut_when_its_dial_capability_expires`, `revoking_the_parent_of_the_dial_capability_cuts_a_live_ssh_relay`, `closing_the_session_that_holds_the_parent_cuts_a_live_ssh_relay`; the last two added after the first review, rr-k2-review1-pins-1), each proved to discriminate at dc2c176b: splice S1F (`a685dd25fdc01e20`, the relay's refusal arm made `pending()`) discriminate `20261129-195850Z-85363-000000` MET, 4 selected / 4 failed; splice S2F (`2a8c67e498dd9cc1`, the pre-switch re-check off) `20261129-195919Z-86590-000000` MET, 1 selected / 1 failed; splice S3F (`c9f9d26a8d2c9cd4`, the re-check's refusal ignored before and after the switch) `20261129-195929Z-87244-000000` MET, 5 selected / 5 failed; splice S4F (`9989fd62a85f800c`, the pass's expiry dropped) `20261129-195949Z-88387-000000` MET, 1 selected / 1 failed; splice S7F (`624809e3f0eadbdd`, a passing re-check cuts) `20261129-200008Z-89376-000000` MET, 1 selected / 1 failed; splice S8 (`27f879f3804de9f0`, the store's revoke walk reaches the root only) `20261129-200015Z-89912-000000` MET, 2 selected / 2 failed; splice S9 (`efe40ed960d86dee`, a session close's root revoke moves no generation) `20261129-200042Z-91985-000000` MET, 1 selected / 1 failed; control `20261129-200107Z-93300-000000` VIOLATED, 6 selected / 0 failed; not here: the expiry that ends a relay is the dialed capability's own, and an ancestor's expiry ends nothing (owed/release-readiness/t13/117); residuals: the subscribe-before-check order, and a re-check dropped mid-append when a relay direction ends at the same instant, are argued, not tested; each passing re-check writes up to one `capability.checked` row per live relay per revocation anywhere on the daemon, and a session close is itself a revocation (the session-close cascade moves the generation once per root), so routine session closes add `capability.checked` rows for every live host ssh relay (read from the code, not measured; owed/release-readiness/t13/113).

**[15](./15-a-session-close-revoke-stops-at-its-first-root-error.md)** a session-close revoke stops at its first root error — Owed · defect · low · cost.

**[16](./16-a-tunnels-close-duration-omits-host-suspend.md)** a tunnel's close duration omits host suspend — Owed · defect · low · later-phase.

**[17](./17-the-sealed-session-set-is-never-pruned.md)** the engine's sealed-session set is never pruned — Owed · deferred-refinement · fix-optimization.

**[18](./18-an-async-calibrate-runs-on-after-its-session-closed.md)** an async calibrate keeps resolving and benchmarking after its session closed — Owed · defect · low · second-opinion.

**[19](./19-issue-handle-accepts-a-pass-whose-capability-was-revoked.md)** issue_handle accepts a pass whose capability was revoked after its check — Owed · defect · low · second-opinion.

**[20](./20-a-busy-throttled-relay-stalls-interactive-ssh.md)** a busy throttled relay stalls interactive ssh past its bounds — Owed · design-input · later-phase.

**[21](./21-the-seal-lock-is-daemon-wide.md)** the seal lock is daemon-wide: every revoke pauses every mint — Owed · deferred-refinement · fix-optimization.

**[22](./22-a-launch-never-consults-its-fired-stop-before-the-create.md)** a launch never consults its fired stop before the pre-issues or the create — Fixed · defect · low · second-opinion. Fixed: PR #782, abc17922, ef406db8, 1f9b3fd4 and e897f5ba (2026-10-29) — merged 00ed9285 (2026-10-30); the item's first candidate fix, as the Shipped section below states: `recipe_launch_until` checks its stop before the first pre-issue, and again before the create after revoking its pre-issues, returning `Stopped` (wire `unavailable`); a create already under way is never interrupted; tag 84's behaviour change was ruled; deviation: none. Pinned by `recipe_launch::a_launch_whose_caller_is_already_gone_mints_nothing` and `recipe_dispatch::a_sync_launch_whose_client_goes_during_its_pre_issues_never_creates` (`proxenos-kernel::integration`), proved to discriminate at main 024850cb (record T13s): splice 22-A (`894135e36cc0ac29`, no check before the pre-issues) discriminate `20261118-001833Z-54952-000000` MET at `recipe_launch.rs:3063` ("nothing minted"); splice 22-B (`fb290b0ce43034e0`, no check before the create) `20261118-001849Z-58129-000000` MET at `recipe_dispatch.rs:1209` ("no create after the client went"); each 1 selected / 1 failed; control `20261118-001529Z-16753-000000` VIOLATED, 5 selected / 5 passed. Residuals as the Shipped section states (the sync door test's 300 ms EOF wait; a stop after the last check still gets a create).

**[23](./23-the-agent-dial-leg-keeps-the-cached-connection-wedge.md)** the agent dial leg keeps the awake-move cached-connection wedge — Owed · defect · moderate · later-phase.

**[24](./24-a-fragmented-sleep-never-retires-the-ssh-cache.md)** a sleep fragmented by dark wakes never retires the ssh cache — Owed · limitation · second-opinion.

**[25](./25-a-failed-pre-issue-leaves-the-earlier-ones-live.md)** a failed pre-issue mid-launch leaves the earlier pre-issues live until the session closes — Owed · defect · low · second-opinion.

**[26](./26-a-windows-seat-keeps-the-post-sleep-wedge.md)** a Windows seat keeps the post-sleep wedge on its cached ssh and agent connections — Owed · limitation · later-phase.

**[27](./27-the-recipe-editor-cannot-set-the-private-address-opt-in.md)** the recipe editor cannot set a destination's private-address opt-in — Owed · deferred-feature · cost.

**[28](./28-the-backend-down-warn-is-per-request.md)** the backend-down WARN fires on every refused request — Owed · hardening · fix-optimization.

**[29](./29-lm-studio-and-omlx-take-an-empty-catalog-as-reachable.md)** LM Studio and oMLX take an empty catalog as a reachable probe with no pools — Owed · defect · moderate · cost.

**[30](./30-hcs-create-call-into-its-append-rollback-is-unpinned.md)** HCS create's call into its append rollback is unpinned — Owed · defect · low · cost.

**[31](./31-a-probe-failure-records-no-cause.md)** a probe failure records no cause, so a refused credential reads as a down backend — Owed · hardening · cost.

**[32](./32-the-mesh-shape-rule-judges-the-whole-policy-at-update.md)** the mesh-shape rule still judges the whole policy at a recipe update — Owed · limitation · later-phase.

**[33](./33-a-class-alias-to-a-down-backend-answers-404.md)** a class alias whose only pool is on a down backend still answers 404 — Owed · defect · low · cost.

**[34](./34-the-per-entry-fleet-use-scope-filter-is-unpinned.md)** the backend-down 503's per-entry fleet-use scope filter is unpinned: `fleet_use_patterns` has no production writer — Owed · hardening · cost.

**[35](./35-the-backend-down-503s-read-failure-branch-is-unpinned.md)** the backend-down 503's read-failure branch is unpinned: the pool registry has no fault seam — Owed · hardening · cost.

**[36](./36-a-departed-peers-fleet-slice-is-never-deleted.md)** a departed peer's fleet slice is never deleted: its models answer the peer-unreachable 503 until this seat restarts — Owed · defect · low · later-phase.

**[37](./37-the-user-guide-omits-the-backend-down-503.md)** the local-endpoint user guide omits the backend-down 503 and its `Retry-After` — Owed · deferred-refinement · later-phase.

**[38](./38-the-source-scan-blanking-helper-misses-raw-c-strings.md)** The source-scan blanking helper misses raw C strings — Owed · defect · low · cost.

**[39](./39-a-mesh-serve-can-still-reach-the-endpoint-arm-through-its-http-door.md)** A mesh serve can still reach the endpoint arm through its HTTP door — Owed · design-input · cost.

**[40](./40-a-hung-avf-queue-parks-a-blocking-thread-undetected.md)** A hung AVF queue parks a blocking thread undetected — Owed · limitation · cost.

**[41](./41-a-panic-on-the-delegates-path-unwinds-through-apples-frames.md)** A panic on the delegate's path unwinds through Apple's frames — Owed · defect · low · second-opinion.

**[42](./42-a-rolled-back-create-leaves-an-orphan-terminal-event.md)** A rolled-back create leaves an orphan terminal event — Owed · defect · low · later-phase.

**[43](./43-no-live-test-drives-an-avf-stop-handler-timeout.md)** No live test drives an AVF stop-handler timeout end to end — Owed · hardening · cost.

**[44](./44-the-avf-crates-needs-live-questions-are-unanswered.md)** The AVF crate's `needs live` questions are unanswered — Owed · hardening · cost.

**[45](./45-fuzz-sh-instrument-faults-read-violated.md)** fuzz.sh's instrument faults still read VIOLATED, not `instrument_error` — Owed · limitation · later-phase.

**[46](./46-an-abandoned-resolving-connect-leaves-its-lookup-holding-the-permit.md)** an abandoned resolving CONNECT leaves its lookup holding the permit — Owed · limitation · fix-optimization.

**[47](./47-evidence-verdicts-refuses-an-odin-run-rooted-via-home.md)** `evidence.mjs verdicts` refuses every odin run whose root was given via /home — Owed · defect · low · cost.

**[48](./48-a-restarted-relay-is-refilled-by-a-revoked-members-retained-snapshot.md)** a restarted relay is refilled by a revoked member's retained snapshot — Owed · defect · moderate · later-phase.

**[49](./49-a-vm-sandboxs-workload-can-forge-its-refusal-notices.md)** a VM sandbox's workload can forge its refusal notices — Owed · defect · moderate · later-phase.

**[50](./50-evidence-verdicts-shortening-left-boundary-on-escaped-and-windows-spellings.md)** `evidence.mjs verdicts`: the shortening's left boundary on escaped and Windows spellings — Fixed · defect · low · second-opinion. Fixed: PR #805, 4a56fa3c, 4c62063e, bdd50a89, 0329622c and 2af11440 (2026-11-04) — merged adb60fd0; candidate (b): `verdicts` shortens each string's decoded value, a root or home only as the value's whole leading path (at its start, after `panoptest:` or one `--flag=`), and refuses every other occurrence; so the Windows verbatim path and the `/var~` twin are refused, never shortened into another path, and a path spelled with JSON escapes is read decoded. NOT fixed, two accepted fail-closed shapes: a path right after a newline is refused, not shortened (rr-b20-record-9), and a short or generic local home refuses unrelated strings that contain it (rr-b20-record-12). This line supersedes the dated notes' filing as the class record. Pinned by `evidence.mjs --self-test`, proved to discriminate at main 024850cb (record T13s; suite `evidence-self-test`, generic parser, expect pass, so a splice reads VIOLATED; read from the raw log): splice E2 (`498c8a3f2940501b`, the raw token shortened, not the decoded value) `20261118-001226Z-59711-000000` VIOLATED ("still holds the local path"); E3 (`2212bed19ed061e8`, `/var` admitted before `/home/`) `20261118-001228Z-59993-000000` VIOLATED ("a named home inside a longer path was not refused"); E4 (`acd314e8342558e8`, the verbatim prefix admitted before a drive path) `20261118-001229Z-60441-000000` VIOLATED ("a Windows home behind the verbatim prefix was not refused"); each exit 1; control `20261118-001201Z-47178-000000` MET, exit 0.

**[51](./51-the-milestone-harnesses-predate-coord-publishs-stated-baseline.md)** the milestone harnesses predate coord-publish's stated baseline — Owed · limitation · cost.

**[52](./52-the-hcs-guest-cannot-hold-the-egress-refusal-notice.md)** the HCS guest cannot hold the egress refusal notice — Owed · limitation · later-phase.

**[53](./53-an-egress-refusal-flood-can-hold-the-whole-blocking-pool.md)** an egress refusal flood can hold the whole blocking pool — Owed · limitation · fix-optimization.

**[54](./54-an-egress-notice-publish-racing-teardown-can-leave-the-control-directory.md)** an egress notice publish racing teardown can leave the control directory — Owed · limitation · fix-optimization.

**[55](./55-the-avf-boot-line-pin-holds-one-remapped-field.md)** the AVF boot-line pin holds one remapped field — Owed · limitation · cost.

**[56](./56-no-live-firecracker-guest-reads-its-egress-refusal-notice.md)** no live Firecracker guest reads its egress refusal notice — Owed · limitation · cost.

**[57](./57-no-live-pin-asserts-the-pointer-bearing-refusal-status-line.md)** no live pin asserts the pointer-bearing refusal status line — Owed · limitation · cost.

**[58](./58-the-self-hosted-linux-guests-pre-job-floor-is-below-one-linux-jobs-need.md)** the self-hosted linux guests' pre-job floor is below one linux job's need — Owed · limitation · later-phase.

**[59](./59-proxd-bundles-and-the-linux-appimage-ship-licence-texts-for-firecracker-only.md)** proxd bundles and the Linux AppImage ship licence texts for Firecracker only — Owed · defect · medium · cost.

**[60](./60-the-updater-signature-does-not-bind-the-app-version.md)** the updater signature does not bind the app version — Fixed · defect · medium · later-phase. Fixed: PR #819, 0d331825 and a4bba6d3 (2026-11-06) — merged d0a2417e (2026-11-07); the item's four bullets: `--app-version "$VERSION"` at both sign sites (`release.yml`'s macOS updater step, `build-app-appimage-linux.sh` §5); `requireSignedVersion: true` with `allowDowngrades` unset; `ci-gate-table.py`'s release rows pinning both; `docs/build/release.md` §2's verifier B with the mismatch negative. Pinned by `scripts/ci-gate-table.py`'s release rows, proved to discriminate at main 024850cb (record T13s; suite `ci-gate-table`, generic parser, expect pass, so a splice reads VIOLATED; read from the raw log): splice S1 (`38fd7df7ab57cd39`, the macOS site unbound) `20261118-001305Z-69094-000000` and S2 (`08ec0b80701445d1`, the AppImage site unbound) `20261118-001331Z-76879-000000` each VIOLATED, with `release-signer-sign-binds-version <that file>` and `release-signed-and-announced-version-is-VERSION` failing; S3 (`f5e7bf3fd757748a`, `requireSignedVersion: false`) `20261118-001353Z-84200-000000` VIOLATED, with `release-app-requires-signed-version` failing; each exit 1; control `20261118-001231Z-61028-000000` MET, 0 failing rows. Scope: the pins are structural (the commands and the config); no CI step checks a signature's trusted comment end to end, and release.md §2's verifier B run is an operator step before each publish; the scan covers `.github/workflows/*.yml` and `scripts/**/*.sh`. Deviation: none.

**[61](./61-the-updater-manifest-has-no-freshness-guarantee.md)** the updater manifest has no freshness guarantee (freeze attacks) — Owed · hardening · later-phase.

**[62](./62-the-release-path-hooks-remaining-spelling-and-consistency-gaps.md)** the release-path hook's remaining spelling and consistency gaps — Owed · hardening · low · later-phase.

**[63](./63-the-address-checks-diff-mode-passes-empty-input.md)** the address check's `--diff` mode passes empty input — Fixed · defect · low · cost. Fixed: 27673e622e7aa606647c34b14e075f125328ae7b and 6ead81882bbd56079779e150c6dc39be25f59d17 (2026-11-26) — `scripts/check-private-addresses.py --diff` refuses input with no `diff --git` header, an empty input included, as nothing checked, and the pre-push hook skips the diff check for a pushed range that changes no file (`git diff --quiet` over the range) with a line saying there is nothing to check, so it never pipes the check an empty diff; it still reads that range's commits' messages. 27673e62 skipped the whole range; 6ead8188 narrowed the skip to the diff check (the hook's comment: "Its commits' messages are still read below."; the skip is the `if git diff --quiet …` branch, the lint the `elif ! git diff -U0 …` one, and the message loop follows both) (rr-seat-refusal-push-refused-1, rr-tooling-t1363-1). Deviation from the candidate fix: no `--diff-range`; the hook tells "no change" apart before it pipes, and `--diff` on stdin refuses empty input. The callers this item names: the pre-push hook, its one `--diff` call, checked (above); `.githooks/pre-push-table.sh`'s fixtures, checked: row 21, an empty-commit push, passes and says so; row 22, an empty commit whose message carries a literal, is blocked; a merge that changes no content, checked by reading only, no fixture: the hook's `git diff --quiet` compares the range's two trees, so such a merge takes the same skip. Pins proved to discriminate, at the shipped hook: private-address-self-test, the two empty-input rows (control 20261127-001223Z-60458-000000 met; S4, the empty diff passing, 20261127-001224Z-60546-000000 violated); pre-push-table rows 21 and 22 (control 20261127-001224Z-60691-000000 met; S5r2 (S5 re-cut: 6ead8188 moved its context), the hook sending an empty range, 20261127-001234Z-61765-000000 violated at row 21; S9, the whole range skipped again (`continue` restored), 20261127-001243Z-62693-000000 violated at row 22).

**[64](./64-public-relays-and-entitlement-hosts-move-to-us-regions.md)** public relays and the entitlement hosts move to US regions — Owed · deferred-feature · cost.

**[65](./65-public-relay-logging-and-metrics.md)** public-relay logging and metrics — Owed · hardening · cost.

**[66](./66-irohs-public-dns-fallback-is-on.md)** iroh's public DNS resolver fallback is on — Fixed · hardening · cost. Fixed: f38093b2, #832 (2026-11-09) — the mesh endpoint's resolver is built with the system configuration and iroh's public fallback tier off, for proxd and the agora's coordinator endpoint; the rule is normative (`invariants.md`, `.claude/rules/mesh.md`). Close text, proofs and the odin capture: the release-readiness PRD's T13p block (`results/T13p.jsonl`). True on a seat or relay once it runs a build that holds the change.

**[67](./67-entitlementd-never-deletes-ended-subscription-rows.md)** entitlementd never deletes ended subscription rows — Fixed · hardening · cost. Fixed: 2fda287b, b3b55b5e, 07fd82f7, #832 (2026-11-09) — entitlementd deletes a row 180 days after its paid period ends, on both rails, with `secure_delete` and the write-ahead log emptied after each delete; the sweep holds an `app_store` row Apple never reported as ended; `root delete <hash>` deletes one root's rows on request. Close text and proofs: the release-readiness PRD's T13q block (`results/T13q.jsonl`). True on a host once it runs a build that holds the change; production at the `future/0325` redeploy.

**[68](./68-the-subscription-view-omits-the-period-and-renewal-terms.md)** the subscription view omits the period and the renewal terms — Fixed · defect · medium · cost. Fixed: #828 (2026-11-09) — the purchase screen shows the price with its period ("$9.99 / year"; the price alone for a product with no subscription period) and one auto-renew sentence under the consent sentence (it renews automatically unless cancelled at least 24 hours before the current period ends; manage or cancel it in the subscription settings of the Apple Account), and says "free" only for a free-trial offer, a paid introductory offer showing no line; the wording and scope are operator-ruled (rr-ios-subscription-period-1, -2), and the three user-facing "Apple ID" strings became "Apple Account" in the same PR; deviations: the candidate fix said "the App Store account settings" and the ruled sentence names the Apple Account's subscription settings, and a free trial in a unit StoreKit adds later now shows no intro line; pinned by seven `@Test`s in `PeriodTextTests` (the period words, the price with and without a period, the free-trial line, no line for a paid offer), each red under at least one of six hand splices: patches `git apply`'d to `PeriodText.swift` and run through `ios/tools/simulator-tests.sh`, control 202 of 202, each splice failing only its named tests (A 2, B 4, C 1, D 2, E 1, F 1 of 202), outputs saved outside the repository (in the builder's worktree, not retained); these are xcodebuild results, NOT panoptest runs, since no Swift suite exists: the operator accepted them for this PR and ruled the suite owed (rr-ios-subscription-period-2, owed/release-readiness/t9/34); residuals: the wiring is unpinned (no test shows that `SubscriptionView` calls `PeriodText`, maps `paymentMode` or shows the new sentence; one simulator screenshot with `Proxenos.storekit` shows the yearly product with a free trial), and whether a returning subscriber is eligible for the introductory offer is not checked (owed/release-readiness/t13/74).

**[69](./69-no-18-plus-age-assurance.md)** no 18+ age assurance — Owed · deferred-feature · cost.

**[70](./70-the-beta-docs-privacy-text-has-drifted.md)** the beta docs' privacy text has drifted — Fixed · defect · medium · cost. Fixed: 5933bb14 (2026-11-27) — the three drift points are corrected in text. The tester notice (paragraph and TestFlight row) and the PRD's TestFlight row say Apple passes crash reports and feedback on to us, that we use them only to fix bugs and that they are kept in App Store Connect; the notice and the PRD row say the name-or-email notes are deleted within 30 days of the beta's end; `compose.beta.yaml`'s log comment says its mint and bind lines name no root. Deviations: the notice's log row and the PRD's log row already said so at 8ad68be7; the runbook's A6b is a fourth place that said a root fingerprint is logged, beyond the three the item names, and is corrected; the TestFlight table rows are beyond the item's `:39-40`; the PRD's §Disclosure is unchanged. Sweep (`scripts/prose-grep.sh` on 8ad68be7's tree for `root hash`, `root fingerprint`, `per voucher mint`, `per mint`, `mesh's root`, `voucher mint and bind` and `hash per`, over `docs/`, `ee/`, `crates/`, `ios/`, `app/` and `changelog.d/`; 143 distinct lines): updated, `compose.beta.yaml:76` and `docs/beta/operator-runbook.md:187`; left as history, `future/0189` (resolved), byzantion/phase-10's findings, PRD and M10.5b record, and this item's own text; left as true or about another thing, the other lines. No pin: text only.

**[71](./71-counsel-reviews-the-terms-and-privacy-text.md)** counsel reviews the terms and privacy text — Owed · hardening · cost.

**[72](./72-the-guest-images-and-the-appimages-host-libraries-ship-without-their-source-or-texts.md)** the guest images and the AppImage's host libraries ship without their source or texts — Owed · defect · medium · cost.

**[73](./73-production-subscription-rows-have-no-durable-copy.md)** production subscription rows have no durable copy — Owed · hardening · later-phase.

**[74](./74-the-intro-line-is-shown-without-an-eligibility-check.md)** the introductory line is shown without an eligibility check — Owed · defect · moderate · later-phase.

**[75](./75-some-shipped-crates-publish-no-licence-text-of-their-own.md)** some shipped crates publish no licence text of their own — Owed · hardening · later-phase.

**[76](./76-a-renewal-status-notice-that-overtakes-a-resubscribe-leaves-the-row-inactive.md)** a renewal-status notice that overtakes a resubscribe leaves the row inactive — Owed · defect · medium · later-phase.

<!-- owed/release-readiness/t13/77: unfiled -->

**[78](./78-the-release-jobs-sign-the-same-frontend-build-the-licence-texts-list.md)** the release jobs sign the same frontend build the licence texts list — Owed · hardening · low · cost.

<!-- owed/release-readiness/t13/79: unfiled -->

**[80](./80-a-deletion-request-misses-a-moved-subscribers-older-row.md)** a deletion request misses a moved subscriber's older row — Owed · defect · medium · later-phase.

**[81](./81-a-killed-ssh-leaves-its-mesh-dial-running.md)** a killed ssh leaves its mesh dial running on Unix — Owed · defect · low · cost.

**[82](./82-a-windows-dial-can-end-a-session-with-a-stdout-error-line.md)** on Windows a dial can end a session with a `stdout:` error line and exit 255 — Owed · defect · low · cost.

**[83](./83-adding-a-mesh-member-needs-its-private-keys-on-the-composing-machine.md)** adding a mesh member needs that member's private keys on the composing machine — Owed · deferred-feature · later-phase.

**[84](./84-a-seat-started-on-lapsed-certs-stayed-unreachable-after-a-hot-installed-epoch.md)** a seat that started on lapsed certs stayed unreachable after a hot-installed epoch — Owed · defect · low · cost.

**[85](./85-no-outside-testers-mesh-while-a-company-machine-can-hold-its-coordinators-capability-key.md)** no outside tester's mesh is composed while a company machine can hold its coordinator's capability key — Owed · hardening · later-phase.

**[86](./86-public-infrastructure-addresses-and-the-seats-private-domain-are-in-the-tree.md)** public-infrastructure addresses and the seats' private domain are in the tree — Owed · hardening · later-phase.

**[87](./87-agoras-events-jsonl-doc-comment-says-only-slot-attributed-events-trace-at-debug.md)** agora's `events_jsonl` doc comment says only slot-attributed events trace at debug — Owed · defect · low · cost.

**[88](./88-a-mac-seats-daily-voucher-refresh-counts-awake-time-only.md)** a Mac seat's daily voucher refresh counts awake time only — Owed · defect · low · cost.

**[89](./89-a-mesh-seat-serves-its-audit-log-to-any-member-on-that-members-own-grant.md)** a mesh seat serves its audit log to any member on that member's own grant — Owed · hardening · later-phase.

**[90](./90-windows-has-no-install-or-service-path-for-the-daemon.md)** Windows has no install or service path for the daemon — Owed · limitation · later-phase.

**[91](./91-two-direct-simulator-runs-can-share-one-fresh-work-dir.md)** two direct simulator runs can share one fresh work dir — Owed · defect · low · cost.

**[92](./92-a-revoked-static-coordinator-keeps-its-live-connection-until-the-seat-restarts.md)** A revoked static coordinator keeps its live connection until the seat restarts — Fixed · defect · medium · later-phase. Fixed: 4fe8d6e9, c8d42a05, 0c33ab60, 951695a8, 5fded34a, c078fc44, b1e4eb32 and 7ab7ea20 (2026-11-29), and 91809efd (2026-11-30) — shipped: each coordinator client, static or derived, once a member list has installed, checks before every dial and every request that its coordinator is a member at this instant (crates/proxenos-mesh/src/coordinator.rs, `Gate`); a removed coordinator's session closes revoked (2) before any further request and the client parks until a later member list names it; a derived client the seat cancels for non-membership closes revoked too (951695a8); a cancel ends a session even while a request waits on an answer (5fded34a); a session held in a read, a request's answer or a Notify stream, re-checks the gate once per poll interval and closes with the refusal's own code (c078fc44), so a static client is closed within one poll interval of its coordinator's removal; a live session whose selected path transits a relay outside the ceiling closes relay-deauthorized (5) and redials, with a wait that grows after each such close to 60 s plus up to 15 s of jitter (0c33ab60), decided by the refusal that closed the session, never a fresh read of the path or the ceiling (b1e4eb32), and a session a refusal closed is not closed a second time when shutdown lands at the same moment (91809efd); a directory listing from a non-member is dropped, and a non-member static coordinator's session and directory slice are pruned (rr-k1-coordinator-gate-1); deviations: a valid newer member list that a removed coordinator already had in flight at the install still installs, since every source feeds the one install gate, which judges the list against the seat's own pinned root; the live-path relay check is pinned with a stub's path report, and a live connection through a dropped relay was NOT run (a hermetic relay needs a certificate the rig cannot make); after a whole-fleet certificate lapse no mesh path delivers a member list (`future/0120`); a coordinator that stays a member and never answers still stalls that client's polling, with no time bound (owed release-readiness/t13/116); the relay check reads the connection's path from the session's first request, right after connect, and what that path reads then was never measured (owed release-readiness/t13/118); pins, proved at 4fe8d6e9 against the control 20261129-062659Z-71620-000000 (VIOLATED, 5 selected / 0 failed; a first control run recorded dirty): `a_static_coordinator_a_snapshot_removes_gets_no_request_and_is_closed_revoked` and `a_coordinator_removed_mid_session_gets_no_request_and_is_not_redialed` (splice T1, the per-request membership check removed: 20261129-062227Z-41848-000000 MET, 5 selected / 2 failed), `a_parked_coordinator_client_dials_again_once_its_target_is_a_member` (T2, the park returning: 20261129-062252Z-42869-000000 MET, 5 / 1; T6, the park's own check removed: 20261129-062338Z-45664-000000 MET, 1 / 1), `a_coordinator_session_on_a_relay_outside_the_ceiling_closes_relay_deauthorized` (T3: 20261129-062301Z-43467-000000 MET, 5 / 1), and `a_removed_static_coordinators_listing_adds_nothing_and_its_slice_is_pruned` (T4, the listing drop removed: 20261129-062310Z-43956-000000 MET, 5 / 1; T5, the prune removed: 20261129-062319Z-44532-000000 MET, 5 / 1); and at c078fc44 against the control 20261129-215015Z-5782-000000 (VIOLATED, 5 selected / 0 failed), one splice and one pin per run, each MET, 1 selected / 1 failed: `a_coordinator_only_reachable_over_a_dropped_relay_is_redialed_with_a_growing_backoff` (B, the wait reset after a relay-deauthorized close: 20261129-215121Z-8569-000000), `a_derived_client_cancelled_for_non_membership_closes_revoked` (R1, every cancel closing shutdown: 20261129-215139Z-9318-000000), `a_coordinator_request_that_is_never_answered_does_not_outlive_the_cancel` (R5, the cancel racing only the pass's branch futures: 20261129-215230Z-11406-000000), and `a_static_coordinator_that_never_answers_a_fetch_is_closed_at_the_next_recheck` and `a_static_coordinator_that_never_finishes_a_notify_is_closed_at_the_next_recheck` (P4, the re-check removed: 20261129-215304Z-13382-000000 and 20261129-215319Z-14317-000000); and at 7ab7ea20 against the control 20261130-023139Z-75703-000000 (VIOLATED, 12 selected / 0 failed), one splice and one pin per run, each MET, 1 selected / 1 failed: `a_relay_refusal_grows_the_wait_even_if_the_path_then_reads_direct` and `a_lost_session_resets_the_wait_even_if_the_path_then_reads_a_dropped_relay` (S5, the wait decided by a fresh read of the gate after the session: 20261130-023251Z-78348-000000 and 20261130-023258Z-79142-000000), and the ten pins above again, each splice re-cut at 7ab7ea20: B 20261130-023304Z-79618-000000, R1 20261130-023312Z-80234-000000, R5 20261130-023320Z-80815-000000, P4 20261130-023328Z-81267-000000 and 20261130-023336Z-81910-000000, T1 20261130-023342Z-82304-000000 (the first pin) and 20261130-023533Z-86916-000000 (the second), T2 20261130-023753Z-94309-000000, T6 20261130-023809Z-95321-000000, T3 20261130-024101Z-16709-000000, T4 20261130-024117Z-17696-000000 and T5 20261130-024134Z-21259-000000 (the earlier runs stay their first proofs); one stated deviation from the frozen predictions: T1's first-pin run 20261130-023342Z-82304-000000 panicked at tests/coord_serving.rs:1067, the next line of the same statement, where the prediction said :1066 (a miscount inside the predicted statement); and at 05c1443b against the control 20261130-081246Z-24325-000000 (VIOLATED, 3 selected / 0 failed): `a_refused_session_is_closed_once_when_shutdown_lands_with_the_refusal` (the guard removed, so the shutdown branch closes again: 20261130-082109Z-63167-000000 MET, 1 selected / 1 failed).

**[93](./93-rebuilding-a-mesh-is-leave-then-join-on-every-machine.md)** Rebuilding a mesh is leave, then join, on every machine — Owed · deferred-feature · later-phase.

**[94](./94-machine-names-are-not-shared-across-a-mesh.md)** Machine names are not shared across a mesh — Owed · deferred-feature · later-phase.

**[95](./95-a-relay-can-install-a-member-list-into-a-slot-it-has-just-pruned.md)** A relay can install a member list into a slot it has just pruned — Fixed · defect · medium · later-phase. Fixed: 784e0147, 51792846 (2026-11-16) — the slot fence: "still registered" is decided under the slot's install mutex in the same step as the commit (`AgoraState::gate_fenced`), the root's floor is read there and raised inside `commit`, and `prune` takes the slot's decision lock under `live` without waiting (51792846, #857's review), so a prune either lands before the decision (the install is refused; neither the set nor the floor moves) or leaves the slot alone for a later pass. The defect this item names stays closed: a decision and a detach remain one serialized step. Prompt reclaim is not promised: a slot whose decision is in flight at the instant of every tick is not reclaimed until one is not, which owed/release-readiness/t9/47 carries to the relay door's build. The change sits at the one shared entrance, `MeshSlot::install_by`, so it covers all three intakes (the boot seed, a re-evaluation and a member's publish), and a publish's condition stays "still registered", never "filled". The relay door's intake, built on the same branch as a test-only vehicle that serves nowhere, shares the fence. Deviation (the arbiter's rr-t13-95-close-1, provisional pending the review round): the interleaving pins drive a member's publish and the door, not the other two intakes. Neither can meet a prune mid-decision today: a boot-seeded slot is never pruned (`slots.rs` :819-821), and re-evaluation runs in the same tick task as prune, just before it (`lib.rs` :524, :529), so an interleaving pin for either has no reachable input. Both reach the same fenced entrance (`slots.rs` :289-304, :316-341), which A1 pins through publish. The residual: a second task for re-evaluation or prune, or a slot calling the unfenced single-mesh re-evaluate (`store.rs` :441-468), would need its own pin. Also unpinned: the floor half of the door's step 9 comparison, an equivalent mutant (for a filled slot the floor never exceeds the installed epoch) kept as defence (the arbiter's rr-join-r2-floor-1, provisional). Pinned by `a_prune_mid_publish_refuses_the_publish`, `prune_skips_a_slot_mid_publish_decision`, `prune_does_not_block_admission_during_a_decision` and `the_floor_rises_inside_the_decision`, and for the door by `a_prune_mid_intake_refuses_the_door` and `prune_skips_a_slot_mid_door_decision`. Each was red at its named assertion under its splice in a panoptest `discriminate-package` run inside the mac-dev lock at 32ed6ef8, MET with 1 run and 1 failed: the fenced check dropped, 20261116-202413Z-7122-000000; prune without the decision lock, 20261116-202418Z-7435-000000 (publish) and 20261116-202422Z-7734-000000 (door); prune waiting on the decision lock, 20261116-202425Z-7989-000000 (publish), 20261116-202459Z-9256-000000 (door) and 20261116-202533Z-10404-000000 (admission); the floor raised outside the decision, 20261116-202607Z-11517-000000; the door's decision without the registered check, 20261116-202646Z-14014-000000. The unspliced control, 20261116-202756Z-17229-000000, read VIOLATED with 20 of 20 passed. These replace the earlier proofs, run at 1fa1538b and at e4e81336 before #857's later fixes.

**[96](./96-join-and-leave-make-the-person-stop-the-daemon-first.md)** Join and leave make the person stop the daemon first — Owed · deferred-feature · later-phase.

**[97](./97-the-relay-picker-needs-a-typed-mesh-table-on-a-joined-machine.md)** The relay picker needs a typed `[mesh]` table on a joined machine — Owed · deferred-feature · later-phase.

**[98](./98-the-root-apps-keychain-service-string-is-renamed-before-outside-testers.md)** the root app's keychain service string is renamed before outside testers get builds — Owed · deferred-refinement · later-phase.

**[99](./99-the-local-dmg-build-does-not-check-bun-against-the-pin.md)** the local DMG build does not check bun against the pin and can rewrite the lockfile — Fixed · defect · low · cost. Fixed: 21165f7b, 7dd34bf3 and 5ff63cf7 (2026-11-17) — `scripts/build-app-dmg-macos.sh` compares `bun --version` with `.bun-version` before any build and refuses a mismatch, naming both versions and the fix, then installs with `bun install --frozen-lockfile`; step 3's bare install is gone. When that install fails, one line says so, that bun's own reason is printed above it, and names the fix by case: a lockfile that would change is updated in a reviewed change, anything else is fixed as bun names it (7dd34bf3, #865's review round: the first line called every failure a lockfile mismatch). Pinned by three `scripts/ci-gate-table.py` rows (5ff63cf7, #865's delta review; CI runs the table in agent-hooks) that hold the script to five known package-manager lines, with a comment in its step 0 pointing to them (rr-owed-verify-gate-rows-1): `local-dmg-refuses-an-unpinned-bun-before-any-bun-step`, `local-dmg-reaches-the-package-manager-only-by-its-known-lines` and `local-dmg-a-failed-install-stops-the-build`, proved to discriminate at 5ff63cf7 (record T13s; suite `ci-gate-table`, generic parser, expect pass, so a splice reads VIOLATED; read from the raw log): S-a (`39276374ce1b7881`, the version gate removed) `20261118-034610Z-63059-000000`, the first row; S-b (`3c58c12ba8e4c009`, a bare `bun install`) `20261118-034639Z-74389-000000`, the second; S-c (`3946409b58e74c90`, the install's `exit 1` made `true`) `20261118-034704Z-84971-000000`, the third; S-d (`94c63efa273ca621`, `--frozen-lockfile=false`) `20261118-034729Z-94361-000000`, the second; S-e (`62f11fb104743b47`, a `bunx` before the gate) `20261118-034750Z-3573-000000`, the first and second; S-f (`5d5d886739c914ae`, `bun i`) `20261118-034814Z-15294-000000`, S-g (`b43aeb9a60da15d9`, bun by its path) `20261118-034837Z-32123-000000`, S-h (`bcb36ea8bddc9339`, `"$PM" install`) `20261118-034858Z-41032-000000` and S-i (`00abc85594faea53`, a `bun update` after the gate) `20261118-034917Z-48718-000000`, each the second; each VIOLATED, exit 1, failing exactly those rows; control `20261118-034552Z-55363-000000` MET, 0 failing rows. Not seen by the rows: a package manager reached with no bun, manager or package-manager verb in its line (a name built at run time). Round 1's two pattern rows (7dd34bf3) are superseded, because the delta review showed them got round: S-a `20261118-022702Z-46916-000000` and S-b `20261118-022725Z-55115-000000` VIOLATED, control `20261118-022643Z-39341-000000` MET. Each refusal also shown to fire, in a scratch copy with no build (`results/transcripts/T13s/t13-99/`): a stub bun printing 1.4.4 refused, exit 1 (21165f7b); the pinned 1.4.2 with a dependency removed from the copy's `package.json` refused, exit 1, `bun.lock` byte-identical (at 21165f7b and again at 7dd34bf3, with the new line); a stub that reports 1.4.2 and fails its install as a network fault does, exit 1, the new line printed and no lockfile mismatch claimed (7dd34bf3). Not here: the bun binary's checksum (owed/release-readiness/t9/36); the AppImage build's own install (owed/release-readiness/t9/67). Deviation: none.

<!-- owed/release-readiness/t13/100: unfiled -->

<!-- owed/release-readiness/t13/101: unfiled -->

<!-- owed/release-readiness/t13/102: unfiled -->

<!-- owed/release-readiness/t13/103: unfiled -->

**[104](./104-the-mesh-fleet-operations-move-off-the-a2a-channel-to-a-stoa-channel-in-one-cutover-sitting.md)** the mesh's fleet operations move off the a2a channel to a stoa channel in one cutover sitting — Owed · defect · low · later-phase.

**[105](./105-the-audit-log-does-not-itself-refuse-a-retired-kind.md)** the audit log does not itself refuse a retired kind — Fixed · hardening · cost. Fixed: a12f81f4 (2026-11-27) — `SqliteAuditLog::append` refuses an event whose kind is in the new `RETIRED_KINDS` list with the new `AuditError::RetiredKind`, before it takes the write lock or opens the transaction, so nothing is written and no sequence number is used; `query` and `verify_chain` are unchanged, so a stored row of a retired kind still reads and verifies. The source scan `retired_audit_kinds_are_never_constructed` stays as the early warning, its kinds now read from `RETIRED_KINDS`. The phase-1 `AuditError` listing, the invariant and the agent guide's checklist line state the refusal (rr-retired-kind-texts-1). Pinned by `append_refuses_a_retired_kind_and_leaves_the_chain_unchanged`, proved to discriminate at a12f81f4 (record T13z): splice S1 (`9bac9a3a025d4ac9`, the refusal's `if` removed) discriminate `20261127-231625Z-4604-000000` MET, 1 selected / 1 failed; control `20261127-231643Z-5427-000000` VIOLATED, 1 selected / 0 failed. Two of its siblings, `append_or_log_on_a_retired_kind_writes_nothing` and `a_stored_retired_kind_row_still_reads_and_verifies`, are not spliced. Not here: a test fake that implements `AuditLog` without the log behind it does not refuse. Deviations: two, each ruled in review: `append_or_log` gained its own text for a refused retired kind, and the scan's doc no longer calls it frozen.

**[106](./106-the-beta-runbooks-part-a-names-the-pre-w2-shared-host.md)** The beta runbook's Part A, A10 included, still names the pre-W2 shared host — Owed · defect · low · cost.

**[107](./107-two-beta-steps-of-the-us-move-are-not-shown.md)** two beta steps of the US move are not shown — Owed · deferred-feature · low · cost.

**[108](./108-an-inbound-mesh-handshake-has-no-deadline.md)** an inbound mesh handshake has no deadline — Fixed · defect · medium · cost. Fixed: e79c4000 (2026-11-27), with bf1a799c (2026-11-27), 3d0b383f (2026-11-28) and 131a919f (2026-11-28) — each inbound handshake `IrohTransport::accept` drives has a deadline, `INBOUND_HANDSHAKE_DEADLINE` (30 s, a stated reason equal to proxenos-mesh's dial bounds, not a measurement): one not complete by it fails, is logged at debug and frees its slot, in the accept arm and the endpoint-closed drain. A compile-time check beside each of the five dial bounds holds it not above the deadline. Pinned by `a_handshake_that_never_completes_frees_its_slot_by_the_deadline`, proved to discriminate at 131a919f (record T13za): splice S1r (`cf3f982f73ab6e4c`, the deadline removed) `20261128-162531Z-53076-000000` MET, 1 selected / 1 failed; splice S2 (`a6960b6677cb5cd3`, the stalled dialers take no slot) `20261128-162525Z-52933-000000` MET, 1 selected / 1 failed; control `20261128-162544Z-53274-000000` VIOLATED, 1 selected / 0 failed. Not pinned: the abandoned connection's release on expiry, read from iroh 1.5.0's and noq 1.5.0's source. Deviations: the constant is public; an expired handshake logs its own message; the pin asserts more than `MAX_INFLIGHT_HANDSHAKES` started, not exactly one more. The full close text is T13za's (README).

**[109](./109-a-peer-that-keeps-opening-handshakes-can-still-fill-an-endpoints-handshake-slots.md)** a peer that keeps opening handshakes can still fill an endpoint's handshake slots — Owed · defect · medium · cost.

**[110](./110-a-seat-gives-no-warning-before-the-mesh-certificates-lapse.md)** A seat gives no warning before the mesh certificates lapse — Owed · hardening · cost.

**[111](./111-agora-still-judges-mesh-membership-without-the-clock.md)** Agora still judges mesh membership without the clock — Owed · defect · medium · later-phase.

**[112](./112-the-approval-runners-endless-line-test-missed-its-deadline-once-under-shared-load.md)** the approval runner's endless-line test missed its deadline once under shared load — Owed · limitation · later-phase.

**[113](./113-every-revocation-adds-an-audit-row-per-live-relay-or-tunnel.md)** every revocation adds an audit row per live relay or tunnel — Owed · limitation · fix-optimization.

**[114](./114-the-handshake-deadlines-dial-bound-checks-name-each-dial-site-by-hand.md)** the handshake deadline's dial-bound checks name each dial site by hand — Owed · hardening · later-phase.

**[115](./115-the-suspend-safe-expiry-wait-is-copied-in-the-host-ssh-relay-and-the-egress-proxy.md)** the suspend-safe expiry wait is copied in the host ssh relay and the egress proxy — Owed · hardening · fix-optimization.

**[116](./116-a-member-coordinator-that-never-answers-stalls-that-clients-polling.md)** A member coordinator that never answers stalls that client's polling — Owed · hardening · cost.

**[117](./117-an-attenuated-capabilitys-expiry-and-binding-are-not-bounded-by-its-parents.md)** an attenuated capability's expiry and binding are not bounded by its parent's — Owed · defect · low · second-opinion.

**[118](./118-a-coordinator-connections-path-at-connect-is-unmeasured.md)** A coordinator connection's path at connect is unmeasured, and the relay check runs on it — Owed · hardening · medium · later-phase.

**[119](./119-a-utf-16-file-with-no-bom-is-read-as-a-binary-by-the-address-check.md)** A UTF-16 file with no BOM is read as a binary by the address check — Owed · defect · low · fix-optimization.

**[120](./120-the-address-check-writes-its-per-line-check-three-times.md)** The address check writes its per-line check three times — Owed · deferred-refinement · cost.

**[121](./121-the-appimage-build-takes-its-appimage-tooling-from-unpinned-upstream-downloads.md)** The AppImage build takes its AppImage tooling from unpinned upstream downloads — Owed · hardening · cost.

**[122](./122-the-daemon-test-rig-leaks-proxd-when-its-discovery-wait-fails.md)** The daemon test rig leaks proxd when its discovery wait fails — Fixed · defect · minor · cost. Fixed: PR #908 (2026-12-08) — shipped crates/proxenos-daemon/tests/integration/common/mod.rs::attach_spawned; deviation the kill-and-reap is bounded at 10 s, restart's wait for the old proxd stays unbounded, and Drop still sends SIGKILL with no wait (Bounds); pin crates/proxenos-daemon/tests/integration/rig_discovery.rs::a_timed_out_attach_kills_and_reaps_the_child; run 20261208-193252Z-63569-000000 MET 0/1; applies when always

**[123](./123-daemon-e2e-files-that-spawn-proxd-with-their-own-wait-do-not-reap-it-on-failure.md)** Daemon e2e files that spawn proxd with their own wait do not reap it on failure — Owed · defect · minor · cost.

**[124](./124-p7-25-s-close-text-names-an-enforcement-posture-claude-md-s-status-no-longer-carries.md)** P7-25's close text names an enforcement posture CLAUDE.md's Status no longer carries — Owed · defect · low · cost.

<!-- owed/release-readiness/t13/125: unfiled -->

<!-- owed/release-readiness/t13/126: unfiled -->

<!-- owed/release-readiness/t13/127: unfiled -->

<!-- owed/release-readiness/t13/128: unfiled -->

**[129](./129-s8-of-the-writable-bind-live-test-fails-on-the-nested-frigg-guests.md)** S8 of the writable-bind live test fails on the nested frigg guests — Owed · defect · moderate · later-phase.

**[130](./130-a-firecracker-live-test-that-fails-before-destroy-leaves-an-empty-per-vm-slice.md)** A Firecracker live test that fails before destroy leaves an empty per-VM slice — Owed · defect · minor · later-phase.

<!-- owed/release-readiness/t13/131: unfiled -->

**[132](./132-a-large-binary-written-to-the-9p-share-is-slow-under-nested-virtualization.md)** A large binary written to the 9p share is slow under nested virtualization — Owed · limitation · later-phase.

**[133](./133-the-9p-share-s-serve-loop-reads-and-writes-its-socket-unbuffered.md)** The 9p share's serve loop reads and writes its socket unbuffered — Owed · defect · minor · later-phase.

**[134](./134-the-docs-and-one-code-comment-say-cache-none-refuses-the-mmap-an-exec-needs.md)** The docs and one code comment say `cache=none` refuses the mmap an exec needs — Owed · defect · trivial · later-phase.

**[135](./135-the-base-image-doc-says-the-9-4-s8-probe-ran-an-esbuild-that-was-descoped.md)** The base-image doc says the 9.4 S8 probe ran an esbuild that was descoped — Owed · defect · trivial · later-phase.

**[136](./136-the-self-hosted-runner-doc-times-the-writable-bind-live-test-with-its-old-s8.md)** The self-hosted runner doc times the writable-bind live test with its old S8 — Owed · defect · trivial · later-phase.

**[137](./137-the-rig-s-attach-error-for-an-exited-proxd-is-not-pinned-against-a-false-kill-cause.md)** The rig's attach error for an exited proxd is not pinned against a false kill cause — Owed · defect · trivial · cost.

**[138](./138-t13-122-is-closed-fixed-with-a-discrimination-run-for-one-of-its-two-pins.md)** t13/122 is closed Fixed with a discrimination run for one of its two pins — Owed · defect · minor · cost.

**[139](./139-the-firecracker-live-tests-self-skip-to-a-pass-with-no-require-switch-consulted.md)** The Firecracker live tests self-skip to a pass with no require switch consulted — Owed · defect · minor · cost.

**[140](./140-the-windows-lane-has-no-target-size-guard.md)** The windows lane has no target/ size guard — Owed · hardening · cost.

**[141](./141-a-warm-macos-lane-job-recompiled-proxenos-sandbox-and-its-dependents.md)** A warm macos-lane job recompiled proxenos-sandbox and its dependents — Owed · limitation · later-phase.

**[142](./142-the-queue-watch-cannot-see-a-linux-job-waiting-with-no-runner.md)** The queue watch cannot see a `linux` job waiting with no runner — Owed · hardening · later-phase.

**[143](./143-a-failed-nightly-target-delete-leaves-an-aside-that-nothing-removes.md)** A failed nightly target/ delete leaves an aside that nothing removes — Owed · limitation · cost.

**[144](./144-the-daemon-e2e-tests-on-the-linux-guests-fail-unpacking-their-images-into-tmp.md)** The daemon e2e tests on the Linux guests fail unpacking their images into /tmp — Owed · defect · moderate · cost.

**[145](./145-no-routine-run-tests-the-hosted-linux-lane-the-failover-relies-on.md)** No routine run tests the hosted `linux` lane the failover relies on — Owed · hardening · later-phase.

**[146](./146-the-daily-hosted-linux-cache-refresh-outlived-its-routine-consumer.md)** The daily hosted `linux` cache refresh outlived its routine consumer — Owed · deferred-refinement · cost.

**[147](./147-the-attach-relay-stalls-on-a-1-mib-full-duplex-echo.md)** The attach relay stalls on a 1 MiB full-duplex echo — Fixed · defect · moderate · cost. Fixed: PR #925 (2026-12-09) — shipped crates/proxenos-test-client/src/attach_relay.rs::relay; deviation `--raw` is not stall-free: in the final live run it stalled 1 of 3 at 1 MiB and plain mode 3 of 3, a daemon-side stall that owed/release-readiness/t13/151 holds (traced for plain, inferred for `--raw`); pin crates/proxenos-test-client/src/attach_relay.rs::p1_a_1_mib_echo_completes; run 20261210-040117Z-19657-000000 MET 0/2; applies when always

**[148](./148-a-throwaway-proxd-s-native-linux-sandbox-exits-at-create-on-odin.md)** A throwaway proxd's native_linux sandbox exits at create on odin — Owed · limitation · cost.

<!-- owed/release-readiness/t13/149: unfiled -->

<!-- owed/release-readiness/t13/150: unfiled -->

**[151](./151-attach-stalls-on-a-1-mib-echo-in-the-daemon-s-control-channel.md)** Attach stalls on a 1 MiB echo in the daemon's control channel — Owed · defect · moderate · cost.

<!-- owed/release-readiness/t13/152: unfiled -->

<!-- owed/release-readiness/t13/153: unfiled -->

<!-- owed/release-readiness/t13/154: unfiled -->

<!-- owed/release-readiness/t13/155: unfiled -->

<!-- owed/release-readiness/t13/156: unfiled -->

<!-- owed/release-readiness/t13/157: unfiled -->

<!-- owed/release-readiness/t13/158: unfiled -->

<!-- owed/release-readiness/t13/159: unfiled -->

<!-- owed/release-readiness/t13/160: unfiled -->

<!-- owed/release-readiness/t13/161: unfiled -->

<!-- owed/release-readiness/t13/162: unfiled -->

<!-- owed/release-readiness/t13/163: unfiled -->

<!-- owed/release-readiness/t13/164: unfiled -->

<!-- owed/release-readiness/t13/165: unfiled -->

<!-- owed/release-readiness/t13/166: unfiled -->

<!-- owed/release-readiness/t13/167: unfiled -->

<!-- owed/release-readiness/t13/168: unfiled -->

<!-- owed/release-readiness/t13/169: unfiled -->

<!-- owed/release-readiness/t13/170: unfiled -->

<!-- tracker:index:end -->

**Note (2026-11-15):** t13/77 and t13/79 stay unfiled. Both described #833's licence tool,
which #836 replaced; whether the defect class they name survives in the tool on `main` is
unchecked.
