# T13h (future/0150) splice batch at `eb66ce11`

> **Committed copy.** The `.claude/` paths below are the author's worktree, as run; they are not in this tree. Here, the patches sit beside this file, the transcripts and compile records are in `../macdev/`, and the other batches are in `../../splices/` and the sibling head directories. The
> batch script is a record of what ran, not a harness to re-run from a clean checkout.

Authored by the independent splice verifier, 2026-10-30, at HEAD `eb66ce114eb64f8861977cabba4ad661b123514f`. Written BEFORE any run.
`git apply` without `--index`. Selected = nextest's `Starting N tests`; run = the instrument's count.

## X3c
- patch: `X3c-mesh-door-passes-endpoint-none.patch`, sha256 `1c050b3ce2423a9b1e805b92f180082ca4dadffb1ba96acac0fe7ff743be521a`
- spliced `crates/proxenos-endpoint/src/serve.rs`: `f5fa192123e49e017a40ecef4ea929dec9a96eded757518293696607fc1d45bf`
- unspliced: `dbb9a5b83a043b9966c25428541aa065485950c8f26f21ef59c9002614b83546`
- filter: `test(/(^|::)the_egress_gate_is_endpoint_dispatch_only$/) | test(/(^|::)consumer_discriminant_threads_to_credential_resolved$/)`
- box: mac-dev
- expected: 2 selected, 2 run, 2 failed. `the_egress_gate_is_endpoint_dispatch_only`: `.expect("the mesh consumer is not gated...")` on `EgressDenied("no_grant_set")`. `consumer_discriminant_threads_to_credential_resolved`: `assert_eq!(seen, ...)`, two `endpoint_dispatch` rows. The raw no-fail-fast log is informational. 

## X3d
- patch: `X3d-mesh-door-passes-endpoint-some.patch`, sha256 `a6a8c1074bf88ff1b8a12cc77caecef4d739baf65f5b6f9796bf588962945ee0`
- spliced `crates/proxenos-endpoint/src/serve.rs`: `9d55543a74a1093e4cf449b551d612b86914871836113d1b118f553d2cedebe0`
- unspliced: `dbb9a5b83a043b9966c25428541aa065485950c8f26f21ef59c9002614b83546`
- filter: `test(/(^|::)the_egress_gate_is_endpoint_dispatch_only$/) | test(/(^|::)consumer_discriminant_threads_to_credential_resolved$/)`
- box: mac-dev
- expected: 2 selected, 2 run, 2 failed. `the_egress_gate_is_endpoint_dispatch_only`: `.expect("the mesh consumer is not gated...")` on `EgressDenied("no_grant_set")`. `consumer_discriminant_threads_to_credential_resolved`: `assert_eq!(seen, ...)`, two `endpoint_dispatch` rows. The raw no-fail-fast log is informational. Same raw failing set as X3c: no test reads `requester` through `serve_target`.

## H1
- patch: `H1-gate-refuses-without-an-authorizer.patch`, sha256 `1981b840aed5d103ced4e8e9bdb83ae41fe1a8d12c3d4ec8188d06c921e2e678`
- spliced `crates/proxenos-endpoint/src/serve.rs`: `96657e3e2b2760ee3deaf93c268654a15b3121f93a1f20d02bb87ecd49ab5a22`
- unspliced: `dbb9a5b83a043b9966c25428541aa065485950c8f26f21ef59c9002614b83546`
- filter: `test(/(^|::)hosted_dispatch_is_unchanged_without_an_egress_authorizer$/)`
- box: mac-dev
- expected: `hosted_dispatch_is_unchanged_without_an_egress_authorizer`: `assert_eq!(status, 200, "hosted dispatch serves with no authorizer installed")` (left 403).

## H2
- patch: `H2-gate-below-the-credential-resolve.patch`, sha256 `fb8a95344d4d4763b70ba2eb1d4d0a105bbd4664bb1dce2e23198bd6bad33b21`
- spliced `crates/proxenos-endpoint/src/serve.rs`: `38620e72088c960618f1aebe686f994e1f945251ec7feffa0671d3e87ccda07f`
- unspliced: `dbb9a5b83a043b9966c25428541aa065485950c8f26f21ef59c9002614b83546`
- filter: `test(/(^|::)an_egress_denial_refuses_before_the_credential_resolve$/)`
- box: mac-dev
- expected: `an_egress_denial_refuses_before_the_credential_resolve`: every earlier assert holds (403, reason, nothing forwarded, in-flight 0), then `"the gate must refuse ABOVE the bind-time credential resolve; saw 1 credential.resolved rows"`.

