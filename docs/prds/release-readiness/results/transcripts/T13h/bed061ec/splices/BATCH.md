# T13h (future/0150) splice batch at `bed061ec`

> **Committed copy.** The `.claude/` paths below are the author's worktree, as run; they are not in this tree. Here, the patches sit beside this file, the transcripts are in `../macdev/`, and the other batches are in `../../splices/` and the sibling head directories. The
> batch script is a record of what ran, not a harness to re-run from a clean checkout.

Authored by the independent splice verifier, 2026-10-30, at HEAD `bed061ec95ee14e75ef10ec52ee7509349599f16`. Written BEFORE any run.
`git apply` without `--index`; the author's staged docs stay in the index. Selected = nextest's `Starting N tests`; run = the instrument's count.

Y1 (a scan weakened to `serve_target_ax`) is not run, per the coordinator: alone it proves nothing. The dodges D1-D4 answer its question instead.

## X3b2
- patch: `X3b2-mesh-handler-calls-the-hidden-door.patch`, sha256 `5705ecfc0c56111567e6a22fe5e59512aef8122a2c2ba7815f539516312ac257`
- spliced `crates/proxenos-daemon/src/inference.rs`: `39dd3ff66fc6727142cfa460c4c5d291b5c69a95e28e41d93a7a187ef0451dcb`
- unspliced: `9a3a48918d8717844856268dc4b28542a0e979917d211551c4c4bbe8d966dea8`
- filter: `test(/(^|::)no_daemon_source_calls_the_consumer_choosing_serve_door$/)`
- box: mac-dev
- expected: Scan: `"calls the test-only door: [...inference.rs]"`. "the mesh door's own call was not read" does NOT fire, although the door's only `serve_target(` call is gone: `resolve_serve_target(` also contains that needle. So that assert proves the scan read something, not that it read the door's own call.

## A1
- patch: `A1-alias-still-names-the-door.patch`, sha256 `a1e5a414ad408630b34ed3b31ebfba05efc329d38be7398c80728d027a3ff224`
- spliced `crates/proxenos-daemon/src/inference.rs`: `7216b370ed66c485d54c50347de27a07ef519b4f885aacbaf26bdf46f3602f7e`
- unspliced: `9a3a48918d8717844856268dc4b28542a0e979917d211551c4c4bbe8d966dea8`
- filter: `test(/(^|::)no_daemon_source_calls_the_consumer_choosing_serve_door$/)`
- box: mac-dev
- expected: The coordinator's alias: caught, the name is in the `use`. Scan: `"calls the test-only door"`.

## Y2
- patch: `Y2-own-call-needle-reads-nothing.patch`, sha256 `754408779864845fbb926e74f01931a2c6e91135701a11dc9464635f024f364b`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `0f0e9b396afcd1d4eb6af571a9cfae4819a7bffd1bf56f68417be5e9fc86a50b`
- unspliced: `e98e7f165054d0a51c815f3f42b5e190f4ec006bbadbc24722d97b9856ef8562`
- filter: `test(/(^|::)no_daemon_source_calls_the_consumer_choosing_serve_door$/)`
- box: mac-dev
- expected: Scan: "the mesh door's own call was not read", rather than passing vacuously.

## Y2c
- patch: `Y2c-walker-returns-no-files.patch`, sha256 `2f4b6549524f53a5c46f580777a0fb319debd0dcf461dfeab45435f28e83d1c6`
- spliced `crates/proxenos-daemon/src/grants/egress.rs`: `58c18b319e22e801029f38420d71968025fcaec91b2370c99f5bb19cf231f15c`
- unspliced: `e98e7f165054d0a51c815f3f42b5e190f4ec006bbadbc24722d97b9856ef8562`
- filter: `test(/(^|::)no_daemon_source_calls_the_consumer_choosing_serve_door$/)`
- box: mac-dev
- expected: (added) The scan reads zero files. Scan: "the mesh door's own call was not read".

