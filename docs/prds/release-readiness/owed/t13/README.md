# owed/release-readiness/t13 — owed items
> **Phase:** Open

<!-- tracker:index:begin -->

**[01](./01-carry-the-frozen-door-in-the-dial-hook.md)** carry the frozen `IdentityAgent` door in the `dial` hook line — Owed · hardening · cost.

**[02](./02-the-mesh-does-not-reconnect-after-a-network-move.md)** the mesh does not reconnect after a network move — Owed · defect · medium · cost.

**[03](./03-a-dead-clients-session-waits-on-its-in-flight-exec.md)** a dead client's session waits on its in-flight exec — Owed · defect · moderate · cost.

**[04](./04-a-revoke-does-not-end-an-open-egress-tunnel.md)** a revoke does not end an open egress tunnel — Fixed · defect · medium · cost. Fixed: 56818343, 99efad29, 3e69bb43, 56b67e6e, e27a676c, #761 (2026-10-26) — every egress tunnel, TCP and `.mesh` on all four backends, now re-judges the authority it was admitted under for its whole life: the capability engine keeps a revocation generation (a `watch` counter) that both writers of `revoked_at` (`revoke`, `revoke_session_capabilities`) move once per revocation (each root of a cascade), after its store write and its `capability.revoked` rows, on every exit (a drop guard), exposed as the new trait method `CapabilityEngine::revocations` (operator ruling, 2026-10-25); the proxy subscribes before the CONNECT's check, and on a move, or once the wall clock passes the earliest capability expiry, re-runs `check` on the `NetworkPolicy` and the seat's `SshDial`, cutting the tunnel on a refusal as an unclean `network.connection_closed` after the engine's `capability.denied` (`revoked` or `expired`) and the existing once-per-capability WARN, with no new kind, reason or field; deviations: the expiry arm is folded in (arbiter ruling); the expiry is read from the CONNECT's own passes, the new getter `CapabilityCheckPass::expires_at` (operator ruling, 2026-10-25), never a second read; a move during the dial or connect is judged before the `200` (403 after `allowed`); the expiry wait sleeps in ≤ 1 s slices and re-reads the wall clock, because on macOS and Linux tokio's timer stops across a host suspend (cited: `proxenos-daemon`'s `host_clock`, which relies on that gap; on Windows `Instant` counts sleep, `docs/future/0154`, so there the slices are only redundant; the suspend arm was measured on Linux only (macOS unmeasured) 2026-10-26, by a throwaway test outside the tree (odin, Linux 7.2.11-200.fc44.x86_64, S3 `deep`, an in-process test rig (egress proxy, engine and audit log in one process; client an in-process duplex), a ~242 s suspend with the expiry 165 s into it: the cut landed on resume, 0.48 s before `PM: suspend exit` (journald's mapped kernel stamps put it 4 ms before `Waking up` and 32 ms before `Restarting tasks`, which a frozen process cannot do, so that mapping is off by tens of ms), while the connection's monotonic duration read 14.8 s across 257 s of wall clock (owed/release-readiness/t13/16); the no-suspend control cut 2.5 ms after the expiry; with vLLM holding 92.7 GiB (94,895 MiB) of VRAM, odin's pre-freeze stall ran 82-88 s and once was still unfrozen at 639 s (rebooted), cause assumed, so the measured run had the GPU empty, after a fresh boot, stall 5.3 s; macOS: a full-sleep figure is unmeasured — the one lid-sleep attempt (thor, macOS 27.0.1) fell in a network DarkWake, so the process was running at expiry and cut +3.7 ms; the monotonic clock read 116.0 s of 120.0 s wall)); pinned by seven tests in `egress/mesh_tests.rs` (`a_live_tcp_tunnel_is_cut_when_its_network_policy_is_revoked`, `a_live_mesh_tunnel_is_cut_when_its_ssh_dial_is_revoked`, `a_session_close_cuts_tcp_and_mesh_tunnels`, `a_revoke_elsewhere_leaves_a_live_tunnel_up`, `a_live_tunnel_is_cut_when_its_network_policy_expires`, `a_revoke_during_the_dial_refuses_before_the_200`, `revoking_the_parent_of_the_held_capability_cuts_the_tunnel`) and the engine's `the_revocation_generation_moves_on_both_revoke_paths`, `the_revocation_generation_moves_after_the_revoked_rows` and `a_failed_revoked_append_still_moves_the_generation`, each red under a splice (the cut arm made `pending()`: 5 of 5; the bump a no-op: every egress test but the expiry one, and all three engine tests; the pre-200 re-check off: the dial test alone; the pass's expiry dropped: the expiry test; the bump before a revocation's rows, in `revoke` or in a cascade root, or once per whole cascade: the after-the-rows test; no bump on the error exit, or two moves for one revoke: the failed-append test), the inflight permit and mesh slot asserted released on the cut and on the pre-`200` refusal; residuals: a cut tunnel records 0/0 bytes like the shutdown and copy-error closes (owed/release-readiness/t13/13); a cut closes the streams with FIN, not a reset, so bytes already handed to the kernel may still arrive; the subscribe-before-check order, constant-traffic fairness, the streams dropped before the close audit on every exit, and the one-poll back-off after an expiry wake whose re-check passes are argued, not tested; only the egress route is fixed: the host's tag-102 ssh door still checks once (owed/release-readiness/t13/14).

