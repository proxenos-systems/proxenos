# t9/75 census: pins cited in closed docs that changed after the citation

This is the census for owed item `release-readiness/t9/75`. It is a one-time read of every test that a closed
doc cites as proof, and whether that test changed after the doc cited it. **Its dispositions are by group**
(ruling rr-pins-census-dispo-1, under "Dispositions"), and none of them re-checks a test.

**No group means a test was re-checked or re-spliced.** A group says only how a cited test came to change. A
disposition recorded for a whole group is written "known, not re-checked".

## What was run

- **Head H:** `3ee931d6092be07a671947201777ae47d85cfddb` (`origin/main` when the census ran).
- **Instrument:** `tools/evidence/evidence.mjs` at `cb9ef180e13dc5bc80496a58ab2d18a6bad5d44a` (sha256
  `2965a77fd8a91d51d29b601b8732f367dac58245ef79861a4ee99e307d26435b`); what it reads and its escape table are
  in `tools/evidence/README.md`, section `census`.
- **Commands**, from the repo root:

  ```
  node tools/evidence/evidence.mjs census 3ee931d6092be07a671947201777ae47d85cfddb > census.jsonl
  node docs/prds/release-readiness/results/t9-75-census/group.mjs 3ee931d6092be07a671947201777ae47d85cfddb > groups.jsonl
  ```

  The census took 5 min 13 s wall time on macOS and exited 0. `group.mjs` exited 0.
- **Inputs and outputs (sha256):**

  | File | sha256 |
  |---|---|
  | `census.jsonl` | `0ae060140d0efa91b5a5622fe1fc4f1ee03d178df96775c3732279ae392b7934` |
  | `closes.jsonl` | `98a6b4d096f333fc0aafadad13c22d01f7129f1c119f653c8ced1d37ecce5f9a` |
  | `group.mjs` | `4d3b378317f510e1d54e9c78d734502f9c4f2ee3d1786946d98075a0ab9d8baa` |
  | `groups.jsonl` | `4b6565cae376f6c3175254fc39f549c561c8bbd9adac6a9ba1f6f835fa04a290` |

An earlier run at the same H used the instrument before `cb9ef180`. That run read a test that is gone from its
file at both ends as unchanged since its last citation. That run is superseded and is not committed. Compared
row by row with its output, 31 of the 409 uncovered rows differ here and none changes class: 28 read "its test fn
is gone at H" where it read "a hunk lands inside it", and 9 read `since_last` "gone" where it read null (6 rows
are in both).

## Counts per class

The corpus has 209 closed docs. 189 of them cite at least one backticked name, giving 4698 (doc, name) pairs:

| Class | Pairs |
|---|---|
| unchanged | 1027 |
| changed, covered by a `Re-verified:` trailer | 301 |
| **changed, uncovered** | **409** |
| not a test fn at the citation, one at H (`test_after_citation`) | 5 |
| not a test fn | 2956 |
| no citing commit found | 0 |

For each of the 409 uncovered rows, the reason its open pins changed (one per open pin):

| Why | Pins |
|---|---|
| a hunk lands inside it | 293 |
| its file is deleted | 86 |
| its test fn is gone at H | 28 |
| its attributes or doc lines changed | 2 |

The 409 rows name 348 distinct tests (name and file).

**409 is a floor, not a complete count.** The kinds of change in the escape table's (a), (b), (d) and (f) are not
counted, and (c) and (g) can read a changed pin as covered, so a statement made from this census says "at least"
or "known so far", never "all".

## Groups

`group.mjs` puts each of the 409 changed-uncovered rows in one group, by the census's own fields; the first
group that matches wins. `groups.jsonl` has one line per row: doc, name, group, citing commit, close, the close's
rule and the open pins' files.

