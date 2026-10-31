# T13h (future/0150) splice batch at `b142b188`

> **Committed copy.** The `.claude/` paths below are the author's worktree, as run; they are not in this tree. Here, the patches sit beside this file, the transcripts are in `../macdev/`, and the earlier heads' record is `../../splices/BATCH.md`. The
> batch script is a record of what ran, not a harness to re-run from a clean checkout.

Authored by the independent splice verifier, 2026-10-30, at HEAD `b142b188f27b4806a02a176a457f39ab986e84d1`.
Every patch re-authored here (`author.py`): exact unique-match edit, `git diff -- <path> > <patch>`,
`git apply -R`, re-applied and checked with `git diff -- <path> | cmp -s - <patch>`, hashed spliced, reversed,
hashed again. This file was written BEFORE any run: the expected reds are predictions.

Suite: `panoptest run discriminate --root "$PWD" --param filter='<filter>'`. MET needs >= 1 selected and >= 1 failed.
The suite runs nextest's default fail-fast (`:wait`): queued tests may not run after a failure; read the counts.

X3 is dropped: it no longer has a code line (`ServeConsumer::MeshDispatch` has no requester field). (added) marks
splices beyond the coordinator's list. Earlier heads' records: `.claude/splices-t13h/BATCH.md`.

Wide filter: `package(proxenos-daemon) | package(proxenos-endpoint)`. Module filter: `test(/^grants::egress::tests::/)`.

## E1
- patch: `E1-forward-chain-drops-requester.patch`, sha256 `7a78f4ebde4cc0d95ee9b31730df135829a2ccc6a9a4e5c88f74f48ca3ddf775`
- spliced `crates/proxenos-endpoint/src/dispatch.rs`: `5b2497ca92ee053e4a41cded8c4272893dc7ac3dbfe0b4f2eb8c19185eb76eca`
- unspliced: `f9a4ae282e713594e8721a9931b7f8b3985001b3623ee99a2b8c30ad43000db9`
- filter: `test(/(^|::)the_egress_op_carries_the_ingress_sandbox$/)`
- box: mac-dev
- expected: `the_egress_op_carries_the_ingress_sandbox`: `assert_eq!(seen[0].requester, want, ...)` on the Sandbox(id) case (left None).

## E1b
- patch: `E1b-serve-resolved-op-drops-requester.patch`, sha256 `88d4a2ac183d8f9942f1e66845cefc43efc04333b26bb887383be67668175f66`
- spliced `crates/proxenos-endpoint/src/serve.rs`: `1b0a63d2265b906136b5b0c2952650173c8d5e3682c62731286866533d81b2b8`
- unspliced: `bbe6f85d7f1293690c0e475b8cfdef271f249ddb335ab2631525de2d405d6670`
- filter: `test(/(^|::)the_egress_op_carries_the_ingress_sandbox$/)`
- box: mac-dev
- expected: The same pin and assertion.

## E2
- patch: `E2-attribution-sandbox-returns-none.patch`, sha256 `952b116a7eca47292b42c0c9af7ef390d14a8c533ce63de58b3924704ef3b690`
- spliced `crates/proxenos-endpoint/src/attribution.rs`: `61a3bce3c22f4316211b4d25f075ee7d1e9eb445ccd80447d920fd6cc2f0856c`
- unspliced: `b98037d985fb377387af7d9912af6e66abb82e77e38e50adf59f886d42385811`
- filter: `package(proxenos-endpoint)`
- box: mac-dev
- expected: Whole endpoint package. Two pins now: `the_egress_op_carries_the_ingress_sandbox` (`seen[0].requester`, left None) and `channel_request_dispatches_with_sandbox_attribution` (`decided[0].actor_sandbox`, left None). Fail-fast may stop the run before the second; read the counts.

## E2b
- patch: `E2b-route-decided-drops-actor-sandbox.patch`, sha256 `673c08cecafddce0ba9ec5c24468cdc86008c4ca93a0cbd549b06a0770db20f0`
- spliced `crates/proxenos-endpoint/src/dispatch.rs`: `22cf4a9a4b518bf27b3ceab2513d4d5e2c1a62838b8945d6633f8349ea7e67b2`
- unspliced: `f9a4ae282e713594e8721a9931b7f8b3985001b3623ee99a2b8c30ad43000db9`
- filter: `test(/(^|::)channel_request_dispatches_with_sandbox_attribution$/)`
- box: mac-dev
- expected: `channel_request_dispatches_with_sandbox_attribution`: `assert_eq!(decided[0].actor_sandbox, Some(sandbox))` (left None).

