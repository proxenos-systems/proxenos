# t9/75 census: pins cited in closed docs that changed after the citation

This is the census for owed item `release-readiness/t9/75`. It is a one-time read of every backticked
`lower_snake` name in a closed doc and, where the name is a test fn, whether that test changed after the doc cited
it. What it cannot see is listed under "Escape table, measured". **Its dispositions are by group**
(rulings rr-pins-census-dispo-1 and rr-910-review1-triage-2, under "Dispositions"), and none of them re-checks a
test.

**No group means a test was re-checked or re-spliced.** A group says only how a cited test came to change. A
disposition recorded for a whole group is written "known, not re-checked".

## What was run

- **Head H:** `3ee931d6092be07a671947201777ae47d85cfddb`, `main`'s tip when the census first ran. The record
  was regenerated at the same H (ruling rr-910-review1-triage-2), after `main` had moved past it.
- **Instrument:** `tools/evidence/evidence.mjs` at `860662f82136f1ef0b575f46326f78149f69c968`, the commit that
  regenerated this record (sha256 `e67037141e9c3333d697d660e58cc77ea349aae640bffe810c7e1a0070ae82a1`); what it reads
  and its escape table are in `tools/evidence/README.md`, section `census`.
- **Commands**, from the repo root:

  ```
  D=docs/prds/release-readiness/results/t9-75-census
  node tools/evidence/evidence.mjs census 3ee931d6092be07a671947201777ae47d85cfddb > $D/census.jsonl
  node $D/group.mjs 3ee931d6092be07a671947201777ae47d85cfddb > $D/groups.jsonl
  ```

  `closes.jsonl` comes from no command here: it is committed as data, and its rules are under "The close table".
  `group.mjs` reads `census.jsonl` and `closes.jsonl` from its own folder. As run, each output went to a scratch
  file first and was then copied into this folder; the hashes below are the committed files'. Run again on
  2026-12-08 with `tools/evidence/evidence.mjs` and `group.mjs` at `881d492c64977e0d58b9fa79a57baea0ba7b980e`,
  both commands wrote `census.jsonl` and `groups.jsonl` byte for byte as committed.

  The run's time file, `census-v3-time.txt`, committed here byte for byte, holds `census rc=0 307s` and
  `closes rc=0`: the census exited 0 after 307 s, and the step that derived `closes.jsonl` exited 0. It holds no exit status
  for `group.mjs`.
- **Inputs and outputs (sha256):**

  | File | sha256 |
  |---|---|
  | `census.jsonl` | `ed2c3e98dc01d1afd5c3760560d907a739dfbdbae07b76ba513543f6dba251aa` |
  | `census-v3-time.txt` | `1045cc274215d75503b45b9ba54134fa42318fccb374b70fe2a98e7096d15c75` |
  | `closes.jsonl` | `dc8ea7a9d632e28e89233ce4849db430b2e1daedf2dd67bd077ab9e11b50f47c` |
  | `group.mjs` | `b535826e3d04e13114ba5436db302ea854a38f1ee4f1c84d39a7a30faca878a7` |
  | `groups.jsonl` | `496984b9f6bcf7878fb50f3c11eb5168316661897e395f26569a685241da4f66` |

This record replaces the one first committed with this PR (ruling rr-910-review1-triage-2). That record's corpus
left out four closed docs: byzantion's two phase-10 files, `byzantion/vllm-backend.md` and
`repo-correctness-hardening.md`. Its 4698 census rows and 209 close rows are here unchanged, byte for byte; the four
docs add 244 census rows and 4 close rows. Its groups tested a later citation before a change after the close: of
its 409 grouped rows, 31 move here from unchanged-since-a-later-citation to changed-after-close, and no other row
changes.

Before that record, an earlier run at the same H used the instrument before `cb9ef180`. That run read a test that
is gone from its file at both ends as unchanged since its last citation. It is superseded and is not committed.
Compared row by row, 31 of the first record's 409 uncovered rows differed from that run and none changed class: 28
read "its test fn is gone at H" where the run read "a hunk lands inside it", and 9 read `since_last` "gone" where
the run read null (6 rows are in both).

## Counts per class

