# owed/release-readiness/t7 — owed items
> **Phase:** Open

<!-- tracker:index:begin -->

**[01](./01-youki-mount-points-land-in-the-shared-base-image.md)** youki writes mount points into the shared base image — Owed · defect · low · cost.

**[02](./02-a-pre-fix-tampered-base-image-survives-the-upgrade.md)** a base image tampered before the fix survives the upgrade — Fixed · defect · low · cost. Fixed: #682 (2026-10-18) — the wipe in `unpack_if_needed` first restores owner `rwx` on every directory (`restore_owner_dir_access`, never following a symlink), the daemon runs it only after the native reconcile's kill pass over the restart survivors it can identify, and T7e's changed image re-unpacks every upgraded host; deviation: the robust wipe and the reorder in place of the release-note remedy first ruled, and no forced re-unpack (operator rulings, 2026-10-18); pinned by `a_locked_tree_re_unpacks` (red without the repair; defers as root, and fails there under `PROXENOS_REQUIRE_LIVE_SANDBOX`) and `the_wipe_leaves_a_symlinks_target_untouched` (red when the walk follows symlinks: both no-follow guards removed; either alone stays green), each under a verifier splice on odin; the order is pinned only by `main_wipes_the_base_image_after_the_native_reconcile`, a source-order pin and not a behavioural proof (red with the unpack moved back before the native reconcile, a verifier splice on odin and the Mac); no live pin is possible for it; residuals: an unidentifiable survivor, and an entry the daemon's user cannot chmod (both fail-closed).

**[03](./03-bump-libcontainer-to-0-7-before-release.md)** bump libcontainer/libcgroups 0.6.0 → 0.7.x before release — Owed · hardening · later-phase.

**[04](./04-the-fleet-gate-runs-a-cached-entrypoint.md)** the fleet gate's live suites run a cached image's entrypoint — Owed · limitation · cost.

**[05](./05-the-per-exec-wall-time-is-not-enforced.md)** the per-exec wall time is not enforced — Fixed · defect · medium · cost. Fixed: 437f1f5f (2026-10-20) — the #690 merge, whose PR head `3cebd635` is the measured code head `cad77539` plus the T7g docs only; `ControlHost::exec_in`, the one exec site on every backend, races the exit frame against `ExecCommand.wall_time` (zero disables it); at the deadline it stops that exec with SIGTERM then SIGKILL, waiting up to `EXEC_STOP_GRACE` (5 s) after each, releases the caller with `TerminationReason::WallClockExceeded` and no exit code, and emits one `sandbox.exec_failed{reason: "wall_clock"}`; the entrypoint now signals a per-exec process group, and the sandbox-wide arm is `kill(-1)` plus the entrypoint; deviations: the T7g kickoff's `exec_id = 0` signal path was dropped for the per-exec stop (operator ruling, design A, 2026-10-19); the sandbox-wide arm also reaches attach sessions and `setsid`'d processes, and the per-exec group's entry lives until its pipes close, reaching a backgrounded member (both operator rulings in review); the test-client's 30 s default wall time is now enforced; an undelivered request is a wall-clock report, not an error; pinned by the live arm `exec_wall_clock::assert_per_exec_wall_clock` on each tier, red with the host deadline spliced out (non-author verifiers, AVF and odin's container and Firecracker arms), measured at cad77539 on AVF, container, Firecracker and HCS (T7g, `results/T7g.jsonl`); residuals (each releases the caller with an honest row): a stop that beats the exec's registration is dropped (owed release-readiness/t7/08); an entrypoint older than per-exec signals cannot confirm the stop (only the fleet gate's cached image can pair one with this daemon, owed release-readiness/t7/04); a process that left its exec's group (`setsid`) is out of the per-exec stop's reach, though the sandbox-wide signal reaches it.

**[06](./06-the-micro-vm-tier-refuses-read-only-binds.md)** the micro-VM tier refuses read-only binds — Owed · limitation · later-phase.

**[07](./07-a-long-runtime-dir-fails-sandbox-create-untyped.md)** a long runtime directory fails sandbox create as an untyped error — Owed · defect · low · cost.

**[08](./08-a-stop-signal-that-beats-the-exec-registration-is-dropped.md)** a per-exec stop signal that beats the exec's registration is dropped — Owed · defect · low · second-opinion.

**[09](./09-the-firecracker-api-socket-stays-live-after-boot.md)** The Firecracker API socket stays live after boot — Fixed · defect · medium · cost. Fixed: 8dcdca26 (2026-10-20) — proxd unlinks `${state_dir}/fc/<id>/api.sock` right after `InstanceStart`, in the harness-image build (PR A), not the egress-hardening round (operator ruling D8 (a), 2026-10-20), so no new connection can reach the VMM's API once the VM runs; a failed unlink WARNs and the create goes on; deviation: the FC `PATCH /drives` arm was not run, and the unlink removes only the name: a process that connected in the boot window, before `InstanceStart`, keeps its connection (proxd's own connections, one per PUT, are closed by then; owed release-readiness/t7/15); pinned by `live_fc_the_running_vmm_alone_holds_the_image_lock` (the path is gone once the VM runs; red with the unlink spliced out, a non-author verifier on odin, 2026-10-20).

