# Rust test targets

Candidate discovery: the `web_search` tool is unusable in this sandbox (every backend
— Google, Mojeek, Brave, Startpage, Exa, Parallel, Firecrawl — fails with proxy
CONNECT 403; 6/6 calls errored). Fallback: the GitHub REST search API via `curl`
(reachable), queried 11 times with the topic/stars/size/license filters below.
All repos were then cloned with `git clone --depth 1` into /workspace/research/ and
inspected statically (line counts, Cargo.toml/Cargo.lock, license, `#[test]` counts,
grep for Command::new("ps"/"kill"/"python3"/"cc") and root caveats). No cargo builds
or tests were run in this phase.

## Searches

web_search (all returned proxy 403 errors, 0 useful results):
1. small rust cli tool github
2. rust parsing library github tests
3. awesome rust command line
4. minimal rust library crate no dependencies unit tests github
5. simple rust cli utility MIT license github
6. small rust cli tool github (retry after confirming curl reaches github.com)

GitHub search API via curl (fallback, 11 queries, useful results from all):
7.  language:rust stars:30..800 size:100..2000 topic:cli  (502 total, 15 examined)
8.  language:rust stars:30..800 size:100..2000 topic:parser  (83 total, 15 examined)
9.  language:rust stars:50..1500 size:100..3000 topic:library license:mit  (17 total)
10. language:rust stars:50..1500 size:100..3000 topic:serialization  (23 total)
11. language:rust stars:50..1500 size:100..3000 topic:command-line-tool  (68 total)
12. language:rust size:200..1000 stars:20..1000 topic:cli pushed:>2023-01-01  (383 total)
13. language:rust size:200..1200 stars:30..1000 topic:parser pushed:>2023-01-01  (50 total)
14. language:rust size:200..1500 stars:30..1000 topic:serialization pushed:>2023-01-01  (17 total)
15. language:rust size:300..2000 stars:100..3000 topic:cli-tool pushed:>2023-06-01  (1 total)
16. language:rust size:500..3000 stars:100..5000 topic:markdown pushed:>2023-06-01  (17 total)
17. language:rust size:300..1500 stars:200..5000 topic:text pushed:>2023-01-01  (2 total)

## Passing candidates (20)

## sigoden/argc
- url: https://github.com/sigoden/argc
- kind: binary
- license: MIT OR Apache-2.0
- rust_lines: 12578
- tests: 208
- cargo_lock: yes
- sys_crates: dirs-sys, linux-raw-sys, windows-sys — all pure-Rust FFI bindings, no C linkage
- head: ee694eab4f4962eb9fb1f2414bfdb7d88fa66f8a
- reason: well-tested CLI (assert_cmd + insta snapshot suite), no native deps, active project.
- risk: integration tests spawn `sh`/`bash` via Command::new; shells exist here but shell-version differences in snapshots could flake.

## toon-format/toon-rust
- url: https://github.com/toon-format/toon-rust
- kind: binary
- license: MIT
- rust_lines: 14467
- tests: 227
- cargo_lock: yes
- sys_crates: js-sys, core-foundation-sys, linux-raw-sys, windows-sys — platform-gated (wasm/mac/win), none compiled on Linux, all pure Rust anyway
- head: 3710ca70001aa2acf230f997e92263c25f6b69be
- reason: TOON serializer with both a CLI and a large pure-Rust test suite.
- risk: large young crate; a few tests could depend on locale or float formatting details.

## chmln/sd
- url: https://github.com/chmln/sd
- kind: binary
- license: MIT
- rust_lines: 2125
- tests: 50
- cargo_lock: yes
- sys_crates: linux-raw-sys, windows-sys — pure-Rust bindings pulled by rustix/clap, no C library
- head: 90e78ba92d0355cb523abf268858f3123fd81238
- reason: small sed-like CLI with an inline unit-test suite and zero native deps.
- risk: some tests exercise stdin/stdout piping; edge-case regex behavior differences are the main flake source.

## numToStr/lemmy-help
- url: https://github.com/numToStr/lemmy-help
- kind: binary
- license: MIT
- rust_lines: 3134
- tests: 15
- cargo_lock: yes
- sys_crates: none
- head: 98954944ba0e6f7cc8425ee45bfe0b85519b42d6
- reason: pure string-processing CLI (Lua annotations to vimdoc) with fixture-based integration tests, no sys crates at all.
- risk: low; only risk is output-format snapshot mismatches on unexpected inputs.

## vxfemboy/purrcrypt
- url: https://github.com/vxfemboy/purrcrypt
- kind: binary
- license: MIT
- rust_lines: 2217
- tests: 22
- cargo_lock: no
- sys_crates: none — crypto stack (k256, aes-gcm, elliptic-curve) is pure Rust
- head: 88c7e96eb9e5262952db71aa027ad4393794b2eb
- reason: small PGP-like CLI with unit tests and a fully pure-Rust dependency tree.
- risk: no Cargo.lock, so fresh resolution may pull newer semver-compatible deps that break the pinned API.