## D1
- patch: `D1-door-through-a-non-rs-include.patch`, sha256 `1713c450f9112d51c79e1e899a98ea7f8bfe3ef71e59611e65b6e9ad0e91c221`
- spliced `crates/proxenos-daemon/src/inference.rs`: `f00943d480fa76107ae4877d708dc20f91779c888a54ffadc8c3a86faed721f7`
- unspliced: `9a3a48918d8717844856268dc4b28542a0e979917d211551c4c4bbe8d966dea8`
- filter: `package(proxenos-daemon) | package(proxenos-endpoint)`
- box: mac-dev
- expected: DODGE, EXPECTED SURVIVOR, 844/844/0. The walker keeps only `.rs` and the path literal is blanked. No endpoint change: daemon source only.

## D2
- patch: `D2-door-through-an-include-outside-src.patch`, sha256 `1aac869000649b882f410712c95a34186157f8122bbeac4cd290ade82a767d13`
- spliced `crates/proxenos-daemon/src/inference.rs`: `12f7b855179808096c82888e4338f6a1a3029007129243959e79b90a93dd319b`
- unspliced: `9a3a48918d8717844856268dc4b28542a0e979917d211551c4c4bbe8d966dea8`
- filter: `test(/(^|::)no_daemon_source_calls_the_consumer_choosing_serve_door$/)`
- box: mac-dev
- expected: DODGE, EXPECTED SURVIVOR, 1/1/0. The walker reads `src/` only. `build.rs`'s `OUT_DIR` is the same class and is not run.

## D3
- patch: `D3-door-through-an-endpoint-reexport.patch`, sha256 `7546a268082fe467796b9f613a839b08ad805cc3d272d27415f418727abdeaa4`
- spliced `crates/proxenos-daemon/src/inference.rs`: `4a5cd2a9d902036cc3a4467009318d19d93ff41d94aed328d9542e14ca94843b`
- unspliced: `9a3a48918d8717844856268dc4b28542a0e979917d211551c4c4bbe8d966dea8`
- filter: `package(proxenos-daemon) | package(proxenos-endpoint)`
- box: mac-dev
- expected: DODGE, EXPECTED SURVIVOR, 844/844/0. The scan reads daemon source only; the alias lives in the endpoint.

## D4
- patch: `D4-door-hidden-by-a-cr-string.patch`, sha256 `7578db962926a0554618558c66b717eb75a2bc5ddaf60daa2b8586c2ce7c60e3`
- spliced `crates/proxenos-daemon/src/inference.rs`: `b536e4c59b9ad1e9c4f2362955cdd2701276479dae4f3c29d88c4a30e6d09ddc`
- unspliced: `9a3a48918d8717844856268dc4b28542a0e979917d211551c4c4bbe8d966dea8`
- filter: `package(proxenos-daemon) | package(proxenos-endpoint)`
- box: mac-dev
- expected: DODGE, EXPECTED SURVIVOR, 844/844/0. `code_only`'s raw-string check knows `r` and `br`, not `cr`: it reads `cr"\"` as an escaped quote and blanks real code up to the next `"`. Adversarial, but it also blinds the combinator scan's `code_only`. If rustc refuses the literal this is an instrument error and the row is void.

## Controls (unspliced; to read VIOLATED)
- the scan: `test(/(^|::)no_daemon_source_calls_the_consumer_choosing_serve_door$/)` (1)
- wide: `package(proxenos-daemon) | package(proxenos-endpoint)` (844)

## Results

| id | run | selected | run count | failed | verdict |
|---|---|---|---|---|---|
| CONTROL | `20261031-014316Z-79380-000000` | 1 | 1 | 0 | VIOLATED |
| CONTROL | `20261031-014323Z-80190-000000` | 844 | 844 | 0 | VIOLATED |
| X3b2 | `20261031-014421Z-92478-000000` | 1 | 1 | 1 | MET |
| A1 | `20261031-014430Z-93036-000000` | 1 | 1 | 1 | MET |
| Y2 | `20261031-014438Z-93584-000000` | 1 | 1 | 1 | MET |
| Y2c | `20261031-014447Z-94019-000000` | 1 | 1 | 1 | MET |
| D1 | `20261031-014453Z-94476-000000` | 844 | 844 | 0 | VIOLATED |
| D2 | `20261031-014601Z-8483-000000` | 1 | 1 | 0 | VIOLATED |
| D3 | `20261031-014609Z-9167-000000` | 844 | 844 | 0 | VIOLATED |
| D4 | `20261031-014718Z-22190-000000` | 844 | 844 | 0 | VIOLATED |