**[10](./10-the-container-off-startup-line-is-not-pinned-end-to-end.md)** the container-off startup line is not pinned end to end — Owed · hardening · second-opinion.

**[11](./11-the-hcs-wall-clock-arm-closes-a-row-on-an-unconfirmed-shutdown.md)** The HCS wall-clock arm closes a row on an unconfirmed shutdown — Owed · defect · minor · later-phase.

**[12](./12-the-windows-daemon-e2e-falls-through-to-a-live-seat.md)** the Windows daemon end to end falls through to a live seat — Owed · defect · low · cost.

**[13](./13-a-container-tier-request-is-not-refused-on-windows-or-macos.md)** A container-tier request is not refused on Windows or macOS — Fixed · defect · minor · later-phase. Fixed: PR #1014 (2026-12-22) — shipped: macOS and Windows refuse a request for the container tier as `unavailable`, whatever `allow_container` says, at the registry's create door and, for a recipe, at launch before anything is issued (`container_gate`, 83558b09); a request that names no kind gets the platform's own sandbox (`kind_request_on`); in the app, Require virtualized is on and cannot be turned off there (532d0d31); ADR 0038, `invariants.md`, `vm-backends.md` and `harness-recipes.md` say so; deviation: the refusal is in the shared registry and launch doors, not in the HCS and AVF backends; a stored container recipe can also be corrected in the app, not only registered again, and one can still be registered there and is refused at launch; the function that plans a recipe's mounts keeps its container rows for macOS and Windows, which no launch reaches; the app's box has no automated test; the refusal has not run live on Windows, where CI runs the tests of both doors; pins, one cited batch at bd5fec7d on macOS with its predictions frozen first, each a `discriminate-package` run read MET with 1 run, 1 failed: a missing kind read as the container (`917089f19f6ccc31`), `a_kind_left_out_decodes_to_the_platforms_own_sandbox`: `20261222-195040Z-58695-000000`; the platform ignored (`252039781dc0f1a8`), `kind_request_proto_round_trips_and_pins_tags`: `20261222-195100Z-61015-000000`; the key admits off Linux (`830a1fe70c3ab993`), `off_linux_a_native_create_refuses_whatever_the_key_says`: `20261222-195107Z-61692-000000`; the refusal's first wording (`e3ce3ef222b67276`), `off_linux_a_native_create_refuses_whatever_the_key_says`: `20261222-195219Z-66540-000000`; no gate at the create door (`e0bf43aef8691433`), `a_container_create_is_refused_before_the_backend_runs`: `20261222-195112Z-61939-000000`; no gate at the launch door (`5d5a336b919e898a`), `a_container_recipe_off_linux_refuses_before_any_mint_until_it_is_changed`: `20261222-195119Z-62372-000000`; a recipe with no kind stored as a container (`89849d11fbe776b5`), `a_recipe_with_no_kind_is_stored_as_the_platforms_own`: `20261222-195135Z-64559-000000`; the CLI shows it as a container (`0be1ab1106875c25`), `recipe_json_shows_a_kind_left_out_as_the_platforms_own`: `20261222-195149Z-65148-000000`; another wire code (`f3907ed8f2247d6a`), `sandbox_management_through_ipc`: `20261222-195204Z-65913-000000` (this test's macOS part never runs in CI); controls VIOLATED, every test passed: `20261222-195232Z-67351-000000`, `20261222-195239Z-67622-000000`, `20261222-195243Z-67949-000000`, `20261222-195246Z-68147-000000`, `20261222-195250Z-68364-000000`

**[14](./14-a-nested-mount-needs-its-mount-point.md)** A mount nested under the harness image or a tmpfs needs its mount point — Owed · limitation · later-phase.

**[15](./15-a-pre-boot-api-socket-connection-outlives-the-unlink.md)** A connection made to the Firecracker API socket before boot outlives its unlink — Owed · defect · low · later-phase.

**[16](./16-a-stopped-hcs-uvm-keeps-its-harness-image-until-destroy.md)** A stopped HCS UVM keeps its harness image until destroy — Owed · defect · minor · later-phase.

**[17](./17-the-container-live-tests-pick-a-stale-base-image-from-target.md)** the container live tests can pick a stale base image from `target/` — Owed · defect · medium · cost.

**[18](./18-the-app-does-not-show-the-sandbox-posture.md)** the app does not show the Linux sandbox posture — Owed · deferred-feature · later-phase.

