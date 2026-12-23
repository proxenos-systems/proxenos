# owed/release-readiness/t7 — owed items
> **Phase:** Open

<!-- tracker:index:begin -->

**[01](./01-youki-mount-points-land-in-the-shared-base-image.md)** youki writes mount points into the shared base image — Owed · defect · low · cost.

**[02](./02-a-pre-fix-tampered-base-image-survives-the-upgrade.md)** a base image tampered before the fix survives the upgrade — Fixed · defect · low · cost. Fixed: #682 (2026-10-18) — the wipe in `unpack_if_needed` first restores owner `rwx` on every directory (`restore_owner_dir_access`, never following a symlink), the daemon runs it only after the native reconcile's kill pass over the restart survivors it can identify, and T7e's changed image re-unpacks every upgraded host; deviation: the robust wipe and the reorder in place of the release-note remedy first ruled, and no forced re-unpack (operator rulings, 2026-10-18); pinned by `a_locked_tree_re_unpacks` (red without the repair; defers as root, and fails there under `PROXENOS_REQUIRE_LIVE_SANDBOX`) and `the_wipe_leaves_a_symlinks_target_untouched` (red when the walk follows symlinks: both no-follow guards removed; either alone stays green), each under a verifier splice on odin; the order is pinned only by `main_wipes_the_base_image_after_the_native_reconcile`, a source-order pin and not a behavioural proof (red with the unpack moved back before the native reconcile, a verifier splice on odin and the Mac); no live pin is possible for it; residuals: an unidentifiable survivor, and an entry the daemon's user cannot chmod (both fail-closed).

**[03](./03-bump-libcontainer-to-0-7-before-release.md)** bump libcontainer/libcgroups 0.6.0 → 0.7.x before release — Fixed · hardening · later-phase. Fixed: PR #1041 (2026-12-23) — shipped Cargo.toml::libcontainer: libcontainer and libcgroups at =0.7.0 and oci-spec at =0.10.0, a mount source that is no folder or regular file is refused at create, and a container starts only when its first process is in its own cgroup; deviation 0.7.0 and not a later version (rr-t7-03-plan-1, owed t7/29), root mode was not run on 0.7.0 so future/0248 stays open, rootfs_ro_mount stays, the runs cited here kept their files on a tmpfs, not also on a plain file system, and the live micro-VM tests ran in CI only; pin crates/proxenos-sandbox::a_containers_limits_reach_its_cgroup, runs 20261223-202944Z-2208259-000000 MET 0/1, 20261223-202951Z-2209565-000000 MET 0/1 and 20261223-202959Z-2211865-000000 MET 0/1; pin crates/proxenos-sandbox::the_container_init_reaps_orphans_and_has_no_swap, run 20261223-203213Z-2238266-000000 MET 0/1; pin crates/proxenos-sandbox::state_written_by_libcontainer_0_6_0_still_loads, run 20261223-203006Z-2213171-000000 MET 0/1; pin crates/proxenos-sandbox::a_bind_source_is_a_folder_or_a_regular_file, runs 20261223-203012Z-2215468-000000 MET 0/1, 20261223-203032Z-2219230-000000 MET 0/1 and 20261223-203044Z-2221679-000000 MET 0/1; pin crates/proxenos-sandbox::a_single_socket_file_is_refused_as_a_bind_source, runs 20261223-203018Z-2216738-000000 MET 0/1, 20261223-203020Z-2216925-000000 MET 0/1 and 20261223-203041Z-2221492-000000 MET 0/1; pin crates/proxenos-sandbox::a_container_starts_only_in_its_own_cgroup, runs 20261223-203049Z-2222980-000000 MET 0/1 and 20261223-203126Z-2230042-000000 MET 0/1; pin crates/proxenos-sandbox::a_container_that_is_not_started_leaves_nothing, runs 20261223-203059Z-2225245-000000 MET 0/1, 20261223-203102Z-2225439-000000 MET 0/1, 20261223-203114Z-2227740-000000 MET 0/1, 20261223-203136Z-2231345-000000 MET 0/1 and 20261223-203149Z-2233655-000000 MET 0/1; pin crates/proxenos-sandbox::a_sent_kill_does_not_prove_the_init_gone, run 20261223-203205Z-2235973-000000 MET 0/1; applies when the opt-in Linux container tier runs a sandbox

**[04](./04-the-fleet-gate-runs-a-cached-entrypoint.md)** the fleet gate's live suites run a cached image's entrypoint — Owed · limitation · cost.

