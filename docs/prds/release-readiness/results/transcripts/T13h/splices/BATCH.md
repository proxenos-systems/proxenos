# T13h (future/0150) splice batch

> **Committed copy.** The `.claude/` paths below are the author's worktree, as run; they are not in this tree. Here, the patches sit beside this file, the transcripts are in `../macdev/`, and the later batches are in `../b142b188/`, `../0c2afa3e/`, `../bed061ec/`, `../03b2672b/`, `../eb66ce11/` and `../f5c251c0/`. The
> batch script is a record of what ran, not a harness to re-run from a clean checkout.

Authored by the independent splice verifier, 2026-10-30, at HEAD
`fa3450add30939e0ca5c378b3ebbb2f441f24e70` (`crates/` identical to HEAD; the
author's uncommitted `docs/future/` edits untouched). Each patch: exact
unique-match edit, `git diff -- <path> > <patch>`, `git apply -R`, re-applied and
checked with `git diff -- <path> | cmp -s - <patch>`, hashed while spliced,
reversed and hashed again (`author.py`). This file was written BEFORE any run:
the expected reds below are predictions, not results.

Suite: `panoptest run discriminate --root "$PWD" --param filter='<filter>'`.
MET needs >= 1 selected and >= 1 failed. The suite runs nextest with its default
fail-fast (`:wait`): in-flight tests finish, queued ones do not, so a filter wider
than the core count (18) can stop early; read the counts. A wide filter's verdict
is judged against the wide control, not alone.

Added splices are marked (added). Batch: `.claude/runs/t13h/t13h-batch.sh`,
rows `.claude/runs/t13h/rows.txt`, transcript `.claude/runs/t13h/t13h-batch.transcript.txt`.

Wide filter: `package(proxenos-daemon) | package(proxenos-endpoint)`.
Module filter: `test(/^grants::egress::tests::/)`.

## E1
- patch: `E1-forward-chain-drops-requester.patch`, sha256 `2cc703b089175ae5bedfa19559a915da460e454377de3a083304188e3b319d67`
- spliced `crates/proxenos-endpoint/src/dispatch.rs`: `357730fc4d37ebfcc84e388cc49f8a0602c5868a72d9c91eb7c7803b85222ff2`
- unspliced: `c2dff6d94b22b1a139be02c8f46c2205a2329ad422236d697e8887da40cca266`
- filter: `test(/(^|::)the_egress_op_carries_the_ingress_sandbox$/)`
- box: mac-dev
- expected: `the_egress_op_carries_the_ingress_sandbox`: `assert_eq!(seen[0].requester, want, ...)` on the Sandbox(id) case (left None).

## E1b
- patch: `E1b-serve-resolved-op-drops-requester.patch`, sha256 `638c2054938dae3aa2e6a82f485aab91cf782148d7236ec74bf93ffbf25f7840`
- spliced `crates/proxenos-endpoint/src/serve.rs`: `2f88ee6f7c15adc958559ff590d78b2cbece56f6244e21b787a065905aeb2a4e`
- unspliced: `8c74d16f49f4767207632255eca55985dad52fd2febffbcc32de059185940592`
- filter: `test(/(^|::)the_egress_op_carries_the_ingress_sandbox$/)`
- box: mac-dev
- expected: (added) the same pin and assertion; the op's own field is a distinct production line from E1's.

## E2
- patch: `E2-attribution-sandbox-returns-none.patch`, sha256 `952b116a7eca47292b42c0c9af7ef390d14a8c533ce63de58b3924704ef3b690`
- spliced `crates/proxenos-endpoint/src/attribution.rs`: `61a3bce3c22f4316211b4d25f075ee7d1e9eb445ccd80447d920fd6cc2f0856c`
- unspliced: `b98037d985fb377387af7d9912af6e66abb82e77e38e50adf59f886d42385811`
- filter: `package(proxenos-endpoint)`
- box: mac-dev
- expected: Whole endpoint package. Same pin and assertion as E1. `route.decided`'s `requestor_context` comes from `context_str`, not `sandbox()`, so `channel.rs`'s pin should stay green; the envelope half is E2b.

## E2b
- patch: `E2b-route-decided-drops-actor-sandbox.patch`, sha256 `f5ec9379b5e2f961e9daf85dec5c9e97a200fb9b846ab8397aaad69965cb89a4`
- spliced `crates/proxenos-endpoint/src/dispatch.rs`: `6d194043feb096200fb9f6c8e1fce8cb00913e96fbe7b3dc22ad63b31cb78c60`
- unspliced: `c2dff6d94b22b1a139be02c8f46c2205a2329ad422236d697e8887da40cca266`
- filter: `package(proxenos-daemon) | package(proxenos-endpoint)`
- box: mac-dev
- expected: (added) `route.decided`'s envelope `actor_sandbox` goes None. EXPECTED SURVIVOR on mac-dev: no hermetic test reads that envelope field (`channel.rs` and the live recipes read `requestor_context`). Wide filter.

## E3
- patch: `E3-denied-row-drops-stamp.patch`, sha256 `e6c634ed0921a0774f1a82a714a63d828b2ecf9aac09569046cd7a005c404e69`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `e698b5587f63aa6c96d4522bbc4e6cb7715dfa24a7791c40b21ad926fdc0354e`
- unspliced: `9a471af5ccf244d3fd1626c0564a052cfdec9d1d47cbeca96444fa8b70606799`
- filter: `test(/^grants::egress::tests::/)`
- box: mac-dev
- expected: `RecordingAudit::sole` on a `grant.denied` row: `assert_eq!(event.actor_sandbox, Some(SANDBOX), "the channel rule...")`. `a_host_loopback_verdict_row_names_no_sandbox` stays green.

## E4
- patch: `E4-allowed-row-drops-stamp.patch`, sha256 `06b032a298ffd48a36bb2217399a31eafe0d71df8a823835cee52a1080fb87a6`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `a941c216101757bf42e5c443c39eddaf572943ba5d89e5e3a25c3e1b8495bae7`
- unspliced: `9a471af5ccf244d3fd1626c0564a052cfdec9d1d47cbeca96444fa8b70606799`
- filter: `test(/^grants::egress::tests::/)`
- box: mac-dev
- expected: `RecordingAudit::sole` on a `grant.allowed` row: the same assertion, e.g. `a_covering_grant_allows_and_records_the_grant_id_and_counted_flag`.

## E5
- patch: `E5-panicked-arm-drops-requester.patch`, sha256 `5a41927e160bf133355a3f90bdc3a6cad0e4d79fed02daf4467480d40966f089`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `b367960b8d31b7f100b94148cfe1ff104ca587321b8db2088b6960b04ab83318`
- unspliced: `9a471af5ccf244d3fd1626c0564a052cfdec9d1d47cbeca96444fa8b70606799`
- filter: `package(proxenos-daemon) | package(proxenos-endpoint)`
- box: mac-dev
- expected: EXPECTED SURVIVOR: nothing makes the spawned verdict task panic. Wide filter.

## E6
- patch: `E6-hostless-arm-drops-requester.patch`, sha256 `34dca99be46e21a2df49daacd37d360f254f2e4c71b2a7b5aec2c8ab8bb849d7`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `58e60489e811b81e6aa7668f51fd176703bb58f5a0441b25e4599444704c9f0a`
- unspliced: `9a471af5ccf244d3fd1626c0564a052cfdec9d1d47cbeca96444fa8b70606799`
- filter: `package(proxenos-daemon) | package(proxenos-endpoint)`
- box: mac-dev
- expected: EXPECTED SURVIVOR: only `egress_endpoint_host` is tested for a host-less URL, never `authorize_egress`. Wide filter.

## E7
- patch: `E7-spawned-verdict-drops-requester.patch`, sha256 `ef64805cdc9fea4a1f2e283c3ea3d9559d54a0fc94e96db986f695197dd6999f`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `855d1e6bf5b5b5342686c7efddda6d0e584e9082e239ba50cc93d17ab206350b`
- unspliced: `9a471af5ccf244d3fd1626c0564a052cfdec9d1d47cbeca96444fa8b70606799`
- filter: `test(/^grants::egress::tests::/)`
- box: mac-dev
- expected: (added) `sole` on any row from the spawned path; the same assertion as E3/E4.

## L1
- patch: `L1-limiter-keys-class-only.patch`, sha256 `4d7a4a8a87d390142a17b8bb5509a59136b507ff9a0dd746714271d77bd15697`
- spliced `crates/proxenos-kernel/src/grant_plane.rs`: `3132dc20c1e37d0fdfdeeae3f7c5293ed1c4dbc99c6d7a9e79fe056ac098e3c3`
- unspliced: `894ee70c04936c9ea4dc6fd398d7a009ed0a896e3d48f8d50be921852462c1cd`
- filter: `test(/(^|::)a_stale_denial_audits_once_per_sandbox_and_a_new_window_clears_the_keys$/) | test(/(^|::)a_stale_set_records_one_row_per_requesting_sandbox$/) | test(/(^|::)a_stale_set_records_one_signing_row_per_requesting_sandbox$/) | test(/(^|::)a_stale_set_never_withholds_a_row_that_records_a_spend_or_an_approval$/)`
- box: mac-dev
- expected: Kernel pin: `"another sandbox's refusal is its own row"`. Egress pin: `assert_eq!(actors, vec![Some(SANDBOX), Some(other), None])`. Signing pin: `assert_eq!(actors, vec![Some(a), Some(b)], ...)`. S5 pin: its seeding loop's `"a fresh rig has not written this window's stale row"`.

## L2
- patch: `L2-new-window-keeps-keys.patch`, sha256 `8e60a6d3e675d721d5ec6a59843546f2f26855e6c2462bf5bf8b6cf911416106`
- spliced `crates/proxenos-kernel/src/grant_plane.rs`: `e6dce068c7e3b557224c1f5a6832846370df11fbfb92b0e763182d540296febe`
- unspliced: `894ee70c04936c9ea4dc6fd398d7a009ed0a896e3d48f8d50be921852462c1cd`
- filter: `test(/(^|::)a_stale_denial_audits_once_per_sandbox_and_a_new_window_clears_the_keys$/)`
- box: mac-dev
- expected: Kernel pin: `"the next window says it again"` (a's key survives, answer false).

## L2b
- patch: `L2b-keys-carry-window-never-pruned.patch`, sha256 `bacf47eeba64b6aa60729f45bb6410bd4b7e1ce20d90bcc81d077cb184bf5c4a`
- spliced `crates/proxenos-kernel/src/grant_plane.rs`: `bbb75d29ed8925b6eb23b1156927dbfd9fc993a9597b42bbc91ebeaad3ba9fc5`
- unspliced: `894ee70c04936c9ea4dc6fd398d7a009ed0a896e3d48f8d50be921852462c1cd`
- filter: `test(/(^|::)a_stale_denial_audits_once_per_sandbox_and_a_new_window_clears_the_keys$/)`
- box: mac-dev
- expected: Kernel pin's LAST assertion only: `keys.len() == 1`, `"the last window's keys are gone..."` (left 4). Every boolean assertion stays correct, including `len == 3`.

## L3
- patch: `L3-egress-limiter-passes-none.patch`, sha256 `11205d73e72fa6c05c7bc20563547bafee399b83c79d52040e8370a1e856e907`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `6df74358b78070321ec7021fe39bea85085197e5ccca91eb72231f6a5d3ce3e0`
- unspliced: `9a471af5ccf244d3fd1626c0564a052cfdec9d1d47cbeca96444fa8b70606799`
- filter: `test(/(^|::)a_stale_set_records_one_row_per_requesting_sandbox$/)`
- box: mac-dev
- expected: Egress pin: `assert_eq!(actors, vec![Some(SANDBOX), Some(other), None])` (left `[Some(SANDBOX)]`).

## L4
- patch: `L4-signing-limiter-passes-none.patch`, sha256 `6ea76109e2571746b174adfc497379b1eeee7ddfe4a43e7f0712559b2523ab8a`
- spliced `crates/proxenos-daemon/src/grants/signing.rs`: `324668008b9cc2f05a1ea9125f303b14a8753a7763a853dacd493833eb599a57`
- unspliced: `5b570073f0b3810852ed15f87a7c75b8594a769bdc479ebfa6e7b53fd997c640`
- filter: `test(/(^|::)a_stale_set_records_one_signing_row_per_requesting_sandbox$/)`
- box: mac-dev
- expected: Signing pin: `assert_eq!(actors, vec![Some(a), Some(b)], ...)` (left `[Some(a)]`), all three module paths.

## L5
- patch: `L5-limiter-keys-sandbox-only.patch`, sha256 `907cc862e538a327b10070b1aedadfc74202ace05b1a884716bf1e13d86e450d`
- spliced `crates/proxenos-kernel/src/grant_plane.rs`: `7f5b6261c9ca2f9ce7a246248514aadc569270eaf109809a72dcf31afc2375b4`
- unspliced: `894ee70c04936c9ea4dc6fd398d7a009ed0a896e3d48f8d50be921852462c1cd`
- filter: `test(/(^|::)a_stale_denial_audits_once_per_class_per_window$/)`
- box: mac-dev
- expected: (added) class dropped from the key. Pre-existing pin `a_stale_denial_audits_once_per_class_per_window`: `"a different class is a different operator-visible outage"`.

## S5R
- patch: `S5R-window-drops-records-spend.patch`, sha256 `9d2230fab51f9a49add63e0e0f3aaf284feea6af090a3637fbcd7f6f2651f84a`
- spliced `crates/proxenos-daemon/src/grants/signing.rs`: `250b0a56580e52c6c12e4a731eae5d8af2a0137b75424421a4af9e148f84a423`
- unspliced: `5b570073f0b3810852ed15f87a7c75b8594a769bdc479ebfa6e7b53fd997c640`
- filter: `test(/(^|::)a_stale_set_never_withholds_a_row_that_records_a_spend_or_an_approval$/)`
- box: mac-dev
- expected: S5 pin: `rig.row(a)`'s `"expected one grant row for <a>, got []"` panic (a's key is seeded, so the approved row is withheld), all three module paths.

## S5U
- patch: `S5U-limiter-always-true.patch`, sha256 `e6d3f3b3b5893baea6bd73d2dab9b772bb7d1b872b437c010aef2056daf451f0`
- spliced `crates/proxenos-kernel/src/grant_plane.rs`: `44b3fb5c51f9e5145310fa8ed8b3301266b7dfaba42412baaa4047eff19229a0`
- unspliced: `894ee70c04936c9ea4dc6fd398d7a009ed0a896e3d48f8d50be921852462c1cd`
- filter: `test(/(^|::)a_stale_set_never_withholds_a_row_that_records_a_spend_or_an_approval$/)`
- box: mac-dev
- expected: S5 pin's SECOND half: `"an unspent stale refusal keeps the one window"` (B's row written). The first half and the seeding loop stay green.

