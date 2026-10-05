# fanout-a (S3): 23 repos, 2 children — assembled on the host from each child's .s3-report.json

The parent's final turn was reasoning-only with empty content, so it never wrote this file.

| repo | suites (verdict passed/run) | env/crate/pt | build_ok | s |
|---|---|---|---|---|
| alacritty/vte | tests=met 31 | 0/0/0 | True | 168 |
| aldanor/fast-float-rust | tests=met 11 | 0/0/0 | True | 163 |
| brocode/fblog | tests=met 28 | 0/0/0 | True | 167 |
| BurntSushi/xsv | tests=violated {'run': 426, 'passed': 422, 'failed': 4, 'skipped': 0} | 0/4/0 | True | 153 |
| Canop/termimad | tests=met 22 | 0/0/0 | True | 120 |
| chmln/sd | tests=violated 47; tests-sandbox-safe=met 47 | 1/0/0 | True | 159 |
| git-bahn/git-graph | tests=instrument_error (zero_selected) {'run': 0, 'passed': 0, 'failed': 0, 'skipped': 0}; tests=instrument_error (zero_selected) {'run': 0, 'passed': 0, 'failed': 0, 'skipped': 0} | 0/0/0 | True | 180 |
| graphql-rust/graphql-parser | tests=met 103 | 0/0/0 | True | 97 |
| greyblake/ta-rs | tests=met 136 | 0/0/0 | True | 264 |
| kamadak/exif-rs | tests=met 100 | 0/0/0 | True | 163 |
| maciejhirsz/json-rust | tests=met 188 | 0/0/0 | True | 168 |
| nikolassv/bartib | tests=met 33 | 0/0/0 | True | 117 |
| numToStr/lemmy-help | tests=met 15 | 0/0/0 | True | 65 |
| ParthJadhav/Rust_Search | tests=met 36 | 0/0/0 | True | 97 |
| PoiScript/orgize | tests=met {'run': 50, 'passed': 50, 'failed': 0, 'skipped': 0} | 0/0/0 | True | 230 |
| pydantic/speedate | tests=met 487 | 0/0/0 | True | 99 |
| rust-lang/rustfix | tests=violated 16; tests-sandbox-safe=met 16 | 1/0/0 | True | 177 |
| shnewto/bnf | tests=met 245 | 0/0/0 | True | 175 |
| sigoden/argc | tests=violated 232; tests-sandbox-safe=met 232 | 1/0/0 | True | 226 |
| SoftbearStudios/bitcode | tests=instrument_error (unparseable_output) 0; tests=met {'run': 209, 'passed': 209, 'failed': 0, 'skipped': 0} | 0/0/0 | True | 79 |
| staktrace/mailparse | tests=met 61 | 0/0/0 | True | 165 |
| toon-format/toon-rust | tests=met {'run': 218, 'passed': 218, 'failed': 0, 'skipped': 0} | 0/0/0 | True | 271 |
| vxfemboy/purrcrypt | tests=met 22 | 0/0/0 | True | 97 |

## Failures, as the children classified them

- **BurntSushi/xsv** `xsv::tests::test_cat::cat_cols_pad` — crate: test_cat.rs passes the wrong workdir name ("cat_cols_headers") to run_cat, so under nextest's one-process-per-test model the per-process NEXT_ID counter resets and cat_cols_pad, cat_cols_no_pad and cat_cols_headers all write the same xit/cat_cols_headers/test-0 directory concurrently, corrupting each other's input files.
- **BurntSushi/xsv** `xsv::tests::test_cat::cat_cols_no_pad` — crate: same shared workdir name "cat_cols_headers" as cat_cols_pad/cat_cols_headers; the hand-replayed command produces the expected output when run alone, proving the failure is a test-side directory race, not an xsv bug.
- **BurntSushi/xsv** `xsv::tests::test_select::select_duplicate_range::no_headers` — crate: the select_test! macro gives the headers and no_headers tests of one module the same Workdir::new(stringify!($name)) path, relying on libtest's in-process atomic counter for uniqueness; nextest gives each test a fresh counter, so both write xit/select_duplicate_range/test-0/data.csv and no_headers read the headers variant's file (left had an extra header row).
- **BurntSushi/xsv** `xsv::tests::test_select::select_not_range::no_headers` — crate: same macro-induced workdir collision with select_not_range::headers under nextest's per-test process isolation; the isolated CLI replay ($B select --no-headers -- '!5-2') gives the expected output, so the crate's test harness, not xsv, is at fault.
- **chmln/sd** `sd-cli::cli::cli::unix_only::correctly_fails_on_unreadable_file` — environment: the sandbox filesystem denies open-for-write on mode-0333 files even as root (reproduced standalone: OpenOptions::mode(0o333).write(true).open() -> EACCES while plain writes succeed), so the test fails creating its fixture, not in sd's code.
- **rust-lang/rustfix** `rustfix::parse_and_replace::everything` — environment: The test shells out to `rustc -Zunstable-options` and panics with "rustfix tests require a nightly compiler"; this sandbox only has stable rustc 1.99 and no nightly toolchain.
- **sigoden/argc** `argc::integration::misc::escape` — environment: The insta snapshot expects bash `printf %q` to leave UTF-8 bytes literal, which requires a UTF-8 locale; the sandbox exports no LANG/LC_ALL so bash escapes 世界 as $'\344\270\226\347\225\214', and the test passes when LC_ALL=C.UTF-8 is set.

