# owed/release-readiness/t4 — owed items
> **Phase:** Open

<!-- tracker:index:begin -->

**[01](./01-the-9p-tuning-arm-for-a-harness-home-is-unmeasured.md)** The 9p tuning arm for a harness home is unmeasured — Owed · design-input · later-phase.

**[02](./02-a-unix-socket-cannot-be-created-on-a-9p-share.md)** A unix socket cannot be created on a 9p share — Owed · limitation · later-phase.

**[03](./03-locks-do-not-exclude-across-a-9p-share.md)** Locks do not exclude between a guest and the host across a 9p share — Owed · limitation · later-phase.

**[04](./04-authenticated-encryption-of-the-harness-image.md)** Authenticated encryption of the harness image — Owed · hardening · later-phase.

**[05](./05-a-daemon-reset-harness-data-action.md)** A daemon "Reset harness data" action — Owed · deferred-feature · later-phase.

**[06](./06-harness-image-growth.md)** Harness image growth — Owed · deferred-feature · later-phase.

**[07](./07-a-read-only-helper-vm-to-inspect-a-harness-image.md)** A read-only helper VM to inspect or export a harness image — Owed · deferred-feature · later-phase.

**[08](./08-telemetry-file-growth-in-a-persisted-home.md)** Telemetry file growth in a persisted harness home — Owed · deferred-refinement · later-phase.

**[09](./09-a-host-crash-durability-test-of-the-avf-image-sync-mode.md)** A host-crash durability test of the AVF image's disk sync mode — Owed · hardening · later-phase.

<!-- owed/release-readiness/t4/10: unfiled -->

**[11](./11-the-guest-wide-writeback-sysctls-cost-on-a-workspace-share-is-unmeasured.md)** The guest-wide writeback sysctls' cost on a workspace share is unmeasured — Owed · limitation · later-phase.

**[12](./12-a-vm-tier-create-refusal-leaves-the-recipe-directory.md)** A VM-tier create refusal leaves the recipe's directory behind — Fixed · defect · low · later-phase. Fixed: PR #978 (2026-12-21) — shipped crates/proxenos-kernel/src/harness_folder.rs::remove_created_recipe_dir; deviation only the recipe's own directory is removed and never the collection, which every recipe shares, two launches the removal does not exclude are each refused once with no data lost (a folder-tier launch of the same recipe after an in-place kind change, and a second daemon on the same account that adopted the directory and has not made its image yet), and the exits before the create still leave the directory (owed t4/18); pin crates/proxenos-kernel::a_refused_vm_tier_create_leaves_no_recipe_dir_it_created; run 20261221-205541Z-2104369-000000 MET 0/1; applies when the harness role is the recipe's image, on Linux Firecracker and Windows HCS

**[13](./13-a-yellow-then-red-caution-sign-for-cert-and-grant-set-lapse.md)** a yellow, then red, caution sign for cert and grant-set lapse — Owed · deferred-feature · cost.

**[14](./14-a-reset-hung-avf-vm-keeps-its-row-and-its-harness-image.md)** A reset-hung AVF VM keeps its row ACTIVE and holds the harness image — Owed · defect · minor · later-phase.

**[15](./15-virtualization-framework-picks-the-avf-harness-images-format-from-its-content.md)** Virtualization.framework picks the AVF harness image's format from its content — Owed · defect · moderate · later-phase.

**[16](./16-avfs-harness-image-lock-outlives-destroy.md)** AVF's harness-image lock outlives destroy: VZ's lock is freed by task teardown, not under the ExitGate claimant — Owed · defect · moderate · later-phase.

**[17](./17-no-avf-rig-drives-the-harness-image-flush-arms.md)** No AVF rig drives the harness-image flush arms — Owed · hardening · later-phase.