## E3
- patch: `E3-denied-row-drops-stamp.patch`, sha256 `71088cbc112ec8bf40fd12c8c102ade698dc1cb08f602caa50a44d00e1f737e3`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `220bf244a70341929eeb8d875079477f4c69099cdd3a8229c830c118879869e9`
- unspliced: `adbe3a8ad1569ea0826af1f24d0397c7c81eab9da253ba48b36e26dd7d027fd8`
- filter: `test(/^grants::egress::tests::/)`
- box: mac-dev
- expected: `sole_as`'s channel-rule `assert_eq!(event.actor_sandbox, sandbox)` on denied rows (expected Some(SANDBOX), left None), and the stale pin's `actors`. The loopback pin stays green (None == None).

## E4
- patch: `E4-allowed-row-drops-stamp.patch`, sha256 `194c52932c3e80335a4d4dfb8f83600c06b0efe0ebc4853d4dcc60f6c7080854`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `b7148ecc63178e50d496f361a147c1b008f3a53855d196eb057feec408995514`
- unspliced: `adbe3a8ad1569ea0826af1f24d0397c7c81eab9da253ba48b36e26dd7d027fd8`
- filter: `test(/^grants::egress::tests::/)`
- box: mac-dev
- expected: `sole_as`'s channel-rule assert on allowed rows, e.g. `a_covering_grant_allows_and_records_the_grant_id_and_counted_flag`.

## E5
- patch: `E5-panicked-arm-drops-requester.patch`, sha256 `66e1e677eaf4bdfac55d4b918e91a71fed97d1dc09e471b99bcd74b585bc58fc`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `67f0a74e4d5b5ae840c80bde97ea0c2b7b5a2f971031143151a03eb88197db9f`
- unspliced: `adbe3a8ad1569ea0826af1f24d0397c7c81eab9da253ba48b36e26dd7d027fd8`
- filter: `test(/(^|::)a_panicked_verdict_task_denies_and_names_the_sandbox$/)`
- box: mac-dev
- expected: `a_panicked_verdict_task_denies_and_names_the_sandbox`: the verdict assert passes, then `sole_as`'s channel-rule assert (left None).

## E6
- patch: `E6-hostless-arm-drops-requester.patch`, sha256 `49bc8c091b94ec18b793d13bb09091777d7a9aa88354eb0b1a33967a33a53e52`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `34ded34b20270331b291472ea79676d5731cb10dae6c8cd7be1c972802fd0353`
- unspliced: `adbe3a8ad1569ea0826af1f24d0397c7c81eab9da253ba48b36e26dd7d027fd8`
- filter: `test(/(^|::)a_host_less_url_denial_names_the_sandbox$/)`
- box: mac-dev
- expected: `a_host_less_url_denial_names_the_sandbox`: the verdict assert passes, then `sole_as`'s channel-rule assert (left None).

## E7
- patch: `E7-spawned-verdict-drops-requester.patch`, sha256 `056ffd1e93ac64eded103b1ffd77749382bc66838e7ec56b90158100e695e505`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `382ad41ae31bff24c78023706cb335bd287c24d3272cb06657aa34348b25f50a`
- unspliced: `adbe3a8ad1569ea0826af1f24d0397c7c81eab9da253ba48b36e26dd7d027fd8`
- filter: `test(/^grants::egress::tests::/)`
- box: mac-dev
- expected: `sole_as`'s channel-rule assert on rows from the spawned path, both kinds, and the stale pin's `actors`.

## L1
- patch: `L1-limiter-ignores-the-sandbox.patch`, sha256 `fc393c72ed57055e0dbe41085665f855f2e23a030df8c0849e1863bc35529bcd`
- spliced `crates/proxenos-kernel/src/grant_plane.rs`: `bc616e4f066c2b3dfdb02b966062be652814d017ff4a4cb8a452d96d77b88fa8`
- unspliced: `1f68631ff89a1cdb87134dc801d8724ec40dc5953d48da18730407fe67ba9a0f`
- filter: `test(/(^|::)a_stale_denial_audits_once_per_sandbox_and_a_new_window_clears_the_keys$/) | test(/(^|::)a_stale_set_records_one_row_per_requesting_sandbox$/) | test(/(^|::)a_stale_set_records_one_signing_row_per_requesting_sandbox$/) | test(/(^|::)a_stale_set_never_withholds_a_row_that_records_a_spend_or_an_approval$/)`
- box: mac-dev
- expected: Eight of eight. Kernel pin: `"another sandbox's refusal is its own row"`. Egress pin: `actors` (left `[Some(SANDBOX)]`). Signing pin x3: `actors` (left `[Some(a)]`). S5 pin x3: the seeding loop's `"a fresh rig has not written this window's stale row"`.

