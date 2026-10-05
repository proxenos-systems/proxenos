# panoptest serial run — 2026-10-02

| repo | suites (name=verdict) | failure causes (env/crate/panoptest) | build_ok | seconds | friction (shortened) |
|---|---|---|---|---|---|
| toon-format/toon-rust | tests=met | 0 / 0 / 0 | true | 60 | instrument_error reason `unparseable_output` hid real cause (nextest test-list failure from unchecked-out git submodule) — only visible in stderr; run_status binding note "no panoptest.toml found in /workspace" despite correct root-arg binding |
| greyblake/ta-rs | tests=met | 0 / 0 / 0 | true | 28 | run_status binding reports "unresolved / no panoptest.toml in /workspace" even though run bound to start_run root |
| PoiScript/orgize | tests=met | 0 / 0 / 0 | true | 28 | run_status "binding: unresolved" note about missing panoptest.toml in /workspace despite correct root-arg binding |

All three repos: last suite verdict = met; no failing tests; no tests-sandbox-safe suite needed.

## Distinct panoptest friction items

1. **Misleading `binding: unresolved` note in run_status structuredContent** — reports "no panoptest.toml found in /workspace or any parent directory; outcome unresolved" even though the run correctly bound to the root passed to start_run and executed fine. Hit by: toon-format/toon-rust, greyblake/ta-rs, PoiScript/orgize.
2. **instrument_error verdict reason too coarse** — verdict kind `instrument_error` with reason `unparseable_output` masked the real cause (nextest "creating test list failed" because a git submodule was not checked out after shallow clone); cause was only discoverable via get_output stderr. Hit by: toon-format/toon-rust.
