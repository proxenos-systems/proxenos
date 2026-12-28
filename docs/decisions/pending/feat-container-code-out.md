| Id | Date | Decision |
|---|---|---|
| rr-container-tier-removed-2 | 2026-12-27 | Operator: of eighteen tests that closed records cite and that ran the container's code, six go, eleven check the VM's way instead, and one keeps a smaller table; the CI switch that made the container's probe tests fail instead of skip goes too. [§](#rr-container-tier-removed-2--the-tests-and-the-ci-switch-that-go-with-the-containers-code) |
| rr-container-tier-removed-3 | 2026-12-27 | Operator: a container sandbox that is open when proxd is updated gets no clean-up at startup, and the changelog calls the removal a breaking change without a further warning; `SandboxRegistry` loses `attribute_connection`. [§](#rr-container-tier-removed-3--no-clean-up-for-containers-open-at-the-update-and-the-lookup-by-process-id-goes) |
| rr-failed-create-names-1 | 2026-12-27 | Operator: the audit entry of a failed create names the user, the session and the task before the first public release (owed `t11/18`). [§](#rr-failed-create-names-1--a-failed-create-names-who-asked-for-it) |
| rr-release-old-image-text-1 | 2026-12-27 | Operator: the text of a release no longer says that the old container image cannot be rebuilt, because no release carries that image any more. [§](#rr-release-old-image-text-1--a-releases-text-no-longer-names-the-old-container-image) |

### rr-container-tier-removed-2 — the tests and the CI switch that go with the container's code

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** rr-container-tier-removed-1 takes the Linux container tier out. Its code stands partly in files that stay, and closed records cite tests of that code there. What becomes of those tests, and of the CI switch `PROXENOS_REQUIRE_SECCOMP_PROBE`?
- **Decision:** As recommended, on all points.
  1. Six cited tests go, because what they test goes. Two are of the app's AppArmor profile: `the_apparmor_profile_fills_only_a_plain_absolute_path` and `deploy_bundled_copies_writes_the_apparmor_profile_and_drops_a_stale_one`. Three are of the refusal notice that proxd wrote as a file on the host: `a_control_dir_notice_coalesces_only_the_byte_identical_line`, `a_control_dir_egress_notice_never_follows_a_link_or_creates_its_directory` and `a_failed_publish_never_changes_the_answer`. One is of the text for a host that blocks containers: `refusal_message_names_mode_and_every_remedy`.
  2. Eleven cited tests keep their names and check the notice that goes to a VM instead of the host's file: `the_same_refusal_within_a_second_is_coalesced_and_a_second_later_rewritten`, `a_held_notice_writer_holds_the_refusal_until_the_notice_lands`, `a_refusal_is_answered_only_after_its_notice_is_published`, `the_egress_notice_never_replaces_the_ssh_notice_in_either_order`, `two_concurrent_refusals_keep_both_lines`, `concurrent_refusals_through_clones_keep_both_lines`, `a_flood_of_hostile_hosts_is_one_unlisted_line_with_no_host_byte`, `an_undeliverable_notice_records_nothing_and_points_nowhere`, `a_refusals_notice_is_on_disk_when_it_is_answered_and_only_a_refusal_writes`, `an_unanswered_ask_times_out_and_its_notice_carries_the_timeout` and `the_coverage_table`.
  3. `a_non_enforcing_landlock_is_refused_where_required_or_writable` keeps its name with four rows instead of eight: proxd demanded Landlock only for a container, so that reason goes, and the refusal on a writable root stays.
  4. Each test of points 2 and 3 is first turned red by a deliberately broken version. Each citing record gets one dated line; the records themselves do not change.
  5. `PROXENOS_REQUIRE_SECCOMP_PROBE` goes from the linux job, with the line in `scripts/ci-gate-table.py` that demands it. The job stays required, and its other switches stay.
  6. The other cited tests of the container go on a list by name that the operator approved on 2026-12-23 and 2026-12-26. The dated lines at the citing records name them.
- **Why:** The reasons shown: the other way was to keep host code that nothing calls, only for its tests, and the switch would guard tests that no longer exist. The operator gave none of their own.
- **Supersedes:** rr-seccomp-2; rr-seccomp-20; rr-seccomp-4 (in part: the container profile's own list and its literal of the mask); rr-seccomp-12 (in part: point 1, the container profile's bullet). The same rule inside the VM stays

### rr-container-tier-removed-3 — no clean-up for containers open at the update, and the lookup by process id goes

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** Two things that rr-container-tier-removed-1 left open. First: proxd used to end leftover containers and close their entries when it started, and that code goes with the tier. What becomes of a container sandbox that is open when proxd is updated? Second: `SandboxRegistry` is frozen, which means changed only by a recorded ruling, and the removal takes a method out of it.
- **Decision:**
  1. The changelog calls the removal a breaking change and gives no further warning. There is no clean-up at startup. The new proxd can neither stop such a container nor close its entry, which stays listed as active.
  2. `SandboxRegistry` loses `attribute_connection`, the container tier's lookup by process id. `invariants.md` says so in both sections that call the trait frozen.
- **Why:** On the first point: nothing has been released yet, and there is no upgrade path ([ADR 0039](../0039-every-sandbox-is-a-virtual-machine.md)). A container normally ends by itself when proxd stops, because its first program ends with the connection; one that hangs goes on until the computer restarts (read in the code, and measured only on a micro-VM with the same start program). On the second point, the reason shown: nothing in the product called the method any more.
- **Supersedes:** none

### rr-failed-create-names-1 — a failed create names who asked for it

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** The audit entry of a create that was allowed and then failed names no user, session or task on any of the three systems, against the rule that every consequential entry carries a requestor. The finding was one line of owed `t7/28`, which was put after 1.0 with the Linux container tier. That tier goes. When is this fixed?
- **Decision:** Before the first public release, on Linux, macOS and Windows, as a small change of its own. No new audit kind, and the hash format stays.
- **Why:** The operator gave no reasons of their own. Shown beforehand: the harm is low, because the entry names the capability and the database shows its owner and the session that issued it; but audit entries are never changed, so each one written before the fix stays without the names.
- **Supersedes:** rr-container-tier-1 (in part: this one finding of `t7/28`)

### rr-release-old-image-text-1 — a release's text no longer names the old container image

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** The text of a release says that the old container image, which the AppImage and the Linux `proxd` bundle still carry, cannot be rebuilt the way the guests can. With the container's code gone, `proxd` no longer holds that image. Does the paragraph stay?
- **Decision:** It goes, with nothing in its place. The release still builds that image until a later change takes the build out too.
- **Why:** The operator gave no reasons of their own. Shown beforehand: on Linux, a `proxd` built with both archives named held none of the 39 sampled pieces that only the old image has, and one built without either image started and answered.
- **Supersedes:** none