**[05](./05-the-per-exec-wall-time-is-not-enforced.md)** the per-exec wall time is not enforced — Fixed · defect · medium · cost. Fixed: 437f1f5f (2026-10-20) — the #690 merge, whose PR head `3cebd635` is the measured code head `cad77539` plus the T7g docs only; `ControlHost::exec_in`, the one exec site on every backend, races the exit frame against `ExecCommand.wall_time` (zero disables it); at the deadline it stops that exec with SIGTERM then SIGKILL, waiting up to `EXEC_STOP_GRACE` (5 s) after each, releases the caller with `TerminationReason::WallClockExceeded` and no exit code, and emits one `sandbox.exec_failed{reason: "wall_clock"}`; the entrypoint now signals a per-exec process group, and the sandbox-wide arm is `kill(-1)` plus the entrypoint; deviations: the T7g kickoff's `exec_id = 0` signal path was dropped for the per-exec stop (operator ruling, design A, 2026-10-19); the sandbox-wide arm also reaches attach sessions and `setsid`'d processes, and the per-exec group's entry lives until its pipes close, reaching a backgrounded member (both operator rulings in review); the test-client's 30 s default wall time is now enforced; an undelivered request is a wall-clock report, not an error; pinned by the live arm `exec_wall_clock::assert_per_exec_wall_clock` on each tier, red with the host deadline spliced out (non-author verifiers, AVF and odin's container and Firecracker arms), measured at cad77539 on AVF, container, Firecracker and HCS (T7g, `results/T7g.jsonl`); residuals (each releases the caller with an honest row): a stop that beats the exec's registration is dropped (owed release-readiness/t7/08); an entrypoint older than per-exec signals cannot confirm the stop (only the fleet gate's cached image can pair one with this daemon, owed release-readiness/t7/04); a process that left its exec's group (`setsid`) is out of the per-exec stop's reach, though the sandbox-wide signal reaches it.

**[06](./06-the-micro-vm-tier-refuses-read-only-binds.md)** the micro-VM tier refuses read-only binds — Owed · limitation · later-phase.

**[07](./07-a-long-runtime-dir-fails-sandbox-create-untyped.md)** a long runtime directory fails sandbox create as an untyped error — Fixed · defect · low · cost. Fixed: PR #1000 (2026-12-21) — shipped crates/proxenos-sandbox/src/backend/host_posture.rs::socket_path_refusal: a create whose socket path would pass Linux's 107 bytes is refused unavailable, with the path, its length, the limit and the fix, before anything is allocated, on the container and Firecracker tiers, and both are named at startup and the micro-VM tier's by proxenos-doctor virtualization; deviation the directory that counts is the state directory, not the runtime directory, and proxenos-doctor sandbox does not check the container tier's limit (owed t11/14); pin crates/proxenos-sandbox::a_socket_path_over_the_limit_is_refused_with_the_fix, run 20261222-052423Z-861951-000000 MET 0/1; pin crates/proxenos-sandbox::a_state_dir_too_long_for_a_socket_refuses_create_before_allocating, runs 20261222-052458Z-875664-000000 MET 0/1 and 20261222-052508Z-881923-000000 MET 0/1; pin crates/proxenos-sandbox::a_state_dir_too_long_for_a_mux_socket_fails_the_startup_probe, runs 20261222-053810Z-903856-000000 MET 0/1 and 20261222-053821Z-909118-000000 MET 0/1; pin crates/proxenos-sandbox::a_create_over_the_socket_path_limit_is_tier_unavailable, run 20261222-053855Z-923830-000000 MET 0/1; pin crates/proxenos-sandbox::tier_decision_names_every_missing_prerequisite, run 20261222-053935Z-937168-000000 MET 0/1; pin crates/proxenos-daemon::a_state_dir_too_long_for_sandbox_sockets_is_named_at_startup, run 20261222-054011Z-950528-000000 MET 0/1; pin crates/proxenos-sandbox::a_tierless_refusal_never_offers_a_container_that_cannot_be_created, run 20261222-060917Z-1066505-000000 MET 0/1; pin crates/proxenos-sandbox::a_tierless_refusal_offers_a_container_only_where_one_fits, runs 20261222-060949Z-1079485-000000 MET 0/1 and 20261222-060959Z-1085393-000000 MET 0/1; pin crates/proxenos-doctor::a_state_dir_too_long_for_a_micro_vm_is_a_failure_here_too, runs 20261222-061028Z-1098466-000000 MET 0/1 and 20261222-061029Z-1099086-000000 MET 0/1; applies when proxd runs a sandbox tier on Linux