The corpus has 213 closed docs. 193 of them cite at least one backticked `lower_snake` name, giving 4942 (doc,
name) pairs:

| Class | Pairs |
|---|---|
| unchanged | 1034 |
| changed, covered by a `Re-verified:` trailer | 303 |
| **changed, uncovered** | **426** |
| not a test fn at the citation, one at H (`test_after_citation`) | 15 |
| not a test fn | 3164 |
| no citing commit found | 0 |

Covered means an accepted `Re-verified:` trailer: the census reads no other kind of re-check. 9 of the 426
uncovered rows (8 in changed-after-close, 1 in unknown-close) carry a `Re-verified:` line the census refused in
form; each is listed in its pin's `refused` field in `census.jsonl`.

For each of the 426 uncovered rows, the reason its open pins changed (one per open pin):

| Why | Pins |
|---|---|
| a hunk lands inside it | 307 |
| its file is deleted | 86 |
| its test fn is gone at H | 31 |
| its attributes or doc lines changed | 2 |

The 426 rows name 362 distinct tests (name and file), with 360 distinct names.

**426 is a floor, not a complete count.** The kinds of change in the escape table's (a), (b), (d), (f) and (h) are
not counted, and (c), (g) and (i) can read a changed pin as covered, so a statement made from this census says "at least"
or "known so far", never "all".

## Groups

`group.mjs` puts each of the 426 changed-uncovered rows in one group; the first group that matches wins. It
reads the row's census fields (each open pin's `why`, `since_last` and file, the citing commit and the last citing
commit), the doc's `close` and `rule` from `closes.jsonl`, and makes two git reads: whether the citing commit is
an ancestor of the close, and whether each open pin's span changed from the close to H. `groups.jsonl` has one line per row: doc, name, group, citing commit, close, the close's
rule and the open pins' files.

| Group | Rows | Distinct tests | Docs | Rows by track | What the rule shows | What it does not show | Disposition |
|---|---|---|---|---|---|---|---|
| moved-renamed-or-deleted | 117 | 91 | 36 | gortyn 60, future 31, v1.0 10, release-readiness 8, byzantion 4, foundation 3, repo-correctness-hardening 1 | At H, an open pin's file or its test fn is gone from where the doc's citation found it. | Whether a same-named test elsewhere is the same test, or still fails when what it guards breaks. | owed t9/132: re-point or annotate each cite; pending |
| unknown-close | 8 | 8 | 7 | gortyn 5, byzantion 1, repo-correctness-hardening 1, v1.0 1 | `closes.jsonl` derives no close for the doc (rules below), so no row is judged against a close. | Anything about when the change landed relative to the doc's close. | owed t9/131: re-splice; pending |
| changed-after-close | 169 | 149 | 47 | release-readiness 54, gortyn 45, future 42, byzantion 22, v1.0 6 | An open pin changed after the doc's close (or, for a release-readiness close text, after its own citing commit), whether or not the doc wrote its name again later. | Whether the change weakened the test. | owed t9/131: re-splice; pending |
| unchanged-since-a-later-citation | 29 | 28 | 14 | gortyn 22, release-readiness 5, future 2 | The test changed after the first citation but not after the doc's close, the doc wrote its name again later, and no open pin changed after that later citation. | That the later citation re-checked the test: writing a name again is not a splice. | recorded: known, not re-checked |
| same-phase-before-close | 103 | 93 | 17 | gortyn 95, future 4, byzantion 3, v1.0 1 | The test changed after the citation but before the doc's close, and no open pin changed from the close to H. | That anyone reviewed the edit at the close, or that the edited test still fails when what it guards breaks. | recorded: known, not re-checked |

A row's group is about the row, (doc, name). One test cited by two docs can sit in two groups. A change after the
close is tested before a later citation (ruling rr-910-review1-triage-2), because writing a name again does not
re-check its test.

## Dispositions

The operator chose the dispositions, one per group (ruling rr-pins-census-dispo-1), and then the group order
that sends a change after the close to t9/131 before a later citation is read (ruling rr-910-review1-triage-2).
Each covers a whole group, so no row's disposition says the test was re-checked. To list a group's rows, filter `groups.jsonl` on its
`group` field.

