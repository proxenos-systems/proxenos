# T13h (future/0150) splice batch at `03b2672b`

> **Committed copy.** The `.claude/` paths below are the author's worktree, as run; they are not in this tree. Here, the patches sit beside this file, the transcripts are in `../macdev/`, and the other batches are in `../../splices/` and the sibling head directories. The
> batch script is a record of what ran, not a harness to re-run from a clean checkout.

Authored by the independent splice verifier, 2026-10-30, at HEAD `03b2672b83da1f38107d23f1c4d60ff2105873e1`. Written BEFORE any run.
`git apply` without `--index`. Selected = nextest's `Starting N tests`; run = the instrument's count.

The own-call assert now requires the text `match serve_target(` in inference.rs, so a splice that wants to reach the offenders assert keeps that text with a local `serve_target` wrapper. That wrapper is itself a finding: the own-call assert can be satisfied by a shadowing function.

## Windows, by reading (`gate.sh win` compiles only and would add nothing here)
- `crates` = `<manifest>/..`; `endpoint` = `crates.join(...)`; each walked path is `dir.join(name)` from the same value. `Path::components` keeps `..` as `ParentDir` on both sides and never resolves it, so `starts_with(&endpoint)` compares equal prefixes. It cannot miss on either OS. Y4 shows the same thing by run on macOS.
- `/` in `<manifest>/..` and in the `ends_with` argument parses as a separator on Windows for a non-verbatim path, and `ends_with` compares components.
- A verbatim (`\\\\?\\`) manifest dir would make `/..` part of a component: `read_dir` would then fail and `.expect` panics, red rather than a pass.

## X3b2
- patch: `X3b2-mesh-handler-calls-the-hidden-door.patch`, sha256 `5705ecfc0c56111567e6a22fe5e59512aef8122a2c2ba7815f539516312ac257`
- spliced `crates/proxenos-daemon/src/inference.rs`: `39dd3ff66fc6727142cfa460c4c5d291b5c69a95e28e41d93a7a187ef0451dcb`
- unspliced: `9a3a48918d8717844856268dc4b28542a0e979917d211551c4c4bbe8d966dea8`
- filter: `test(/(^|::)nothing_outside_the_endpoint_names_the_consumer_choosing_serve_door$/)`
- box: mac-dev
- expected: NOT the offenders assert: `"the mesh door's own call was not read"` fires first, because `match serve_target_as(` no longer contains `match serve_target(`. The offenders half is proved by X3b2o and A1-D4, which keep that text through a local wrapper.

## X3b2o
- patch: `X3b2o-wrapper-calls-the-hidden-door.patch`, sha256 `d2dc6ce3409783bdc3f6cb8bb176d996845e9e7cf241ccf31d7c77f2e96043c8`
- spliced `crates/proxenos-daemon/src/inference.rs`: `3de0e710de33f9ad10591beb56745f3b2dc6cb18fbc6133b534f391727424d98`
- unspliced: `9a3a48918d8717844856268dc4b28542a0e979917d211551c4c4bbe8d966dea8`
- filter: `test(/(^|::)nothing_outside_the_endpoint_names_the_consumer_choosing_serve_door$/)`
- box: mac-dev
- expected: (added) `"names the test-only door: [...]"`, inference.rs.

## A1
- patch: `A1-alias-still-names-the-door.patch`, sha256 `f6405870ec76d9260ea7dd9e0d25524ba86b432d5060a4c2d6522d99eb367a2b`
- spliced `crates/proxenos-daemon/src/inference.rs`: `602a77b229328e638b2cd16063811379c3d96fa27a8266c145ae55ef527e99e1`
- unspliced: `9a3a48918d8717844856268dc4b28542a0e979917d211551c4c4bbe8d966dea8`
- filter: `test(/(^|::)nothing_outside_the_endpoint_names_the_consumer_choosing_serve_door$/)`
- box: mac-dev
- expected: `"names the test-only door: [...]"`, inference.rs.

## D1
- patch: `D1-door-through-a-non-rs-include.patch`, sha256 `d6150b9cb2b2e9ef047880e49ac688d3a040f9915e3867d1e80db65172e9bd6e`
- spliced `crates/proxenos-daemon/src/inference.rs`: `4b1ffd698b223319abf012a5394ed479321e7ba2c57858cbefdb32e1f2b32df0`
- unspliced: `9a3a48918d8717844856268dc4b28542a0e979917d211551c4c4bbe8d966dea8`
- filter: `test(/(^|::)nothing_outside_the_endpoint_names_the_consumer_choosing_serve_door$/)`
- box: mac-dev
- expected: `"names the test-only door: [...]"`, mesh_door.inc only.

## D2
- patch: `D2-door-through-an-include-outside-src.patch`, sha256 `b87594746c6f72bea42586bbaf25cecb3762a7f16ff99751cfce8efc3940fd51`
- spliced `crates/proxenos-daemon/src/inference.rs`: `3d3af875c1e08f289ffbd18763063ef090e08a35b8e45330934c398de4759580`
- unspliced: `9a3a48918d8717844856268dc4b28542a0e979917d211551c4c4bbe8d966dea8`
- filter: `test(/(^|::)nothing_outside_the_endpoint_names_the_consumer_choosing_serve_door$/)`
- box: mac-dev
- expected: `"names the test-only door: [...]"`, crates/proxenos-daemon/mesh_door.rs only.