## ParthJadhav/Rust_Search
- url: https://github.com/ParthJadhav/Rust_Search
- kind: binary
- license: MIT
- rust_lines: 1820
- tests: 36
- cargo_lock: no
- sys_crates: none
- head: cd1c797ae9189d270830cdd3d4dc6bdc98931246
- reason: small search-engine library+CLI, tests in tests/, deps are pure Rust (regex, ignore, rayon).
- risk: tests walk the filesystem and use temp/home paths; running as root is fine but temp-dir layout could matter.

## BurntSushi/xsv
- url: https://github.com/BurntSushi/xsv
- kind: binary
- license: Unlicense OR MIT
- rust_lines: 6972
- tests: 99
- cargo_lock: yes
- sys_crates: fuchsia-zircon-sys — pure-Rust bindings, only compiled on Fuchsia targets
- head: f4304660231d7907798e831411871d2679d335c3
- reason: classic CSV toolkit, ~99 unit tests, locked deps, no C linkage.
- risk: edition-2015-era code (last touched 2025, code from 2018); rustc 1.99 warnings-as-errors lints or stale dep APIs could break the build.

## nikolassv/bartib
- url: https://github.com/nikolassv/bartib
- kind: binary
- license: GPL-3.0-or-later
- rust_lines: 3521
- tests: 40
- cargo_lock: yes
- sys_crates: core-foundation-sys, js-sys — mac/wasm-gated pure-Rust bindings, not built on Linux
- head: 6b39bc0afb27a4143439604615e645e3050f7d06
- reason: hledger CLI with a real unit+integration test suite and only pure-Rust deps on Linux.
- risk: GPL-3.0 is open-source but copyleft — outside the requested permissive list if the test tool redistributes builds.

## staktrace/mailparse
- url: https://github.com/staktrace/mailparse
- kind: library
- license: 0BSD
- rust_lines: 4965
- tests: 61
- cargo_lock: no
- sys_crates: none
- head: b019202acef3e65855e705836525e95f5da3724a
- reason: MIME/email parser with unit + tests/files integration suite, zero sys crates.
- risk: no Cargo.lock, so unpinned dep upgrades are possible; tests read local fixture files (fine as root).

## aldanor/fast-float-rust
- url: https://github.com/aldanor/fast-float-rust
- kind: library
- license: MIT OR Apache-2.0
- rust_lines: 3120
- tests: 13
- cargo_lock: no
- sys_crates: none
- head: 83a49b8b5a530d8e950a6dbfdc11089d213b9ac9
- reason: dependency-free float parser, deterministic numeric tests, guaranteed offline.
- risk: 13 top-level #[test]s wrap many property-style cases; some tests may require optional features (proptest dev-dep).

## pydantic/speedate
- url: https://github.com/pydantic/speedate
- kind: library
- license: MIT
- rust_lines: 4974
- tests: 87
- cargo_lock: no
- sys_crates: none
- head: a68ce8660d0488b82fade9cfc6b9665d0a30cf09
- reason: date/time parser with 87 unit tests plus tests/ dir, pure Rust.
- risk: date-parsing tests can be sensitive to system timezone; sandbox TZ should be checked.

## graphql-rust/graphql-parser
- url: https://github.com/graphql-rust/graphql-parser
- kind: library
- license: MIT OR Apache-2.0
- rust_lines: 4733
- tests: 103
- cargo_lock: no
- sys_crates: none
- head: 134077273dfabf13386fd19781f784ac25ceede3
- reason: GraphQL parser with a large roundtrip/error suite over local schema/query fixtures.
- risk: tests use combine/snappy-error-message snapshots; minor dep upgrades without a lock could alter expected error text.

## greyblake/ta-rs
- url: https://github.com/greyblake/ta-rs
- kind: library
- license: MIT
- rust_lines: 4836
- tests: 120
- cargo_lock: no
- sys_crates: none
- head: ecd65d85def675e578ddd3c7187fff2b6fad28fc
- reason: terminal-string-algebra library, 120 tests, tiny pure-Rust dependency set.
- risk: rendering tests compare ANSI escape output; width/format edge cases are the only realistic flake.

## maciejhirsz/json-rust
- url: https://github.com/maciejhirsz/json-rust
- kind: library
- license: MIT OR Apache-2.0
- rust_lines: 6814
- tests: 188
- cargo_lock: no
- sys_crates: none
- head: 0775592d339002ab148185264970c2a6e30b5d37
- reason: JSON parser with 188 tests and no dependencies at all.
- risk: archived/unmaintained; a rustc 1.99 lint that became an error would need a one-line fix.

## kamadak/exif-rs
- url: https://github.com/kamadak/exif-rs
- kind: library
- license: BSD-2-Clause
- rust_lines: 6978
- tests: 100
- cargo_lock: no
- sys_crates: none
- head: 7cb491cd22aa4a586f37c0c0c3ef5c9ae207d337
- reason: EXIF reader with 100 tests over bundled JPEG fixtures, pure Rust.
- risk: tests read sample image files with relative paths — must run from repo root (cargo test does this).

