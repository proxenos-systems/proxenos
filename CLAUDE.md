# Project Proxenos — agent guide

This file is loaded automatically into every agent session in this repo.
It captures the operational rules and the current state of work; the
authoritative specs live in `README.md`, `docs/foundation/phase-*-*.md`
(substrate), `docs/architecture/principles.md` and
`docs/architecture/amendments/` (design-level), `docs/decisions/` (ADRs),
and `docs/prds/v1.0/` (product PRDs). Read those before making
non-trivial changes.

## Status (snapshot — `git log --oneline` is authoritative)

**Phase 4.1–4.4 shipped.** Native-Linux sandbox backend ships:
create/destroy/supervise via `libcontainer = "=0.6.0"` over
cgroup v2 + user namespaces; allow-list seccomp profile;
landlock RO+RW path partitioning applied from the entrypoint;
pidfd-based supervisor with wall-clock enforcement and OOM
detection; control-channel handshake at IPC ClientFrame tag 50;
`exec_in`/`signal` over a length-prefixed prost protocol on the
bind-mounted daemon socket; credential injection via
`Broker::use_handle_from_sandbox` (post-handshake via
`CredentialEnv` control-channel frame as of
v1-prelim-housekeeping H.3 — the previously documented OCI env
zeroization gap is closed); static-pie musl entrypoint at 873 KB;
standalone seccomp-probe test fixture for runtime security-
boundary tests; PID-based orphan reconciliation at daemon
startup. New audit kinds: 9 sandbox.* (created, create_failed,
exec_started, exec_completed, exec_failed, signal_sent,
destroyed, unexpected_termination, orphan_reconciled — the last
extended to orphan-all restart survivors in 4.7),
bringing the registered total to **25** (was 16 at Phase 3
close). **Phase 3 closed** earlier (all twelve 3.1–3.12
milestones shipped: ten macOS-side, 3.11 Linux against KDE
`secretservicecompat`, 3.12 WSL against GNOME Keyring 46.1 +
KeePassXC 2.7.6). **Phase 4.5 (macOS AVF backend) and 4.7
(registry composition) shipped**: `SandboxRegistryImpl` composes
the host-OS native backend behind the `SandboxRegistry` trait
(kind dispatch — `Wasm`/`invoke_wasm` → `FeatureUnsupported`;
`KindMismatch`/`NotFound` exec/signal pre-check; `get`/`list`;
peer attribution), threaded onto the kernel as
`Kernel::sandbox_registry` ahead of its 4.8 IPC consumer. Startup
reconciliation now orphans ALL Linux daemon-restart survivors
(cgroup-scoped kill, never a raw `kill(pid)`), symmetric with the
macOS AVF backend. **A sandbox-session authority hardening
milestone (ADR 0007) then landed before 4.8**: each Linux sandbox
now reaches the daemon only over a per-sandbox,
control-channel-only listener the backend owns (the structural
analogue of the macOS per-VM vsock listener), so in-sandbox code
can no longer open a daemon session (D1) — the kernel's
`sandbox_supervisor` field + `control.rs` were retired with it.
`CapabilityIssue` issuance was confirmed an intentionally-unbounded
owner-admin primitive (D2); a strict delegation bound was
implemented and reverted as incompatible with scoped per-resource
minting (`CredentialUse`, `SandboxExec`) and unnecessary in v1
given D1. **Phase 4.8 (host-facing sandbox-management IPC RPCs)
shipped**: six RPCs at `proto/ipc.proto` oneof tags 40–45
(`SandboxCreate`/`Destroy`/`Signal`/`List`/`Get`/`Exec`), 46–49
reserved for the 4.6 WASM RPCs; `ExecCommandProto`/
`ExecutionReportProto` + codec for the exec `command_payload`/
`report_payload`; `map_sandbox_error_to_wire` (every `SandboxError`
onto the existing eight codes, none added); dispatch enforces
capability gating (create/destroy/signal → `SandboxLifecycle`; exec
→ a `SandboxExec` covering the target's name) AND ownership opacity
(another user's sandbox reads `not_found`); create authorizes BEFORE
the backend-availability guard. New owner template `SandboxLifecycle`
(session-bound, `introduced_in_version` 0.0.3) — owner
`capabilities_issued` is now **5** (`SandboxExec` stays unseeded,
minted per-sandbox via `IssueCapability`). 4.8's session-attribution
deliverable is superseded by D1 (no sandbox session to attribute).
`proxenos-test-client` gains a `sandbox` subcommand group; hermetic
e2e at `crates/proxenos-daemon/tests/sandbox_e2e.rs`. Remaining:
4.6 (WASM backend, deferred), 4.9 (full create→exec→destroy demo on
the privileged devbox), 4.10 (phase close).

Workspace version: **0.0.3** (bumped from 0.0.1 in 3.7a, stayed at
0.0.2 through Phase 4.5e close, bumped to 0.0.3 in
v1-prelim-housekeeping H.2 to mark the foundation/v1.0 boundary —
the AVF arc shipped and the next work is v1.0 product PRDs, ahead
of any 4.6+ close-out). Per CLAUDE.md "Versioning conventions".

- Phase 3 macOS-side (3.1–3.10): credential broker reachable
  end-to-end through IPC. New `proxenos-credentials` crate
  (broker, secret type with 4-arm `compile_fail` defense, store,
  backend trait + KeyringBackend + MemoryBackend, audit
  emission). New `proxenos-doctor` standalone CLI for keyring
  diagnostics + test-cruft cleanup. Migrations squashed into
  `0001_initial.sql` while pre-release; `capability_templates.
  introduced_in_version TEXT` replaces the dev-internal phase
  numbers. Audit registry grew from 9 to 16 kinds (3 credential.*
  + 4 handle.*). Seven new IPC RPCs at oneof tags 30–36.
  `CredentialManage` capability template added to the owner role
  at version 0.0.2. `Broker::reconcile()` runs at daemon boot to
  catch metadata-without-backend orphans. End-to-end test
  (`credentials_e2e.rs`) walks the full lifecycle through IPC
  against a real daemon subprocess with `--backend memory`.
  Multi-user isolation enforced at the dispatch layer.
  Documentation pass: `crates/proxenos-credentials/README.md`,
  `crates/proxenos-doctor/README.md`,
  `docs/architecture/credentials.md`,
  `docs/user/credentials-wsl.md`.

- Phase 3 platform validation (3.11 Linux, 3.12 WSL): both
  platform-validation milestones shipped. 3.11 walked Aurora
  (rpm-ostree, KDE Plasma 6) against `org.kde.secretservicecompat`
  and discovered the KDE shim is not binary-safe (high-bit bytes
  get U+FFFD-replaced via QString); the
  `binary_round_trip_handles_non_utf8_bytes` smoke now self-skips
  on non-binary-safe backends. 3.12 walked Ubuntu 24.04 in WSL2
  against both GNOME Keyring 46.1 (Path A, binary-safe) and
  KeePassXC 2.7.6 (Path B, **also not binary-safe** — same QString
  pattern as KDE). Of the three Secret Service implementations
  verified, only GNOME Keyring round-trips arbitrary bytes
  cleanly. The 3.12 commit body and `docs/architecture/credentials.md
  ## Verified on WSL` section catalog the doc fixes folded in:
  fixed `--unlock` + `--start` two-step recipe for fresh-WSL,
  removed `libsecret-1-dev` from prereqs, added `libsecret-tools`,
  fixed rc-script `pgrep -f` form, documented per-database
  KeePassXC settings, documented gnome-keyring-vs-keepassxc bus
  name conflict.

- Phase 1 (1.1–1.8): workspace skeleton, ID newtypes, SQLite store +
  migration 0001, hash-chained audit log + migration 0002, identity
  store + AuditPayload registry, IPC transport + peer-cred
  verification, daemon entry point + per-connection dispatch + six
  APPEND-ONLY wire error codes, test client + E2E, doc pass.
- 2.1 capability types + structural defense (new
  `proxenos-capabilities` crate, full `CapabilityGrant` enum +
  `Attenuable` lattice + helper types, `CapabilityCheckPass` with
  private constructor + `compile_fail` doctest enforcing it).
  2.2 attenuation property tests (proptest at 1024 cases default,
  10K via `PROPTEST_CASES`). 2.3 migration 0003 + internal store
  (capabilities + capability_templates tables, recursive-CTE
  cascade, prost-encoded grant payloads via
  `proto/capabilities.proto`; also added `proxenos-store/build.rs`
  to fix sqlx-migrate cache invalidation when adding new
  migrations). 2.4 `CapabilityEngine` impl + 5 audit payloads
  (capability.{issued,attenuated,revoked,checked,denied} appended
  to the lockstep registry). 2.5 template seeding (idempotent
  collision check, append-only across daemon versions). 2.6 engine
  wired into kernel + session-bound capability instantiation
  (Kernel struct gains `Arc<dyn CapabilityEngine>`;
  OpenSessionResponse adds `capabilities_issued` field; session
  open/close auto-instantiate/cascade-revoke). 2.7 IPC integration
  (5 new RPCs at oneof tags 20-24; QueryAudit now requires
  `SystemMetadata`; two new wire codes `permission_denied` and
  `revoked` join the existing six; `cap` subcommands in the test
  client). 2.8 capabilities E2E (full lifecycle through IPC
  including multi-user isolation; dispatch-layer denial path now
  emits its own `capability.denied` audit). 2.9 doc pass
  (`crates/proxenos-capabilities/README.md`,
  `docs/architecture/capabilities.md`).

Each commit's body documents the milestone, tests added, and any
deviations from the PRD with rationale. `git show <sha>` is verbose by
design.

## Release-engineering follow-ups (pre-1.0)

These are deliberate compromises taken during 0.0.x to keep dev
ergonomics smooth. Before a tagged release they need to be
revisited.

- **Memory backend gating**: `proxenos-daemon` currently links
  `proxenos-credentials` with `test-memory-backend` enabled, which
  means `--backend memory` is always usable in the daemon binary.
  Pre-1.0, we accept this for test-spawning convenience. Before
  release, split into a daemon-level `test-memory-backend` feature
  that flows through to proxenos-credentials, drop the unconditional
  `features = ["test-memory-backend"]` on the dep, and have
  `--backend memory` error out at runtime in release builds. See
  TODO comments in `crates/proxenos-daemon/Cargo.toml` and
  `crates/proxenos-daemon/src/main.rs` for the concrete steps.
- **macOS code-sign detection**: the daemon emits an unconditional
  "dev build keychain prompts may appear" advisory at startup
  (Phase 3.8). Detection of code-signing status from inside the
  binary is non-trivial; before release, replace this with an
  actual `codesign -dv` probe so signed builds don't emit a
  spurious warning.
- **`cargo-semver-checks` baseline**: the plan called for adding
  this as regression defense for the `Secret` type's
  no-Display/Serialize/PartialEq invariants. Pre-1.0 we deferred
  the install + CI-lane work — the four `compile_fail` doctests
  on `Secret` are doing the load-bearing work and they fire on
  every `cargo test` run, which is sufficient for now. Before
  release, install `cargo install cargo-semver-checks`, capture a
  baseline against the Phase 3 close commit, and add a CI lane on
  PRs touching `proxenos-credentials`. The compile_fail doctests
  stay as the primary defense; semver-checks is the
  belt-and-suspenders.

## Naming conventions

The project is **Proxenos** (Greek πρόξενος — citizen of one polis who
brokers for visitors from another). The metaphor encodes the platform's
structural commitment. See [`docs/naming.md`](docs/naming.md) for the
longer story; the rules an agent must apply:

- **`Proxenos`** — prose, headers, narrative. Title-case.
- **`proxenos`** — code identifiers, paths, crate names; lower-case.
- **`PROXENOS_`** — environment-variable prefix.
- **`proxd`** — daemon binary specifically (Unix-daemon convention).
  Also `proxd-*` for daemon-bootstrap helpers (e.g.
  `/sbin/proxd-init`).
- **`proxenos-*`** — every workspace crate; all other binaries
  (`proxenos-test-client`, `proxenos-doctor`,
  `proxenos-agent-entrypoint`); in-guest system components the daemon
  launches (e.g. `/sbin/proxenos-agent-entrypoint`).
- **`πρόξενος`** — acceptable in doc flavor; not in normative spec
  text.
- NOT `Proxenus` / `Proxeny` / `Proxenia` / `Proxen`. The spelling is
  fixed.

The project was renamed from `project-solenoid` to `proxenos` on
2026-05-24 between v1.0/phase-3 M.2 and M.3. Old commits and
pre-rename audit-log entries still reference `solenoid-*`; those are
historical and intentionally not rewritten. New code, new audit
entries, and new documentation use the names above.

## Versioning conventions

- `[workspace.package].version` bumps once per **phase close**
  (semver minor for now, while pre-1.0). `0.0.1` → `0.0.2` for Phase
  3. `0.0.2` → `0.0.3` in `v1-prelim-housekeeping` to mark the
  foundation/v1.0 boundary; subsequent v1.0 phase work ships under
  `0.0.3` until the next deliberate bump. Cargo treats this as the
  version of every workspace crate that uses `version.workspace = true`.
- `capability_templates.introduced_in_version` records the workspace
  version at which a template was first defined in code. Pre-0.0.2
  templates (the Phase 1+2 set) carry `"0.0.1"` retroactively.
  Templates added in 0.0.2 carry `"0.0.2"`. Future v1.0 phase
  templates will carry `"0.0.3"` (or whatever workspace version is
  current at first seed). Forensic-only column — nothing branches on
  it at runtime.
- Migration files were squashed into `0001_initial.sql` at the 0.0.1
  → 0.0.2 boundary while still pre-release. The append-only
  invariant resets there: future schema changes ship as new
  migrations on top of `0001_initial.sql`.

## Prerequisites

- Rust toolchain pinned in `rust-toolchain.toml` (currently `stable`).
  Workspace MSRV is **1.85** (the edition-2024 floor).
- `protoc` on `PATH`:
  - macOS: `brew install protobuf`
  - Fedora Atomic / Aurora: `brew install protobuf` (avoids
    `rpm-ostree`'s reboot)
  - Fedora: `dnf install protobuf-compiler`
  - Debian / Ubuntu: `apt install protobuf-compiler`
- **System Z3** (`libz3`) for `proxenos-prover`, which links the system
  solver (the `z3` crate's `bundled` feature is deliberately *not*
  enabled). This is a considered exception to "zero further setup",
  parallel to `protoc`:
  - macOS: `brew install z3`
  - Fedora Atomic / Aurora: `brew install z3`
  - Fedora: `dnf install z3-devel`
  - Debian / Ubuntu: `apt install libz3-dev`
- `cargo build --workspace` should pass with the two system packages
  above (`protoc`, `libz3`) and no further setup.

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
- Migrations under `crates/proxenos-store/migrations/` are
  **append-only**. Never edit a committed migration. Add a new one.
- The hash format in `crates/proxenos-audit/src/hash.rs` is
  **permanent**. The doc comment above `compute_entry_hash` is the sole
  source of truth for the byte layout. If a new format is ever needed,
  introduce an `audit_entries_v2` table — never modify this function.
- `proxenos_audit::GENESIS_HASH` and the hex literal in migration 0002
  (`X'1b6b...c98b'`) must stay in lockstep. The unit test
  `genesis_hash_matches_computation` enforces it at build time; the
  startup check in `SqliteAuditLog::open` panics on mismatch.
- Every `// AUDITED: kind = "..."` marker in
  `proto/audit_events.proto` must have a matching `AuditPayload` impl
  in `proxenos-audit`, and vice versa. The test
  `proto_audited_markers_match_registered_kinds` enforces it.
- IPC error code strings (in `proxenos_proto::ipc::Error.code`) are
  **append-only** — never rename one after it ships. The current set
  is eight strings: `unauthenticated`, `bad_request`,
  `session_expired`, `not_found`, `unavailable`, `internal`
  (Phase 1) plus `permission_denied`, `revoked` (Phase 2).
- `auth_methods.parameters` is canonical JSON serialized from a
  `BTreeMap<&str, &str>` for byte-stable `UNIQUE(kind, parameters)`
  matching. Don't change the producer.
- **`CapabilityCheckPass` has no public constructor.** The fields
  are `pub(crate)`. No `pub fn new`, no `From` impl, no
  `#[derive(Default)]` ever. The only constructor lives inside
  `CapabilityEngineImpl::check`. A `compile_fail` doctest on the
  type catches the most common regression (E0451 when an external
  struct literal is attempted). Reviewers must reject any PR that
  adds a public constructor or a `From` impl — the structural
  defense is the only guarantee the type provides.
- **No daemon code path assumes a specific harness is the caller.**
  Per `docs/architecture/amendments/04-platform-for-harnesses.md`
  (Principle 17, extended by Amendment 06), the daemon serves any
  caller that speaks the OpenAI-compatible protocol correctly.
  Harness-specific behavior — if any is ever needed — lives in
  optional adapter shims, not in the request-handling path. The
  recipe data model (v1.0/phase-4) captures per-harness
  configuration declaratively; runtime dispatch stays
  harness-neutral. `match recipe_id { ... }` in the routing
  engine, the credential broker, or the audit attribution code is
  a structural violation, not a special case.
- **`CapabilityGrant` proto encoding is stable from Phase 2.** Tag
  numbers in `oneof variant` (in `proto/capabilities.proto`) are
  append-only forever; later phases extend the enum and add
  variants but never renumber. Same rule for the wire-side
  `oneof body` slots in `proto/ipc.proto` — the Phase 2 RPCs
  occupy tags 20–24 permanently. Phase 3 credential RPCs occupy
  30–36; **Phase 4.8 sandbox-management RPCs occupy 40–45**
  (`SandboxCreate`=40, `Destroy`=41, `Signal`=42, `List`=43,
  `Get`=44, `Exec`=45); **tags 46–49 are RESERVED for the 4.6 WASM
  RPCs** (`WasmModuleLoad`/`Unload`/`List`, `WasmInvoke`) and must
  not be reused for anything else. The `ExecCommandProto` /
  `ExecutionReportProto` tags in `proto/sandbox.proto` are likewise
  append-only.
- **`grant_kind_str` and `binding_kind_str` discriminants are
  append-only** — they appear in row data
  (`capabilities.grant_kind`, `capability_templates.binding_kind`)
  and in audit payload BLOBs that consumers may pattern-match.
- **Capability templates are append-only across daemon versions.**
  The seeder (`CapabilityEngineImpl::seed_default_templates`)
  inserts only when no row matches `(role_id, grant_kind,
  binding_kind, encoded grant_payload)`; it never updates or
  deletes. A future daemon writing into the same database leaves
  older rows alone, and an older daemon leaves newer rows alone.
  The owner-role set grew to **6** templates at 4.8 (added
  `SandboxLifecycle`, session-bound, `introduced_in_version` 0.0.3);
  5 are session-bound, so a fresh owner session's
  `capabilities_issued` is **5**. `SandboxExec` is deliberately NOT
  seeded — like `CredentialUse`, it is minted per-resource via
  `IssueCapability`.
- **The capability framework is the architectural keystone.** Per
  `docs/architecture/amendments/05-capability-framework-as-foundation.md`
  (Principle 16), every consequential operation in the daemon must
  be mediated by an unforgeable, attenuable, audit-attributed
  capability. Adding a new operation without a capability check is
  a structural violation, not a missing feature. New PRDs that add
  consequential operations must specify the capability grant that
  gates them.
- **The `Attenuable` partial order is canonical.** Reflexivity
  and transitivity are proptest-verified per grant kind;
  cross-variant pairs are never comparable. Any change to the
  match arms requires updated property tests AND the table-driven
  unit tests in lockstep.
- **`CapabilityIssue` issuance is intentionally UNBOUNDED in v1
  (ADR 0007 D2); it is an owner-admin primitive.** The IPC
  `IssueCapability` RPC (and `CapabilityEngineImpl::issue`) mints a
  fresh ROOT capability carrying any grant, with NO check that the
  issuer holds subsuming authority — by design, because that is how
  *scoped, per-resource* capabilities the issuer does not hold are
  created (the credential broker mints a `CredentialUse` per handle;
  4.8 mints a `SandboxExec` per sandbox). Do NOT add a delegation
  bound to the wire RPC in v1: it breaks those flows (a strict "issue
  only ⊑ what you hold" check was implemented and reverted — the owner
  holds `CredentialManage`/`SandboxLifecycle`, not
  `CredentialUse`/`SandboxExec`). v1 safety rests on `CapabilityIssue`
  being seeded owner-only and on the per-sandbox control-channel-only
  listener (D1) preventing sandboxes from opening a session, so the
  only holder is the host owner = trust root. Bounding issue-authority
  for v2/v3 non-root principals (fleet peers, sub-agents) is a real
  delegation-model problem, deferred to
  `docs/future/0006-issuance-authority-bounding.md`. (`attenuate` IS
  bounded — child `≤` parent — and stays so.)
- Every `// AUDITED:` marker added to `proto/audit_events.proto`
  must have a matching `AuditPayload` impl in `proxenos-audit`,
  and the `proto_audited_markers_match_registered_kinds` test
  enforces this. Phase 2 added five new kinds
  (`capability.issued`, `capability.attenuated`,
  `capability.revoked`, `capability.checked`, `capability.denied`)
  bringing the total to nine; the `reason` strings used in
  `capability.denied` payloads (`not_found`, `revoked`, `expired`,
  `binding_mismatch`, `grant_exceeded`, `not_held`) are also
  append-only. Phase 3 added seven more
  (`credential.{enrolled,rotated,revoked}` and
  `handle.{issued,revoked,used,use_denied}`) bringing the total
  to **sixteen**; the `reason` strings used in
  `handle.use_denied` payloads (`not_found`, `expired`, `revoked`,
  `binding_mismatch`, `operation_not_permitted`,
  `use_limit_exceeded`, `authorizing_capability_invalid`,
  `credential_revoked`, `credential_not_found`, `internal`) are
  also append-only.
- **Every consequential audit event carries a requestor.** Per
  `docs/architecture/amendments/03-fleet-product-v1.md`
  (Principle 14), no code path produces a consequential audit
  event without recording who the immediate requestor was. v1.0
  supports `Session` and `Kernel` requestor kinds; the
  `Requestor` enum is `#[non_exhaustive]` so v2.0's `FleetPeer`
  and v3+'s `Task` / `Sandbox` variants can be added without
  breakage. The IPC, broker, and (forthcoming) routing surfaces
  must all accept and propagate `Requestor` as a non-optional
  parameter.
- **`Secret` has no `Display`, `Serialize`, `PartialEq`, or
  public field access.** Four independent `compile_fail` doctests
  in `proxenos-credentials/src/secret.rs` enforce this at compile
  time. The inner `Zeroizing<Vec<u8>>` is private; `Debug`
  redacts as `Secret(<redacted, N bytes>)`. Reviewers must
  reject any PR that adds a leaking trait impl or makes the
  field public.
- **Inbound IPC `bytes` fields carrying secret material are
  zeroized at the dispatch boundary.** The prost-generated
  `Vec<u8>` type has no allocator hook; `EnrollCredentialRequest.
  secret` and `RotateCredentialRequest.new_secret` are *moved*
  via `std::mem::take` into `Zeroizing<Vec<u8>>` immediately
  after decode in `proxenos-kernel/src/dispatch.rs`. Reversing
  this discipline silently leaves secret bytes in process memory
  for as long as the prost buffer survives.
- **Backend-first ordering for `enroll`/`rotate`.** The backend
  write happens before the metadata insert/update. If metadata
  fails after a successful backend write, the broker attempts a
  compensating backend delete; if that also fails, startup
  reconciliation cleans up the orphan. Reversing this order
  creates a window where metadata says a credential exists but
  the backend has no entry — exactly the orphan that
  reconciliation has to clean up.
- **`use_handle` re-validates `authorizing_capability` on every
  call.** Catches post-issuance revocation/expiry/attenuation of
  the underlying `CredentialUse` capability. The validation order
  (load handle → binding check → operation check → engine.check
  on the cap → atomic increment → backend get) is load-bearing.
- **Service-name segregation.** Production code uses keyring
  service name `"proxenos"`. The `#[ignore]`-gated test suite
  uses `"proxenos-test"`. `proxenos-doctor clean-test` operates
  only on `"proxenos-test"`. Both constants live in
  `proxenos-credentials/src/backend/keyring.rs` as
  `PRODUCTION_SERVICE` and `TEST_SERVICE`.
- **No new wire error codes in Phase 3.** The 8 strings remain
  unchanged: `unauthenticated`, `bad_request`, `session_expired`,
  `not_found`, `unavailable`, `internal`, `permission_denied`,
  `revoked`. Every `CredentialError` variant maps to one of these
  via `proxenos-kernel/src/dispatch.rs::map_credential_error_to_wire`.
- **Migrations were squashed into `0001_initial.sql` at the 0.0.1
  → 0.0.2 boundary.** Append-only invariant resets there. Future
  schema changes (Phase 4+) ship as new migrations on top of
  `0001_initial.sql`. Existing dev `state.db` files (only on the
  dev mac, no prod state existed pre-release) need to be wiped
  and re-created — daemons re-seed from scratch.
- **Tag 50 in `proto/ipc.proto::ClientFrame.body` is reserved
  permanently for `SandboxControlHello`.** Tag 50 in
  `ServerFrame.body` is reserved for `SandboxControlReady`. Both
  reservations survive deprecation: any deployed sandbox's
  entrypoint binary sends/expects tag 50 to handshake. Future
  variants extend additively elsewhere in the oneofs.
- **`proto/sandbox_control.proto::SandboxControlFrame.body`
  oneof tags are append-only forever.** Phase 4.4c-1 set:
  `entrypoint_hello = 1`, `entrypoint_ready = 2`,
  `exec_request = 3`, `exec_output = 4`, `exit_frame = 5`,
  `signal_request = 6`, `shutdown_request = 7`. Tags 8–11 are
  reserved for the Phase 5 syscall dispatcher
  (`syscall_request`, `syscall_response`, `syscall_cancel`,
  `syscall_progress`). v1-prelim-housekeeping H.3 added
  `credential_env = 12` (daemon → entrypoint; carries
  post-handshake credential-derived env vars; see the
  credential-zeroization invariant above). New variants extend
  the oneof with new tag numbers from 13+; never renumber.
- **The Proxenos seccomp profile is allow-list, not
  deny-list.** `default_action = SCMP_ACT_ERRNO(EPERM)`; only
  the syscalls in
  `crates/proxenos-sandbox/src/backend/seccomp.rs::allowed_syscalls()`
  are permitted. Adding a syscall to the allow-list is a
  security-sensitive change; reviewers must verify the addition
  does not enable any of the documented denied categories
  (kernel keyring, eBPF, namespace manipulation, debugger
  attachment, kernel-module loading, swap/reboot/kexec,
  mount-namespace manipulation, io_uring). Removing a syscall
  is always safe.
- **Proxenos's cgroup path is `/proxenos/<sandbox_id>`.** Set
  in `oci_spec::build_linux` as `linux.cgroups_path` (4.4b).
  Distinct from libcontainer's `:youki:<id>` default. The
  supervisor reads
  `/sys/fs/cgroup/proxenos/<id>/memory.events` to detect
  OOM-kill (4.4b decision tree).
- **`TerminationReason` inference is observation-based, NOT
  exit-code-based.** With libcontainer's `with_detach(true)`,
  the init pid is reparented away from the daemon, so
  `waitid(P_PIDFD)` returns `ECHILD`. The supervisor decides
  reason from {wall-clock-arm-fired, gate.destroy_owns_cleanup,
  cgroup oom_kill counter}; the `Killed { signal: <n> }`
  branch is unreachable for grandchild processes from the
  daemon's vantage. `SandboxUnexpectedTerminationPayload.exit_code`
  is the documented sentinel value `-1` (4.4b).
- **`SandboxControlHello.nonce` is never persisted to disk.**
  The daemon's `pending_nonces` table is in-memory only; a
  daemon restart forfeits any pending sandbox's nonce, and
  `reconcile_at_startup` cleans up the orphan on the next
  boot.
- **`reconcile_at_startup` orphans ALL Linux daemon-restart
  survivors (4.7 "orphan-all" policy).** A daemon restart leaves
  any surviving container with a dead control channel, no
  supervisor task, and no wall-clock enforcement, and v1 has no
  control-channel re-attach — so a survivor is unmanageable and is
  torn down rather than kept. Symmetric with the macOS AVF backend
  (VMs never outlive the daemon). Walks `sandboxes` rows where
  `terminated_at IS NULL AND kind = 'native_linux'`, parses
  `backend_handle` as a PID, and per row: init PID dead → clean
  state, reason `"pid_dead"`; init PID alive + `Container::load`
  ok → cgroup-scoped SIGKILL (`Container::kill(.., all = true)`) +
  `delete`, reason `"daemon_restart"`; init PID alive +
  `Container::load` fails (crash mid-create, or a recycled PID
  that is not our container) → best-effort cgroup-scoped kill via
  `cgroup.kill`, reason `"backend_unreachable"`. Kills are ALWAYS
  cgroup-scoped, never a raw `kill(pid)`, so a recycled PID owned
  by an unrelated process can never be signalled. Every row is
  marked `TerminationReason::Orphaned` regardless of reason (the
  three strings are `SandboxOrphanReconciledPayload.reason` audit
  values, not termination reasons). This deliberately deviates
  from the phase-4 PRD's "alive + healthy → keep" acceptance: a
  kept survivor would be unmanageable in v1; see the PRD's 4.7
  acceptance annotation. The "keep-healthy" cgroup-membership
  classifier and its `metadata_inconsistent` reason were NOT
  adopted; that reason stays reserved for a future re-attach
  milestone.
- **The 9 sandbox.* audit kinds + their reason strings are
  append-only.** New kinds extend the registry; new reason
  strings extend the documented sets.
  `sandbox.create_failed` reasons: `oci_spec_invalid`,
  `libcontainer_create`, `libcontainer_start`,
  `credential_injection`, `mount_setup`, `nonce_collision`,
  `nonce_mismatch`.
  `sandbox.exec_failed` reasons: `wall_clock`,
  `entrypoint_disconnected`, `child_spawn`, `internal`.
  `sandbox.signal_sent` discriminants: `term`, `kill`, `int`,
  `hup`, `usr1`, `usr2`.
  `sandbox.unexpected_termination` reason strings come from
  `codec::termination_reason_str`: `graceful`, `killed:<signal>`,
  `memory_limit_exceeded`, `cpu_limit_exceeded`,
  `wall_clock_exceeded`, `fuel_exhausted`, `epoch`,
  `backend_error:<msg>`, `daemon_shutdown`, `orphaned`.
  `sandbox.orphan_reconciled` reasons: `pid_dead` (4.4),
  `daemon_restart` (4.5 macOS; Linux survivors as of 4.7),
  `backend_unreachable` (4.7, Linux survivor whose libcontainer
  state is unreadable). `metadata_inconsistent` remains RESERVED
  (the keep-healthy classifier that would emit it was not adopted
  under the 4.7 orphan-all policy).
  `audit.exit_code = -1` is the documented sentinel (cannot
  reap grandchild — see TerminationReason rule above).
- **v1.0 ships harnesses in sandboxes by default.** Per
  `docs/architecture/amendments/06-platform-with-sandboxed-harnesses.md`
  (extends Principle 17), agentic harnesses (Claude Code, OpenCode,
  Open WebUI) run inside libcontainer-managed Linux containers or
  Apple Virtualization Framework VMs, with the daemon socket
  bind-mounted in as the only outbound surface. The harness-neutral
  platform commitment from Amendment 04 (Principle 17) stays intact:
  recipes describe what a specific harness needs, but no daemon code
  path assumes a specific harness is the caller.
- **Credential bytes do not flow through the OCI spec / kernel
  cmdline.** v1-prelim-housekeeping H.3 closed the previously
  documented `oci_spec` env zeroization gap by deferring
  credential resolution out of `create()` and onto a post-handshake
  `CredentialEnv` control-channel frame (see
  `docs/future/0001-oci-spec-env-zeroization.md` for the option
  trade-off). The create-time discipline: backends iterate
  `spec.env` once, dispatch each entry by variant — `Literal`
  entries flow into the OCI spec env (Linux) or the kernel cmdline
  string (macOS AVF), `Credential` entries are stashed in a
  per-sandbox `pending_credentials` map keyed by `SandboxId`. The
  broker is NOT called from `create()`. After the entrypoint
  completes its handshake, the backend pops the pending entry,
  resolves each via `Broker::use_handle_from_sandbox`, packs the
  resolved bytes into a `CredentialEnv` frame, and ships it
  through the LiveControlChannel. The control-channel owner task
  (`backend/control_channel.rs::owner_task`) calls
  `String::zeroize()` on each entry's `value` field IMMEDIATELY
  after `conn.send` returns, overwriting the heap-resident bytes
  via volatile writes the optimizer cannot elide. The only
  remaining non-Zeroizing window on the daemon side is the
  short-lived `BytesMut` -> `Bytes` chain inside tokio's
  `Framed::send`; it is documented in
  `docs/future/0001-oci-spec-env-zeroization.md` and is
  fundamentally narrower than the previous OCI / config.json
  window (microseconds inside a write buffer vs. seconds on
  tmpfs + libcontainer-internal `Vec<String>` copies). The
  create-time invariant — that an `EnvValue::Credential` never
  reaches the OCI spec env (and from there config.json / the
  kernel cmdline) — is enforced deterministically by the
  `split_env` unit tests in
  `crates/proxenos-sandbox/src/backend/native_linux.rs`:
  `split_env` is the pure function `create()` calls to route
  `Literal` entries into the OCI env and `Credential` entries
  into `pending_credentials` (resolved + zeroized post-handshake),
  and the tests assert a `Credential` produces no OCI env entry.
  (This replaced an earlier heap-byte-scan test,
  `credential_bytes_not_added_to_daemon_heap_by_create`, which
  counted the credential pattern across the whole process heap;
  the v1.0/phase-3-n4-egress verification proved that metric
  non-deterministic — it also tallied freed/unzeroed transient
  copies and the scan's own buffers, so consecutive no-op scans
  varied ~30×, and it could not open `/proc/self/mem` once a
  prior sandbox-create left the process non-dumpable.)
- **Daemon runtime requires `libseccomp.so.2`.** The daemon
  binary statically links the `libseccomp` crate (4.4b enabled
  the `libseccomp` feature on `libcontainer`); without
  `libseccomp.so.2` reachable, the dynamic linker fails before
  `main()` runs. CI installs `libseccomp-dev` (provides the
  shared object on Ubuntu); production hosts need the runtime
  package (typically `libseccomp` on Fedora, `libseccomp2` on
  Debian).
- **`libcontainer` and `libcgroups` are pinned to exactly
  `=0.6.0`.** Per PRD line 854. Both crates ship from `youki`
  and their pre-1.0 API may break across minor versions.
  Workspace `Cargo.toml` uses `version = "=0.6.0"` (note the
  leading `=`). Bumping the pin requires a deliberate review
  of: the `libseccomp` feature spelling, the `with_systemd`
  behavior, the `with_detach` reparenting semantics, the
  `Container::load`/`delete` API surface, and any
  cgroup-path-handling changes. Treat each youki minor bump as
  a security-sensitive review.
- **Vsock port 52000 is the sole daemon↔sandbox byte path on
  macOS.** The AVF backend installs exactly one per-VM
  `VZVirtioSocketListener` on this port (4.5c); future
  host-mediated operations (the Phase 5 syscall dispatcher,
  HTTP proxy, host LLM-inference proxy for oMLX et al.) extend
  `proto/sandbox_control.proto::SandboxControlFrame.body` with
  new oneof tags — they do NOT open additional vsock ports.
  Tags 8–11 are reserved in the proto comment for the Phase 5
  syscall dispatcher (`syscall_request`, `syscall_response`,
  `syscall_cancel`, `syscall_progress`). Reason: AVF gives us
  per-VM listeners cheaply, but the entrypoint's single
  control connection already multiplexes typed frames; adding
  ports complicates attribution, supervision, and teardown
  without buying isolation we don't otherwise have (the
  listener is already per-VM). Phase-4 PRD line 432's
  "syscall dispatcher" forward declaration is load-bearing
  for this decision.
- **A sandbox's only daemon byte-path is a control-channel-only
  listener; the shared host socket is NEVER bind-mounted into a
  sandbox (ADR 0007).** On Linux the backend binds a per-sandbox
  Unix socket at `${state_dir}/sandbox-sockets/<sandbox_id>.sock`,
  owns its accept loop (`run_uds_control_listener_loop` in
  `backend/native_linux.rs`), and bind-mounts THAT socket into the
  one sandbox at `/run/proxenos/daemon.sock` — the structural
  analogue of the macOS per-VM vsock listener. The accept loop
  hands a first-frame `SandboxControlHello` to
  `accept_control_handshake` and rejects every other first frame
  (notably `OpenSession`), so in-sandbox code can never reach an
  `OpenSession`-speaking listener and thus cannot obtain a daemon
  session — which on Linux would otherwise resolve to the owner via
  the container-uid-0 → daemon-UID namespace map. The kernel no
  longer holds a `sandbox_supervisor`: each backend calls its own
  `accept_control_handshake` from its own listener, and the shared
  `handle_connection` rejects a `SandboxControlHello` with
  `unauthenticated`. `destroy()` aborts the listener task + unlinks
  the socket; `reconcile_at_startup` wipes the sockets dir (no
  listener survives a daemon restart). `create()` switches to a
  `self: &Arc<Self>` receiver so it can spawn the loop.
- **`vm_<cid>` is the canonical `backend_handle` format for
  macOS AVF sandboxes.** Set in `NativeMacOsVmBackend::create`
  per 4.5c (e.g. `vm_3`, `vm_4`, …). The `reconcile_at_startup`
  path parses this format to walk the sandboxes table. Distinct
  from the Linux backend's `backend_handle = "<pid>"` shape.
  Reason: macOS sandboxes are identified by allocated guest CID,
  not by a host PID — the AVF VM is detached and the host has
  no useful pid for it.
- **`proxenos.transport=vsock` is the canonical macOS-path
  cmdline token.** The daemon's `NativeMacOsVmBackend::create`
  bakes this into the kernel command line for every AVF VM it
  spawns (4.5d), alongside `proxenos.sandbox_id=` and
  `proxenos.nonce=`. The entrypoint dispatches on it: token
  present → AF_VSOCK connect to (CID=2, port=52000) with
  identity from cmdline; token absent → env-driven UDS connect
  to `/run/proxenos/daemon.sock` (Linux container path). Any
  value other than `vsock` is reserved for future use and
  causes the entrypoint to error at startup. New transports
  extend the token's enum domain rather than introducing
  implicit-fallback inference.
- **macOS AVF backend requires Apple Silicon
  (`aarch64-apple-darwin`).** `arcbox-vz` + AVF's Linux
  boot-loader path are practical only on arm64 macOS; the
  `linux-image-cloud-arm64` Debian kernel embedded in the guest
  image (4.5e) only boots on arm64 hosts. Intel macs running
  the daemon emit the W2-stub warning and operate with the
  macOS AVF backend disabled. No CLAUDE.md-tracked code yet
  enforces an `target_arch = "aarch64"` gate at construction;
  the disable path is image-driven, not architecture-driven.
- **`arcbox-vz` is pinned to exactly `=0.1.6`.** Pre-1.0 macOS
  AVF binding; minor-version bumps may break the
  `VirtualMachine` Send assertion (currently load-bearing for
  the `SendFuture` wrapper around `vm.start()` / `vm.stop()`),
  the `LinuxBootLoader` API, socket-device construction, or
  the `VirtualMachineState` discriminants the supervisor task
  polls. Mirrors the libcontainer pin discipline. Treat each
  bump as a security-sensitive review.
- **Embedded macOS guest image is hash-validated at unpack.**
  `proxenos-macos-guest.tar.zst` (Debian-trixie arm64 rootfs +
  vmlinuz + initrd.img, ~64MB compressed) embeds via
  `include_bytes!`. `${state_dir}/macos-guest/.hash` holds the
  SHA-256 of the embedded archive bytes; mismatch → wipe +
  re-unpack. Empty archive (reachable only when
  `PROXENOS_PREBUILT_MACOS_GUEST_IMAGE` points at an empty file,
  or on a non-macOS daemon binary where the const is `&[]`) →
  daemon starts with the macOS AVF backend disabled and a clear
  warn. A configured macOS build always produces a non-empty
  archive: `build.rs` invokes
  `assets/macos-guest/build.sh` and panics if no container
  engine is reachable. Future hash-mismatch-after-reunpack
  failures will surface as a new `sandbox.create_failed` reason
  `avf_guest_image_corrupted` — append-only, added when the
  code that emits it lands.
- **macOS AVF guest image is a multi-stage Debian-trixie
  Containerfile.** `assets/macos-guest/{Containerfile,build.sh}`
  matches the Linux base-image's pin convention
  (`debian:trixie-slim@sha256:cedb...c5a` — same digest as
  `assets/base-image/`, "same userland in both backends" per
  PRD line 374). The two stages: `rootfs` (production —
  trixie-slim + `linux-image-cloud-arm64` + the static-pie
  aarch64-musl `proxenos-agent-entrypoint`) and `builder`
  (rootfs + e2fsprogs, used only at build time for
  `mkfs.ext4 -d`; never reaches the packaged image). Pinning
  by index digest is load-bearing for reproducibility — bumps
  to a newer trixie-slim should bump BOTH base-image and
  macos-guest Containerfiles in lockstep.
- **The `docs/future/` directory tracks minor issues that are not
  blocking any release.** Consult it before assuming an issue is
  unknown or that a documented compromise has not been addressed.
  See `docs/future/README.md` for the index. Adding a new note
  follows the convention `docs/future/NNNN-<slug>.md` with a
  `Severity:` header (Trivial, Minor, Optimization).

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
- `Store::open` (in `proxenos-store`) is the only path that takes a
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
    is 1024 cases (in `proxenos-capabilities/tests/attenuation_proptest.rs`).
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
- `docs/foundation/phase-1-identity-and-foundation.md` — Phase 1 PRD
  (closed, but still the spec the implementation matches).
- `docs/foundation/phase-2-capability-system.md` — Phase 2 PRD
  (closed, the normative spec the engine matches).
- `docs/architecture/amendments/01-worker-tiering-and-provider-boundary.md`
  — Amendment 01 (Worker pools, Provider boundary; refines Principle
  11, adds Principle 13). Renamed from the misleading
  `docs/phase-2-capability-amendment.md` in v1.0/prelim-housekeeping.
- `docs/foundation/phase-3-credential-broker.md` — Phase 3 PRD
  (closed, the normative spec the broker matches).
- `docs/foundation/phase-4-sandboxing-substrate.md` — Phase 4
  sandboxing substrate PRD. (Phase 5 doesn't exist in this repo; it
  was an original-agent-OS-plan reference that's now superseded by
  the v3+ continuous-evolution framing.)
- `docs/architecture/identity.md` — cross-crate identity architecture
  (peer-cred verification, schema, session lifecycle, audit events,
  v2 forward-compat plan).
- `docs/architecture/capabilities.md` — capability lattice,
  templates, lifecycle, IPC mapping, structural defense, deferred
  items.
- `docs/architecture/credentials.md` — credential broker, secret
  hygiene rules, handle lifecycle, backend-first ordering,
  reconciliation, audit attribution, v2 evolution paths.
- `docs/user/credentials-wsl.md` — WSL Secret Service setup guide
  (GNOME Keyring + KeePassXC paths). Walked end-to-end in 3.12 on
  Ubuntu 24.04 / WSL2; both paths verified.
- `crates/proxenos-daemon/README.md`,
  `crates/proxenos-identity/README.md`,
  `crates/proxenos-capabilities/README.md`,
  `crates/proxenos-credentials/README.md`,
  `crates/proxenos-doctor/README.md`,
  `crates/proxenos-sandbox/README.md` — per-crate usage docs.

### New structure (2026-05-21)

The docs tree was reorganized to separate design-level material from
substrate PRDs and product PRDs:

- `docs/architecture/principles.md` — the canonical design principles.
  Source of truth for the structural commitments.
- `docs/architecture/amendments/01-06-*.md` — six amendments refining
  or extending the principles. Read in order: 01 (worker pools,
  provider boundary), 02 (inference backends), 03 (fleet product v1),
  04 (harness-neutral platform), 05 (capability framework as
  keystone), 06 (sandboxed harness execution).
- `docs/decisions/0001-0006-*.md` — Architectural Decision Records.
  Cover Rust as the language (0001), no local TCP (0002), inference
  backend selection (0003), v1 product pivot (0004), defer mesh to v2
  (0005), platform with sandboxed harnesses (0006).
- `docs/foundation/` — substrate phase PRDs (moved from
  `docs/phase-*.md`) and per-phase summaries.
- `docs/prds/v1.0/README.md` — canonical v1.0 phase plan (8 phases).
  When v1.0 phase PRDs land, they live at
  `docs/prds/v1.0/phase-N-*.md`.
- `docs/future/` — minor-issue tracking notes for things not blocking
  any release. Consult before assuming an issue is unknown.

- `git log --oneline` + `git show <sha>` — milestone progress and
  rationale.