| Groups | Rows | Disposition |
|---|---|---|
| changed-after-close, unknown-close | 177 (153 distinct tests, 54 docs) | Owed `owed/release-readiness/t9/131`: one batch that re-splices each, Linux-only and Windows-only tests on the fleet's hosts. |
| moved-renamed-or-deleted | 117 (91 distinct tests, 36 docs) | Owed `owed/release-readiness/t9/132`: each cite is re-pointed to where the test now is, or annotated as gone. |
| unchanged-since-a-later-citation, same-phase-before-close | 132 | Recorded: known, not re-checked. |

**Pending.** Until t9/131 closes, the 177 citations in its groups, and any moved test t9/132 adds to its batch,
are pending. Each names a test that changed
after its doc's close (or whose doc has no derived close), with no accepted `Re-verified:` trailer since; 9 of
them carry a `Re-verified:` line the census refused in form (see "Counts per class"). This does
not block the repository going public (ruling rr-pins-census-dispo-1). A re-point under t9/132 moves a citation
and does not re-check its test. The 132 recorded rows are not re-checked either. Like the census itself, these
counts are a floor (see "Counts per class").

## The close table (`closes.jsonl`)

`closes.jsonl` has one row per corpus doc: its close commit, or `null`, the rule that gave it, and a `note`.
Every row outside `status-line` has a note (the version it read, or why no rule gave a close); 3 of the 103
`status-line` rows do, and the other 100 have `null`.
The table is committed as data. The derivation that found the close commits is not committed, and no output of
its git reads is either: each rule below says what it looked for, which git history can check.

| Rule | Docs | How the close is found |
|---|---|---|
| `minor-bump` | 57 | A phase file (`docs/prds/{gortyn,byzantion,v1.0}/phase-N-*.md` or `docs/foundation/phase-N-*.md`): it took the version `docs/versioning.md` names as that phase's close, and looked for the one commit that sets `[workspace.package] version` in `Cargo.toml` to it from an earlier version. gortyn/phase-1 has two rows, a spike close at `0.23.0` and a close at `0.24.0`; the rule takes the close row, and `closes.jsonl` notes `0.24.0` for each of its docs. |
| `status-line` | 103 | An owed or future item: it looked for the first commit that writes its `Fixed` or `Resolved` Status line (the note says when it found more than one). |
| `citing-commit` | 1 | The release-readiness README's `## Close texts` section: a close text is written at its close, so each row's close is its own citing commit. |
| `unknown` | 52 | None of the rules above gives one commit. |

The 52 unknown docs: 42 that no rule names: 32 gortyn results files and transcripts, the three track READMEs, and seven
other docs outside the phase-file pattern (`gortyn/threat-model-review.md`, `byzantion/vllm-backend.md`,
`repo-correctness-hardening.md`, and in v1.0 `10.5-linux-app-polish.md`, `8r-cleanup-milestone.md`,
`phase-8.6-close-checklist.md`, `pre-1.0-release-readiness.md`), and 10 that a stricter reading of the phase rule leaves unknown:

- `foundation/phase-1` and `foundation/phase-2` (4 docs): their versioning row is `0.0.1`, the first version; the
  derivation's note for each says no single commit bumps `[workspace.package]` to it from an earlier version.
- `foundation/phase-4` and `v1.0/phase-10` (4 docs): `docs/versioning.md` has no close row for them.
- `v1.0/phase-3` (2 docs): its versioning row says the minor was stamped at a later milestone, so the bump is not
  that phase's close.

## Escape table, measured

What the census cannot see or classes apart, from the `census` section of `tools/evidence/README.md`, with what
this run measured:

- **(a) A pin cited as a suite, in prose or as a macro-generated test:** invisible; not measured.
- **(b) A doc whose text was copied in from elsewhere** gets a late citing commit, so a change before the copy is
  missed. The census cannot tell a copied doc from one written whole in one commit. Listed: 30 docs where more
  than 20 candidates share one citing commit and that commit is the doc's first (its oldest in git history with
  renames followed, as the census dates a citation), 1145 candidates between them; 48 of those rows are among
  the 426 uncovered. No committed file lists them; they are recomputed from `census.jsonl` by grouping its rows
  by `doc` and `cited_at`, keeping the groups over 20, and keeping of those each whose `cited_at` is its doc's
  oldest commit by `git log --follow`.
  A change made before the copy would hide in their unchanged rows. Listed below.
