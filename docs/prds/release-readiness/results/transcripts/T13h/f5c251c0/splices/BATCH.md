# T13h (future/0150) splice batch at `f5c251c0`

> **Committed copy.** The `.claude/` paths below are the author's worktree, as run; they are not in this tree. Here, the patches sit beside this file, the transcripts are in `../macdev/`, and the other batches are in `../../splices/` and the sibling head directories. The
> batch script is a record of what ran, not a harness to re-run from a clean checkout.

Authored by the independent splice verifier, 2026-10-30, at HEAD `f5c251c091745d865d97b2848712f7d7423d5c3d` (signed merge of main `bc5c9ae9` onto `2d1a8651`). Written BEFORE any run.
`git apply` without `--index`.

## What the two suites' verdicts mean (read from `panoptest.toml`, to be checked against the run records)
- `discriminate`: nextest parser, `expect = "fail"`. MET = >= 1 selected and >= 1 failed. Zero-selected = instrument_error.
- `discriminate-doc`: generic parser, `expect = "pass"`. The parser sees only an exit code; the arithmetic is in the command. Exit 0 (>= 1 selected, >= 1 FAILED) is MET. `failed 0` exits 1 and reads VIOLATED.
- PREDICTION, zero-selected (and a broken build): the command prints `INSTRUMENT:` and exits 3. A generic parser with `expect = "pass"` has no reason to know 3 from 1, so I expect the record to read VIOLATED with tool exit 3, not instrument_error, and the `INSTRUMENT:` line is then the only distinction.

## T1
- patch: `T1-root-reexport.patch`, sha256 `86d16fde2470b2272c0fc4053061b524211c6276c093188cb5db37b87f04d094`
- spliced `crates/proxenos-endpoint/src/lib.rs`: `97e10ba2d14337cd678bc0f7b15a0fca13f3abc40fd03c9f5744e294fbc92bd5`
- unspliced: `468d1ab3d50aa0606444c6c4a4250fbd3b8fd6f06845106d078d509fa3a3c7a2`
- filter: `serve_target`
- suite: discriminate-doc
- box: mac-dev
- expected: `discriminate-doc: selected 2, failed 1`, exit 0, MET. The E0432 doctest compiles, so it fails; the E0603 one stays green (the module is still private). `#![deny(missing_docs)]` holds: the enum, its variants and the field are documented.

## T2
- patch: `T2-public-module.patch`, sha256 `94c947f02cd94818b6b87e7cb356a8cbb3ae7bf20a9df6e60dc4f974e02495fc`
- spliced `crates/proxenos-endpoint/src/lib.rs`: `6249a814e6c3e3c4e61a6ad805845e3c8f5648a05188cfc05fc61dcb755ab843`
- unspliced: `468d1ab3d50aa0606444c6c4a4250fbd3b8fd6f06845106d078d509fa3a3c7a2`
- filter: `serve_target`
- suite: discriminate-doc
- box: mac-dev
- expected: `selected 2, failed 1`, exit 0, MET: the E0603 doctest only. RISK: `pub mod` exposes every `pub` item of `serve.rs` to `missing_docs`. If one lacks docs the build breaks, the line reads INSTRUMENT, and this patch must be fixed.

## T3
- patch: `T3-renamed-reexport.patch`, sha256 `f0e634bc95ae170e320973a896be29b19121c9dbc284dff141f64b94cea4c111`
- spliced `crates/proxenos-endpoint/src/lib.rs`: `f94e7fe487b613ccbfbb052783b77bd2846f025a50c1f220d003349c59683ca7`
- unspliced: `468d1ab3d50aa0606444c6c4a4250fbd3b8fd6f06845106d078d509fa3a3c7a2`
- filter: `serve_target`
- suite: discriminate-doc
- box: mac-dev
- expected: SURVIVES, the stated residual: `selected 2, failed 0`, exit 1, VIOLATED.

## F1
- patch: `F1-egress-denied-audits-as-denied.patch`, sha256 `0938cddd109afc47db865ec6d725ad68f49a2a654720f5b223b6b2c9246db9ec`
- spliced `crates/proxenos-endpoint/src/serve.rs`: `a4ed6afdcc6d3447948c4c5a820d08c40b5ecdcc18c6a31c07e81936d4967594`
- unspliced: `57e0a0e388ae9b591f2976ecc456c3710f5665dba591325a07b021d10108ec9d`
- filter: `test(/(^|::)serve_error_policy_methods_agree_with_the_contract$/)`
- suite: discriminate
- box: mac-dev
- expected: `serve_error_policy_methods_agree_with_the_contract`: the `!e.audit_as_denied()` loop's assert. Raw no-fail-fast: that test only, since the arm cannot reach the mesh handler.