## X1
- patch: `X1-verdict-refuses-a-requesterless-ask.patch`, sha256 `23d38c81e239a0675fa363e0b86f698e7d2593ffb42c890fe5122887fd553304`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `730aa2cf6475afe32690fd59938e92098d70acabbf9ae96626fc3798f6d6e12a`
- unspliced: `9a471af5ccf244d3fd1626c0564a052cfdec9d1d47cbeca96444fa8b70606799`
- filter: `test(/^grants::egress::tests::/)`
- box: mac-dev
- expected: (added) a requester-less ask is refused: `a_host_loopback_verdict_row_names_no_sandbox`: `assert_eq!(event.kind, want)` on the allowed rig (left grant.denied).

## X2a
- patch: `X2a-requester-reaches-the-binding-match.patch`, sha256 `a81398007b64fb89163f15454656e0d5726825e5aca619e429177035a99e5710`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `226b876f457c74befe7519e767faa8db12265482c106575e010483228909fc24`
- unspliced: `9a471af5ccf244d3fd1626c0564a052cfdec9d1d47cbeca96444fa8b70606799`
- filter: `test(/^grants::egress::tests::/)`
- box: mac-dev
- expected: (added) the requester reaches the binding match through the model string: a verdict test on a covering grant goes red, if a covering grant in that module narrows on model.