## L2
- patch: `L2-new-window-keeps-keys.patch`, sha256 `d65113289fbc167a9979670c126a207528bf7d5b331c8cec68ed64a49378fb95`
- spliced `crates/proxenos-kernel/src/grant_plane.rs`: `52f5f7848f18eb488ea6d07d5cb2f186baa33466c89b6ab5a37711034dfbd521`
- unspliced: `1f68631ff89a1cdb87134dc801d8724ec40dc5953d48da18730407fe67ba9a0f`
- filter: `test(/(^|::)a_stale_denial_audits_once_per_sandbox_and_a_new_window_clears_the_keys$/)`
- box: mac-dev
- expected: Kernel pin: `"the next window says it again"`.

## L2b
- patch: `L2b-keys-carry-window-never-pruned.patch`, sha256 `8de5d355539014c5a6413be56e482acf04e6b906e41055b44f04b04011048abc`
- spliced `crates/proxenos-kernel/src/grant_plane.rs`: `d8adc19db2994d1d83d2e243abe5aa33297738a29f1989491906a4ef09e8c5cc`
- unspliced: `1f68631ff89a1cdb87134dc801d8724ec40dc5953d48da18730407fe67ba9a0f`
- filter: `test(/(^|::)a_stale_denial_audits_once_per_sandbox_and_a_new_window_clears_the_keys$/)`
- box: mac-dev
- expected: Kernel pin, the pruning assert only: `keys(class) == 1`, `"the last window's keys are gone..."` (left 4). The other class's assert is not reached.

## L3
- patch: `L3-egress-limiter-passes-none.patch`, sha256 `c4ba0fa29141e10e207272b0dd4f018792aa328bb41d9a6cb6df78806f197619`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `1bd82cf29a70131cecdae15b3ae02dca6ade781810c3687a1d21ac5702e59426`
- unspliced: `adbe3a8ad1569ea0826af1f24d0397c7c81eab9da253ba48b36e26dd7d027fd8`
- filter: `test(/(^|::)a_stale_set_records_one_row_per_requesting_sandbox$/)`
- box: mac-dev
- expected: Egress pin: `actors` (left `[Some(SANDBOX)]`).

## L4
- patch: `L4-signing-limiter-passes-none.patch`, sha256 `6ea76109e2571746b174adfc497379b1eeee7ddfe4a43e7f0712559b2523ab8a`
- spliced `crates/proxenos-daemon/src/grants/signing.rs`: `324668008b9cc2f05a1ea9125f303b14a8753a7763a853dacd493833eb599a57`
- unspliced: `5b570073f0b3810852ed15f87a7c75b8594a769bdc479ebfa6e7b53fd997c640`
- filter: `test(/(^|::)a_stale_set_records_one_signing_row_per_requesting_sandbox$/)`
- box: mac-dev
- expected: Signing pin x3: `actors` (left `[Some(a)]`).

## L5
- patch: `L5-one-shared-entry-for-every-class.patch`, sha256 `fddcf67ab4351218a3892aeaebac2de7a7f2a0d9060f792ca57211b784f4b611`
- spliced `crates/proxenos-kernel/src/grant_plane.rs`: `b08452c4c38c2d8ebc3bea424b7d3ca232e0421846612f73af17a12190f0ee62`
- unspliced: `1f68631ff89a1cdb87134dc801d8724ec40dc5953d48da18730407fe67ba9a0f`
- filter: `test(/(^|::)a_stale_denial_audits_once_per_class_per_window$/) | test(/(^|::)a_stale_denial_audits_once_per_sandbox_and_a_new_window_clears_the_keys$/)`
- box: mac-dev
- expected: `a_stale_denial_audits_once_per_class_per_window`: `"a different class is a different operator-visible outage"`. `a_stale_denial_audits_once_per_sandbox_and_a_new_window_clears_the_keys` also goes red, but only incidentally: its `keys` closure indexes `[&class]` and the entry does not exist (a `HashMap` index panic), so this pin's own class assert is not what fails.