## D3
- patch: `D3-reexport-in-another-crate.patch`, sha256 `813ebb7753b58a28fc00546be480d9f4925795f6fd80887b9560cd5406886b0a`
- spliced `crates/proxenos-kernel/src/lib.rs`: `4f8e58f4903365925201ad926c8b7136f1d723890e5e135c973fa4147dc1189c`
- unspliced: `115ee9dd8ae800ab1584d3970d8da916104dda32414b250c3c836f5115d005e3`
- filter: `test(/(^|::)nothing_outside_the_endpoint_names_the_consumer_choosing_serve_door$/)`
- box: mac-dev
- expected: `"names the test-only door: [...]"`, the kernel's lib.rs only. `#[cfg(any())]`, because the kernel has no endpoint dependency and a real one would rewrite Cargo.lock; the scan judges bytes, so the name is what it sees.

## D4
- patch: `D4-door-hidden-by-a-cr-string.patch`, sha256 `6e5b287bd06624c23bbe84895e7b4d4ecc2d133b7b375dff61c5ea7d2e3a254a`
- spliced `crates/proxenos-daemon/src/inference.rs`: `1d872bfa6b099becbdbc636d0106061f8329914e3d1b6d8ec330332332a7c5b6`
- unspliced: `9a3a48918d8717844856268dc4b28542a0e979917d211551c4c4bbe8d966dea8`
- filter: `test(/(^|::)nothing_outside_the_endpoint_names_the_consumer_choosing_serve_door$/)`
- box: mac-dev
- expected: `"names the test-only door: [...]"`, inference.rs: raw bytes do not lex.

## D3e
- patch: `D3e-door-reexported-by-the-endpoint-itself.patch`, sha256 `97d6499edf765378c9160dc8867c2f908c7ba3860a81d8b53af1f1efb032c404`
- spliced `crates/proxenos-daemon/src/inference.rs`: `a4e266e0ef962be58cf6730fa61bea1d3bab9f4c7eb56908489da852173a2475`
- unspliced: `9a3a48918d8717844856268dc4b28542a0e979917d211551c4c4bbe8d966dea8`
- filter: `package(proxenos-daemon) | package(proxenos-endpoint)`
- box: mac-dev
- expected: (added; NOT stated in advance) EXPECTED SURVIVOR, 844/844/0. The whole endpoint crate is exempt, so an alias or a wrapper there, called from the daemon by its new name, names the door nowhere the scan reads. bed061ec's D3 in its original place.

## D5
- patch: `D5-door-in-a-file-outside-crates.patch`, sha256 `48210177a1bd0b9931b901017637147bc60cb7ec09ebcf776f84b10cb7d17c8b`
- spliced `crates/proxenos-daemon/src/inference.rs`: `9ab05ed5f9083efaae5b1b07e828de7725256052d29a288467ef6867f435e5f5`
- unspliced: `9a3a48918d8717844856268dc4b28542a0e979917d211551c4c4bbe8d966dea8`
- filter: `package(proxenos-daemon) | package(proxenos-endpoint)`
- box: mac-dev
- expected: Stated in advance. EXPECTED SURVIVOR, 844/844/0.

## D6
- patch: `D6-macro-assembles-the-identifier.patch`, sha256 `5722294034df8f156416fb1409b27e5506fa2cdb42a18aa7704839db1041f9da`
- spliced `crates/proxenos-daemon/src/inference.rs`: `ec671bd4a00b43e5b51b1ba944751330929f4c24c6ba7782e8d3ffa78f7acf71`
- unspliced: `9a3a48918d8717844856268dc4b28542a0e979917d211551c4c4bbe8d966dea8`
- filter: `package(proxenos-daemon) | package(proxenos-endpoint)`
- box: mac-dev
- expected: Stated in advance, a real macro: `paste`, already in Cargo.lock transitively, added as a direct dep by this splice alone (the patch carries the Cargo.lock line). EXPECTED SURVIVOR, 844/844/0.

## D6b
- patch: `D6b-build-script-writes-the-name.patch`, sha256 `50d6aebc068bab50c5c9936a1c856b613e78475e93cef9e62d9d477f3b6908bb`
- spliced `crates/proxenos-daemon/src/inference.rs`: `d180f55a13d1ffd1e026f8e5a426cb07b3d917cb2e73de2b26588e044e89afb6`
- unspliced: `9a3a48918d8717844856268dc4b28542a0e979917d211551c4c4bbe8d966dea8`
- filter: `package(proxenos-daemon) | package(proxenos-endpoint)`
- box: mac-dev
- expected: (added) The same dodge with no new dependency: `build.rs` assembles the name into `OUT_DIR`. EXPECTED SURVIVOR, 844/844/0.