## X2b
- patch: `X2b-verdict-keyed-on-odd-sandbox-ids.patch`, sha256 `fdf82f534cf6a4b0ee7b52b88e20b6c987bb9d0ccbf404c51cadd5889a536dfe`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `feee06d4eb4f29981fb20517e50e2718c1a2534df104c5626a48e6a7b3ae81e7`
- unspliced: `9a471af5ccf244d3fd1626c0564a052cfdec9d1d47cbeca96444fa8b70606799`
- filter: `package(proxenos-daemon) | package(proxenos-endpoint)`
- box: mac-dev
- expected: (added) an odd sandbox id is refused NoMatchingGrant. EXPECTED SURVIVOR: no test asks a covering grant as two requesters; SANDBOX (0x5a4db0) and `other` (0x07be2) are both even. The mutant is tailored to expose exactly that; the seam's claim is otherwise structural (`ClassOperation::InferenceEgress` has no requester field). Wide filter.

## X3
- patch: `X3-mesh-serve-names-a-sandbox.patch`, sha256 `966feeb6efd9e0f60431a37ba194301f59920b5811219d155a116d430df58d4d`
- spliced `crates/proxenos-endpoint/src/serve.rs`: `95056a2052bba4c6276e29e55f341bba1e2507a6a43ea55277f45695e5675af7`
- unspliced: `8c74d16f49f4767207632255eca55985dad52fd2febffbcc32de059185940592`
- filter: `test(/(^|::)the_egress_op_describes_the_resolved_candidate$/)`
- box: mac-dev
- expected: (added) `serve_target` names a sandbox: `the_egress_op_describes_the_resolved_candidate`: `assert_eq!(seen[0], EgressOp { requester: None, ... })`.