## panoptest friction, per child

- vte: start_run counted a panoptest.toml schema/parse error as an MCP server failure and marked the server 'unreachable', blocking all further calls for ~2 minutes until the cooldown expired.
- vte: run_status's structuredContent carried a stale binding detail ('no panoptest.toml found in /workspace') even though context.config_root had correctly resolved to the target directory via the root argument.
- vte: panoptest init in an empty fresh directory printed 'panoptest.toml already exists here; not overwriting' yet a subsequent cat showed the template, making it unclear whether the file was created in the probe dir or found via the upward search.
- fast-float-rust: The intuitive TOML shape `[[suites]]` / `[[suite]]` array-of-tables is rejected; the real schema wants a `[suite.<name>]` map, and no `panoptest validate` or documented example (only `panoptest init`, which writes nothing about the suite shape) made that discoverable up front.
- fast-float-rust: Client-side config mistakes (TOML parse errors from my own panoptest.toml) were counted as MCP server failures, tripping an 'unreachable after N consecutive failures' circuit breaker that forced ~60s waits before the next call even though the server was healthy.
- fblog: The TOML schema uses a `[suite.<name>]` map, but the parse errors for the common `[[suites]]` array-of-tables form were the only clue; nothing documents that suites are keyed by name.
- fblog: After a config parse error the MCP server marked itself 'unreachable after 3 consecutive failures' with a ~60s backoff, so fixing the config and retrying immediately was blocked even though the failure was user-side.
- xsv: The suite-config shape is undiscoverable from the tool description: `[[suites]]` fails with 'unknown field, expected suite' and `[[suite]]` then fails with 'invalid type: sequence, expected a map'; only the map form [suite.<name>] works, and two failed start_run calls were needed to find it.
- xsv: run_status reported state 'running' and then, on the very next poll, the MCP server returned 'unreachable after 3 consecutive failures' even though only one call had been made since the last success, forcing a ~50s wait before recovery.
- xsv: get_violations returns only test-name strings, with no panic message or stdout/stderr snippet, so classifying failures required reading stderr.log directly out of .panoptest/runs/<id>/ on disk rather than through the MCP tools.
- termimad: The suite config format is a map keyed by name ([suite.tests]) rather than [[suites]]/[[suite]] array-of-tables, and the two successive TOML parse errors ('unknown field suites', then 'invalid type: sequence, expected a map') only reveal this by trial and error.
- termimad: After the config errors the MCP server reported itself 'unreachable after 3 consecutive failures' with a ~60s cooldown, so a trivial config fix cost a minute of forced waiting.
- termimad: run_status carries a binding detail saying 'no panoptest.toml found in /workspace' even though the run correctly bound to the root passed via the call argument, which is confusing noise alongside a healthy run.
- sd: the config table is [suite.NAME] but a plain-language spec saying 'suites' produces a TOML parse error; the error message was clear but names only the accepted fields, not the intent
- sd: run_status structuredContent carried a binding detail 'no panoptest.toml found in /workspace' that was confusing because the run itself had bound fine via root_source=call
- sd: nextest filterset rejects '::' inside test()/full_name(), so excluding one test by its exact full name was impossible and a unique substring filter had to be used instead
- git-graph: The suite table must be written as [suite.<name>] (a map), but the natural TOML idiom [[suites]]/[[suite]] fails with two different confusing parse errors before you find the right shape.
- git-graph: panoptest correctly refuses a zero-test run as instrument_error even when nextest exits 0 via --no-tests pass, so a crate with no compiled tests can never be certified 'pass' — there is no way to record a 'zero tests' verdict.
- git-graph: The MCP server went 'unreachable after 3 consecutive failures' after two config-parse rejections plus one refusal, and had to cool down ~60s even though the errors were my config's fault.
- graphql-parser: The suite config is a map keyed by name ([suite.tests]) rather than an array of tables ([[suites]]/[[suite]] with a name field), and the two parse errors did not make the correct shape obvious (first said unknown field `suites`, second said invalid type: sequence, expected a map).
- graphql-parser: After three failed start_run calls the MCP server marked itself unreachable and forced a ~60s cooldown before the next attempt, which slowed fixing config syntax errors.
- ta-rs: The suite config shape is undiscoverable: `[suites.tests]` and `[[suite]]` were both rejected, and only the raw TOML error reveals that the accepted form is `[suite.<name>]`.
- ta-rs: Three config-parse failures in a row tripped the MCP circuit breaker and blocked all panoptest MCP calls for over a minute, so a trivial TOML typo cost several minutes of forced waiting.
- ta-rs: run_status's structured binding field kept reporting 'no panoptest.toml found in /workspace ... unresolved' even though the run had correctly bound via the explicit root, which is misleading noise alongside a healthy running record.
- exif-rs: The suite-config shape is undocumented and error-message trial-and-error took three attempts: `[suites.<name>]` is rejected, `[[suite]]` array-of-tables is rejected, and only a `[suite.<name>]` map is accepted.
- exif-rs: Client-side panoptest.toml parse errors returned via start_run count as MCP server failures, tripping a circuit breaker that reports the server 'unreachable' and forces a ~60s wait before the next call.
- exif-rs: run_status's structuredContent carries a confusing `binding.outcome=unresolved` with 'no panoptest.toml found in /workspace or any parent' even though the run correctly bound to config_root via the root argument.
- json-rust: The config schema expects suites as a map ([suite.<name>]) but both `[[suites]]` and `[[suite]]` array-of-table forms produce confusing TOML parse errors (first 'unknown field suites', then 'invalid type: sequence, expected a map') with no hint of the correct shape.
- json-rust: The MCP server marked itself unreachable with a ~60s cooldown after a plain config parse error, forcing wasted waits before the next start_run attempt.
- bartib: The suite config shape is undiscoverable from errors alone: `[[suites]]` and `[[suite]]` both failed with type errors, and only `panoptest init` reveals the `[suite.<name>]` table syntax.
- bartib: Three consecutive config-file parse errors tripped the MCP server's circuit breaker ('unreachable after 3 consecutive failures'), forcing a ~60s wait even though the failures were client config mistakes, not server faults.
- bartib: run_status carries a `binding.outcome: unresolved` detail ('no panoptest.toml found in /workspace or any parent') alongside a run that resolved fine via the explicit root, which is confusing.
- lemmy-help: The panoptest.toml suite section is a map keyed by suite name ([suite.tests]) but the error for the natural [[suites]] array form is a cryptic 'invalid type: sequence, expected a map' with no example of the correct shape.
- lemmy-help: A compile failure of the test binaries is reported only as verdict kind 'instrument_error' with reason 'unparseable_output' and empty counts, so the real cause (missing vimdoc feature) had to be dug out of the stored stderr.
- lemmy-help: run_status's structured binding detail keeps saying 'no panoptest.toml found in /workspace or any parent' even though the run bound correctly to the root passed in start_run, which is misleading noise.
- Rust_Search: The MCP error for a wrong suites shape ('invalid type: sequence, expected a map' on [[suite]]) does not mention the expected [suite.<name>] table syntax; only `panoptest init` reveals the template.
- Rust_Search: After the single config-parse failure the MCP server reported 'unreachable after 3 consecutive failures' and forced a ~53s wait before any retry, which overstated the failure count and blocked a quick fix-and-retry.
- orgize: The MCP start_run error for the wrong table syntax ([suites.tests]) surfaced only a raw TOML parse error with no pointer to the expected schema (map under [suite.<name>]), and the error surfaced through the MCP caused the server to be marked unreachable with a ~60s cooldown even though it was a config error, not a server failure.
- speedate: The config schema expects a [suite.<name>] table, not [[suites]] as the task template implied; only the MCP parse error's 'unknown field' hint revealed the real shape.
- speedate: After the invalid-TOML start_run, the panoptest MCP server was marked unreachable for ~60s, delaying the retry.
- speedate: run_status carries a confusing binding.detail ('no panoptest.toml found in /workspace or any parent') even though the run correctly bound to config_root=/workspace/targets/pydantic__speedate via the root argument.
- rustfix: The suites table form is `[suite.<name>]` rather than the intuitive `[[suite]]` or `[suites.<name>]`, and neither TOML parse error hinted at the correct shape beyond an enum of field names.
- rustfix: One config-file parse error tripped the MCP server's 'unreachable after 3 consecutive failures' circuit breaker and imposed a ~60s cooldown, even though the failure was my own panoptest.toml syntax, not the server.
- rustfix: run_status's structuredContent included a misleading 'binding' note ('no panoptest.toml found in /workspace ... run panoptest init') even though the run was correctly bound to the passed root via root_source=call.
- rustfix: When the nextest `-E test(rustfix::parse_and_replace::everything)` filter silently matched nothing (test() takes the bare test name, not the fully-qualified id), panoptest just reported the identical violation with no hint that the filter excluded zero tests.
- bnf: The TOML schema uses `suite` as a name-keyed table (`[suite.tests]`) but both `[[suites]]` and `[[suite]]` array-of-table forms produce cryptic errors (`unknown field suites` then `invalid type: sequence, expected a map`) with no hint of the correct form.
- bnf: Two config-file parse errors were counted as MCP server 'unreachable after N consecutive failures', forcing ~2 minutes of cooldown waits even though the failures were my config mistakes, not server faults.
- bnf: The run_status binding detail claims 'no panoptest.toml found in /workspace or any parent directory' even though the run bound successfully via the explicit root and the file exists in the config_root, which is confusing.
- argc: The task template's expected `[[suite]]` array-of-tables syntax is rejected ('invalid type: sequence, expected a map'); suites must be written as named tables `[suite.NAME]`, which the error message does not illustrate.
- argc: After a config parse error, subsequent start_run calls report the MCP server as 'unreachable after N consecutive failures' with a ~60s cooldown, so the real problem is masked and every fix cycle costs a minute.
- argc: get_violations returns only test names (no failure output), so the failing-test details had to be read from the run's stderr.log on disk via the terminal.
- bitcode: panoptest.toml expects suites as a map of tables ([suite.name]) but a common TOML habit ([[suite]] array) fails with a terse 'invalid type: sequence, expected a map' error pointing only at the line; `panoptest init` scaffold is the only in-band discovery path.
- bitcode: The first run's verdict said kind=instrument_error, reason=unparseable_output, but the real cause was a cargo compile error (#![feature(test)] rejected on stable); the reason string was misleading and the cause was only findable via get_output on stderr.
- bitcode: run_status/structuredContent includes a confusing unrelated 'binding' note ('no panoptest.toml found in /workspace or any parent') even though the run was correctly bound to the passed root via root_source=call.
- mailparse: The suite config key is a name-keyed map ([suite.tests]) but neither the '[[suites]]' error ('unknown field suites, expected ... suite') nor the '[[suite]]' error ('invalid type: sequence, expected a map') shows the expected shape, so finding the right syntax took trial and error.
- mailparse: A plain panoptest.toml validation error was reported as 'MCP server unreachable after N consecutive failures' with a ~60s lockout, misclassifying a config mistake as a server outage.
- mailparse: run_status included a binding detail 'no panoptest.toml found in /workspace or any parent directory; run panoptest init' even though the run was correctly bound via the root argument (root_source=call), which is contradictory noise.
- toon-rust: The panoptest.toml schema is not documented anywhere I could read: [suites.<name>] and [[suite]] were both rejected with parse errors before [suite.<name>] worked, and the error only lists expected top-level field names, not the table layout.
- toon-rust: A missing git submodule (spec/) surfaced only as verdict kind=instrument_error with reason=unparseable_output; the real cause (a panic from the spec_fixtures test binary listing itself) was buried in stderr and had to be dug out with get_output.
- toon-rust: The MCP server threw 'unreachable after N consecutive failures' cooldowns on calls that were actually just my own invalid-config rejections, forcing sleeps before the next legitimate start_run.
- purrcrypt: The panoptest.toml schema uses a map form [suite.<name>] rather than [[suite]] array-of-tables, and the error 'invalid type: sequence, expected a map' gave no hint of the expected shape, costing two config-fix iterations.
- purrcrypt: After three failed start_run calls the MCP server marked panoptest unreachable with a ~56s auto-retry cooldown, blocking an immediate retry even though the third attempt had a corrected config.