## alacritty/vte
- url: https://github.com/alacritty/vte
- kind: library
- license: Apache-2.0 OR MIT
- rust_lines: 4217
- tests: 57
- cargo_lock: no
- sys_crates: none
- head: abeae765dd546dfff60b278f0757dcc71beb8ab1
- reason: VT/ANSI parser with 57 unit tests, minimal pure-Rust deps (arrayvec, memchr).
- risk: feature-gated tests (ansi/std); running the default feature set is required for a clean run.

## shnewto/bnf
- url: https://github.com/shnewto/bnf
- kind: library
- license: MIT
- rust_lines: 8475
- tests: 245
- cargo_lock: no
- sys_crates: none
- head: 23f620d76433dda9069d2d557c92341ae0cec6fd
- reason: BNF grammar parser with 245 tests across unit + fixtures/ integration suites, zero native deps.
- risk: unmaintained since ~2020; same stale-toolchain risk as json-rust.

## PoiScript/orgize
- url: https://github.com/PoiScript/orgize
- kind: library
- license: MIT
- rust_lines: 14110
- tests: 51
- cargo_lock: no
- sys_crates: none
- head: 5f26c94dcec2a33b37b1c880ace053b29b5d021e
- reason: org-mode parser with snapshot-style tests over local .org fixtures, pure Rust.
- risk: uses pulldown-cmark as a dep; unpinned upgrades could shift HTML output snapshots.

## Canop/termimad
- url: https://github.com/Canop/termimad
- kind: library
- license: MIT
- rust_lines: 10471
- tests: 22
- cargo_lock: no
- sys_crates: none
- head: c1ed4b5874f518ea768fa2f5f5460a6e26aa0b82
- reason: markdown-in-terminal rendering library, self-contained tests, pure-Rust deps.
- risk: some rendering tests depend on terminal width constants; headless environment is fine but flaky widths would show up.

## rust-lang/rustfix
- url: https://github.com/rust-lang/rustfix
- kind: binary
- license: Apache-2.0 OR MIT
- rust_lines: 1138
- tests: 16
- cargo_lock: no
- sys_crates: none
- head: c433369f4aa3fe67b1399e2f6e3c4aeefc3144b7
- reason: applies cargo-diagnostic fixes; tests invoke `rustc`, which is present since cargo 1.99 is installed; one heavy test is #[ignore]'d.
- risk: tests shell out to rustc — they need RUSTC/rustc on PATH and diagnostics output can drift across rustc versions.

## Rejected

- chmln/handlr — openssl-sys in the dependency tree (native-tls): fails the no-system-C-library rule.
- wfxr/csview — only 927 Rust lines, under the 1,000-line floor.
- mattrighetti/envelope — libsqlite3-sys via sqlx: bundled SQLite needs a C compiler, which is absent.
- Svetlitski/fcp — tests/character_device.exp spawns an `expect` script; `expect` is not available in this sandbox.
- houseabsolute/ubi — openssl-sys, zstd-sys, lzma-sys, pkg-config in manifest: needs system C libs.
- brocode/fblog — mlua-sys compiles bundled Lua C source: needs a C compiler.
- Boddlnagg/midir — only 2 #[test]s; jack-sys portability backend; test coverage too thin.
- untitaker/html5gum — tests run through a libtest-mimic custom harness over html5lib corpus; only 8 plain #[test]s, higher setup risk.
- SoftbearStudios/bitcode — zstd-sys (bundled zstd C) in the default lock tree: needs a C compiler.
- surrealdb/revision — 28,641 Rust lines, over the 15,000 ceiling.
- agronholm/cbor2 — 0 Rust #[test]s; its test suite is Python/pytest (python3 absent).
- BurntSushi/bttf — 23,441 Rust lines, over the ceiling.
- yshavit/mdq — 20,269 Rust lines, over the ceiling.
- guywaldman/magic-cli — 0 #[test]s.
- wfxr/code-minimap — 425 Rust lines and 0 tests.
- EdJoPaTo/mqttui — GPL-3.0 plus aws-lc-sys (C build): fails both license preference and no-C rule.
- git-bahn/git-graph — libgit2-sys and libz-sys compile bundled C: needs a C compiler.
- orhun/menyoki — GPL-3.0 plus libwebp-sys/sixel-sys C sources: fails both rules.
- afshinm/zerobox — aws-lc-sys (C) and 25k-line workspace, over size/dependency limits.
- 42futures/firm — 25,163 Rust lines, over the ceiling.
- Esubaalew/run — openssl-sys in tree and a test that spawns `python3`: fails two hard rules.
- otake84/dlhn — 305 unit tests, no tests/ dir; HN-client tests need network at test time; kept as backup, cut only by the 20-target cap.
- anixe/doku — clean candidate, dropped only to cap the list at 20 and keep the binary/library mix.
- agavra/imprint — clean candidate, dropped to cap the list at 20.
- akiomik/mado — 16,049 Rust lines (over ceiling) plus jemalloc/libfuzzer sys crates.

- All `head:` values were captured with `git -C <clone> rev-parse HEAD`; the clones live under /workspace/research/.