**[19](./19-the-appimage-profile-path-has-not-run-on-a-desktop.md)** the AppImage's AppArmor profile path has not run on a desktop — Owed · limitation · cost.

**[20](./20-the-startup-caveat-names-a-profile-file-that-may-not-exist.md)** the startup caveat names a profile file that may not exist — Owed · defect · low · second-opinion.

**[21](./21-a-stale-profile-outlives-a-switch-to-an-external-proxd.md)** a stale AppArmor profile outlives a switch to an external proxd — Owed · defect · low · second-opinion.

**[22](./22-the-binary-copy-writes-through-a-symlinked-tmp.md)** the app's binary copy writes through a symlinked `.tmp` — Owed · hardening · second-opinion.

<!-- owed/release-readiness/t7/23: unfiled -->

**[24](./24-the-hcs-harness-image-release-blocks-an-async-worker.md)** The HCS harness image's release blocks an async worker — Owed · defect · low · fix-optimization.

**[25](./25-bun-1-4-2-still-bundles-emsign-ecc-root-ca-g3.md)** Bun 1.4.2 still bundles `emSign ECC Root CA - G3` — Fixed · defect · low · cost. Fixed: `40808cc1` and `0fa54dbb` (2026-11-19) — `.bun-version` and the four guest images' Bun donor move from 1.4.2 to 1.4.4 (donor index digest `sha256:93d5032fe06d163427822dc1598f420363759bb18155c9cc90eb1be05a64a19e`), and `BUN_G3_EXCEPTION` and its branch are deleted from `assets/guest-trust-check.sh`, so no Bun is exempt. Proved, and nothing more: (1) Bun 1.4.4's bundled root list (118 roots, `require("tls").rootCertificates` in the donor) holds neither `emSign ECC Root CA - G3` nor `AAA Certificate Services`; (2) it is the same set as Node 24.22.1's bundled roots, compared by SHA-256 of each certificate's DER (both sorted lists hash to `077fe6a7…`); (3) the trust check passes on the 1.4.4 donor and, with the exception gone, refuses the 1.4.2 donor (exit 1, `FAIL bun 1.4.2 bundled roots: distrusted emSign ECC Root CA - G3`), in a docker rig of the shipped stage's inputs (four rows, control included; raw logs and hashes in `results/transcripts/BunBump/`), and the macOS guest image built with the check on the 1.4.4 donor (`guest-trust-check: ok (node 24.22.1, bun 1.4.4)`). Deviations: (a) 1.4.4 STILL bundles `emSign Root CA - G1`: oven-sh/bun#46159 removed G1, G3, C1 and C3, and #46300 then regenerated the list from NSS 3.131.1 with no exclusion list, which restored G1 (this item's body says the upstream fix removes G1; that was true of #46159 only). G1 is not in the check's distrusted set, and Node 24.22.1 and Debian's `ca-certificates` 20250419+deb13u1 keep it too. (b) That Bun 1.4.4 refuses the eight compromised intermediates by key (#46300 says it ports Node's blocked-public-key check) is upstream's statement and is not tested here: `owed/release-readiness/t7/26`. (c) The pin is a docker-rig run, not a panoptest run: no panoptest suite runs `assets/guest-trust-check.sh` today. Its first run was an instrument error (docker looked for a file named `Dockerfile`), kept and re-run with `-f`; the rig ran on mac-dev's Docker (linux/arm64). In `results/transcripts/BunBump/`, odin's Firecracker and Windows guest builds of `ad9a6a9a` and CI's `guest-image-firecracker` (run 44522949960) each log `guest-trust-check: ok (node 24.22.1, bun 1.4.4)`; the Linux base image's own check line was not captured. (d) No Bun 1.4.4 Windows guest boot is claimed: `owed/release-readiness/t9/79`.

**[26](./26-bun-1-4-4s-refusal-of-the-eight-compromised-emudhra-keys-is-upstreams-claim.md)** Bun 1.4.4's refusal of the eight compromised eMudhra keys is upstream's claim, not tested here — Owed · limitation · cost.

<!-- owed/release-readiness/t7/27: unfiled -->

<!-- owed/release-readiness/t7/28: unfiled -->

<!-- owed/release-readiness/t7/29: unfiled -->

<!-- owed/release-readiness/t7/30: unfiled -->

<!-- owed/release-readiness/t7/31: unfiled -->

<!-- owed/release-readiness/t7/32: unfiled -->

<!-- owed/release-readiness/t7/33: unfiled -->

<!-- owed/release-readiness/t7/34: unfiled -->

<!-- owed/release-readiness/t7/35: unfiled -->

<!-- owed/release-readiness/t7/36: unfiled -->

<!-- owed/release-readiness/t7/37: unfiled -->

<!-- owed/release-readiness/t7/38: unfiled -->

<!-- owed/release-readiness/t7/39: unfiled -->

<!-- owed/release-readiness/t7/40: unfiled -->

<!-- tracker:index:end -->