## H3
- patch: `H3-gate-drops-the-sovereignty-conjunct.patch`, sha256 `9e3886a83d694f00c6231dfe0bc0432c78852bea4726b07839bacf4787e20a6b`
- spliced `crates/proxenos-endpoint/src/serve.rs`: `9906e00503154f55202b229baabd6a25622cd4d9ea30934019d035a8d2d6ebd9`
- unspliced: `dbb9a5b83a043b9966c25428541aa065485950c8f26f21ef59c9002614b83546`
- filter: `test(/(^|::)the_egress_gate_skips_local_sovereignty$/)`
- box: mac-dev
- expected: `the_egress_gate_skips_local_sovereignty`: `assert_eq!(status, 200, "a local pool is not egress")` (left 403).

## H4a
- patch: `H4a-op-carries-the-clients-string.patch`, sha256 `a8a421f906bc0fc8d2d002ba259f743506d75be9f5da9adc2032c2191dc390e9`
- spliced `crates/proxenos-endpoint/src/serve.rs`: `9073a8731c9537780bf17a9d4aa9ceda532dded225cbafc781337d21b731476f`
- unspliced: `dbb9a5b83a043b9966c25428541aa065485950c8f26f21ef59c9002614b83546`
- filter: `test(/(^|::)the_egress_op_describes_the_resolved_candidate$/)`
- box: mac-dev
- expected: `the_egress_op_describes_the_resolved_candidate`: `assert_eq!(seen[0], EgressOp {...})`, model left `hosted-alias`, right `claude-real-variant`.

## H4b
- patch: `H4b-op-carries-a-rederived-url.patch`, sha256 `36313b5fa3a4b28b67250ca88bc0dd952ea91fde72e700e7a867e57cf844e02e`
- spliced `crates/proxenos-endpoint/src/serve.rs`: `35b8a70a11765e6c83a8cc4f37f3957edd52aa517e19e39a816df1d126bd4500`
- unspliced: `dbb9a5b83a043b9966c25428541aa065485950c8f26f21ef59c9002614b83546`
- filter: `test(/(^|::)the_egress_op_describes_the_resolved_candidate$/)`
- box: mac-dev
- expected: `the_egress_op_describes_the_resolved_candidate`: the same assert, `endpoint_url`.

## H4c
- patch: `H4c-class-ignores-the-live-override.patch`, sha256 `4300267338d1bee882c7695231939a251741481d43254a5d0952596d81672c02`
- spliced `crates/proxenos-endpoint/src/serve.rs`: `dc83f073bfe3329a94cfaffd0aabdd7efbe45e24441955a66b98570234ed4dfe`
- unspliced: `dbb9a5b83a043b9966c25428541aa065485950c8f26f21ef59c9002614b83546`
- filter: `test(/(^|::)the_egress_op_describes_the_resolved_candidate$/)`
- box: mac-dev
- expected: (added; the comment says the override is the live read.) `the_egress_op_describes_the_resolved_candidate`: the same assert, `request_class` left Some(small).

## H5
- patch: `H5-class-defaults-when-none-derives.patch`, sha256 `1b59c74892c1b2192e1af4dd2bd678b7dc1c8586500ac75286c807ac9e283513`
- spliced `crates/proxenos-endpoint/src/serve.rs`: `710729c18dbf6eb386a1f5fe2c6adb8da55587fc1829d872789719906b318c9e`
- unspliced: `dbb9a5b83a043b9966c25428541aa065485950c8f26f21ef59c9002614b83546`
- filter: `test(/(^|::)an_unclassified_model_carries_no_request_class$/)`
- box: mac-dev
- expected: `an_unclassified_model_carries_no_request_class`: `assert_eq!(seen[0].request_class, None)` (left Some("small")).