## L6
- patch: `L6-one-shared-index-across-classes.patch`, sha256 `7a476dffe58e0ff08eb71e9911f3d74f263734d1f517ac2ea9ef41874be235fd`
- spliced `crates/proxenos-kernel/src/grant_plane.rs`: `df4348d86519cdbc9e06c452fe59ebc87f587f57f70bb9b6ed3e94d3148b68d3`
- unspliced: `1f68631ff89a1cdb87134dc801d8724ec40dc5953d48da18730407fe67ba9a0f`
- filter: `test(/(^|::)a_stale_denial_audits_once_per_sandbox_and_a_new_window_clears_the_keys$/)`
- box: mac-dev
- expected: `a_stale_denial_audits_once_per_sandbox_and_a_new_window_clears_the_keys`: `"a clock step one class sees leaves the other classes' keys alone"`, and nothing earlier. Every prior assert holds under one shared index.

## S5R
- patch: `S5R-window-drops-records-spend.patch`, sha256 `9d2230fab51f9a49add63e0e0f3aaf284feea6af090a3637fbcd7f6f2651f84a`
- spliced `crates/proxenos-daemon/src/grants/signing.rs`: `250b0a56580e52c6c12e4a731eae5d8af2a0137b75424421a4af9e148f84a423`
- unspliced: `5b570073f0b3810852ed15f87a7c75b8594a769bdc479ebfa6e7b53fd997c640`
- filter: `test(/(^|::)a_stale_set_never_withholds_a_row_that_records_a_spend_or_an_approval$/)`
- box: mac-dev
- expected: S5 pin x3: `rig.row(a)`'s `"expected one grant row for <a>, got []"`, at `case: finite=true`.

## S5U
- patch: `S5U-limiter-always-true.patch`, sha256 `c01cdbdbcaa4423f333fe24a8c51e50b2be3cb75cdecef919300f072aef4e42a`
- spliced `crates/proxenos-kernel/src/grant_plane.rs`: `bc6022626f610f94e568680e3aa6e2bc34df2d807e936ec3607b27b069eec5d2`
- unspliced: `1f68631ff89a1cdb87134dc801d8724ec40dc5953d48da18730407fe67ba9a0f`
- filter: `test(/(^|::)a_stale_set_never_withholds_a_row_that_records_a_spend_or_an_approval$/)`
- box: mac-dev
- expected: S5 pin x3, the second half: `"an unspent stale refusal keeps the one window"`, at `case: finite=true`.

## S5V
- patch: `S5V-records-spend-drops-approved.patch`, sha256 `03a238a6b4c0cf822c2be018238d0b857784a96f9e15f4940f6278c26ea6c27f`
- spliced `crates/proxenos-daemon/src/grants/signing.rs`: `462e7eb70090f850e8246c25272778796702407ceef48503b19e93195a147763`
- unspliced: `5b570073f0b3810852ed15f87a7c75b8594a769bdc479ebfa6e7b53fd997c640`
- filter: `test(/(^|::)a_stale_set_never_withholds_a_row_that_records_a_spend_or_an_approval$/)`
- box: mac-dev
- expected: S5 pin x3: `rig.row(a)`'s panic, at `case: finite=false` (finite=true passes first).

## X1
- patch: `X1-verdict-refuses-a-requesterless-ask.patch`, sha256 `b71d3a89013b58c1a14316ef143bce4405f80e7d86b6814fa1f913391f55e926`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `64a19351bf706ba2b80af99036ae104475fd211e7403f60d775c2bb41987b90f`
- unspliced: `adbe3a8ad1569ea0826af1f24d0397c7c81eab9da253ba48b36e26dd7d027fd8`
- filter: `test(/^grants::egress::tests::/)`
- box: mac-dev
- expected: `a_host_loopback_verdict_row_names_no_sandbox`: the allowed rig's `sole_as`, `assert_eq!(event.kind, P::KIND, "wrong kind appended")` (left grant.denied). `a_stale_set_records_one_row_per_requesting_sandbox`: `"every request is refused..."` (left no_matching_grant).

## X2a
- patch: `X2a-requester-reaches-the-binding-match.patch`, sha256 `6f01307669b5b7122a6494dfa776a25f5ad111de21cf1896f8b7d05139b7d204`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `372ffe92a30740d824221f404e5a653243d4f89ac9d0930da3ee8322c919b3fe`
- unspliced: `adbe3a8ad1569ea0826af1f24d0397c7c81eab9da253ba48b36e26dd7d027fd8`
- filter: `test(/^grants::egress::tests::/)`
- box: mac-dev
- expected: Verdict asserts on a covering grant (left Deny no_matching_grant).