- **(c) A trailer for a same-named pin of another claim over-credits:** each of the 303 covered rows names its
  trailer in its pin's `cover` field in `census.jsonl`, so each can be read.
- **(d) A `cfg` on the module, or a Cargo edit outside the span:** invisible (as `touched`, `docs/future/0314`).
- **(e) A name cited before its test existed:** its own class, all 15 listed below.
- **(f) Work merged after H:** not in this census. Owed item t9/74 (`touched` reading pins that only docs cite)
  covers diffs after H.
- **(g) A cover read at the citation's path:** when the pin's file is renamed or deleted before the trailer, a
  later change to the test at its new path still reads covered. Not measured: 131 of the covered rows have a pin
  whose file is deleted at H, and each names its trailer in `cover`, so each can be read.
- **(h) A test outside a `.rs` file** (a node, Python or Swift test): the census looks for test fns in `*.rs`
  only, so such a cited name reads `not_a_test`. Not measured.
- **(i) A name added as a word before it was a citation** dates the citation earlier. That widens the
  comparison, and it also lets a `Re-verified:` trailer between the word and the citation count as cover, so a
  row can read covered that is not. Not measured this run.

(b), the 30 docs:

| Doc | Its first commit (git history) | Candidates it adds | Of them changed-uncovered |
|---|---|---|---|
| `docs/prds/gortyn/results/M4.6-pins.md` | `85a483fd6fd6ef523d119dc20b30db54cfef95ca` | 136 | 25 |
| `docs/prds/byzantion/phase-10-billing-and-subscription.md` | `ed6e4df5c09b20e9da4768d634ef91b4d19f3e03` | 58 | 0 |
| `docs/prds/byzantion/phase-10-audit-findings.md` | `712b8577a75fee8c085c835917a1d013d84b4e97` | 54 | 3 |
| `docs/prds/byzantion/phase-4-fleet-aware-routing.md` | `6bbe9800edce7aa244a39ae01a98aec73e49e6b9` | 54 | 0 |
| `docs/prds/gortyn/phase-6-touch-approval.md` | `ac36251f00e34e640702efb9e07aae42c48604c0` | 50 | 0 |
| `docs/prds/v1.0/phase-1-milestone-1.3.md` | `2462c87000cbccdf912f77fca573b7ef6d9d1c5f` | 50 | 1 |
| `docs/prds/byzantion/phase-6-fleet-ui-and-relay-selection.md` | `c1d3ca77432e68f55f69d66f3051f864fe2d7247` | 48 | 0 |
| `docs/prds/byzantion/phase-3-cross-machine-identity.md` | `5d90608f06092fd0ba5b6564296c0faaefa17289` | 46 | 0 |
| `docs/prds/byzantion/phase-5-fleet-discovery-and-embedded-coordinator.md` | `b8879a3c198d0bfebeb386c471c4604aab9efccd` | 45 | 0 |
| `docs/prds/gortyn/phase-1-a3-cut-review.md` | `7eef3787ff75a07ba302481c74e18a5121e3efba` | 44 | 14 |
| `docs/prds/byzantion/phase-7-windows-seat.md` | `cc4042699c12b4dd88d3bfcae55de86007c3ade9` | 41 | 1 |
| `docs/prds/repo-correctness-hardening.md` | `cefeea84aa3c529c212e17ad75ed0d3f65efb467` | 40 | 1 |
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

(e), the 15 names cited before their test existed:

| Doc | Name | Citing commit |
|---|---|---|
| `docs/prds/byzantion/phase-10-billing-and-subscription.md` | `colocated_coordinator_survives_the_flip` | `e116e765c` |
| `docs/prds/byzantion/phase-10-billing-and-subscription.md` | `entitlement_deny_forces_refresh_once_then_rate_limits` | `e116e765c` |
| `docs/prds/byzantion/phase-10-billing-and-subscription.md` | `expired_voucher_swept` | `ed6e4df5c` |
| `docs/prds/byzantion/phase-10-billing-and-subscription.md` | `no_voucher_denied_at_connect` | `ed6e4df5c` |
| `docs/prds/byzantion/phase-10-billing-and-subscription.md` | `one_transaction_binds_one_mesh` | `e116e765c` |
| `docs/prds/byzantion/phase-10-billing-and-subscription.md` | `paid_voucher_admitted` | `ed6e4df5c` |
| `docs/prds/byzantion/phase-10-billing-and-subscription.md` | `stale_snapshot_replay_refused_by_epoch_floor` | `e116e765c` |
| `docs/prds/byzantion/phase-10-billing-and-subscription.md` | `typed_reason_prefix_stable` | `ed6e4df5c` |
| `docs/prds/byzantion/phase-10-billing-and-subscription.md` | `voucher_refresh_ratchet` | `ed6e4df5c` |
| `docs/prds/byzantion/phase-9-writable-workspace.md` | `create_ro_bind_refused_writable_bind_accepted` | `978aeec6c` |
| `docs/prds/byzantion/phase-9-writable-workspace.md` | `live_fc_recipe_launch_claude_code_workspace_rw` | `978aeec6c` |
| `docs/prds/byzantion/phase-9-writable-workspace.md` | `live_sandbox_writable_bind_roundtrip` | `978aeec6c` |
| `docs/prds/byzantion/phase-9-writable-workspace.md` | `rename_at` | `7861cefeb` |
| `docs/prds/byzantion/vllm-backend.md` | `flavor_admits_vllm_on_both_flavors` | `df63aa87d` |
| `docs/prds/gortyn/phase-7-code-security-review.md` | `a_failed_rollback_leaves_the_stopped_unit_stopped` | `205f41832` |

## Hand sample

The groups were checked by hand against git, with a method that does not use `evidence.mjs`. From each group, 6 rows
were taken at even spacing through `groups.jsonl`'s order (row i·n/6 for i = 0 to 5, of a group's n rows), 30 rows
in all, drawn again from this record's groups; for each,
its first open pin's file. A pin's span at H was found by `awk`: from the `fn` line up over attribute, doc and
comment lines to the previous item boundary, and down to the `}` at the `fn` line's indentation. Commits touching
the span were counted with `git log -L <start>,<end>:<file> <from>..H`. What each group's rule predicts:

- moved-renamed-or-deleted: the file is absent at H, or present with no `fn <name>`; any same-named `fn` elsewhere
  in a `.rs` file is listed.
- unchanged-since-a-later-citation: at least 1 commit from the citation to H, and 0 from the later citation to H
  and 0 from the close to H.
- unknown-close: at least 1 from the citation to H (and `closes.jsonl` has `close: null` for the doc).
- same-phase-before-close: at least 1 from the citation to H, and 0 from the close to H.
- changed-after-close: at least 1 from the close to H.

**Result: all 30 rows agree with their group.** The closes table has `close: null` for each of the 6 docs in the
`unknown-close` sample. Of the 6 moved rows, 5 have a file absent at H, each with a same-named `fn`
elsewhere; 1 has its file present without the `fn`, and no same-named `fn` in any `.rs` file at H.

Three caveats from the hand-check method. None changes a reading:

- The check uses explicit line ranges, not git's funcname form (`git log -L :<name>:<file>`).
- A range that starts at the `#[test]` line misses edits to the doc lines above it. The ranges here start above
  the doc lines, as the census's span does, except for the two rows in the next caveat.
- The `awk` walk-up stops at a doc line that ends in `;`. For two sampled rows the range started inside the doc
  comment: `openssh_identity_agent_precedence_direct_name_versus_short_alias` (`crates/proxenos-ssh/src/enable.rs`,
  from line 3523, not 3515) and `the_destination_comes_from_the_operators_stores_by_host_key`
  (`crates/proxenos-daemon/src/approval/sheet_tests.rs`, from line 1081, not 1079). Re-counted from above the doc
  lines, both read as before (cite..H 1; and 2, 0, 0). No other sampled row's range changes.