## F2
- patch: `F2-egress-denied-not-failover-eligible.patch`, sha256 `90b5b83554b1ec8d431fab57385fd635899189c222eb7a3e6a3afdd2a0faad5d`
- spliced `crates/proxenos-endpoint/src/serve.rs`: `33d1a687e0f5b66b0145cefb57a519dcd9b438c832b1e930fa86e029fd415af0`
- unspliced: `57e0a0e388ae9b591f2976ecc456c3710f5665dba591325a07b021d10108ec9d`
- filter: `test(/(^|::)serve_error_policy_methods_agree_with_the_contract$/) | test(/(^|::)a_denied_hosted_candidate_fails_over_to_a_local_one$/) | test(/(^|::)a_grant_denied_chain_exhausts_as_a_403_naming_the_reason$/) | test(/(^|::)an_egress_denial_refuses_before_the_credential_resolve$/)`
- suite: discriminate
- box: mac-dev
- expected: `serve_error_policy_methods_agree_with_the_contract`: `assert!(EgressDenied.failover_eligible())`. `a_denied_hosted_candidate_fails_over_to_a_local_one`: the walk stops, so the local pool never serves. `a_grant_denied_chain_exhausts_as_a_403_naming_the_reason` and `an_egress_denial_refuses_before_the_credential_resolve`: status, if the non-eligible arm no longer shapes 403 (I lean red; a whole-request 500 per the comment on `failover_eligible`).

## F3
- patch: `F3-egress-denied-wire-reason-internal.patch`, sha256 `e0315c61d57255a6a87bb5ec1fc00fabbdcac63525bdac20bfa12e57236c752c`
- spliced `crates/proxenos-endpoint/src/serve.rs`: `21e06ba8439459c2f2e78272459d25f0e88848a01cf5b45e93e635d67b33b2b4`
- unspliced: `57e0a0e388ae9b591f2976ecc456c3710f5665dba591325a07b021d10108ec9d`
- filter: `test(/(^|::)serve_error_policy_methods_agree_with_the_contract$/)`
- suite: discriminate
- box: mac-dev
- expected: `serve_error_policy_methods_agree_with_the_contract`: `assert_eq!(wire_reason, "grant_denied")`, left `internal`. Raw: that test only, the mesh plane being the only reader.

## H2
- patch: `H2-gate-below-the-credential-resolve.patch`, sha256 `78eba76bc98486dbb3f400ec54bf93669a68259cbfaa4b70809cd6212f8ad6cc`
- spliced `crates/proxenos-endpoint/src/serve.rs`: `365352ce4e8dc5ba9e28a8c0215ccc3c2094c0a548579a2a37f55cbf0db859ad`
- unspliced: `57e0a0e388ae9b591f2976ecc456c3710f5665dba591325a07b021d10108ec9d`
- filter: `test(/(^|::)an_egress_denial_refuses_before_the_credential_resolve$/)`
- suite: discriminate
- box: mac-dev
- expected: `an_egress_denial_refuses_before_the_credential_resolve`: `"the gate must refuse ABOVE the bind-time credential resolve; saw 1..."`.

## H8
- patch: `H8-gate-returns-another-eligible-variant.patch`, sha256 `3edd635bb1d6a3e08d42d4e9bc5733814c9763606c2f39448b59faf449729ea9`
- spliced `crates/proxenos-endpoint/src/serve.rs`: `40f0984e992e9acd0234eda0b3e216f0a672c63308b8fd0d19f87ff3075d6e9e`
- unspliced: `57e0a0e388ae9b591f2976ecc456c3710f5665dba591325a07b021d10108ec9d`
- filter: `test(/(^|::)an_egress_denial_refuses_before_the_credential_resolve$/)`
- suite: discriminate
- box: mac-dev
- expected: STILL discriminates, on the HTTP status: `an_egress_denial_refuses_before_the_credential_resolve`: `assert_eq!(status, 403, "the denying authorizer must refuse the attempt")`, left 502. The deleted self-built method asserts never saw this variant.

## X3c
- patch: `X3c-mesh-door-passes-endpoint-none.patch`, sha256 `fce3fa0bce206db6b6605ac1cb2ceb0cccaab45383fa82845311cbb4634f6ef0`
- spliced `crates/proxenos-endpoint/src/serve.rs`: `2e258083f23d1550880861c7a603b46620edf0d40c2ab091f9529a847a13854e`
- unspliced: `57e0a0e388ae9b591f2976ecc456c3710f5665dba591325a07b021d10108ec9d`
- filter: `test(/(^|::)the_egress_gate_is_endpoint_dispatch_only$/) | test(/(^|::)consumer_discriminant_threads_to_credential_resolved$/)`
- suite: discriminate
- box: mac-dev
- expected: 2/2/2. `the_egress_gate_is_endpoint_dispatch_only`: the `.expect`. `consumer_discriminant_threads_to_credential_resolved`: `seen`, two `endpoint_dispatch` rows.