**[05](./05-no-revisions-table-for-a-launched-recipes-values.md)** no revisions table for a launched recipe's values — Owed · deferred-feature · later-phase.

**[06](./06-recipe-updated-is-appended-after-the-update-commits.md)** `recipe.updated` is appended after the update commits — Owed · hardening · cost.

**[07](./07-the-collection-refusal-is-lexical.md)** the collection refusal is lexical — Owed · hardening · later-phase.

<!-- owed/release-readiness/t13/08: unfiled -->

**[09](./09-the-apps-cached-lifecycle-cap-can-be-a-launchs.md)** the app's cached lifecycle capability can be a launch's — Owed · defect · low · cost.

**[10](./10-a-shutdown-abort-skips-the-session-teardown.md)** a shutdown abort skips the session teardown — Owed · defect · low · cost.

**[11](./11-an-async-launch-mints-grants-after-its-session-closed.md)** an async launch mints live grants after its session closed — Owed · defect · medium · cost.

**[12](./12-a-pre-move-ssh-connection-wedges-new-dials.md)** a pre-move ssh connection wedges new dials — Owed · defect · moderate · cost.

**[13](./13-an-unclean-tunnel-close-records-zero-bytes.md)** an unclean tunnel close records zero bytes — Owed · defect · low · fix-optimization.

**[14](./14-a-host-ssh-relay-outlives-a-revoke-from-another-session.md)** a host ssh relay outlives a revoke from another session — Owed · defect · medium · later-phase.

**[15](./15-a-session-close-revoke-stops-at-its-first-root-error.md)** a session-close revoke stops at its first root error — Owed · defect · low · cost.

**[16](./16-a-tunnels-close-duration-omits-host-suspend.md)** a tunnel's close duration omits host suspend — Owed · defect · low · later-phase.

**[17](./17-the-sealed-session-set-is-never-pruned.md)** the engine's sealed-session set is never pruned — Owed · deferred-refinement · fix-optimization.

**[18](./18-an-async-calibrate-runs-on-after-its-session-closed.md)** an async calibrate keeps resolving and benchmarking after its session closed — Owed · defect · low · second-opinion.

**[19](./19-issue-handle-accepts-a-pass-whose-capability-was-revoked.md)** issue_handle accepts a pass whose capability was revoked after its check — Owed · defect · low · second-opinion.

**[20](./20-a-busy-throttled-relay-stalls-interactive-ssh.md)** a busy throttled relay stalls interactive ssh past its bounds — Owed · design-input · later-phase.

**[21](./21-the-seal-lock-is-daemon-wide.md)** the seal lock is daemon-wide: every revoke pauses every mint — Owed · deferred-refinement · fix-optimization.

**[22](./22-a-launch-never-consults-its-fired-stop-before-the-create.md)** a launch never consults its fired stop before the pre-issues or the create — Owed · defect · low · second-opinion.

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

**[50](./50-evidence-verdicts-shortening-left-boundary-on-escaped-and-windows-spellings.md)** `evidence.mjs verdicts`: the shortening's left boundary on escaped and Windows spellings — Owed · defect · low · second-opinion.

**[51](./51-the-milestone-harnesses-predate-coord-publishs-stated-baseline.md)** the milestone harnesses predate coord-publish's stated baseline — Owed · limitation · cost.

**[52](./52-the-hcs-guest-cannot-hold-the-egress-refusal-notice.md)** the HCS guest cannot hold the egress refusal notice — Owed · limitation · later-phase.

**[53](./53-an-egress-refusal-flood-can-hold-the-whole-blocking-pool.md)** an egress refusal flood can hold the whole blocking pool — Owed · limitation · fix-optimization.