## H6
- patch: `H6-consumer-mapping-swapped.patch`, sha256 `2c0410b6123b2acd93944a8a5eeb1ca293508090cb0be3eba25f7387166207e1`
- spliced `crates/proxenos-endpoint/src/serve.rs`: `beaa048603b86573bb8f78ce38e9b8c6bbd11234afe09102f34df67fefc64812`
- unspliced: `dbb9a5b83a043b9966c25428541aa065485950c8f26f21ef59c9002614b83546`
- filter: `test(/(^|::)consumer_discriminant_threads_to_credential_resolved$/)`
- box: mac-dev
- expected: `consumer_discriminant_threads_to_credential_resolved`: `assert_eq!(seen, ...)`, the labels on the wrong backends.

## H6b
- patch: `H6b-axum-path-passes-the-mesh-consumer.patch`, sha256 `310661d22f049e230f014473b2412afcfead4dcf1952afd440ea78dba210410f`
- spliced `crates/proxenos-endpoint/src/dispatch.rs`: `77801831be41fd4e4f39f16e726d2bfd457a23d12dfa50b28748e8657cbc14f9`
- unspliced: `f9a4ae282e713594e8721a9931b7f8b3985001b3623ee99a2b8c30ad43000db9`
- filter: `test(/(^|::)consumer_discriminant_threads_to_credential_resolved$/)`
- box: mac-dev
- expected: `consumer_discriminant_threads_to_credential_resolved`, the local arm: `assert_eq!(seen, ...)`, two `mesh_dispatch` rows.

## H8
- patch: `H8-gate-returns-another-eligible-variant.patch`, sha256 `97fc52e68993e5f7586089dc4a928c7d1dc35fbeb54ca300d7079bcfc9dd05c1`
- spliced `crates/proxenos-endpoint/src/serve.rs`: `39e32c5584840570fe7a9f30bc1e607581e6d2734cbc1733775b9c0b2e80d7fe`
- unspliced: `dbb9a5b83a043b9966c25428541aa065485950c8f26f21ef59c9002614b83546`
- filter: `test(/(^|::)an_egress_denial_refuses_before_the_credential_resolve$/)`
- box: mac-dev
- expected: (added; the old pin matched the variant, the new one builds its own `ServeError::EgressDenied` for the method asserts.) `an_egress_denial_refuses_before_the_credential_resolve`: `assert_eq!(status, 403, ...)`, unless this variant also shapes 403, which would be a lost discrimination.

## E1
- patch: `E1-forward-chain-drops-requester.patch`, sha256 `7a78f4ebde4cc0d95ee9b31730df135829a2ccc6a9a4e5c88f74f48ca3ddf775`
- spliced `crates/proxenos-endpoint/src/dispatch.rs`: `5b2497ca92ee053e4a41cded8c4272893dc7ac3dbfe0b4f2eb8c19185eb76eca`
- unspliced: `f9a4ae282e713594e8721a9931b7f8b3985001b3623ee99a2b8c30ad43000db9`
- filter: `test(/(^|::)the_egress_op_carries_the_ingress_sandbox$/)`
- box: mac-dev
- expected: `the_egress_op_carries_the_ingress_sandbox`: `seen[0].requester` (left None).

## E1b
- patch: `E1b-serve-resolved-op-drops-requester.patch`, sha256 `95025d752522d1d75d87ad4e0f359b0a676c24aa254ac430836ecaf452fe0429`
- spliced `crates/proxenos-endpoint/src/serve.rs`: `3e3d1508aae26e1b06fde8dd1805921bbce3cdf6ef7badf5f8b2b3ba7cd566f5`
- unspliced: `dbb9a5b83a043b9966c25428541aa065485950c8f26f21ef59c9002614b83546`
- filter: `test(/(^|::)the_egress_op_carries_the_ingress_sandbox$/)`
- box: mac-dev
- expected: The same pin and assertion.

## G1
- patch: `G1-gate-fires-on-a-mesh-serve.patch`, sha256 `2440f32ee5cb1dd150a3f2460fa503db26f5104c7b03e60d4bf0728e00953f6b`
- spliced `crates/proxenos-endpoint/src/serve.rs`: `b748b68954135260dc02775f4cede1384791f2041ffd6ff94a5e0f7a4cfd0397`
- unspliced: `dbb9a5b83a043b9966c25428541aa065485950c8f26f21ef59c9002614b83546`
- filter: `test(/(^|::)the_egress_gate_is_endpoint_dispatch_only$/)`
- box: mac-dev
- expected: `the_egress_gate_is_endpoint_dispatch_only`: the `.expect` on `EgressDenied("no_grant_set")`.