**[08](./08-a-stop-signal-that-beats-the-exec-registration-is-dropped.md)** a per-exec stop signal that beats the exec's registration is dropped — Owed · defect · low · second-opinion.

**[09](./09-the-firecracker-api-socket-stays-live-after-boot.md)** The Firecracker API socket stays live after boot — Fixed · defect · medium · cost. Fixed: 8dcdca26 (2026-10-20) — proxd unlinks `${state_dir}/fc/<id>/api.sock` right after `InstanceStart`, in the harness-image build (PR A), not the egress-hardening round (operator ruling D8 (a), 2026-10-20), so no new connection can reach the VMM's API once the VM runs; a failed unlink WARNs and the create goes on; deviation: the FC `PATCH /drives` arm was not run, and the unlink removes only the name: a process that connected in the boot window, before `InstanceStart`, keeps its connection (proxd's own connections, one per PUT, are closed by then; owed release-readiness/t7/15); pinned by `live_fc_the_running_vmm_alone_holds_the_image_lock` (the path is gone once the VM runs; red with the unlink spliced out, a non-author verifier on odin, 2026-10-20).

**[10](./10-the-container-off-startup-line-is-not-pinned-end-to-end.md)** the container-off startup line is not pinned end to end — Fixed · hardening · second-opinion. Fixed: PR #1000 (2026-12-21) — shipped crates/proxenos-sandbox/src/backend/host_posture.rs::level, the pure function that gives the startup line its level, and a test that starts a real proxd without and with the opt-in and reads the line; deviation none; pin crates/proxenos-sandbox::the_startup_level_follows_the_line, run 20261222-054046Z-964883-000000 MET 0/1; pin crates/proxenos-daemon::the_startup_line_says_whether_the_container_tier_is_on, run 20261222-054121Z-978651-000000 MET 0/1 with the opt-in ignored at the call and run 20261222-054128Z-979462-000000 MET 0/1 with the line logged at INFO whatever its level; applies when proxd runs on Linux

**[11](./11-the-hcs-wall-clock-arm-closes-a-row-on-an-unconfirmed-shutdown.md)** The HCS wall-clock arm closes a row on an unconfirmed shutdown — Fixed · defect · minor · later-phase. Fixed: 2bdee031 (2026-10-21) — shipped crates/proxenos-sandbox/src/backend/windows_uvm_supervisor_task.rs::enforce_wall_clock; deviation the supervisor WARNs on every unconfirmed attempt, not once as the candidate said, and the splice run fails at the test's first case (a refused stop), so the closed-pipe and connect-failure cases are asserted by the test but not shown to discriminate on their own; pin proxenos-sandbox::an_unconfirmed_hcs_wall_clock_stop_keeps_the_sandbox_active; run 20261222-033450Z-31188-000000 MET 0/1; applies when the HCS backend on Windows stops a sandbox at its wall-clock limit

**[12](./12-the-windows-daemon-e2e-falls-through-to-a-live-seat.md)** the Windows daemon end to end falls through to a live seat — Owed · defect · low · cost.

**[13](./13-a-container-tier-request-is-not-refused-on-windows-or-macos.md)** A container-tier request is not refused on Windows or macOS — Fixed · defect · minor · later-phase. Fixed: PR #1014 (2026-12-22) — shipped: macOS and Windows refuse a request for the container tier as `unavailable`, whatever `allow_container` says, at the registry's create door and, for a recipe, at launch before anything is issued (`container_gate`, 83558b09); a request that names no kind gets the platform's own sandbox (`kind_request_on`); in the app, Require virtualized is on and cannot be turned off there (532d0d31); ADR 0038, `invariants.md`, `vm-backends.md` and `harness-recipes.md` say so; deviation: the refusal is in the shared registry and launch doors, not in the HCS and AVF backends; a stored container recipe can also be corrected in the app, not only registered again, and one can still be registered there and is refused at launch; the function that plans a recipe's mounts keeps its container rows for macOS and Windows, which no launch reaches; the app's box has no automated test; the refusal has not run live on Windows, where CI runs the tests of both doors; pins, one cited batch at bd5fec7d on macOS with its predictions frozen first, each a `discriminate-package` run read MET with 1 run, 1 failed: a missing kind read as the container (`917089f19f6ccc31`), `a_kind_left_out_decodes_to_the_platforms_own_sandbox`: `20261222-195040Z-58695-000000`; the platform ignored (`252039781dc0f1a8`), `kind_request_proto_round_trips_and_pins_tags`: `20261222-195100Z-61015-000000`; the key admits off Linux (`830a1fe70c3ab993`), `off_linux_a_native_create_refuses_whatever_the_key_says`: `20261222-195107Z-61692-000000`; the refusal's first wording (`e3ce3ef222b67276`), `off_linux_a_native_create_refuses_whatever_the_key_says`: `20261222-195219Z-66540-000000`; no gate at the create door (`e0bf43aef8691433`), `a_container_create_is_refused_before_the_backend_runs`: `20261222-195112Z-61939-000000`; no gate at the launch door (`5d5a336b919e898a`), `a_container_recipe_off_linux_refuses_before_any_mint_until_it_is_changed`: `20261222-195119Z-62372-000000`; a recipe with no kind stored as a container (`89849d11fbe776b5`), `a_recipe_with_no_kind_is_stored_as_the_platforms_own`: `20261222-195135Z-64559-000000`; the CLI shows it as a container (`0be1ab1106875c25`), `recipe_json_shows_a_kind_left_out_as_the_platforms_own`: `20261222-195149Z-65148-000000`; another wire code (`f3907ed8f2247d6a`), `sandbox_management_through_ipc`: `20261222-195204Z-65913-000000` (this test's macOS part never runs in CI); controls VIOLATED, every test passed: `20261222-195232Z-67351-000000`, `20261222-195239Z-67622-000000`, `20261222-195243Z-67949-000000`, `20261222-195246Z-68147-000000`, `20261222-195250Z-68364-000000`