**[54](./54-an-egress-notice-publish-racing-teardown-can-leave-the-control-directory.md)** an egress notice publish racing teardown can leave the control directory — Owed · limitation · fix-optimization.

**[55](./55-the-avf-boot-line-pin-holds-one-remapped-field.md)** the AVF boot-line pin holds one remapped field — Owed · limitation · cost.

**[56](./56-no-live-firecracker-guest-reads-its-egress-refusal-notice.md)** no live Firecracker guest reads its egress refusal notice — Owed · limitation · cost.

**[57](./57-no-live-pin-asserts-the-pointer-bearing-refusal-status-line.md)** no live pin asserts the pointer-bearing refusal status line — Owed · limitation · cost.

**[58](./58-the-self-hosted-linux-guests-pre-job-floor-is-below-one-linux-jobs-need.md)** the self-hosted linux guests' pre-job floor is below one linux job's need — Owed · limitation · later-phase.

**[59](./59-proxd-bundles-and-the-linux-appimage-ship-licence-texts-for-firecracker-only.md)** proxd bundles and the Linux AppImage ship licence texts for Firecracker only — Owed · defect · medium · cost.

**[60](./60-the-updater-signature-does-not-bind-the-app-version.md)** the updater signature does not bind the app version — Owed · defect · medium · later-phase.

**[61](./61-the-updater-manifest-has-no-freshness-guarantee.md)** the updater manifest has no freshness guarantee (freeze attacks) — Owed · hardening · later-phase.

**[62](./62-the-release-path-hooks-remaining-spelling-and-consistency-gaps.md)** the release-path hook's remaining spelling and consistency gaps — Owed · hardening · low · later-phase.

**[63](./63-the-address-checks-diff-mode-passes-empty-input.md)** the address check's `--diff` mode passes empty input — Owed · defect · low · cost.

**[64](./64-public-relays-and-entitlement-hosts-move-to-us-regions.md)** public relays and the entitlement hosts move to US regions — Owed · deferred-feature · cost.

**[65](./65-public-relay-logging-and-metrics.md)** public-relay logging and metrics — Owed · hardening · cost.

**[66](./66-irohs-public-dns-fallback-is-on.md)** iroh's public DNS resolver fallback is on — Fixed · hardening · cost. Fixed: f38093b2, #832 (2026-11-09) — the mesh endpoint's resolver is built with the system configuration and iroh's public fallback tier off, for proxd and the agora's coordinator endpoint; the rule is normative (`invariants.md`, `.claude/rules/mesh.md`). Close text, proofs and the odin capture: the release-readiness PRD's T13p block (`results/T13p.jsonl`). True on a seat or relay once it runs a build that holds the change.

**[67](./67-entitlementd-never-deletes-ended-subscription-rows.md)** entitlementd never deletes ended subscription rows — Fixed · hardening · cost. Fixed: 2fda287b, b3b55b5e, 07fd82f7, #832 (2026-11-09) — entitlementd deletes a row 180 days after its paid period ends, on both rails, with `secure_delete` and the write-ahead log emptied after each delete; the sweep holds an `app_store` row Apple never reported as ended; `root delete <hash>` deletes one root's rows on request. Close text and proofs: the release-readiness PRD's T13q block (`results/T13q.jsonl`). True on a host once it runs a build that holds the change; production at the `future/0325` redeploy.

**[68](./68-the-subscription-view-omits-the-period-and-renewal-terms.md)** the subscription view omits the period and the renewal terms — Owed · defect · medium · cost.

**[69](./69-no-18-plus-age-assurance.md)** no 18+ age assurance — Owed · deferred-feature · cost.

**[70](./70-the-beta-docs-privacy-text-has-drifted.md)** the beta docs' privacy text has drifted — Owed · defect · medium · cost.

**[71](./71-counsel-reviews-the-terms-and-privacy-text.md)** counsel reviews the terms and privacy text — Owed · hardening · cost.

**[72](./72-the-guest-images-and-the-appimages-host-libraries-ship-without-their-source-or-texts.md)** the guest images and the AppImage's host libraries ship without their source or texts — Owed · defect · medium · cost.

**[73](./73-production-subscription-rows-have-no-durable-copy.md)** production subscription rows have no durable copy — Owed · hardening · later-phase.

<!-- owed/release-readiness/t13/74: unfiled -->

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

**[92](./92-a-revoked-static-coordinator-keeps-its-live-connection-until-the-seat-restarts.md)** A revoked static coordinator keeps its live connection until the seat restarts — Owed · defect · medium · later-phase.