## X4
- patch: `X4-ssh-limiter-key-per-admission.patch`, sha256 `2e09887f7e57ef7e08360e7fbad745ba37ce0c00baf1c7d2dbdfa8a0fd67a53f`
- spliced `crates/proxenos-daemon/src/ssh.rs`: `c999b0ce433eb48ede27968eac5dfa2900a764e58e90fa8613dd56dd6ec10383`
- unspliced: `52c31441e338c05b0258b87708700a399397e0e28bc00f5916c642ff39a75da6`
- filter: `package(proxenos-daemon) | package(proxenos-endpoint)`
- box: mac-dev
- expected: (added) ssh.rs's constant `None` becomes a per-admission fresh key, defeating the window with one remotely driven key per refusal. EXPECTED SURVIVOR: ssh.rs has no stale-row test (`every_non_stale_*` only). Wide filter.

## Controls (unspliced head; to read VIOLATED, every selected test passed)
- the L1 union filter (8 selected expected)
- the wide filter
- the module filter

## S5V (added after the first batch; prediction written before its run)
- patch: `S5V-records-spend-drops-approved.patch`, sha256 `03a238a6b4c0cf822c2be018238d0b857784a96f9e15f4940f6278c26ea6c27f`
- spliced `crates/proxenos-daemon/src/grants/signing.rs`: `462e7eb70090f850e8246c25272778796702407ceef48503b19e93195a147763`
- unspliced: `5b570073f0b3810852ed15f87a7c75b8594a769bdc479ebfa6e7b53fd997c640`
- filter: `test(/(^|::)a_stale_set_never_withholds_a_row_that_records_a_spend_or_an_approval$/)`
- box: mac-dev
- expected: S5 pin, the `case: finite=false` iteration only: `rig.row(a)`'s `"expected one grant row for <a>, got []"` panic (an unlimited allowance's approved row is uncounted, so only the approval could carry it past the window). The finite=true iteration passes first. S5R's red lands on finite=true, so it does not prove this case.

