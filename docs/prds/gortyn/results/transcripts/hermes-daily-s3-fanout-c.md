# Fan-out C — panoptest results (2026-10-02)

| repo | suites (name=verdict) | failure causes (env/crate/panoptest) | build_ok | seconds | friction |
|---|---|---|---|---|---|
| toon-format/toon-rust | tests=met (218 passed) | 0/0/0 | true | 197 | instrument_error reason 'unparseable_output' hid real cause (uninitialized git submodule) visible only in stderr; stale 'no panoptest.toml found' binding warning in run_status |
| greyblake/ta-rs | tests=met (136 passed) | 0/0/0 | true | 35 | stale 'no panoptest.toml found' binding warning in run_status; start_run/run_status results double-encoded as JSON strings in a 'result' field |
| PoiScript/orgize | tests=met (50 passed) | 0/0/0 | true | 131 | stale 'no panoptest.toml found' binding warning in run_status despite correct call-supplied root |

## Distinct panoptest friction items

1. Stale/misleading binding warning — run_status's structuredContent includes `binding: "no panoptest.toml found in /workspace or any parent directory; run panoptest init at the repo root"` even though the run resolves its config correctly from the explicit root argument.
   - Repos: toon-format/toon-rust, greyblake/ta-rs, PoiScript/orgize
2. instrument_error reason 'unparseable_output' (tool_exit 104) when nextest's test-list creation failed due to an uninitialized git submodule; the real cause was only in stderr — a 'test_list_failed' style reason would point straight at it.
   - Repos: toon-format/toon-rust
3. start_run/run_status results are double-encoded JSON strings inside a 'result' field, so structured content had to be parsed from a string instead of being returned directly.
   - Repos: greyblake/ta-rs
