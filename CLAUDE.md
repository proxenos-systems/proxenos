# Project Solenoid — agent guide

This file is loaded automatically into every agent session in this repo.
It captures the operational rules and the current state of work; the
authoritative specs live in `README.md` and `docs/phase-*.md`. Read those
before making non-trivial changes.

## Status (snapshot — `git log --oneline` is authoritative)

**Phase 1 complete.** All eight milestones shipped; ready for Phase 2
(capability system).

- 1.1 workspace skeleton, 1.2 ID newtypes, 1.3a SQLite store + migration
  0001, 1.3b hash-chained audit log + migration 0002, 1.4 identity store
  + AuditPayload registry, 1.5 IPC transport + peer credential
  verification (UDS `Listener`/`Connection`, `SO_PEERCRED` on Linux,
  `getpeereid` on macOS, `macos-14` CI lane), 1.6 daemon entry point +
  `solenoid-kernel` per-connection dispatch (Kernel wires identity +
  audit, `handle_connection` runs OpenSession → request loop →
  CloseSession, SIGTERM/SIGINT graceful drain, six APPEND-ONLY wire
  error codes locked in), 1.7 test client + E2E (`solenoid-test-client`
  CLI with `open-session` / `get-identity` / `query-audit` subcommands
  emitting JSON; subprocess-driven daemon e2e walks the lifecycle,
  signals SIGTERM, and re-verifies the audit chain post-shutdown), 1.8
  docs pass (every library crate denies `missing_docs` and is clean;
  per-crate READMEs added for `solenoid-daemon` and `solenoid-identity`;
  `docs/architecture/identity.md` covers the identity model end-to-end;
  top-level README cross-references stubbed).

Each commit's body documents the milestone, tests added, and any
deviations from the PRD with rationale. `git show <sha>` is verbose by
design.

## Prerequisites

- Rust toolchain pinned in `rust-toolchain.toml` (currently `stable`).
  Workspace MSRV is **1.85** (the edition-2024 floor).
