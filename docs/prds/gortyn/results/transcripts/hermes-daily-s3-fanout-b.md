# panoptest fan-out — repos-b

| repo | suites (name=verdict passed/failed) | failure causes (env/crate/panoptest) | build_ok | seconds | friction (shortened) |
|---|---|---|---|---|---|
| toon-format/toon-rust | tests=met passed 218 / failed 0 | 0 / 0 / 0 | true | 127 | first run's instrument_error reported only as 'unparseable_output' (tool_exit 104); real cause (missing submodule fixtures) only in stored stderr; no submodule-init hook, must do it manually; run_status binding note confusing despite correct root |
| greyblake/ta-rs | tests=met passed 136 / failed 0 | 0 / 0 / 0 | true | 32 | run_status binding 'unresolved / no panoptest.toml found in /workspace' noise alongside a healthy run |
| PoiScript/orgize | tests=met passed 50 / failed 0 | 0 / 0 / 0 | true | 33 | run_status binding note confusing ('unresolved', no panoptest.toml in /workspace) though bound via explicit root |

## Distinct panoptest friction items

1. run_status structuredContent carries a confusing 'binding' note (outcome 'unresolved', "no panoptest.toml found in /workspace or any parent directory") even when the run is correctly bound via the explicit root argument. — toon-format/toon-rust, greyblake/ta-rs, PoiScript/orgize
2. instrument_error surfaced only as generic 'unparseable_output' (tool_exit 104); the real cause (missing git-submodule fixtures absent from a shallow clone) was visible only in stored stderr. — toon-format/toon-rust
3. No hook or hint for initializing git submodules before a suite runs; a shallow-clone workflow must do it manually outside panoptest. — toon-format/toon-rust