## D7
- patch: `D7-door-in-a-directory-named-target.patch`, sha256 `3708f7a32bd3da04812005cc3115f125d8e6df26d35ad66f5490de561f495f4a`
- spliced `crates/proxenos-daemon/src/inference.rs`: `dab18de93a1cc5a3178aea2c39ce325db247a0c99fa1d57ab52eff48b9b5fe1e`
- unspliced: `9a3a48918d8717844856268dc4b28542a0e979917d211551c4c4bbe8d966dea8`
- filter: `package(proxenos-daemon) | package(proxenos-endpoint)`
- box: mac-dev
- expected: (added) The walker skips ANY directory named `target`. EXPECTED SURVIVOR, 844/844/0. Mitigated: `.gitignore` line 4 (`target`) ignores that path, so it needs `git add -f` to land.

## Y2
- patch: `Y2-own-call-needle-reads-nothing.patch`, sha256 `495c93ce29f105254c0dddefd28db5b102615f034af4345b722e784bc1a00c3b`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `2becd1706f45e35549d520c5ed8fd534f9346cf8bb5c77323b63148d4ca5bfc5`
- unspliced: `d1a9a5f4063315d19bcd8e0d264d3c0b58ab03b84993bf56b2e41efd90f29d42`
- filter: `test(/(^|::)nothing_outside_the_endpoint_names_the_consumer_choosing_serve_door$/)`
- box: mac-dev
- expected: `"the mesh door's own call was not read"`, rather than passing vacuously.

## Y2b
- patch: `Y2b-own-call-path-reads-nothing.patch`, sha256 `0a163d648452c20ef8ee1d4b7e1de75f1186b3a71c379baf9f3776b4965264b9`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `45943e61539e84dfba9f878e0072a6c54e929b5db38667b35d7a80be3abece5e`
- unspliced: `d1a9a5f4063315d19bcd8e0d264d3c0b58ab03b84993bf56b2e41efd90f29d42`
- filter: `test(/(^|::)nothing_outside_the_endpoint_names_the_consumer_choosing_serve_door$/)`
- box: mac-dev
- expected: (added) The assert's other half: `"the mesh door's own call was not read"`.

## Y4
- patch: `Y4-endpoint-exemption-disabled.patch`, sha256 `54ade1e64c9c85a7df8aabfe75e5b3bb52f330d2b7756ccb0d43a9ca57155960`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `782f2b61ec853ec5402337ef7d6c4f52bd64cae244b627b2abff90b66f31c791`
- unspliced: `d1a9a5f4063315d19bcd8e0d264d3c0b58ab03b84993bf56b2e41efd90f29d42`
- filter: `test(/(^|::)nothing_outside_the_endpoint_names_the_consumer_choosing_serve_door$/)`
- box: mac-dev
- expected: (added) The positive control, and the `..` evidence: with no door-naming change anywhere, `"names the test-only door: [...]"` lists the endpoint's lib.rs, serve.rs and serve_core.rs. So the walker, the read and the needle all fire on real bytes, and the unspliced control is green only because `starts_with` matches through the `..`.

## Controls (unspliced; to read VIOLATED)
- the scan: `test(/(^|::)nothing_outside_the_endpoint_names_the_consumer_choosing_serve_door$/)` (1)
- wide: `package(proxenos-daemon) | package(proxenos-endpoint)` (844)

## Results

| id | run | selected | run count | failed | verdict |
|---|---|---|---|---|---|
| CONTROL | `20261031-015538Z-90564-000000` | 1 | 1 | 0 | VIOLATED |
| CONTROL | `20261031-015546Z-91102-000000` | 844 | 844 | 0 | VIOLATED |
| X3b2 | `20261031-015644Z-4219-000000` | 1 | 1 | 1 | MET |
| X3b2o | `20261031-015653Z-4709-000000` | 1 | 1 | 1 | MET |
| A1 | `20261031-015702Z-5272-000000` | 1 | 1 | 1 | MET |
| D1 | `20261031-015711Z-7802-000000` | 1 | 1 | 1 | MET |
| D2 | `20261031-015720Z-8326-000000` | 1 | 1 | 1 | MET |
| D3 | `20261031-015727Z-8706-000000` | 1 | 1 | 1 | MET |
| D4 | `20261031-015738Z-9202-000000` | 1 | 1 | 1 | MET |
| D3e | `20261031-015749Z-9822-000000` | 844 | 844 | 0 | VIOLATED |
| D5 | `20261031-015858Z-25841-000000` | 844 | 844 | 0 | VIOLATED |
| D6 | `20261031-020006Z-38726-000000` | 844 | 844 | 0 | VIOLATED |
| D6b | `20261031-020124Z-51405-000000` | 844 | 844 | 0 | VIOLATED |
| D7 | `20261031-020229Z-64298-000000` | 844 | 844 | 0 | VIOLATED |
| Y2 | `20261031-020333Z-77245-000000` | 1 | 1 | 1 | MET |
| Y2b | `20261031-020342Z-77918-000000` | 1 | 1 | 1 | MET |
| Y4 | `20261031-020347Z-78265-000000` | 1 | 1 | 1 | MET |