## Results (read from each run's meta.json; copies under .claude/runs/t13h/)

Every failing assertion matched its prediction above. E5, E6, E2b, X2b and X4 survived, as predicted: each compiled the spliced crate (its `Compiling` line is in the run's log) and passed all 840 tests, the same 840 as the wide control.

| id | run | selected | failed | verdict |
|---|---|---|---|---|
| CONTROL | `20261030-231242Z-93393-000000` | 8 | 0 | VIOLATED |
| CONTROL | `20261030-231310Z-95517-000000` | 840 | 0 | VIOLATED |
| CONTROL | `20261030-231408Z-8649-000000` | 14 | 0 | VIOLATED |
| E1 | `20261030-231409Z-8876-000000` | 1 | 1 | MET |
| E1b | `20261030-231414Z-9232-000000` | 1 | 1 | MET |
| E2 | `20261030-231421Z-9743-000000` | 101 | 1 | MET |
| E2b | `20261030-231427Z-10096-000000` | 840 | 0 | VIOLATED |
| E3 | `20261030-231530Z-22328-000000` | 14 | 4 | MET |
| E4 | `20261030-231539Z-22863-000000` | 14 | 3 | MET |
| E5 | `20261030-231546Z-23271-000000` | 840 | 0 | VIOLATED |
| E6 | `20261030-231652Z-35540-000000` | 840 | 0 | VIOLATED |
| E7 | `20261030-231757Z-47704-000000` | 14 | 7 | MET |
| L1 | `20261030-231805Z-48203-000000` | 8 | 8 | MET |
| L2 | `20261030-231814Z-48674-000000` | 1 | 1 | MET |
| L2b | `20261030-231823Z-49212-000000` | 1 | 1 | MET |
| L3 | `20261030-231835Z-49749-000000` | 1 | 1 | MET |
| L4 | `20261030-231848Z-50393-000000` | 3 | 3 | MET |
| L5 | `20261030-231856Z-50807-000000` | 1 | 1 | MET |
| S5R | `20261030-231906Z-51273-000000` | 3 | 3 | MET |
| S5U | `20261030-231922Z-52481-000000` | 3 | 3 | MET |
| X1 | `20261030-231937Z-53665-000000` | 14 | 2 | MET |
| X2a | `20261030-231947Z-54170-000000` | 14 | 4 | MET |
| X2b | `20261030-232000Z-54707-000000` | 840 | 0 | VIOLATED |
| X3 | `20261030-232105Z-66278-000000` | 1 | 1 | MET |
| X4 | `20261030-232114Z-66740-000000` | 840 | 0 | VIOLATED |
| S5V | `20261030-232331Z-80168-000000` | 3 | 3 | MET |

## Re-run at HEAD `14b2812a892b74d906ba6c116523ffd095f38a7a` (commit C, tests only)

Patches re-authored at this head (`-14b2812a` suffix): the edits are the same but the old patches' blob ids no longer match, so `git diff | cmp` would fail. Predictions written before the runs. Targeted filters, not the wide one.

### E2b
- patch: `E2b-route-decided-drops-actor-sandbox-14b2812a.patch`, sha256 `f5ec9379b5e2f961e9daf85dec5c9e97a200fb9b846ab8397aaad69965cb89a4`
- spliced `crates/proxenos-endpoint/src/dispatch.rs`: `6d194043feb096200fb9f6c8e1fce8cb00913e96fbe7b3dc22ad63b31cb78c60`
- unspliced: `c2dff6d94b22b1a139be02c8f46c2205a2329ad422236d697e8887da40cca266`
- filter: `test(/(^|::)channel_request_dispatches_with_sandbox_attribution$/)`
- box: mac-dev
- expected: `channel_request_dispatches_with_sandbox_attribution`: `assert_eq!(decided[0].actor_sandbox, Some(sandbox))` (left None).

### E5
- patch: `E5-panicked-arm-drops-requester-14b2812a.patch`, sha256 `5fcbd74d0de251e28f966858f5ff1c31b77f75ab0713932fd1f8d4fbad2f6808`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `7f4398fcba571e2e2f38634ca7075d56a4b4545a42c8d497b0fb2b48c4026345`
- unspliced: `dc2f20abc126bf7ef0c76c171aa5c2af143211f778e2ea56b99becfc4e0fae68`
- filter: `test(/(^|::)a_panicked_verdict_task_denies_and_names_the_sandbox$/)`
- box: mac-dev
- expected: `a_panicked_verdict_task_denies_and_names_the_sandbox`: the verdict assert passes, then `sole`'s channel-rule `assert_eq!(event.actor_sandbox, Some(SANDBOX))` (left None).

### E6
- patch: `E6-hostless-arm-drops-requester-14b2812a.patch`, sha256 `4f846dd3c54d451532dd4bfe87288e1254ed5bf8618af5e0769476c49acbccf8`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `80225b0e203cb0f94f376c5fecabab22696a4d40f3b174e7f30b48a6d479f22e`
- unspliced: `dc2f20abc126bf7ef0c76c171aa5c2af143211f778e2ea56b99becfc4e0fae68`
- filter: `test(/(^|::)a_host_less_url_denial_names_the_sandbox$/)`
- box: mac-dev
- expected: `a_host_less_url_denial_names_the_sandbox`: the verdict assert passes, then `sole`'s channel-rule assert (left None).

### X4
- patch: `X4-ssh-limiter-key-per-admission-14b2812a.patch`, sha256 `fbd67c6e651126fddfccb82b8bbbf4717f40ca041a569fc2296082c7a1581bbd`
- spliced `crates/proxenos-daemon/src/ssh.rs`: `3db90323661d91ae466f3922729c89fa027d763f9d3fcd2920ae5937705aaf1a`
- unspliced: `31edb2efb86bbf7ae240eb554f86c8b1729b68d1fe62fb5024b54fec8e7a5aa3`
- filter: `test(/(^|::)stale_admissions_share_the_class_row$/)`
- box: mac-dev
- expected: `stale_admissions_share_the_class_row`: ssh.rs `sole`'s wrong-row-count panic, two `grant.denied` rows.

### P1
- patch: `P1-panicked-arm-answers-another-reason-14b2812a.patch`, sha256 `ddb13a8878cc777ffddacc1f119dc26f9c41f4cd50d7c5a8b7e3aaa43c78f547`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `96deb6d9f4db5a998ca04daacf67b097d746a1e102185eec3405c2c861782adf`
- unspliced: `dc2f20abc126bf7ef0c76c171aa5c2af143211f778e2ea56b99becfc4e0fae68`
- filter: `test(/(^|::)a_panicked_verdict_task_denies_and_names_the_sandbox$/)`
- box: mac-dev
- expected: (coordinator's check) the `Err` arm of `verdict` denies `no_matching_grant`. `a_panicked_verdict_task_denies_and_names_the_sandbox`: the FIRST assert, `rig.ask()` == Deny{ledger_unavailable} (left no_matching_grant). It goes red only if the arm produced the verdict. The failing test's output should also hold the ledger's panic text, `the ledger's spend panics`, and the arm's `the egress verdict task did not complete` log if tracing is captured.

### Control (unspliced; to read VIOLATED, 4 selected, 0 failed)
- filter: `test(/(^|::)channel_request_dispatches_with_sandbox_attribution$/) | test(/(^|::)a_panicked_verdict_task_denies_and_names_the_sandbox$/) | test(/(^|::)a_host_less_url_denial_names_the_sandbox$/) | test(/(^|::)stale_admissions_share_the_class_row$/)`

### Results at 14b2812a (read from each run's meta.json)

| id | run | selected | failed | verdict |
|---|---|---|---|---|
| CONTROL | `20261030-233112Z-15633-000000` | 4 | 0 | VIOLATED |
| E2b | `20261030-233117Z-15992-000000` | 1 | 1 | MET |
| E5 | `20261030-233122Z-16360-000000` | 1 | 1 | MET |
| E6 | `20261030-233131Z-16804-000000` | 1 | 1 | MET |
| X4 | `20261030-233139Z-17232-000000` | 1 | 1 | MET |
| P1 | `20261030-233147Z-17650-000000` | 1 | 1 | MET |
