# T13h (future/0150) splice batch at `0c2afa3e`

> **Committed copy.** The `.claude/` paths below are the author's worktree, as run; they are not in this tree. Here, the patches sit beside this file, the transcripts are in `../macdev/`, and the earlier heads' records are `../../b142b188/splices/BATCH.md` and `../../splices/BATCH.md`. The
> batch script is a record of what ran, not a harness to re-run from a clean checkout.

Authored by the independent splice verifier, 2026-10-30, at HEAD `0c2afa3ed583dc07fa2a50496f776ae59589ded0`. Same procedure as
`../b142b188/`; written BEFORE any run. Selected = nextest's `Starting N tests`; run = the instrument's count. They differ only on a fail-fast stop.

Fail-fast: the suite's `cmd` is fixed and nextest has no env form of `--no-fail-fast`, so the instrument does not allow it. X3c and X3d therefore use a 2-test filter, and each also gets an informational raw `cargo nextest run --no-fail-fast` over the wide filter under the same splice (`.claude/runs/t13h-0c2afa3e/<id>.nff.log`, not a proof).

Patches NOT re-authored (their files' blobs are unchanged since b142b188): E1, E2, E2b, E3-E7, L3, L4, S5R, S5V, X1, X2a, X2b, X4, X5*, X6*, P1. X3b has no target now (the daemon's literal is gone): X3b2 replaces it.

## X3c
- patch: `X3c-mesh-door-hard-codes-endpoint-none.patch`, sha256 `a42ffddfebb69343c21d58a1b7001299a3517d369c13f444a22a141c527ffaa5`
- spliced `crates/proxenos-endpoint/src/serve.rs`: `8b19af19d5c21d84bccb0d1b522341a28db7dae98b615b3912aa6bb9c19b442a`
- unspliced: `3f7698aac61285283646702d6e605090d53472a15374b2f59477173c25f883b2`
- filter: `test(/(^|::)the_egress_gate_is_endpoint_dispatch_only$/) | test(/(^|::)consumer_discriminant_threads_to_credential_resolved$/)`
- box: mac-dev
- expected: 2 selected, 2 run, 2 failed. `the_egress_gate_is_endpoint_dispatch_only`: `.expect("the mesh consumer is not gated...")` on `EgressDenied("no_grant_set")`. `consumer_discriminant_threads_to_credential_resolved`: `assert_eq!(seen, ...)`, two `endpoint_dispatch` rows and no `mesh_dispatch`. The filter holds 2 tests, so both start before fail-fast can stop either. The raw no-fail-fast log is informational.