**[18](./18-exits-before-create-leave-the-recipe-directory.md)** A launch that ends before create leaves the recipe's directory behind — Fixed · defect · low · later-phase. Fixed: PR #987 (2026-12-21) — shipped crates/proxenos-kernel/src/recipe_launch.rs::remove_image_dir_after_failed_create; deviation a launch dropped during the create or during the clean-up and a prepare that refuses its own directory still leave it, as the item says, and the second stop check and a failed mint have no folder test of their own because they reach the same clean-up as the tested exits; pin proxenos-kernel::a_failed_pre_issue_leaves_no_recipe_dir_it_created; run 20261222-013040Z-3675616-000000 MET 1/2; applies when the harness role is the recipe's image, on Linux Firecracker and Windows HCS

**[19](./19-a-harness-image-is-not-refused-below-a-relative-home.md)** A recipe's harness image is not refused below a home that is no absolute path — Owed · defect · minor · cost.

**[20](./20-the-sentence-behind-an-i-opens-on-hovering-only.md)** The sentence behind an (i) in the desktop app opens on hovering only — Owed · defect · low · later-phase.

**[21](./21-pi-and-opencode-answer-when-opened-from-the-app.md)** Pi and OpenCode answer when opened from the app — Fixed · defect · medium · later-phase. Fixed: PR #1158 (2026-12-28) — shipped crates/proxenos-recipes/src/defaults.rs::opencode_broker_recipe; deviation OpenCode has not been opened from the app on a Mac, and neither agent from the app on Windows; pin proxenos-recipes::the_default_model_is_one_the_setup_declares; run 20261229-030539Z-8811-000000 MET 0/1; applies when a recipe is seeded or registered after the change

**[22](./22-the-app-opens-every-agent-in-the-root-folder.md)** The app opens every agent in `/` — Fixed · defect · medium · later-phase. Fixed: dcf8c65661916c409edd93a291f605cd1b427ff8 (2026-12-29) — shipped app/src-tauri/src/attach.rs::workspace_folder; deviation a terminal opened while the launch's setup still runs, or after that setup failed, still starts in `/`, and so do `proxenos sandbox attach` without `--cwd` and `proxenos sandbox exec`; pin app/src-tauri/src/attach.rs::a_terminal_starts_in_the_workspace_of_its_own_launch; run 20261230-025332Z-26201-000000 MET 0/2; applies when the launch of a recipe with a workspace has completed

**[23](./23-what-happens-to-saved-recipes-after-an-update-of-proxenos.md)** What happens to saved recipes after an update of Proxenos — Owed · design-input · later-phase.

**[24](./24-opencode-and-hermes-get-a-broken-config-from-a-recipe-without-a-model.md)** OpenCode gets a broken config and Hermes's setup fails from a recipe without a model — Owed · defect · minor · later-phase.

**[25](./25-remove-and-launch-do-not-say-which-daemon-they-mean.md)** Remove and Launch in the app do not say which daemon they mean — Owed · defect · low · later-phase.

<!-- owed/release-readiness/t4/26: unfiled -->

<!-- owed/release-readiness/t4/27: unfiled -->

<!-- owed/release-readiness/t4/28: unfiled -->

<!-- owed/release-readiness/t4/29: unfiled -->

<!-- owed/release-readiness/t4/30: unfiled -->

<!-- owed/release-readiness/t4/31: unfiled -->

<!-- owed/release-readiness/t4/32: unfiled -->

<!-- owed/release-readiness/t4/33: unfiled -->

<!-- owed/release-readiness/t4/34: unfiled -->

<!-- owed/release-readiness/t4/35: unfiled -->

<!-- owed/release-readiness/t4/36: unfiled -->

<!-- owed/release-readiness/t4/37: unfiled -->

<!-- owed/release-readiness/t4/38: unfiled -->

<!-- owed/release-readiness/t4/39: unfiled -->

<!-- owed/release-readiness/t4/40: unfiled -->

<!-- tracker:index:end -->

**Note (2026-11-03):** the reservation of t4/10 (a reset signal for AVF's harness image) is
released. The operator ruled after #804's security review that t4/14 absorbs its subject: the
reset-signal fix is t4/14's first candidate. t4/10 stays unfiled.