## X2b
- patch: `X2b-verdict-keyed-on-odd-sandbox-ids.patch`, sha256 `7ae108489a6e2e9679eb2bd956cc3fda5e50f082f5f212b8966bed7998e5f592`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `60de0a39b9adcf925ff0fa9492dbb16dadc9fa873babff53e790fdb5ed0f7dba`
- unspliced: `adbe3a8ad1569ea0826af1f24d0397c7c81eab9da253ba48b36e26dd7d027fd8`
- filter: `package(proxenos-daemon) | package(proxenos-endpoint)`
- box: mac-dev
- expected: EXPECTED SURVIVOR, the stated residual: no test asks a covering grant as two requesters; both test ids are even. The seam's claim is structural.

## X3b
- patch: `X3b-mesh-caller-picks-the-endpoint-variant.patch`, sha256 `d38d00b1dbc0318cfdf642fc248f70f4e2e0c3de8d5f36334bef045d96d7ce57`
- spliced `crates/proxenos-daemon/src/inference.rs`: `50442e6f2be9296d467be7e97b1878b243bd736a79060c8fe175f44c013a7dec`
- unspliced: `1abfa01f75f76deb5a463f14e338a4df369f15f958a7ba5e631d3e9b052a45b3`
- filter: `package(proxenos-daemon) | package(proxenos-endpoint)`
- box: mac-dev
- expected: (added; the one way left to name a sandbox on a mesh serve: X3's unrepresentability holds for the variant, not for a caller's choice of variant.) No confident prediction: `inference.rs`'s tests would have to see a `credential.resolved` consumer or a gate. `resolve_serve_target` fast-rejects hosted, so the gate stays unreached. LEANING SURVIVOR. Wide filter.

## X4
- patch: `X4-ssh-limiter-key-per-admission.patch`, sha256 `fbd67c6e651126fddfccb82b8bbbf4717f40ca041a569fc2296082c7a1581bbd`
- spliced `crates/proxenos-daemon/src/ssh.rs`: `3db90323661d91ae466f3922729c89fa027d763f9d3fcd2920ae5937705aaf1a`
- unspliced: `31edb2efb86bbf7ae240eb554f86c8b1729b68d1fe62fb5024b54fec8e7a5aa3`
- filter: `test(/(^|::)stale_admissions_share_the_class_row$/)`
- box: mac-dev
- expected: `stale_admissions_share_the_class_row`: ssh.rs `sole`'s `"expected exactly one audit row, got [grant.denied, grant.denied]"`.

## X5
- patch: `X5-loopback-denied-row-stamps-a-user.patch`, sha256 `37884e2b9dadfe4c220d933a1b716fb9708d1fd894cba140427408de933dd762`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `4b85c63ed7bc0c24b8554719e988b40e15c55bad0cee968ba5dae5656ebbf8b4`
- unspliced: `adbe3a8ad1569ea0826af1f24d0397c7c81eab9da253ba48b36e26dd7d027fd8`
- filter: `test(/(^|::)a_host_loopback_verdict_row_names_no_sandbox$/)`
- box: mac-dev
- expected: (added) `a_host_loopback_verdict_row_names_no_sandbox`: `sole_as`'s `"no session on this seat drove the request..."`, the denied rig.

## X5b
- patch: `X5b-loopback-allowed-row-stamps-a-session.patch`, sha256 `c9258134e4441cc83da2786e0483eb3d3c5aafbaf14e5315d95cc2d6603fea35`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `935961eaf736a8f49b0be0a2baa2497bc4a5f8197f2c97be3c5217d754ada73a`
- unspliced: `adbe3a8ad1569ea0826af1f24d0397c7c81eab9da253ba48b36e26dd7d027fd8`
- filter: `test(/(^|::)a_host_loopback_verdict_row_names_no_sandbox$/)`
- box: mac-dev
- expected: (added) `a_host_loopback_verdict_row_names_no_sandbox`: the same assert, the allowed rig (the old hand-written check missed this).

