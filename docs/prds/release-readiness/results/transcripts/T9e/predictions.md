FREEZE MATERIALS — #948 cited splice batch, before any cited run

Head: 5e9ed2a5199e24079f5f89d689b5567e43797cf2 (pushed; the merge of main f69999aa), the PR's worktree, clean.
Instrument: panoptest 0.6.0-dev (panoptest). Suites: discriminate (workspace nextest, -E filter) and discriminate-package (-p proxenos-mesh --features mesh). Each inside macdev-lock-v2.sh --class shared, --root <worktree>.
Procedure per splice (driver below): git apply <patch>; git diff -- <files> | cmp -s - <patch> (STOP if not); note spliced sha256; one run per row package; git apply -R; check the tree is clean; restore the tracked mesh-cert regressions file from a backup copy (+touch) when a run wrote a seed; move a new untracked proptest-regressions file (ipc's file_owner_proptest, no committed one) aside, out of the tree. One splice in the tree at a time; a trap reverses on every exit path.
Reading: from the run's JSON counts and its nextest lines. MET = suite VIOLATED-expected-fail reads MET, >=1 selected, and the FAIL set is exactly the predicted set below; anything else is reported as it reads. Zero selected = instrument error.

Re-cuts at 5e9ed2a5 (same +/- lines in every patch; checked line by line):
- unchanged: S3v2, S4v2, S6v2 (identical bytes).
- offset-only, re-cut: S5v3 -> S5v4 (+11 lines), S7v3 -> S7v4 (+2), S15v2 -> S15v3 (+2), S16v2 -> S16v3 (+2), t806 S1 -> S1v2 (+1), S2 -> S2v2 (+1), S9 -> S9v2 (+1; the old file had a reversed b/a header).
- header-only re-cut (no offset; index line / git header): S12v2, S13v2, S14v2, S18v2, S19v2.

| Splice (patch name) | sha256 | filter | predicted (= uncited pre-run) | pre-run |
|---|---|---|---|---|
| S3v2 (t9110-S3v2-allow-reads-as-none) | 66f5f518da85f2bb4eaea6fd6689421b90ef88862d9e7eeb50fede285aeee41f | ACL3 (ipc) | FAIL all 3: macos_acl::tests::{an_allow_entry_on_a_file_is_reported, an_allow_entry_after_a_deny_entry_is_reported, a_directory_and_an_inherited_entry_are_judged_too} | 20261216-185334Z-66152-000000 MET 3/3 |
| S4v2 (t9110-S4v2-deny-refuses) | 0ed672520f2979af2652bb9047484010438a18432b3b3005705705e743a58513 | DENY (ipc+store) | FAIL both: macos_acl::tests::deny_entries_alone_are_not_an_allow_entry; store tests::a_state_dir_with_only_a_deny_entry_is_prepared | 20261216-185347Z-67671-000000 MET 2/2 |
| S5v3 (t9110-S5v4-no-create-check) | a9206dc3601c55447b208d84b158fef5434bb1dafc7185f594f385c266f4ac3c | MESH2 (mesh, features mesh) | FAIL a_key_that_would_inherit_an_allow_entry_is_never_written; PASS a_key_file_with_an_extended_allow_entry_is_refused | 20261216-185400Z-69103-000000 MET 2 run/1 failed |
| S6v2 (t9110-S6v2-no-state-dir-check) | 92c43ab12085bc178fabcf6775901c9d77e4142e749782b7bba57d4dcd9b4fae | STORE | FAIL tests::a_state_dir_with_an_extended_allow_entry_is_refused | 20261216-185426Z-71273-000000 MET 1/1 |
| S7v3 (t9110-S7v4-no-load-check) | 93cd1f7fce776864f23b547a2a530a9f7c3fe4d7060e8b1467d956c03a4be5bd | MESH2 | FAIL a_key_file_with_an_extended_allow_entry_is_refused; PASS the inherit test | 20261216-185438Z-72602-000000 MET 2/1 |
| S12 (t9111-S12v2-file-owner-any) | 27ae0f3388c0487cf58f67e0d96ffd42b2db4538e811597b4126bf8137327617 | OWN3 (ipc) | FAIL file_owner_admitted_is_exactly_the_account_system_and_administrators_table + an_owner_is_admitted_exactly_when_it_is_the_account_system_or_administrators; PASS the_state_files_rule_agrees_with_the_owner_set | 20261216-185442Z-72934-000000 MET 3/2 |
| S13 (t9111-S13v2-file-owner-no-admins) | ec1322a3bd7846447f5ca14a4ced03a288bdd10331a1378754df995bce369daf | OWN3 | same as S12 | 20261216-185458Z-74542-000000 MET 3/2 |
| S14 (t9111-S14v2-file-arm-directory-rule) | 0da5540dcdad716359f552dc77e47eb937272fda64de0277144c6a9c45c8c1db | OWN3 | FAIL the table + the_state_files_rule_agrees_with_the_owner_set; PASS an_owner_is_admitted_exactly_when… | 20261216-185515Z-79236-000000 MET 3/2 |
| S19 (t9111-S19v2-daemon-not-admitted) | eb043a3fc7a8ef344d010bc96e10c697f1d5e8be6d4e4b52702adfdff5c8792b | OWN3 | same as S12 | 20261216-185530Z-82342-000000 MET 3/2 |
| S15v2 (t9110-S15v3-path-unquoted) | 7ee19b4ea5d2e88124dbd84cbed5a9c28f2c3702e57135080de3bff165507c8f | MESH2 then STORE (two runs, one splice) | mesh: FAIL both; store: FAIL the refused test | 20261216-185548Z-88205-000000 MET 2/2; 20261216-185552Z-88516-000000 MET 1/1 |
| S16v2 (t9110-S16v3-dir-fix-not-recursive) | aa43b077ab6e1b3baeadd2adf1ace5d777fa96e287ae99a13ff861f46c012b6f | MESH2 then STORE | mesh: FAIL the inherit test, PASS the load test; store: FAIL the refused test | 20261216-185613Z-90119-000000 MET 2/1; 20261216-185616Z-90428-000000 MET 1/1 |
| S18 (t9111-S18v2-key-path-is-the-temp) | b736218af791462f22ce2de591eb0e37382876dad78fb9aef9d46d2db9053f38 | MESH2 | FAIL the inherit test; PASS the load test | 20261216-185634Z-92733-000000 MET 2/1 |
| V-S1 (t806-S1v2-no-length-check) | 15759b5c2ac67f8418727e55aee113dcc0ff60e3ae44e3498b104657fd599320 | VOUCH (mesh-cert) | FAIL a_voucher_token_at_the_cap_decodes_and_one_past_it_is_refused + a_voucher_token_decodes_iff_it_is_within_the_cap; PASS voucher_token_cap_derivation + an_over_cap_token_is_refused_for_length. Writes a seed (bytes = 3073) to the tracked format_freeze_proptest.proptest-regressions; the driver restores it from a backup copy | 20261216-185639Z-94963-000000 MET 4/2 |
| V-S2 (t806-S2v2-cap-under-widest) | 0d3cbd4ef04c64f791d5cdb5fea4a8da90e8781a219ae920438f665bae2f1768 | VOUCH | FAIL voucher_token_cap_derivation + the at-the-cap table; PASS both proptests | 20261216-185702Z-5161-000000 MET 4/2 |
| V-S9 (t806-S9v2-helper-unfixed) | 3b00695f962d39c057548bb4c3e5365ccffdda241302c2dd19aa2c1e0dfc3898 | VOUCH | FAIL a_voucher_token_decodes_iff_it_is_within_the_cap only | 20261216-185723Z-14019-000000 MET 4/1 |
| Controls | — | workspace union of ACL3, DENY, STORE, OWN3, VOUCH; mesh MESH2 | VIOLATED, every test PASS | 20261216-185744Z-22235-000000 VIOLATED 13/0; 20261216-185749Z-22616-000000 VIOLATED 2/0 |

Own check per row: each splice's FAIL set holds its row's own pin (S3v2 the three allow-entry pins; S4v2 the deny pins; S5/S16/S18 the inherit pin; S6/S15 store the state-dir pin; S7 the load pin; S12/S13/S19 the owner-set table + proptest; S14 the state-files rule proptest (and the table); voucher S1 the at-the-cap table, S2 the cap derivation, S9 the iff proptest).

Filters (exact, as the driver passes them):
ACL3 = package(proxenos-ipc) & (test(/(^|::)an_allow_entry_on_a_file_is_reported$/) | test(/(^|::)an_allow_entry_after_a_deny_entry_is_reported$/) | test(/(^|::)a_directory_and_an_inherited_entry_are_judged_too$/))
DENY = (package(proxenos-ipc) & test(/(^|::)deny_entries_alone_are_not_an_allow_entry$/)) | (package(proxenos-store) & test(/(^|::)a_state_dir_with_only_a_deny_entry_is_prepared$/))
STORE = package(proxenos-store) & test(/(^|::)a_state_dir_with_an_extended_allow_entry_is_refused$/)
OWN3 = package(proxenos-ipc) & test(/(^|::)(file_owner_admitted_is_exactly_the_account_system_and_administrators_table|an_owner_is_admitted_exactly_when_it_is_the_account_system_or_administrators|the_state_files_rule_agrees_with_the_owner_set)$/)
VOUCH = package(proxenos-mesh-cert) & test(/(^|::)(a_voucher_token_at_the_cap_decodes_and_one_past_it_is_refused|voucher_token_cap_derivation|an_over_cap_token_is_refused_for_length|a_voucher_token_decodes_iff_it_is_within_the_cap)$/)
MESH2 = test(/(^|::)a_key_that_would_inherit_an_allow_entry_is_never_written$/) | test(/(^|::)a_key_file_with_an_extended_allow_entry_is_refused$/)

Range plan: the cited batch runs at the head the freeze names. If that head is 5e9ed2a5, as now, the driver runs as is. If a later commit lands first (the record commit), its diff is checked against the spliced files (crates/proxenos-ipc/src/{macos_acl,dir_custody}.rs, crates/proxenos-mesh/src/keyfile.rs, crates/proxenos-store/src/lib.rs, crates/proxenos-mesh-cert/src/voucher.rs, crates/proxenos-mesh-cert/tests/format_freeze_proptest.rs): untouched -> the batch runs there unchanged.
Offset-only re-check plan: at the cited head, before any cited run, each patch is applied and cmp'd, then reversed (no build). A patch that lands as made goes ahead. One that applies only at an offset is re-cut with git diff, its +/- lines compared with the frozen patch's (must be equal), and the new sha256 sent to you; NO cited run until you accept. A patch that fails to apply, or whose changed lines differ, is a STOP to you.
Cited runs: each run dir (minus artifacts/) copied to <runs>/ as it finishes. Driver: <scratch>/cited-948-driver.sh (the pre-run driver <scratch>/prerun-948.sh with the patches renamed into <splices>/ and the run-dir copy added).