**[14](./14-a-nested-mount-needs-its-mount-point.md)** A mount nested under the harness image or a tmpfs needs its mount point — Owed · limitation · later-phase.

**[15](./15-a-pre-boot-api-socket-connection-outlives-the-unlink.md)** A connection made to the Firecracker API socket before boot outlives its unlink — Owed · defect · low · later-phase.

**[16](./16-a-stopped-hcs-uvm-keeps-its-harness-image-until-destroy.md)** A stopped HCS UVM keeps its harness image until destroy — Owed · defect · minor · later-phase.

**[17](./17-the-container-live-tests-pick-a-stale-base-image-from-target.md)** the container live tests can pick a stale base image from `target/` — Fixed · defect · medium · cost. Fixed: PR #982 (2026-12-21) — shipped crates/proxenos-sandbox/tests/integration/native_linux.rs::unpack_embedded_rootfs; deviation naming another image at test time no longer works and needs a build with PROXENOS_PREBUILT_BASE_IMAGE set, and a kept target/ can still embed an older entrypoint when only a crate it is built from changed (owed t7/27); pin crates/proxenos-sandbox::the_fixture_unpacks_the_image_this_build_embeds; run 20261222-002807Z-3062788-000000 MET 0/1; applies when the native-Linux live tests run on a build that embeds a base image

**[18](./18-the-app-does-not-show-the-sandbox-posture.md)** the app does not show the Linux sandbox posture — Owed · deferred-feature · later-phase.

**[19](./19-the-appimage-profile-path-has-not-run-on-a-desktop.md)** the AppImage's AppArmor profile path has not run on a desktop — Owed · limitation · cost.

**[20](./20-the-startup-caveat-names-a-profile-file-that-may-not-exist.md)** the startup caveat names a profile file that may not exist — Owed · defect · low · second-opinion.

**[21](./21-a-stale-profile-outlives-a-switch-to-an-external-proxd.md)** a stale AppArmor profile outlives a switch to an external proxd — Owed · defect · low · second-opinion.

**[22](./22-the-binary-copy-writes-through-a-symlinked-tmp.md)** the app's binary copy writes through a symlinked `.tmp` — Owed · hardening · second-opinion.

<!-- owed/release-readiness/t7/23: unfiled -->

**[24](./24-the-hcs-harness-image-release-blocks-an-async-worker.md)** The HCS harness image's release blocks an async worker — Owed · defect · low · fix-optimization.