## X5c
- patch: `X5c-loopback-denied-row-stamps-a-task.patch`, sha256 `4f757c27bf46b616e3ec8680e88ed381ae8c92e392186fe9a99def894a2829a7`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `68f999038ebd42958183c0e93b93c032edae142a3513712345b5ef8e53f9b128`
- unspliced: `adbe3a8ad1569ea0826af1f24d0397c7c81eab9da253ba48b36e26dd7d027fd8`
- filter: `test(/(^|::)a_host_loopback_verdict_row_names_no_sandbox$/)`
- box: mac-dev
- expected: (added) `a_host_loopback_verdict_row_names_no_sandbox`: the same assert, the denied rig.

## X6a
- patch: `X6a-loopback-denied-row-borrows-a-sandbox.patch`, sha256 `d321266ef7d6557e4626a199573c79ca08baf78b41708aed23deb84b6d342f43`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `620cbbe9b697f9938ff80e497b9feff4a12d7cbda2f7eb73dbce8d6f3f96f591`
- unspliced: `adbe3a8ad1569ea0826af1f24d0397c7c81eab9da253ba48b36e26dd7d027fd8`
- filter: `test(/(^|::)a_host_loopback_verdict_row_names_no_sandbox$/)`
- box: mac-dev
- expected: (added) `a_host_loopback_verdict_row_names_no_sandbox`: `sole_as`'s channel-rule assert, the denied rig (left Some(nil), expected None).

## X6b
- patch: `X6b-loopback-allowed-row-borrows-a-sandbox.patch`, sha256 `4ace0bc94fcdb1f90e3732f36d1c08a93e574bf7dbdff0151f416fa4bbc3d315`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `fe30a40cf20ae30d75341f41bfa0d9d72ff41ca4fffece912a9de2f28c75bc29`
- unspliced: `adbe3a8ad1569ea0826af1f24d0397c7c81eab9da253ba48b36e26dd7d027fd8`
- filter: `test(/(^|::)a_host_loopback_verdict_row_names_no_sandbox$/)`
- box: mac-dev
- expected: (added) `a_host_loopback_verdict_row_names_no_sandbox`: the same assert, the allowed rig: it proves the rewrite's second half.