| Group | Rows | Distinct tests | Docs | Rows by track | What the rule shows | What it does not show | Disposition |
|---|---|---|---|---|---|---|---|
| moved-renamed-or-deleted | 114 | 88 | 34 | gortyn 60, future 31, v1.0 10, release-readiness 8, foundation 3, byzantion 2 | At H, an open pin's file or its test fn is gone from where the doc's citation found it. | Whether a same-named test elsewhere is the same test, or still fails when what it guards breaks. | owed t9/132: re-point or annotate each cite; pending |
| unchanged-since-a-later-citation | 60 | 59 | 23 | release-readiness 34, gortyn 23, future 3 | The test changed after the first citation, the doc wrote its name again later, and no open pin changed after that later citation. | That the later citation re-checked the test: writing a name again is not a splice. | recorded: known, not re-checked |
| unknown-close | 6 | 6 | 5 | gortyn 5, v1.0 1 | `closes.jsonl` derives no close for the doc (rules below), so no row is judged against a close. | Anything about when the change landed relative to the doc's close. | owed t9/131: re-splice; pending |
| same-phase-before-close | 103 | 93 | 17 | gortyn 95, byzantion 3, future 4, v1.0 1 | The test changed after the citation but before the doc's close, and no open pin changed from the close to H. | That anyone reviewed the edit at the close, or that the edited test still fails when what it guards breaks. | recorded: known, not re-checked |
| changed-after-close | 126 | 110 | 40 | gortyn 44, future 41, release-readiness 25, byzantion 10, v1.0 6 | An open pin changed after the doc's close (or, for a release-readiness close text, after its own citing commit). | Whether the change weakened the test. | owed t9/131: re-splice; pending |

A row's group is about the row, (doc, name). One test cited by two docs can sit in two groups.

## Dispositions

The operator chose the dispositions, one per group (ruling rr-pins-census-dispo-1). Each covers a whole group,
so no row's disposition says the test was re-checked. To list a group's rows, filter `groups.jsonl` on its
`group` field.

| Groups | Rows | Disposition |
|---|---|---|
| changed-after-close, unknown-close | 132 (113 distinct tests, 45 docs) | Owed `owed/release-readiness/t9/131`: one batch that re-splices each, Linux-only and Windows-only tests on the fleet's hosts. |
| moved-renamed-or-deleted | 114 (88 distinct tests, 34 docs) | Owed `owed/release-readiness/t9/132`: each cite is re-pointed to where the test now is, or annotated as gone. |
| same-phase-before-close, unchanged-since-a-later-citation | 163 | Recorded: known, not re-checked. |