## X9
- patch: `X9-mesh-handler-takes-the-axum-door.patch`, sha256 `ab4344209c13996acdd27280d009a8037fc01a2cd669b88e84a9b2ae9ed5c3e8`
- spliced `crates/proxenos-daemon/src/inference.rs`: `ac002481e779d55615bd79253be123cf0a6f8412040a98c0f10eec494f8bcbba`
- unspliced: `9a3a48918d8717844856268dc4b28542a0e979917d211551c4c4bbe8d966dea8`
- filter: `package(proxenos-daemon) | package(proxenos-endpoint)`
- box: mac-dev
- expected: (added; the attack that compiles.) `serve_connections` and `Attribution::Sandbox(id)` are `pub`, as the per-sandbox sink needs (`main.rs:2303`), so the daemon's mesh handler can serve a peer's request through the axum path: `EndpointDispatch { requester: Some(id) }` with no `ServeConsumer` named. EXPECTED: it compiles. On the wide run I LEAN SURVIVOR, but `inference.rs`'s tests may read a reply this rough parser misshapes; a red there would be about the parser, not a consumer pin.

# Compile probes (recorded, not panoptest runs: `run_cf.py`, outputs `.claude/runs/t13h-eb66ce11/compile-failure-*.txt`)

## CF use-of-serve-consumer
- patch: `CF-use-of-serve-consumer.patch`, sha256 `bf48f068d8510294a9713c8c086ab177185180b7f07834da9ff5c5a1ebac94f2`
- `cargo check -p proxenos-daemon`
- expected: nonzero, E0432 unresolved import.

## CF seventh-argument
- patch: `CF-seventh-argument.patch`, sha256 `8d10078f90aa04cd05c14d3e259a362589cb38d69f9c78e29cf7b019831b9759`
- `cargo check -p proxenos-daemon`
- expected: nonzero, E0061, 7 arguments to a 6-argument function. `()`, because naming a consumer would stop at resolution before typeck.

## CF alias-of-the-deleted-door
- patch: `CF-alias-of-the-deleted-door.patch`, sha256 `9a8262520f7c86cc4f9df0445f747d977fb5ead6ef38b88daecc31fb6d0540e1`
- `cargo check -p proxenos-daemon`
- expected: nonzero, E0432.

## CF private-module-path
- patch: `CF-private-module-path.patch`, sha256 `7167d388d1ae171e039360ef9a32845e3a879c517d7dc07edc497a3f5db464fb`
- `cargo check -p proxenos-daemon`
- expected: nonzero, E0603, private module.

## CF include-non-rs
- patch: `CF-include-non-rs.patch`, sha256 `d7cd8f99befb52a75d3e7e9c83c43208137a112ba7245934aca3284a59fbe9db`
- `cargo check -p proxenos-daemon`
- expected: nonzero, E0432.

## CF target-dir
- patch: `CF-target-dir.patch`, sha256 `561feae560b34a3ef75aa5f9b4ad1ef6b98e8146462d2bd17ee516cc96f1d965`
- `cargo check -p proxenos-daemon`
- expected: nonzero, E0432.

## CF outside-crates
- patch: `CF-outside-crates.patch`, sha256 `4b8981a46b8bdf1b07d81d634c0177dc55a212ca29799293a3e3a509adfaf1f2`
- `cargo check -p proxenos-daemon`
- expected: nonzero, E0432.

## CF macro-assembled
- patch: `CF-macro-assembled.patch`, sha256 `445a0ab42aba581786ed1e4e70225f935c29c2fceb2f5252c019f4701e35f9c1`
- `cargo check -p proxenos-daemon`
- expected: nonzero, E0432, through a real `paste` macro.

## CF reexport-from-the-endpoint
- patch: `CF-reexport-from-the-endpoint.patch`, sha256 `c601bd6b63e34d331ccf1d4e70a44c215a0ddda34cd1265da4e4f1be86c3f2a0`
- `cargo check -p proxenos-endpoint`
- expected: nonzero, E0364/E0365: `pub(crate)`, cannot be re-exported.