## G1
- patch: `G1-gate-fires-on-a-mesh-serve.patch`, sha256 `271b539591c9e9c2e25a040d505997ccfe4152e7fb10c6ac2dd86b1cc272e7e9`
- spliced `crates/proxenos-endpoint/src/serve.rs`: `3df34bbab8161798cc998f1714f83868e46e0cb270fa982a0ede156c18076380`
- unspliced: `bbe6f85d7f1293690c0e475b8cfdef271f249ddb335ab2631525de2d405d6670`
- filter: `test(/(^|::)the_egress_gate_is_endpoint_dispatch_only$/)`
- box: mac-dev
- expected: (added; the fix rewrote the gate's conjunct from `==` to `if let`.) `the_egress_gate_is_endpoint_dispatch_only`: the deny authorizer refuses the mesh serve, so the serve's expect/assert fails.

## P1
- patch: `P1-panicked-arm-answers-another-reason.patch`, sha256 `da2ca35315bb54283f77aab04de5249510edff19e8a14588c599a568bbf5b733`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `b5955d1dd24d7081f08cfc07d31a73dcc88427a5d059758645598dfaff04c64e`
- unspliced: `adbe3a8ad1569ea0826af1f24d0397c7c81eab9da253ba48b36e26dd7d027fd8`
- filter: `test(/(^|::)a_panicked_verdict_task_denies_and_names_the_sandbox$/)`
- box: mac-dev
- expected: `a_panicked_verdict_task_denies_and_names_the_sandbox`: the first assert, `rig.ask()` == Deny{ledger_unavailable} (left no_matching_grant); the log holds `the ledger's spend panics`.

## Controls (unspliced; to read VIOLATED, all selected passed)
- targeted: `test(/(^|::)the_egress_op_carries_the_ingress_sandbox$/) | test(/(^|::)a_stale_denial_audits_once_per_sandbox_and_a_new_window_clears_the_keys$/) | test(/(^|::)a_stale_denial_audits_once_per_class_per_window$/) | test(/(^|::)a_stale_set_records_one_row_per_requesting_sandbox$/) | test(/(^|::)a_stale_set_records_one_signing_row_per_requesting_sandbox$/) | test(/(^|::)a_stale_set_never_withholds_a_row_that_records_a_spend_or_an_approval$/) | test(/(^|::)channel_request_dispatches_with_sandbox_attribution$/) | test(/(^|::)a_panicked_verdict_task_denies_and_names_the_sandbox$/) | test(/(^|::)a_host_less_url_denial_names_the_sandbox$/) | test(/(^|::)stale_admissions_share_the_class_row$/) | test(/(^|::)a_host_loopback_verdict_row_names_no_sandbox$/) | test(/(^|::)the_egress_gate_is_endpoint_dispatch_only$/)`
- wide: `package(proxenos-daemon) | package(proxenos-endpoint)`
- module: `test(/^grants::egress::tests::/)`

## Results (read from each run's meta.json; copies under .claude/runs/t13h-b142b188/)

| id | run | selected | failed | verdict |
|---|---|---|---|---|
| CONTROL | `20261031-004649Z-25663-000000` | 16 | 0 | VIOLATED |
| CONTROL | `20261031-004717Z-28105-000000` | 843 | 0 | VIOLATED |
| CONTROL | `20261031-004816Z-40841-000000` | 16 | 0 | VIOLATED |
| E1 | `20261031-004817Z-41076-000000` | 1 | 1 | MET |
| E1b | `20261031-004823Z-41482-000000` | 1 | 1 | MET |
| E2 | `20261031-004830Z-41964-000000` | 101 (58 run; fail-fast cancelled 43) | 1 | MET |
| E2b | `20261031-004837Z-42454-000000` | 1 | 1 | MET |
| E3 | `20261031-004843Z-43085-000000` | 16 | 6 | MET |
| E4 | `20261031-004852Z-43565-000000` | 16 | 3 | MET |
| E5 | `20261031-004900Z-44104-000000` | 1 | 1 | MET |
| E6 | `20261031-004908Z-44607-000000` | 1 | 1 | MET |
| E7 | `20261031-004916Z-45024-000000` | 16 | 7 | MET |
| L1 | `20261031-004924Z-45481-000000` | 8 | 8 | MET |
| L2 | `20261031-004935Z-46142-000000` | 1 | 1 | MET |
| L2b | `20261031-004945Z-46604-000000` | 1 | 1 | MET |
| L3 | `20261031-004958Z-47258-000000` | 1 | 1 | MET |
| L4 | `20261031-005012Z-47951-000000` | 3 | 3 | MET |
| L5 | `20261031-005021Z-48509-000000` | 2 | 2 | MET |
| L6 | `20261031-005031Z-49032-000000` | 1 | 1 | MET |
| S5R | `20261031-005042Z-49702-000000` | 3 | 3 | MET |
| S5U | `20261031-005059Z-51315-000000` | 3 | 3 | MET |
| S5V | `20261031-005115Z-52906-000000` | 3 | 3 | MET |
| X1 | `20261031-005137Z-54958-000000` | 16 | 2 | MET |
| X2a | `20261031-005146Z-55498-000000` | 16 | 5 | MET |
| X2b | `20261031-005200Z-56125-000000` | 843 | 0 | VIOLATED |
| X3b | `20261031-005305Z-68658-000000` | 843 | 0 | VIOLATED |
| X4 | `20261031-005412Z-81007-000000` | 1 | 1 | MET |
| X5 | `20261031-005420Z-81508-000000` | 1 | 1 | MET |
| X5b | `20261031-005429Z-81968-000000` | 1 | 1 | MET |
| X5c | `20261031-005437Z-82389-000000` | 1 | 1 | MET |
| X6a | `20261031-005444Z-82866-000000` | 1 | 1 | MET |
| X6b | `20261031-005453Z-83284-000000` | 1 | 1 | MET |
| G1 | `20261031-005501Z-83707-000000` | 1 | 1 | MET |
| P1 | `20261031-005511Z-84246-000000` | 1 | 1 | MET |

## E2t (added after the first run: E2's package filter stopped after 58 of 101 selected, by fail-fast, so its second pin went unobserved; prediction written before this run)
- patch: `E2-attribution-sandbox-returns-none.patch` (the same patch)
- filter: `test(/(^|::)the_egress_op_carries_the_ingress_sandbox$/) | test(/(^|::)channel_request_dispatches_with_sandbox_attribution$/)`
- expected: 2/2. `the_egress_op_carries_the_ingress_sandbox`: `seen[0].requester` left None. `channel_request_dispatches_with_sandbox_attribution`: `decided[0].actor_sandbox` left None.
| E2t | `20261031-005559Z-86044-000000` | 2 | 2 | MET |