**[93](./93-rebuilding-a-mesh-is-leave-then-join-on-every-machine.md)** Rebuilding a mesh is leave, then join, on every machine — Owed · deferred-feature · later-phase.

**[94](./94-machine-names-are-not-shared-across-a-mesh.md)** Machine names are not shared across a mesh — Owed · deferred-feature · later-phase.

**[95](./95-a-relay-can-install-a-member-list-into-a-slot-it-has-just-pruned.md)** A relay can install a member list into a slot it has just pruned — Fixed · defect · medium · later-phase. Fixed: 784e0147, 51792846 (2026-11-16) — the slot fence: "still registered" is decided under the slot's install mutex in the same step as the commit (`AgoraState::gate_fenced`), the root's floor is read there and raised inside `commit`, and `prune` takes the slot's decision lock under `live` without waiting (51792846, #857's review), so a prune either lands before the decision (the install is refused; neither the set nor the floor moves) or leaves the slot alone for a later pass. The defect this item names stays closed: a decision and a detach remain one serialized step. Prompt reclaim is not promised: a slot whose decision is in flight at the instant of every tick is not reclaimed until one is not, which owed/release-readiness/t9/47 carries to the relay door's build. The change sits at the one shared entrance, `MeshSlot::install_by`, so it covers all three intakes (the boot seed, a re-evaluation and a member's publish), and a publish's condition stays "still registered", never "filled". The relay door's intake, built on the same branch as a test-only vehicle that serves nowhere, shares the fence. Deviation (the arbiter's rr-t13-95-close-1, provisional pending the review round): the interleaving pins drive a member's publish and the door, not the other two intakes. Neither can meet a prune mid-decision today: a boot-seeded slot is never pruned (`slots.rs` :819-821), and re-evaluation runs in the same tick task as prune, just before it (`lib.rs` :524, :529), so an interleaving pin for either has no reachable input. Both reach the same fenced entrance (`slots.rs` :289-304, :316-341), which A1 pins through publish. The residual: a second task for re-evaluation or prune, or a slot calling the unfenced single-mesh re-evaluate (`store.rs` :441-468), would need its own pin. Also unpinned: the floor half of the door's step 9 comparison, an equivalent mutant (for a filled slot the floor never exceeds the installed epoch) kept as defence (the arbiter's rr-join-r2-floor-1, provisional). Pinned by `a_prune_mid_publish_refuses_the_publish`, `prune_skips_a_slot_mid_publish_decision`, `prune_does_not_block_admission_during_a_decision` and `the_floor_rises_inside_the_decision`, and for the door by `a_prune_mid_intake_refuses_the_door` and `prune_skips_a_slot_mid_door_decision`. Each was red at its named assertion under its splice in a panoptest `discriminate-package` run inside the mac-dev lock at 32ed6ef8, MET with 1 run and 1 failed: the fenced check dropped, 20261116-202413Z-7122-000000; prune without the decision lock, 20261116-202418Z-7435-000000 (publish) and 20261116-202422Z-7734-000000 (door); prune waiting on the decision lock, 20261116-202425Z-7989-000000 (publish), 20261116-202459Z-9256-000000 (door) and 20261116-202533Z-10404-000000 (admission); the floor raised outside the decision, 20261116-202607Z-11517-000000; the door's decision without the registered check, 20261116-202646Z-14014-000000. The unspliced control, 20261116-202756Z-17229-000000, read VIOLATED with 20 of 20 passed. These replace the earlier proofs, run at 1fa1538b and at e4e81336 before #857's later fixes.

**[96](./96-join-and-leave-make-the-person-stop-the-daemon-first.md)** Join and leave make the person stop the daemon first — Owed · deferred-feature · later-phase.

**[97](./97-the-relay-picker-needs-a-typed-mesh-table-on-a-joined-machine.md)** The relay picker needs a typed `[mesh]` table on a joined machine — Owed · deferred-feature · later-phase.

**[98](./98-the-root-apps-keychain-service-string-is-renamed-before-outside-testers.md)** the root app's keychain service string is renamed before outside testers get builds — Owed · deferred-refinement · later-phase.

**[99](./99-the-local-dmg-build-does-not-check-bun-against-the-pin.md)** the local DMG build does not check bun against the pin and can rewrite the lockfile — Owed · defect · low · cost.

<!-- tracker:index:end -->

**Note (2026-11-15):** t13/77 and t13/79 stay unfiled. Both described #833's licence tool,
which #836 replaced; whether the defect class they name survives in the tool on `main` is
unchecked.