## CF reexport-of-serve-resolved
- patch: `CF-reexport-of-serve-resolved.patch`, sha256 `fae14e6e1ea1ee7ab1cd2c63e3e57924c55819bb80d99b8d4922ed97bf5f0fbc`
- `cargo check -p proxenos-endpoint`
- expected: nonzero, E0364: `serve_resolved` is `pub(crate)`.

## Controls (unspliced; to read VIOLATED)
- targeted: `test(/(^|::)the_egress_op_carries_the_ingress_sandbox$/) | test(/(^|::)the_egress_gate_is_endpoint_dispatch_only$/) | test(/(^|::)consumer_discriminant_threads_to_credential_resolved$/) | test(/(^|::)hosted_dispatch_is_unchanged_without_an_egress_authorizer$/) | test(/(^|::)an_egress_denial_refuses_before_the_credential_resolve$/) | test(/(^|::)the_egress_gate_skips_local_sovereignty$/) | test(/(^|::)the_egress_op_describes_the_resolved_candidate$/) | test(/(^|::)an_unclassified_model_carries_no_request_class$/)` (8)
- wide: `package(proxenos-daemon) | package(proxenos-endpoint)` (843: 844 less the removed scan)

## Results

| id | run | selected | run count | failed | verdict |
|---|---|---|---|---|---|
| CONTROL | `20261031-023940Z-47171-000000` | 8 | 8 | 0 | VIOLATED |
| CONTROL | `20261031-023947Z-47732-000000` | 843 | 843 | 0 | VIOLATED |
| X3c | `20261031-024045Z-60163-000000` | 2 | 2 | 2 | MET |
| X3d | `20261031-024152Z-75907-000000` | 2 | 2 | 2 | MET |
| H1 | `20261031-024258Z-90731-000000` | 1 | 1 | 1 | MET |
| H2 | `20261031-024307Z-91781-000000` | 1 | 1 | 1 | MET |
| H3 | `20261031-024316Z-92281-000000` | 1 | 1 | 1 | MET |
| H4a | `20261031-024326Z-94495-000000` | 1 | 1 | 1 | MET |
| H4b | `20261031-024335Z-95836-000000` | 1 | 1 | 1 | MET |
| H4c | `20261031-024344Z-96406-000000` | 1 | 1 | 1 | MET |
| H5 | `20261031-024353Z-97014-000000` | 1 | 1 | 1 | MET |
| H6 | `20261031-024402Z-97644-000000` | 1 | 1 | 1 | MET |
| H6b | `20261031-024411Z-98268-000000` | 1 | 1 | 1 | MET |
| H8 | `20261031-024420Z-98975-000000` | 1 | 1 | 1 | MET |
| E1 | `20261031-024429Z-99687-000000` | 1 | 1 | 1 | MET |
| E1b | `20261031-024437Z-350-000000` | 1 | 1 | 1 | MET |
| G1 | `20261031-024446Z-1703-000000` | 1 | 1 | 1 | MET |
| X9 | `20261031-024455Z-2187-000000` | 843 | 568 | 3 | MET |

## Findings at eb66ce11
- The name is sealed: all ten compile probes exit 101 (E0432, E0061, E0603, E0364, E0365). `serve_target`'s consumer cannot be chosen.
- The ARM is not: `serve_connections` and `Attribution::Sandbox(id)` are `pub`, as the per-sandbox sink needs (`main.rs:2303`). X9 compiles (`compile-success-axum-door.txt`) and gives the daemon `EndpointDispatch { requester: Some(id) }` with no `ServeConsumer` named. `the_egress_op_carries_the_ingress_sandbox` already does the same from an external crate. `router` plus `Extension(Attribution)` is the same reach.
- X9's red is the wholesale swap failing the mesh tests (404, no saturated refusal), as the prediction allowed. No test pins the consumer against a partial swap.
- No discrimination lost by the move to HTTP: H1-H8 and H6b all go red on the predicted assert. H4c's left value was `mid`, not the predicted `small`; H8's status was 502.
- X3c and H6b leave a variant never constructed, so a `-D warnings` clippy gate would also refuse them.