## X3d
- patch: `X3d-mesh-door-hard-codes-endpoint-some.patch`, sha256 `85fa806753dcce4c23c3900d681a562661ea31585d22927b18b4d92d7ba91c5a`
- spliced `crates/proxenos-endpoint/src/serve.rs`: `0873e99743a666242021c5a7a8ef7a7ec526f84f89a7636a917c11bc1b91dc84`
- unspliced: `3f7698aac61285283646702d6e605090d53472a15374b2f59477173c25f883b2`
- filter: `test(/(^|::)the_egress_gate_is_endpoint_dispatch_only$/) | test(/(^|::)consumer_discriminant_threads_to_credential_resolved$/)`
- box: mac-dev
- expected: 2 selected, 2 run, 2 failed. `the_egress_gate_is_endpoint_dispatch_only`: `.expect("the mesh consumer is not gated...")` on `EgressDenied("no_grant_set")`. `consumer_discriminant_threads_to_credential_resolved`: `assert_eq!(seen, ...)`, two `endpoint_dispatch` rows and no `mesh_dispatch`. The filter holds 2 tests, so both start before fail-fast can stop either. Prediction on the difference: NONE. No test reads `requester` on an op reaching the gate through `serve_target` (the gate pin's authorizer denies and the pin stops at the expect), so X3c and X3d's raw failing sets should be identical.

## X3b2
- patch: `X3b2-mesh-handler-calls-the-hidden-door.patch`, sha256 `67d4a459ac374ee19be89526f1242525a3d32140cf305b57a662cfdf50f5f7a1`
- spliced `crates/proxenos-daemon/src/inference.rs`: `19b852db9b6418c55386ae01cb1bdf896fadff0c24bd46da4e2c46252c878292`
- unspliced: `9a3a48918d8717844856268dc4b28542a0e979917d211551c4c4bbe8d966dea8`
- filter: `package(proxenos-daemon) | package(proxenos-endpoint)`
- box: mac-dev
- expected: X3b's successor. EXPECTED SURVIVOR, 843 selected, 843 run, 0 failed: nothing in the daemon reads a mesh serve's consumer.

## X3e
- patch: `X3e-hidden-door-ignores-its-consumer.patch`, sha256 `863c60cff533bf428781356c7ee98979085a57732b8f9555bfb2b5ac309c5a92`
- spliced `crates/proxenos-endpoint/src/serve.rs`: `42b642d3e9c10354310c03a4f71d1051d21918994690ce1236924ec5ffbd7101`
- unspliced: `3f7698aac61285283646702d6e605090d53472a15374b2f59477173c25f883b2`
- filter: `test(/(^|::)an_egress_denial_refuses_before_the_credential_resolve$/) | test(/(^|::)the_egress_op_describes_the_resolved_candidate$/) | test(/(^|::)consumer_discriminant_threads_to_credential_resolved$/)`
- box: mac-dev
- expected: (added; the new door's pass-through is new code.) `an_egress_denial_refuses_before_the_credential_resolve`: its let-else, the serve is not refused. `the_egress_op_describes_the_resolved_candidate`: `seen` is empty, so its index or length assert. `consumer_discriminant_threads_to_credential_resolved`: `seen`, two `mesh_dispatch` rows.

## E1b
- patch: `E1b-serve-resolved-op-drops-requester.patch`, sha256 `bc280e617f2c372c19fecd5f5dc4a0cf04b123b00ff0d0fa333ddb9c82f5fadb`
- spliced `crates/proxenos-endpoint/src/serve.rs`: `ad67d8d6bfefefb3d3f5b80371b8f266486ea7700f0d9f243268be4900e18c1a`
- unspliced: `3f7698aac61285283646702d6e605090d53472a15374b2f59477173c25f883b2`
- filter: `test(/(^|::)the_egress_op_carries_the_ingress_sandbox$/)`
- box: mac-dev
- expected: `the_egress_op_carries_the_ingress_sandbox`: `seen[0].requester` (left None).

## G1
- patch: `G1-gate-fires-on-a-mesh-serve.patch`, sha256 `303cf2f7ab8769285b9549fefed9d6d05e979da21f3612ebb5b02b0f22027d66`
- spliced `crates/proxenos-endpoint/src/serve.rs`: `3551831cf9aa9c69bc7230632cc01036edc72457a7e15f3a15381e4615c97f64`
- unspliced: `3f7698aac61285283646702d6e605090d53472a15374b2f59477173c25f883b2`
- filter: `test(/(^|::)the_egress_gate_is_endpoint_dispatch_only$/)`
- box: mac-dev
- expected: `the_egress_gate_is_endpoint_dispatch_only`: the same `.expect` on `EgressDenied("no_grant_set")`.

## L1
- patch: `L1-limiter-ignores-the-sandbox.patch`, sha256 `c40bc3b04cd2d989b73c20ae54602cc71a7c93a921d3917afbd767cf879f39a7`
- spliced `crates/proxenos-kernel/src/grant_plane.rs`: `5876df4eea4aace941e5dee651b3c1f86cb49d23d89a700003535ca561c29c57`
- unspliced: `93d9e40c1ea452a4413042f37e9c78c2339b5aad6aaa0d451b00bcf70b142d23`
- filter: `test(/(^|::)a_stale_denial_audits_once_per_sandbox_and_a_new_window_clears_the_keys$/) | test(/(^|::)a_stale_set_records_one_row_per_requesting_sandbox$/) | test(/(^|::)a_stale_set_records_one_signing_row_per_requesting_sandbox$/) | test(/(^|::)a_stale_set_never_withholds_a_row_that_records_a_spend_or_an_approval$/)`
- box: mac-dev
- expected: 8/8/8. Kernel: `"another sandbox's refusal is its own row"`. Egress and signing: `actors`. S5: the seeding loop's `"a fresh rig..."`.

## L2
- patch: `L2-new-window-keeps-keys.patch`, sha256 `7c0ace26f70d994c001d11c802a607f69a08204e9fd9669338be2199ca4fbb7e`
- spliced `crates/proxenos-kernel/src/grant_plane.rs`: `a2fd0b585ce2f2816a0f8a50799d83787aaf5d8e0ef8cbd90ba060d7cb406933`
- unspliced: `93d9e40c1ea452a4413042f37e9c78c2339b5aad6aaa0d451b00bcf70b142d23`
- filter: `test(/(^|::)a_stale_denial_audits_once_per_sandbox_and_a_new_window_clears_the_keys$/)`
- box: mac-dev
- expected: Kernel pin: `"the next window says it again"`.

## L2b
- patch: `L2b-keys-carry-window-never-pruned.patch`, sha256 `a49b476143d7bc4395940102f234b5dc5563578a0b02edc000878b4bfefabf98`
- spliced `crates/proxenos-kernel/src/grant_plane.rs`: `cfd96b25603304ec34bf4c0a4f4e940772eef7f240ac385584668051c723b06c`
- unspliced: `93d9e40c1ea452a4413042f37e9c78c2339b5aad6aaa0d451b00bcf70b142d23`
- filter: `test(/(^|::)a_stale_denial_audits_once_per_sandbox_and_a_new_window_clears_the_keys$/)`
- box: mac-dev
- expected: Kernel pin: `"the last window's keys are gone..."` (left 4, right 1).

## L5
- patch: `L5-one-shared-entry-for-every-class.patch`, sha256 `c1d5799c766924fd48032d0b099aa31c1a41e79185035edb5ec49b7a5857818e`
- spliced `crates/proxenos-kernel/src/grant_plane.rs`: `208c0ff250f292fb13bf2d0a5c3c51fd205215a9c336a2227af46b6b1ab33538`
- unspliced: `93d9e40c1ea452a4413042f37e9c78c2339b5aad6aaa0d451b00bcf70b142d23`
- filter: `test(/(^|::)a_stale_denial_audits_once_per_class_per_window$/) | test(/(^|::)a_stale_denial_audits_once_per_sandbox_and_a_new_window_clears_the_keys$/)`
- box: mac-dev
- expected: 2/2/2. `a_stale_denial_audits_once_per_class_per_window`: `"a different class is a different operator-visible outage"`. `a_stale_denial_audits_once_per_sandbox_and_a_new_window_clears_the_keys`: NOT an index panic now. The `.get()` closure returns 0, so `assert_eq!(keys(class), 3)` (left 0, right 3), an unmessaged assert; every boolean before it holds.

## L6
- patch: `L6-one-shared-index-across-classes.patch`, sha256 `33ce65bdc59e9f45214e1ddf21564d9338063107a1e8cd353eb1eae87d7aa7a7`
- spliced `crates/proxenos-kernel/src/grant_plane.rs`: `d5f5200e9ee341b863be687e781876383d491b13ee371d61aa7422b23a0f4ee4`
- unspliced: `93d9e40c1ea452a4413042f37e9c78c2339b5aad6aaa0d451b00bcf70b142d23`
- filter: `test(/(^|::)a_stale_denial_audits_once_per_sandbox_and_a_new_window_clears_the_keys$/)`
- box: mac-dev
- expected: Kernel pin: `"a clock step one class sees leaves the other classes' keys alone"`, and nothing earlier.

## S5U
- patch: `S5U-limiter-always-true.patch`, sha256 `317f52f2dd9b9781e8e28a79e6d79f999f4465a80b693c45df612e7b4eaff175`
- spliced `crates/proxenos-kernel/src/grant_plane.rs`: `c7c0f7341fb08603d2e0a2eee610f726573a8845d8e33c20bbd7333c4cbc30ec`
- unspliced: `93d9e40c1ea452a4413042f37e9c78c2339b5aad6aaa0d451b00bcf70b142d23`
- filter: `test(/(^|::)a_stale_set_never_withholds_a_row_that_records_a_spend_or_an_approval$/)`
- box: mac-dev
- expected: (added; not on the coordinator's list, but its patch is on `grant_plane.rs`, whose blob moved, so the b142b188 patch no longer passes `cmp`.) S5 pin x3: `"an unspent stale refusal keeps the one window"`.

## Controls (unspliced; to read VIOLATED, all selected passed)
- targeted: `test(/(^|::)the_egress_op_carries_the_ingress_sandbox$/) | test(/(^|::)a_stale_denial_audits_once_per_sandbox_and_a_new_window_clears_the_keys$/) | test(/(^|::)a_stale_denial_audits_once_per_class_per_window$/) | test(/(^|::)a_stale_set_records_one_row_per_requesting_sandbox$/) | test(/(^|::)a_stale_set_records_one_signing_row_per_requesting_sandbox$/) | test(/(^|::)a_stale_set_never_withholds_a_row_that_records_a_spend_or_an_approval$/) | test(/(^|::)the_egress_gate_is_endpoint_dispatch_only$/) | test(/(^|::)consumer_discriminant_threads_to_credential_resolved$/) | test(/(^|::)an_egress_denial_refuses_before_the_credential_resolve$/) | test(/(^|::)the_egress_op_describes_the_resolved_candidate$/)` (14 expected)
- wide: `package(proxenos-daemon) | package(proxenos-endpoint)` (843 expected)

## Results (read from each run's meta.json and nextest's Starting line)

| id | run | selected | run count | failed | verdict |
|---|---|---|---|---|---|
| CONTROL | `20261031-012637Z-41855-000000` | 14 | 14 | 0 | VIOLATED |
| CONTROL | `20261031-012656Z-45963-000000` | 843 | 843 | 0 | VIOLATED |
| X3c | `20261031-012754Z-58768-000000` | 2 | 2 | 2 | MET |
| X3d | `20261031-012859Z-72413-000000` | 2 | 2 | 2 | MET |
| X3b2 | `20261031-013005Z-87061-000000` | 843 | 843 | 0 | VIOLATED |
| X3e | `20261031-013113Z-448-000000` | 3 | 3 | 3 | MET |
| E1b | `20261031-013124Z-1843-000000` | 1 | 1 | 1 | MET |
| G1 | `20261031-013132Z-2383-000000` | 1 | 1 | 1 | MET |
| L1 | `20261031-013140Z-3112-000000` | 8 | 8 | 8 | MET |
| L2 | `20261031-013152Z-3870-000000` | 1 | 1 | 1 | MET |
| L2b | `20261031-013202Z-4485-000000` | 1 | 1 | 1 | MET |
| L5 | `20261031-013216Z-5667-000000` | 2 | 2 | 2 | MET |
| L6 | `20261031-013232Z-8565-000000` | 1 | 1 | 1 | MET |
| S5U | `20261031-013245Z-9256-000000` | 3 | 3 | 3 | MET |