**Pending.** Until t9/131 closes, the 132 citations in its groups are pending. Each names a test that changed
after its doc's close (or whose doc has no derived close), and none of them has been re-spliced since. This does
not block the repository going public. A re-point under t9/132 moves a citation and does not re-check its test.
The 163 recorded rows are not re-checked either. Like the census itself, these counts are a floor (see "Counts
per class").

## The close table (`closes.jsonl`)

`closes.jsonl` has one row per corpus doc: its close commit, or `null`, and the rule that gave it, with a note.
The table is committed as data. The script that derived it is not committed; its rules are these:

| Rule | Docs | How the close is found |
|---|---|---|
| `minor-bump` | 55 | A phase file (`docs/prds/{gortyn,byzantion,v1.0}/phase-N-*.md` or `docs/foundation/phase-N-*.md`): `docs/versioning.md` names the version that closed that phase in exactly one row; the close is the one commit that sets `[workspace.package] version` in `Cargo.toml` to it from an earlier version. |
| `status-line` | 103 | An owed or future item: the first commit that writes its `Fixed` or `Resolved` Status line (the note says when more than one commit wrote it). |
| `citing-commit` | 1 | The release-readiness README's `## Close texts` section: a close text is written at its close, so each row's close is its own citing commit. |
| `unknown` | 50 | None of the rules above gives one commit. |

The 50 unknown docs: 40 that no rule names: 32 gortyn results files and transcripts, the three track READMEs, and five
other docs outside the phase-file pattern (`gortyn/threat-model-review.md`, and in v1.0 `10.5-linux-app-polish.md`,
`8r-cleanup-milestone.md`, `phase-8.6-close-checklist.md`, `pre-1.0-release-readiness.md`), and 10 that a stricter reading of the phase rule leaves unknown:

- `foundation/phase-1` and `foundation/phase-2` (4 docs): their versioning row is `0.0.1`, the first version, so
  no commit bumps to it from an earlier one.
- `foundation/phase-4` and `v1.0/phase-10` (4 docs): `docs/versioning.md` has no close row for them.
- `v1.0/phase-3` (2 docs): its versioning row says the minor was stamped at a later milestone, so the bump is not
  that phase's close.

## Escape table, measured

What the census cannot see, from the `census` section of `tools/evidence/README.md`, with what this run measured:

- **(a) A pin cited as a suite, in prose or as a macro-generated test:** invisible; not measured.
- **(b) A doc whose text was copied in from elsewhere** gets a late citing commit, so a change before the copy is
  missed. The census cannot tell a copied doc from one written whole in one commit. Measured: 27 docs whose first
  commit adds more than 20 candidates, 993 candidates between them; 44 of those rows are among the 409 uncovered.
  Their unchanged rows are the ones a copy could hide. Listed below.
- **(c) A trailer for a same-named pin of another claim over-credits:** each of the 301 covered rows names its
  trailer in its pin's `cover` field in `census.jsonl`, so each can be read.
- **(d) A `cfg` on the module, or a Cargo edit outside the span:** invisible (as `touched`, `docs/future/0314`).
- **(e) A name cited before its test existed:** its own class, all 5 listed below.
- **(f) Work merged after H:** not in this census. Owed item t9/74 (`touched` reading pins that only docs cite)
  covers diffs after H.
- **(g) A cover read at the citation's path:** when the pin's file is renamed or deleted before the trailer, a
  later change to the test at its new path still reads covered. Not measured: 131 of the covered rows have a pin
  whose file is deleted at H, and each names its trailer in `cover`, so each can be read.

(b), the 27 docs:

| Doc | Its first commit | Candidates it adds | Of them changed-uncovered |
|---|---|---|---|
| `docs/prds/gortyn/results/M4.6-pins.md` | `85a483fd6fd6ef523d119dc20b30db54cfef95ca` | 136 | 25 |
| `docs/prds/byzantion/phase-4-fleet-aware-routing.md` | `6bbe9800edce7aa244a39ae01a98aec73e49e6b9` | 54 | 0 |
| `docs/prds/gortyn/phase-6-touch-approval.md` | `ac36251f00e34e640702efb9e07aae42c48604c0` | 50 | 0 |
| `docs/prds/v1.0/phase-1-milestone-1.3.md` | `2462c87000cbccdf912f77fca573b7ef6d9d1c5f` | 50 | 1 |
| `docs/prds/byzantion/phase-6-fleet-ui-and-relay-selection.md` | `c1d3ca77432e68f55f69d66f3051f864fe2d7247` | 48 | 0 |
| `docs/prds/byzantion/phase-3-cross-machine-identity.md` | `5d90608f06092fd0ba5b6564296c0faaefa17289` | 46 | 0 |
| `docs/prds/byzantion/phase-5-fleet-discovery-and-embedded-coordinator.md` | `b8879a3c198d0bfebeb386c471c4604aab9efccd` | 45 | 0 |
| `docs/prds/gortyn/phase-1-a3-cut-review.md` | `7eef3787ff75a07ba302481c74e18a5121e3efba` | 44 | 14 |
| `docs/prds/byzantion/phase-7-windows-seat.md` | `cc4042699c12b4dd88d3bfcae55de86007c3ade9` | 41 | 1 |
| `docs/prds/gortyn/phase-7-yubikey-approval.md` | `f70ff22c6451adcef7f69cc0bfc37e4bd459e50d` | 38 | 0 |
| `docs/prds/gortyn/phase-8-windows-fleet-ssh.md` | `087a9ae8ab4f1f57717d6389fe8ac65684bb66f3` | 37 | 0 |
| `docs/prds/v1.0/phase-1-pool-registry.md` | `fbec7a03dd9b06712a3c54ce8639d6942568a22c` | 33 | 0 |
| `docs/prds/v1.0/phase-1-milestone-1.5.md` | `710c2b98d01983724f032395125e3db7293aab1e` | 31 | 1 |
| `docs/prds/v1.0/phase-2-omlx-adapter.md` | `5f905d5373703313d2cb81c96d3a5e9d55cc3b30` | 28 | 0 |
| `docs/foundation/phase-3-summary.md` | `b0719831f54617ceb27d5a1f6d145bd116556719` | 27 | 1 |
| `docs/prds/v1.0/phase-3-network-policy.md` | `fa5e1953d9e58de5353af8ab95016564a5566084` | 27 | 1 |
| `docs/foundation/phase-3-credential-broker.md` | `9b70c875bcd7afcd18eb84e3e0f74b6f59814a88` | 26 | 0 |
| `docs/prds/byzantion/phase-2-fleet-coordination.md` | `0556d93ec38359b5e4dc8fe92810deb9fd221829` | 26 | 0 |
| `docs/prds/gortyn/results/M4.6-real-fleet.md` | `e7ab515a57518b84b099a7a9615df303889d7e07` | 25 | 0 |
| `docs/prds/v1.0/phase-2-design-notes.md` | `5f905d5373703313d2cb81c96d3a5e9d55cc3b30` | 25 | 0 |
| `docs/foundation/phase-2-capability-system.md` | `9b70c875bcd7afcd18eb84e3e0f74b6f59814a88` | 24 | 0 |
| `docs/prds/byzantion/phase-9-writable-workspace.md` | `978aeec6cc670c26a904e066cc8b945f102f9cac` | 23 | 0 |
| `docs/prds/v1.0/phase-6-routing.md` | `5672e90f5b0c2a43ddbb61def2dd725592509cf7` | 23 | 0 |
| `docs/foundation/phase-4-sandboxing-substrate.md` | `9b70c875bcd7afcd18eb84e3e0f74b6f59814a88` | 22 | 0 |
| `docs/prds/gortyn/results/M8.x-pins.md` | `99a677e9be3e75f6446dd2f21a3844110ed5c93b` | 22 | 0 |
| `docs/foundation/phase-2-summary.md` | `b0719831f54617ceb27d5a1f6d145bd116556719` | 21 | 0 |
| `docs/prds/gortyn/phase-3-code-security-review.md` | `22322b2b379ead46b3e74c813fc85a5a657eb0a4` | 21 | 0 |

(e), the 5 names cited before their test existed:

| Doc | Name | Citing commit |
|---|---|---|
| `docs/prds/byzantion/phase-9-writable-workspace.md` | `create_ro_bind_refused_writable_bind_accepted` | `978aeec6c` |
| `docs/prds/byzantion/phase-9-writable-workspace.md` | `live_fc_recipe_launch_claude_code_workspace_rw` | `978aeec6c` |
| `docs/prds/byzantion/phase-9-writable-workspace.md` | `live_sandbox_writable_bind_roundtrip` | `978aeec6c` |
| `docs/prds/byzantion/phase-9-writable-workspace.md` | `rename_at` | `7861cefeb` |
| `docs/prds/gortyn/phase-7-code-security-review.md` | `a_failed_rollback_leaves_the_stopped_unit_stopped` | `205f41832` |

## Hand sample

The groups were checked by hand against git, with a method that does not use `evidence.mjs`. From each group, 6 rows
were taken at even spacing through `groups.jsonl`'s order (all 6 rows of `unknown-close`), 30 rows in all; for each,
its first open pin's file. A pin's span at H was found by `awk`: from the `fn` line up over attribute, doc and
comment lines to the previous item boundary, and down to the `}` at the `fn` line's indentation. Commits touching
the span were counted with `git log -L <start>,<end>:<file> <from>..H`. What each group's rule predicts:

- moved-renamed-or-deleted: the file is absent at H, or present with no `fn <name>`; any same-named `fn` elsewhere
  in a `.rs` file is listed.
- unchanged-since-a-later-citation: at least 1 commit from the citation to H, and 0 from the later citation to H.
- unknown-close: at least 1 from the citation to H (and `closes.jsonl` has `close: null` for the doc).
- same-phase-before-close: at least 1 from the citation to H, and 0 from the close to H.
- changed-after-close: at least 1 from the close to H.

**Result: all 30 rows agree with their group.** The closes table has `close: null` for each of the 5 docs in the
`unknown-close` sample. Of the 6 moved rows, 5 have a file absent at H, each with a same-named `fn`
elsewhere; 1 has its file present without the `fn`, and no same-named `fn` anywhere.

Two caveats from the hand-check method. Neither changes a reading:

- `git log -L :<name>:<file>` (git's funcname form) silently matches nothing for an indented Rust `fn` under git's
  default funcname heuristic, so the check uses explicit line ranges.
- A range that starts at the `#[test]` line misses edits to the doc lines above it. In an earlier sample, one
  test's only change was to its doc lines. The ranges here start above the doc lines, as the census's span does.

The 30 rows:

| Group | Doc | Test | File | At H |
|---|---|---|---|---|
| moved-renamed-or-deleted | `docs/foundation/phase-1-summary.md` | `genesis_hash_matches_computation` | `crates/solenoid-audit/src/lib.rs` | file absent; elsewhere: crates/proxenos-audit/src/lib.rs  |
| moved-renamed-or-deleted | `docs/future/0140-phase-4-close-texts-carry-sub-obligations-without-a-recorded-discrimination.md` | `a_held_forward_released_without_cancellation_writes_its_row` | `crates/proxenos-daemon/src/mesh_agent/tests/security_review.rs` | file absent; elsewhere: crates/proxenos-daemon/src/mesh_ssh_agent/tests/security_review.rs  |
| moved-renamed-or-deleted | `docs/prds/gortyn/phase-3-code-security-review.md` | `avf_listener_backlog_is_bounded_and_queued_descriptors_close` | `crates/proxenos-sandbox/src/backend/native_macos_vm.rs` | file present, fn lines 0; elsewhere:  |
| moved-renamed-or-deleted | `docs/prds/gortyn/phase-4-mesh-agent-forwarding.md` | `measure_the_refusal_rate_a_hostile_peer_can_force` | `crates/proxenos-daemon/src/mesh_agent/tests/measure.rs` | file absent; elsewhere: crates/proxenos-daemon/src/mesh_ssh_agent/tests/measure.rs  |
| moved-renamed-or-deleted | `docs/prds/gortyn/results/M4.6-pins.md` | `a_queued_request_is_judged_against_the_set_current_when_its_turn_comes` | `crates/proxenos-mesh/src/agent.rs` | file absent; elsewhere: crates/proxenos-mesh/src/ssh_agent.rs  |
| moved-renamed-or-deleted | `docs/prds/gortyn/results/M4.6-pins.md` | `unknown_frames_faster_than_the_gap_do_not_hold_a_request_open` | `crates/proxenos-mesh/src/agent.rs` | file absent; elsewhere: crates/proxenos-mesh/src/ssh_agent.rs  |
| changed-after-close | `docs/future/0047-sandbox-backend-twin-dedup.md` | `proto_audited_markers_match_registered_kinds` | `crates/proxenos-audit/src/lib.rs` | close..H 2 |
| changed-after-close | `docs/future/0155-a-create-that-fails-after-registration-leaves-a-running-sandbox.md` | `an_unconfirmed_created_append_forfeits_the_handshake_through_create` | `crates/proxenos-sandbox/src/backend/firecracker.rs` | close..H 5 |
| changed-after-close | `docs/prds/byzantion/phase-7-windows-seat.md` | `credential_injection_writes_env` | `crates/proxenos-sandbox/tests/integration/native_linux.rs` | close..H 2 |
| changed-after-close | `docs/prds/gortyn/phase-3-ssh-agent-brokering.md` | `control_listener_recovers_descriptor_exhaustion_before_the_entrypoint_hello` | `crates/proxenos-sandbox/src/backend/native_linux.rs` | close..H 1 |
| changed-after-close | `docs/prds/gortyn/phase-5-sandbox-mesh-ssh.md` | `an_ssh_dial_for_this_seats_own_uuid_spawns_a_leg_the_transport_refuses` | `crates/proxenos-mesh/src/supervisor.rs` | close..H 2 |
| changed-after-close | `docs/prds/release-readiness/README.md` | `a_version_mismatch_refuses_both_doors_before_any_rpc` | `app/src-tauri/src/recipes.rs` | close..H 1 |
| same-phase-before-close | `docs/future/0093-seeded-egress-allowlist.md` | `harness_egress_policy_is_a_closed_setup_only_allowlist` | `crates/proxenos-recipes/src/defaults.rs` | cite..H 1; close..H 0 |
| same-phase-before-close | `docs/prds/gortyn/phase-1-a3-cut-review.md` | `the_set_issue_time_is_pinned_to_field_6_on_the_wire` | `crates/proxenos-mesh-cert/src/grant.rs` | cite..H 1; close..H 0 |
| same-phase-before-close | `docs/prds/gortyn/phase-4-mesh-agent-forwarding.md` | `revoking_either_capability_refuses_an_existing_connection_and_the_row_names_which` | `crates/proxenos-daemon/src/agent/forward_tests.rs` | cite..H 1; close..H 0 |
| same-phase-before-close | `docs/prds/gortyn/phase-7-code-security-review.md` | `a_failed_sibling_leaves_the_old_proxd_in_place` | `app/src-tauri/src/systemd.rs` | cite..H 1; close..H 0 |
| same-phase-before-close | `docs/prds/gortyn/phase-7-yubikey-approval.md` | `after_a_silent_startup_the_first_ask_to_find_a_yubikey_warns_once` | `crates/proxenos-daemon/src/grants/signing/ask_factor_tests.rs` | cite..H 2; close..H 0 |
| same-phase-before-close | `docs/prds/gortyn/phase-8-code-security-review.md` | `a_refused_snapshot_at_a_tick_keeps_the_installed_set_as_a_corrupt_one_does` | `crates/proxenos-mesh/src/supervisor.rs` | cite..H 1; close..H 0 |
| unchanged-since-a-later-citation | `docs/future/0120-membership-is-time-blind-between-snapshot-installs.md` | `a_seat_that_is_not_a_member_closes_its_covered_conns_revoked` | `crates/proxenos-mesh/src/supervisor.rs` | cite..H 1; last..H 0 |
| unchanged-since-a-later-citation | `docs/prds/gortyn/phase-5-code-security-review.md` | `the_empty_store_warning_names_only_ordinary_destinations` | `crates/proxenos-sandbox/src/ssh_plumbing.rs` | cite..H 1; last..H 0 |
| unchanged-since-a-later-citation | `docs/prds/gortyn/phase-7-code-security-review.md` | `enable_never_replaces_an_installed_binary` | `app/src-tauri/src/systemd.rs` | cite..H 1; last..H 0 |
| unchanged-since-a-later-citation | `docs/prds/release-readiness/README.md` | `a_request_cap_of_usize_max_still_reads_and_decides_a_small_body` | `crates/proxenos-agora/src/door.rs` | cite..H 2; last..H 0 |
| unchanged-since-a-later-citation | `docs/prds/release-readiness/README.md` | `prepare_refuses_a_link_at_the_collection_level` | `crates/proxenos-kernel/src/harness_folder.rs` | cite..H 1; last..H 0 |
| unchanged-since-a-later-citation | `docs/prds/release-readiness/owed/t11/09-firecracker-0155-unconfirmed-rollback-keeps-the-pending-handshake.md` | `an_unconfirmed_created_append_forfeits_the_handshake_through_create` | `crates/proxenos-sandbox/src/backend/firecracker.rs` | cite..H 4; last..H 0 |
| unknown-close | `docs/prds/gortyn/results/M4.4-probes.md` | `openssh_identity_agent_precedence_direct_name_versus_short_alias` | `crates/proxenos-ssh/src/enable.rs` | cite..H 1 |
| unknown-close | `docs/prds/gortyn/results/M4.6-pins.md` | `mesh_table_presence_is_enablement_even_when_empty` | `crates/proxenos-daemon/src/config.rs` | cite..H 2 |
| unknown-close | `docs/prds/gortyn/results/M4.6-pins.md` | `the_local_seat_check_precedes_the_bind_in_main` | `crates/proxenos-daemon/src/agent/host_door_tests.rs` | cite..H 1 |
| unknown-close | `docs/prds/gortyn/results/M5.4-real-fleet.md` | `lan_discovery_live_resolves_without_hints_and_admission_gates` | `crates/proxenos-ipc/src/transport.rs` | cite..H 1 |
| unknown-close | `docs/prds/gortyn/threat-model-review.md` | `every_domain_label_is_distinct_and_non_prefixing` | `crates/proxenos-mesh-cert/tests/format_freeze_table.rs` | cite..H 4 |
| unknown-close | `docs/prds/v1.0/8r-cleanup-milestone.md` | `proto_audited_markers_match_registered_kinds` | `crates/proxenos-audit/src/lib.rs` | cite..H 2 |