**[25](./25-bun-1-4-2-still-bundles-emsign-ecc-root-ca-g3.md)** Bun 1.4.2 still bundles `emSign ECC Root CA - G3` — Fixed · defect · low · cost. Fixed: `40808cc1` and `0fa54dbb` (2026-11-19) — `.bun-version` and the four guest images' Bun donor move from 1.4.2 to 1.4.4 (donor index digest `sha256:93d5032fe06d163427822dc1598f420363759bb18155c9cc90eb1be05a64a19e`), and `BUN_G3_EXCEPTION` and its branch are deleted from `assets/guest-trust-check.sh`, so no Bun is exempt. Proved, and nothing more: (1) Bun 1.4.4's bundled root list (118 roots, `require("tls").rootCertificates` in the donor) holds neither `emSign ECC Root CA - G3` nor `AAA Certificate Services`; (2) it is the same set as Node 24.22.1's bundled roots, compared by SHA-256 of each certificate's DER (both sorted lists hash to `077fe6a7…`); (3) the trust check passes on the 1.4.4 donor and, with the exception gone, refuses the 1.4.2 donor (exit 1, `FAIL bun 1.4.2 bundled roots: distrusted emSign ECC Root CA - G3`), in a docker rig of the shipped stage's inputs (four rows, control included; raw logs and hashes in `results/transcripts/BunBump/`), and the macOS guest image built with the check on the 1.4.4 donor (`guest-trust-check: ok (node 24.22.1, bun 1.4.4)`). Deviations: (a) 1.4.4 STILL bundles `emSign Root CA - G1`: oven-sh/bun#46159 removed G1, G3, C1 and C3, and #46300 then regenerated the list from NSS 3.131.1 with no exclusion list, which restored G1 (this item's body says the upstream fix removes G1; that was true of #46159 only). G1 is not in the check's distrusted set, and Node 24.22.1 and Debian's `ca-certificates` 20250419+deb13u1 keep it too. (b) That Bun 1.4.4 refuses the eight compromised intermediates by key (#46300 says it ports Node's blocked-public-key check) is upstream's statement and is not tested here: `owed/release-readiness/t7/26`. (c) The pin is a docker-rig run, not a panoptest run: no panoptest suite runs `assets/guest-trust-check.sh` today. Its first run was an instrument error (docker looked for a file named `Dockerfile`), kept and re-run with `-f`; the rig ran on mac-dev's Docker (linux/arm64). In `results/transcripts/BunBump/`, odin's Firecracker and Windows guest builds of `ad9a6a9a` and CI's `guest-image-firecracker` (run 44522949960) each log `guest-trust-check: ok (node 24.22.1, bun 1.4.4)`; the Linux base image's own check line was not captured. (d) No Bun 1.4.4 Windows guest boot is claimed: `owed/release-readiness/t9/79`.

**[26](./26-bun-1-4-4s-refusal-of-the-eight-compromised-emudhra-keys-is-upstreams-claim.md)** Bun 1.4.4's refusal of the eight compromised eMudhra keys is upstream's claim, not tested here — Owed · limitation · cost.

**[27](./27-build-rs-keeps-an-old-agent-entrypoint-in-the-image-when-only-a-crate-it-is-built-from-changes.md)** `build.rs` keeps an old agent entrypoint in the image when only a crate it is built from changes — Owed · defect · medium · cost.

**[28](./28-the-linux-container-tier-never-writes-sandbox-create-failed.md)** The Linux container tier never writes `sandbox.create_failed` — Owed · defect · low · cost.

**[29](./29-libcontainer-to-0-9-or-later.md)** Move libcontainer and libcgroups from 0.7.0 to 0.9.x or later — Owed · hardening · later-phase.

**[30](./30-libcontainer-changes-proxds-working-directory-during-a-create.md)** libcontainer changes proxd's working directory during a create, and nothing keeps two creates apart — Owed · defect · medium · cost.

**[31](./31-proxd-never-collects-the-first-process-of-an-ended-container.md)** proxd never collects the first process of an ended container — Owed · defect · low · cost.

**[32](./32-a-failed-create-can-leave-a-container-or-its-folders-that-no-row-names.md)** A failed create can leave a container, or its folders, that no row names — Owed · defect · low · cost.

<!-- owed/release-readiness/t7/33: unfiled -->

<!-- owed/release-readiness/t7/34: unfiled -->

<!-- owed/release-readiness/t7/35: unfiled -->

<!-- owed/release-readiness/t7/36: unfiled -->

<!-- owed/release-readiness/t7/37: unfiled -->

<!-- owed/release-readiness/t7/38: unfiled -->

<!-- owed/release-readiness/t7/39: unfiled -->

<!-- owed/release-readiness/t7/40: unfiled -->

<!-- owed/release-readiness/t7/41: unfiled -->

<!-- owed/release-readiness/t7/42: unfiled -->

<!-- owed/release-readiness/t7/43: unfiled -->

<!-- owed/release-readiness/t7/44: unfiled -->

<!-- owed/release-readiness/t7/45: unfiled -->

<!-- owed/release-readiness/t7/46: unfiled -->

<!-- owed/release-readiness/t7/47: unfiled -->

<!-- owed/release-readiness/t7/48: unfiled -->

<!-- owed/release-readiness/t7/49: unfiled -->

<!-- owed/release-readiness/t7/50: unfiled -->

<!-- tracker:index:end -->