The 30 rows:

| Group | Doc | Test | File | At H |
|---|---|---|---|---|
| moved-renamed-or-deleted | `docs/foundation/phase-1-summary.md` | `genesis_hash_matches_computation` | `crates/solenoid-audit/src/lib.rs` | file absent; elsewhere: crates/proxenos-audit/src/lib.rs  |
| moved-renamed-or-deleted | `docs/future/0140-phase-4-close-texts-carry-sub-obligations-without-a-recorded-discrimination.md` | `a_held_forward_released_without_cancellation_writes_its_row` | `crates/proxenos-daemon/src/mesh_agent/tests/security_review.rs` | file absent; elsewhere: crates/proxenos-daemon/src/mesh_ssh_agent/tests/security_review.rs  |
| moved-renamed-or-deleted | `docs/prds/gortyn/phase-1-capability-grant-model.md` | `g3_an_installed_revocation_tears_down_a_live_parked_stream_without_a_tick` | `crates/proxenos-daemon/src/grants/spike.rs` | file present, fn lines 0; elsewhere:  |
| moved-renamed-or-deleted | `docs/prds/gortyn/phase-4-mesh-agent-forwarding.md` | `consumed_and_malformed_frames_leave_no_body_in_the_wire_buffer` | `crates/proxenos-mesh/src/agent.rs` | file absent; elsewhere: crates/proxenos-mesh/src/ssh_agent.rs  |
| moved-renamed-or-deleted | `docs/prds/gortyn/results/M4.6-pins.md` | `a_queued_request_is_judged_against_the_set_current_when_its_turn_comes` | `crates/proxenos-mesh/src/agent.rs` | file absent; elsewhere: crates/proxenos-mesh/src/ssh_agent.rs  |
| moved-renamed-or-deleted | `docs/prds/gortyn/results/M4.6-pins.md` | `unknown_frames_faster_than_the_gap_do_not_hold_a_request_open` | `crates/proxenos-mesh/src/agent.rs` | file absent; elsewhere: crates/proxenos-mesh/src/ssh_agent.rs  |
| unknown-close | `docs/prds/byzantion/vllm-backend.md` | `live_recipe_launch_claude_code_broker_vllm` | `crates/proxenos-daemon/tests/integration/recipes_live_e2e.rs` | cite..H 1 |
| unknown-close | `docs/prds/gortyn/results/M4.4-probes.md` | `openssh_identity_agent_precedence_direct_name_versus_short_alias` | `crates/proxenos-ssh/src/enable.rs` | cite..H 1 |
| unknown-close | `docs/prds/gortyn/results/M4.6-pins.md` | `mesh_table_presence_is_enablement_even_when_empty` | `crates/proxenos-daemon/src/config.rs` | cite..H 2 |
| unknown-close | `docs/prds/gortyn/results/M5.4-real-fleet.md` | `lan_discovery_live_resolves_without_hints_and_admission_gates` | `crates/proxenos-ipc/src/transport.rs` | cite..H 1 |
| unknown-close | `docs/prds/gortyn/threat-model-review.md` | `every_domain_label_is_distinct_and_non_prefixing` | `crates/proxenos-mesh-cert/tests/format_freeze_table.rs` | cite..H 4 |
| unknown-close | `docs/prds/repo-correctness-hardening.md` | `live_vm_oom_classified_memory_limit_exceeded` | `crates/proxenos-sandbox/tests/integration/firecracker.rs` | cite..H 1 |
| changed-after-close | `docs/future/0047-sandbox-backend-twin-dedup.md` | `proto_audited_markers_match_registered_kinds` | `crates/proxenos-audit/src/lib.rs` | close..H 2 |
| changed-after-close | `docs/future/0188-the-relays-default-journal-records-client-addresses.md` | `the_journal_names_no_client` | `crates/proxenos-agora/tests/coord/local_twin.rs` | close..H 3 |
| changed-after-close | `docs/prds/byzantion/phase-7-windows-seat.md` | `exec_in_echo_hello` | `crates/proxenos-sandbox/tests/integration/native_linux.rs` | close..H 1 |
| changed-after-close | `docs/prds/gortyn/phase-4-mesh-agent-forwarding.md` | `agent_create_requires_its_capability_and_cannot_assert_recipe_provenance` | `crates/proxenos-kernel/tests/integration/sandbox.rs` | close..H 2 |
| changed-after-close | `docs/prds/release-readiness/README.md` | `a_host_loopback_verdict_row_names_no_sandbox` | `crates/proxenos-daemon/src/grants/egress.rs` | close..H 1 |
| changed-after-close | `docs/prds/release-readiness/README.md` | `moved_door_table` | `crates/proxenos-ssh/src/enable.rs` | close..H 1 |
| unchanged-since-a-later-citation | `docs/future/0148-the-brokered-bases-github-glob-admits-github-ssh-on-443.md` | `harness_egress_policy_is_a_closed_setup_only_allowlist` | `crates/proxenos-recipes/src/defaults.rs` | cite..H 1; last..H 0; close..H 0 |
| unchanged-since-a-later-citation | `docs/prds/gortyn/phase-1-a3-cut-review.md` | `the_refresh_cadence_is_pinned_to_field_7_on_the_wire` | `crates/proxenos-mesh-cert/src/grant.rs` | cite..H 1; last..H 0; close..H 0 |
| unchanged-since-a-later-citation | `docs/prds/gortyn/phase-5-sandbox-mesh-ssh.md` | `ssh_dial_refusals_come_before_any_mode_switch` | `crates/proxenos-kernel/tests/integration/ssh.rs` | cite..H 2; last..H 0; close..H 0 |
| unchanged-since-a-later-citation | `docs/prds/gortyn/phase-6-touch-approval.md` | `the_destination_comes_from_the_operators_stores_by_host_key` | `crates/proxenos-daemon/src/approval/sheet_tests.rs` | cite..H 2; last..H 0; close..H 0 |
| unchanged-since-a-later-citation | `docs/prds/gortyn/phase-7-code-security-review.md` | `harden_is_the_first_thing_the_linux_entry_point_does` | `crates/proxenos-factor/src/main.rs` | cite..H 1; last..H 0; close..H 0 |
| unchanged-since-a-later-citation | `docs/prds/release-readiness/owed/t11/07-the-0155-create-rollback-orphans-on-unaddressable.md` | `an_unaddressable_create_rollback_keeps_the_sandbox_for_its_supervisor` | `crates/proxenos-sandbox/src/backend/native_linux.rs` | cite..H 1; last..H 0; close..H 0 |
| same-phase-before-close | `docs/future/0093-seeded-egress-allowlist.md` | `harness_egress_policy_is_a_closed_setup_only_allowlist` | `crates/proxenos-recipes/src/defaults.rs` | cite..H 1; close..H 0 |
| same-phase-before-close | `docs/prds/gortyn/phase-1-a3-cut-review.md` | `the_set_issue_time_is_pinned_to_field_6_on_the_wire` | `crates/proxenos-mesh-cert/src/grant.rs` | cite..H 1; close..H 0 |
| same-phase-before-close | `docs/prds/gortyn/phase-4-mesh-agent-forwarding.md` | `revoking_either_capability_refuses_an_existing_connection_and_the_row_names_which` | `crates/proxenos-daemon/src/agent/forward_tests.rs` | cite..H 1; close..H 0 |
| same-phase-before-close | `docs/prds/gortyn/phase-7-code-security-review.md` | `a_failed_sibling_leaves_the_old_proxd_in_place` | `app/src-tauri/src/systemd.rs` | cite..H 1; close..H 0 |
| same-phase-before-close | `docs/prds/gortyn/phase-7-yubikey-approval.md` | `after_a_silent_startup_the_first_ask_to_find_a_yubikey_warns_once` | `crates/proxenos-daemon/src/grants/signing/ask_factor_tests.rs` | cite..H 2; close..H 0 |
| same-phase-before-close | `docs/prds/gortyn/phase-8-code-security-review.md` | `a_refused_snapshot_at_a_tick_keeps_the_installed_set_as_a_corrupt_one_does` | `crates/proxenos-mesh/src/supervisor.rs` | cite..H 1; close..H 0 |