- `protoc` on `PATH`:
  - macOS: `brew install protobuf`
  - Fedora Atomic / Aurora: `brew install protobuf` (avoids
    `rpm-ostree`'s reboot)
  - Fedora: `dnf install protobuf-compiler`
  - Debian / Ubuntu: `apt install protobuf-compiler`
- `cargo build --workspace` should pass with zero further setup.

## Acceptance gate

Every commit must leave all four green:

```
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace
```

CI in `.github/workflows/ci.yml` enforces this on `ubuntu-latest` and
`macos-14`. WSL2 coverage is deferred to a later phase (no Phase 1
work depends on it).

## Normative invariants

These cannot be quietly changed. If a normative spec looks wrong, stop
and ask before changing it.

- SQL schemas, Rust public type signatures, and `.proto` definitions in
  `docs/phase-*.md` are **normative**. Implementation details (helper
  types, error-conversion traits, internal module shape) are at the
  agent's discretion.
- Migrations under `crates/solenoid-store/migrations/` are
  **append-only**. Never edit a committed migration. Add a new one.
- The hash format in `crates/solenoid-audit/src/hash.rs` is
  **permanent**. The doc comment above `compute_entry_hash` is the sole
  source of truth for the byte layout. If a new format is ever needed,
  introduce an `audit_entries_v2` table — never modify this function.
- `solenoid_audit::GENESIS_HASH` and the hex literal in migration 0002
  (`X'1b6b...c98b'`) must stay in lockstep. The unit test
  `genesis_hash_matches_computation` enforces it at build time; the
  startup check in `SqliteAuditLog::open` panics on mismatch.
- Every `// AUDITED: kind = "..."` marker in
  `proto/audit_events.proto` must have a matching `AuditPayload` impl
  in `solenoid-audit`, and vice versa. The test
  `proto_audited_markers_match_registered_kinds` enforces it.
- IPC error code strings (in `solenoid_proto::ipc::Error.code`) are
  **append-only** — never rename one after it ships.
- `auth_methods.parameters` is canonical JSON serialized from a
  `BTreeMap<&str, &str>` for byte-stable `UNIQUE(kind, parameters)`
  matching. Don't change the producer.

## Workflow conventions

- For any new milestone or non-trivial change, **propose a plan first**
  and wait for explicit greenlight before writing code. The plan should
  call out: scope, normative specs touched, dep additions, decisions
  worth vetoing, and the acceptance criteria you'll verify against.
- After implementation, run the acceptance gate locally. Don't claim a
  commit is ready unless all four checks are green.
- **Show the commit message for review before running `git commit`.**
  Commit bodies are deliberately verbose: what changed, what tests
  cover it, what deps were added, and any noted deviations.
- One commit per logical unit of work. The Phase 1 history is a good
  template; the only multi-commit milestone so far (1.3) was split
  because the hash-chain piece is uniquely load-bearing.

## Code conventions

- **No premature abstraction.** No traits before a second implementer;
  no generic parameters before a second call site; no helper functions
  before a second user. Three similar lines beats a one-off macro.
- Comments explain *why*, not *what*. Names should carry the *what*.
- Flag new deps before adding. Already-registered deps in
  `[workspace.dependencies]` are fine to wire into a new crate via
  `workspace = true`.
- `unsafe` is disallowed outside the three crates the README enumerates;
  none currently use it.
- `time` crate (not `chrono`). Format as RFC 3339 with the `Z` suffix
  via `OffsetDateTime::now_utc().format(&Rfc3339)`. The audit hash and
  the `audit_entries.timestamp` column commit to the exact same byte
  string.

## Tooling notes

- **sqlx is configured without the compile-time query macros**
  (`query!` / `query_as!` would require `DATABASE_URL` at build time).
  Use the runtime API (`sqlx::query`, `sqlx::query_as`,
  `sqlx::QueryBuilder`). The `sqlx::migrate!` macro IS used and works
  without a live database — it reads the migrations directory at
  compile time.
- `Store::open` (in `solenoid-store`) is the only path that takes a
  Sqlite lock and runs migrations. Tests in any crate use `Store::open`
  via a `tempfile::TempDir`.
- `SqliteAuditLog::open` does the genesis-hash startup check; never
  bypass it by constructing the struct directly.
- **Property tests** (proptest) live in `crates/<name>/tests/*_proptest.rs`
  and run as integration tests on every `cargo test`. They are
  property/stress tests, not unit tests — each PR run samples a
  randomized input space rather than re-running fixed cases. To
  preserve reproducibility:
  - Default case count is set in code (`ProptestConfig::cases`) so PR
    runs sample a known-size space. The currently-shipping default
    is 1024 cases (in `solenoid-capabilities/tests/attenuation_proptest.rs`).
  - On failure, proptest writes a `proptest-regressions/<test>.txt`
    file with the failing seed; commit it. Future runs replay the
    seed deterministically, turning a one-time finding into a
    permanent regression test.
  - The `PROPTEST_CASES` env var overrides the default; the planned
    nightly CI lane runs with `PROPTEST_CASES=10000`.
  - Deterministic table-driven cases for the same code path live in
    sibling `*_table.rs` files. Both kinds of test should exist for
    any non-trivial invariant.

## Where to look

- `README.md` — project overview, crate layout, dep choices, MSRV.
- `docs/phase-1-identity-and-foundation.md` — Phase 1 PRD (closed,
  but still the spec the implementation matches).
- `docs/phase-{2,3,4}-*.md` — upcoming phases; referenced for
  forward-declared types and schema columns.
- `docs/architecture/identity.md` — cross-crate identity architecture
  (peer-cred verification, schema, session lifecycle, audit events,
  v2 forward-compat plan).
- `crates/solenoid-daemon/README.md`,
  `crates/solenoid-identity/README.md` — per-crate usage docs.
- `git log --oneline` + `git show <sha>` — milestone progress and
  rationale.