## Controls (unspliced)
- doc: filter `serve_target`: `selected 2, failed 0`, exit 1, VIOLATED
- zero-selected probe: filter `zz_matches_no_doctest`: `INSTRUMENT:`, exit 3
- targeted: `test(/(^|::)the_egress_op_carries_the_ingress_sandbox$/) | test(/(^|::)the_egress_gate_is_endpoint_dispatch_only$/) | test(/(^|::)consumer_discriminant_threads_to_credential_resolved$/) | test(/(^|::)hosted_dispatch_is_unchanged_without_an_egress_authorizer$/) | test(/(^|::)an_egress_denial_refuses_before_the_credential_resolve$/) | test(/(^|::)the_egress_gate_skips_local_sovereignty$/) | test(/(^|::)the_egress_op_describes_the_resolved_candidate$/) | test(/(^|::)an_unclassified_model_carries_no_request_class$/) | test(/(^|::)serve_error_policy_methods_agree_with_the_contract$/) | test(/(^|::)a_grant_denied_chain_exhausts_as_a_403_naming_the_reason$/) | test(/(^|::)a_denied_hosted_candidate_fails_over_to_a_local_one$/)` (11, VIOLATED)
- wide: `package(proxenos-daemon) | package(proxenos-endpoint)` (843 plus whatever the merge added to these packages, VIOLATED)

## Results (from each run's meta.json and log)

| id | suite | run | counts | verdict | exit |
|---|---|---|---|---|---|
| CONTROL | discriminate-doc | `20261031-065457Z-56524-000000` | discriminate-doc: selected 2, failed 0 | VIOLATED | tool exit 1 |
| CONTROL | discriminate-doc | `20261031-065515Z-57216-000000` | INSTRUMENT: filter 'zz_matches_no_doctest' selected zero doctests | VIOLATED | tool exit 3 |
| CONTROL | discriminate | `20261031-065516Z-57293-000000` | 11/11/0 | VIOLATED | tool exit 0 |
| CONTROL | discriminate | `20261031-065712Z-60768-000000` | 843/843/0 | VIOLATED | tool exit 0 |
| T1 | discriminate-doc | `20261031-065810Z-72425-000000` | discriminate-doc: selected 2, failed 1 | MET | tool exit 0 |
| T2 | discriminate-doc | `20261031-065812Z-72533-000000` | discriminate-doc: selected 2, failed 1 | MET | tool exit 0 |
| T3 | discriminate-doc | `20261031-065813Z-72664-000000` | discriminate-doc: selected 2, failed 0 | VIOLATED | tool exit 1 |
| F1 | discriminate | `20261031-065816Z-72792-000000` | 1/1/1 | MET | tool exit 100 |
| F2 | discriminate | `20261031-065921Z-84956-000000` | 4/4/1 | MET | tool exit 100 |
| F3 | discriminate | `20261031-070029Z-97065-000000` | 1/1/1 | MET | tool exit 100 |
| H2 | discriminate | `20261031-070136Z-9955-000000` | 1/1/1 | MET | tool exit 100 |
| H8 | discriminate | `20261031-070145Z-10433-000000` | 1/1/1 | MET | tool exit 100 |
| X3c | discriminate | `20261031-070154Z-10892-000000` | 2/2/2 | MET | tool exit 100 |

## F4 (added after the batch; prediction written before its run)
F2 went red on the unit test ALONE (raw no-fail-fast: 1 of 843), against my prediction: `dispatch.rs:337` matches `EgressDenied` in its own arm before `failover_eligible` is asked, so that method's answer for this variant does not drive the walk.
- patch: `F4-dispatch-stops-the-walk-on-a-denial.patch`, sha256 `147d786c81248f09df4edaafcff408eb1cda118ceb91d4a56001d9dea1366be3`
- spliced `crates/proxenos-endpoint/src/dispatch.rs`: `8ca4243996f9f2c8189cdd69cdf96d15460d86e6755a2a7f97b392b9ef3fa8a0`
- filter: `test(/(^|::)a_denied_hosted_candidate_fails_over_to_a_local_one$/)`
- expected: the walk is pinned at its true site. `a_denied_hosted_candidate_fails_over_to_a_local_one`: its status assert, left 403, right 200.
- result: `20261031-070351Z-24129-000000`, 1 run, 1 failed, MET
