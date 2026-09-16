# Project Proxenos — agent guide

This file is loaded automatically into every agent session in this repo, so
**keep it lean** (target ≤ ~40k bytes; `scripts/gate.sh` prints a warning
when the file exceeds that): it carries the operational rules and a
one-line-per-item index into the real specs, not the specs themselves.
Structure rules that keep it that way: a checklist bullet is a 1–2-line
headline (clauses beyond that go into `docs/architecture/invariants.md`, same
commit); a closed phase's status entry is ONE line; conventions that only
matter in one subtree overflow into path-scoped `.claude/rules/` files, never
into new sections here. The authoritative material lives in `README.md`,
`docs/foundation/phase-*-*.md` + `phase-*-summary.md` (substrate),
`docs/architecture/principles.md` and `docs/architecture/amendments/`
(design-level), `docs/architecture/invariants.md` (the complete normative
"do-not-break" rules — this file keeps only a checklist pointing there),
`docs/decisions/` (ADRs), and `docs/prds/` (product PRDs). Read those before
making non-trivial changes.

## Status (snapshot — `git log --oneline` is authoritative)

> Maintenance: a closed phase gets ONE line (name, version, deep-dive); only
> the open track gets 2–4 lines. Close-out detail belongs in the phase summary
> / PRD as-built / subsystem deep-dive / commit bodies — link, don't restate.
> When a phase closes, replace its in-progress entry with a one-liner.

**Closed: foundation phases 1–4** — identity/sessions/hash-chained audit/IPC ·
capabilities · credentials · sandboxing (rootless youki + macOS AVF). Deferred:
4.6 WASM (`future/0017`), the degraded-host warn/ack + root-mode pass. Detail:
`docs/foundation/phase-N-summary.md`.

**Closed v1.0 phases** (close texts: the PRD as-builts in `docs/prds/v1.0/`;
deep-dives named per entry live in `docs/architecture/`):

- **1 — pool registry** (`0.1.0`) — `pool-registry.md`.
- **2 — oMLX adapter** (`0.2.0`) — `backends.md`.
- **3 — network policy** (`0.3.0`) — `network-policy.md`.
- **4 — harness recipes** (`0.4.0`) — `harness-recipes.md`.
- **5 — hosted adapters** (`0.5.0`) — `backends.md`.
- **6 — routing engine** (`0.6.0`) — `routing.md`.
- **7 — unified inference endpoint** (`0.7.0`) — `endpoint.md`.
- **8 — control-plane app + distribution** (`0.8.0`) — `app.md`.
- **9 — LM Studio backend** (`0.9.0`) — `backends.md`.
- **10 — Linux app + AppImage** (`0.10.1`–`0.10.4`) — `linux-packaging.md`.
- **11 — Pi + OpenCode harnesses** (`0.11.0`) — `harness-recipes.md`.
- **12 — windows-native** (`0.12.0`; ADR 0013) — `invariants.md` "Windows
  native sandbox".

**Closed byzantion phases** (close texts in the PRD milestone sections in
`docs/prds/byzantion/`; capstone evidence in `results/`):

- **1 — mesh transport** (`0.13.0`) — the iroh substrate + the iOS SE root.
- **2 — fleet coordination** (`0.14.0`) — `proxenos-agora`; fsn1 graduated.
- **3 — cross-machine identity** (`0.15.0`) — the envelope-gated mesh ingress.
- **4 — fleet-aware routing** (`0.16.0`; ADRs 0017/0018) — mesh inference.
- **5 — discovery & the embedded coordinator** (`0.17.0`; ADRs 0019/0020).
- **6 — fleet UI & relay selection** (`0.18.0`; ADR 0021).
- **7 — the Windows seat** (`0.19.0`) — Mjolnir a permanent seat.
- **8 — the Firecracker micro-VM tier** (`0.20.0`; ADR 0023).
- **9 — writable workspace** (`0.21.0`; ADRs 0026/0027).
- **10 — billing & subscription** (`0.22.0`; ADR 0028) — `ee/` goes live.

**Closed gortyn phases** (close texts: the PRD headers in
`docs/prds/gortyn/`):

- **1 — grant model** (`0.24.0`; ADRs 0029/0030) — `results/M1.1-d.jsonl`.
- **2 — ssh-stream-bridge** (`0.25.0`) — verdict FINDINGS
  (`results/M2.4.jsonl` + `M2.4-real-fleet.md`).
- **3 — ssh-agent-brokering** (`0.26.0`) — verdict PASS
  (`results/M3.4.jsonl` + `M3.4-real-fleet.md`).

**Open: gortyn phase 4** (Γ — mesh agent forwarding; `docs/prds/gortyn/`),
PLANNED. Fleet at epoch 22 / grant seq 4 / 9 members, proxd seats
loopback-only behind the mesh (the Windows seats still answer on :22);
enforcement `on` at mac-dev — STANDING — off elsewhere, so the re-mint before
the certs lapse 2026-10-14 (signing grant 2026-10-24) is load-bearing: under
`on` a lapse is a silent git outage in sandboxes.

**v1.0 is feature-complete at `0.8.0`** (phases 9–12 are post-feature-complete
extensions — additive, still pre-1.0). The remaining work to a tagged release
is the soft-public-availability gate — checklists in
[`docs/release-engineering-followups.md`](docs/release-engineering-followups.md)
and [`docs/prds/v1.0/phase-8.6-close-checklist.md`](docs/prds/v1.0/phase-8.6-close-checklist.md).

Registered audit kinds total **60**; workspace version **0.26.0** (the
gortyn/phase-3 close). The full version history — every phase close and
patch batch back to `0.0.1` — is the phase↔version table in
[`docs/versioning.md`](docs/versioning.md).

## Release-engineering follow-ups (pre-1.0)

Deliberate pre-1.0 compromises (memory-backend gating, launch-at-login,
`cargo-semver-checks`, rootless operationalization, the AGPL go-public
licensing/legal items — ADR 0009) must be revisited before a tagged release;
detail + concrete steps in
[`docs/release-engineering-followups.md`](docs/release-engineering-followups.md).
[`docs/prds/repo-correctness-hardening.md`](docs/prds/repo-correctness-hardening.md)
is **CLOSED at `0.24.1`** (R23's durable half + N6 open by decision — the
PRD's deferred section).

## Naming conventions

The project is **Proxenos** (Greek πρόξενος — a citizen of one polis who
brokers for visitors from another). Story, rename history
(`project-solenoid`→`proxenos`; old commits/audit entries keep `solenoid-*`,
not rewritten), and the full rules: [`docs/naming.md`](docs/naming.md). Apply:

- **`Proxenos`** prose/headers · **`proxenos`** code/paths/crates ·
  **`PROXENOS_`** env-var prefix · **`proxd`** the daemon binary (`proxd-*`
  bootstrap helpers) · **`proxenos-*`** every other workspace crate, binary,
  and in-guest component · **`πρόξενος`** doc flavor only, never spec text.
- NOT `Proxenus` / `Proxeny` / `Proxenia` / `Proxen`. The spelling is fixed.
- **Generation codenames** are Greek **poleis in Greek-alphabet order**:
  `argos` (Α — v1.0; the `v1.0/` label stands) · `byzantion` (Β — mesh) ·
  `gortyn` (Γ — grant plane, active). Lowercase in qualifiers/paths,
  Title-case in prose; `vX.Y` is reserved for SemVer.

## Phase & milestone references

Multiple phase tracks share the low phase numbers, so **never write a bare
"Phase N"** — always qualify the track:

| Qualifier | Track | Phases |
|---|---|---|
| `foundation/phase-N` | substrate (closed) | 1 identity · 2 capabilities · 3 credentials · 4 sandboxing |
| `v1.0/phase-N` | v1.0 product — generation Α "argos", label retained (`docs/prds/v1.0/`) | 1 pool · 2 oMLX · 3 network · 4 recipes · 5 hosted · 6 routing · 7 endpoint · 8 mac-app · 9 lmstudio · 10 linux-app · 11 harnesses · 12 windows-native (9–12 post-feature-complete) |
| `byzantion/phase-N` | mesh product — generation Β (`docs/prds/byzantion/`) | 1 mesh-transport · 2 coordination · 3 identity · 4 routing · 5 discovery · 6 UI · 7 windows-seat · 8 firecracker · 9 writable-workspace · 10 billing (all closed) |
| `gortyn/phase-N` | grant plane + fleet SSH — generation Γ, open-ended (`docs/prds/gortyn/`) | 1 grant-model · 2 ssh-stream-bridge · 3 ssh-agent-brokering · 4 mesh-agent-forwarding (1–3 closed; 4 planned; later append) |

- **Milestones are dotted `phase.milestone`**, qualified outside their own
  phase doc: `foundation/4.10`, `v1.0/3.4`. (Early `v1.0/phase-3` commits used
  `M.x`/`N.x` labels; history not rewritten.)
- **`v1.0` names the product generation / release target, not the current
  SemVer version** — we are pre-`1.0` (`0.x`); see Versioning conventions.

## Versioning conventions

Full text + the phase↔version history table:
[`docs/versioning.md`](docs/versioning.md). The rules an agent must apply:

- **We follow [SemVer](https://semver.org/): the version reflects API
  stability, not the roadmap generation.** Pre-1.0 (`0.x`) until the first
  public release; every crate inherits via `version.workspace = true`. `1.0.0`
  is the **first stable public release** — NOT feature-completeness (reached at
  `0.8.0`); the cut is deferred to the first external API-stability promise
  (`docs/prds/v1.0/pre-1.0-release-readiness.md`).
- **A phase close bumps the minor, once** — in the closing commit (merge to
  main), whichever track. **Patches (`0.N.x`) are fixes / docs / housekeeping
  between closes**, never per milestone.
- **A version rev's close includes its artifacts**: the closing merge's three
  bundle producers must be green before the close is claimed; released bytes
  are unique per version — re-releasing different bytes bumps the patch (dev
  bundles stay sha-identified; full text in `docs/versioning.md`).
- **The minor is a monotonic progress marker, NOT a phase index** — the "0.N.0
  = v1.0/phase-N" reading ended at `0.12.0`; the map is the table in
  `docs/versioning.md`, never arithmetic on the digits.
- **Roadmap generations map to SemVer majors** (argos → `1.0.0`; byzantion →
  `2.0.0`): the codename names the generation, SemVer is what ships.
- A version bump updates CLAUDE.md's status-snapshot citation in the same
  commit (CI-enforced: `docs_cite_current_workspace_version` in
  `proxenos-audit`).
- `capability_templates.introduced_in_version` is forensic-only — nothing
  branches on it at runtime.
- Migrations were squashed into `0001_initial.sql` at the 0.0.1 → 0.0.2
  boundary; the append-only invariant resets there (see invariants.md).

## Prerequisites

- Rust toolchain pinned in `rust-toolchain.toml`; workspace MSRV **1.91**.
- Two system packages beyond the toolchain: `protoc` (prost codegen) and system
  `libz3` (`proxenos-prover` links the system solver; the `z3` crate's
  `bundled` feature is deliberately off). Per-distro install matrix:
  **README.md → "Building from source"**.

## Acceptance gate

Every commit must leave the gate green. The canonical runner is
`scripts/gate.sh` (or `/gate`) — one PASS/FAIL line per gate, full output only
on failure:

```
scripts/gate.sh          # full gate: fmt, clippy, nextest, doctests, doc
scripts/gate.sh fast     # inner-loop: fmt, clippy, nextest only (skips doctests + doc)
```

By hand, the full gate is these five — note the **test runner is cargo-nextest,
not `cargo test`**, and **doctests run separately** (nextest does not execute
them, and the workspace's executable `compile_fail` doctests are normative
structural guards):

```
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo nextest run --workspace        # honors .config/nextest.toml (serial-sandboxes group)
cargo test --doc --workspace         # doctests — NOT covered by nextest
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --workspace
```

`gate.sh` falls back to `cargo test --workspace` when cargo-nextest is not
installed. See the `testing` skill for the full story (serialization, the macOS
VM-concurrency knob, and the live-test env gates).

A green local gate is not a green Linux or Windows gate: on a **non-Linux host
the privileged sandbox tests cfg-out and false-pass** (the REAL gate runs on a
native-Linux devbox — [`tools/fleet/README.md`](tools/fleet/README.md)), and a
`cfg(unix)`-gated item named from a shared file compiles on macOS AND Linux
but fails on Windows — `scripts/gate.sh win` is the local check (the pre-push
hook runs it); a multi-session branch opens its PR DRAFT at its FIRST push.

CI in `.github/workflows/ci.yml` enforces this on `ubuntu-latest` and
`macos-14`.

## Normative invariants (checklist)

These rules cannot be quietly changed. **If a normative spec looks wrong, stop
and ask before changing it.** Each line below is the *rule's headline only*;
the full text, rationale, and enforcement live in
[`docs/architecture/invariants.md`](docs/architecture/invariants.md) under the
matching section. When you add or change an invariant, write it **in full
there** and add/update **one line** here — never grow a multi-paragraph block
back into this file.

### Audit & identity
- Normative specs (SQL schemas, public Rust signatures, `.proto` in the phase
  docs) are normative; internal impl shape is the agent's discretion.
- Migrations are append-only (squashed into `0001_initial.sql` at the
  0.0.1→0.0.2 boundary).
- The audit hash format (`compute_entry_hash`) is permanent — a new format
  means `audit_entries_v2`, never an edit to the function.
- `GENESIS_HASH` ↔ the migration-0002 hex literal stay in lockstep.
- Every `// AUDITED:` marker ↔ a registered `AuditPayload`; registered kinds
  total **60** (test `proto_audited_markers_match_registered_kinds`; the
  docs-cited count is CI-checked).
- IPC error codes are append-only — exactly the **8** strings; every
  `*Error`→wire mapping targets these.
- `auth_methods.parameters` is canonical JSON from a `BTreeMap<&str,&str>`;
  don't change the producer.
- A proto3 scalar whose ZERO is a meaningful value carries explicit presence
  (`optional`), never an overloaded default.
- Every consequential audit event carries a requestor — the threaded
  `(actor_user, …)` tuple + the typed `Requestor` enum; no path collapses
  attribution to "the local operator" or assumes one user. `UserId` is the
  seat abstraction; multi-seat is additive, zero-migration.

### Capabilities
- The capability framework is the architectural keystone (Principle 16): every
  consequential operation is capability-mediated — adding one without a check
  is a structural violation.
- `CapabilityCheckPass` has no public constructor; only
  `CapabilityEngineImpl::check` builds it.
- The `Attenuable` partial order is canonical; `attenuate` is bounded (child ≤
  parent).
- `CapabilityGrant` / IPC `oneof body` tags are append-only — grant variants
  22–28 (tag 6 retained decode-only), message-field and sandbox-proto tags
  too; the full tag map lives in invariants.md §Capabilities.
- `SandboxLifecycle` carries two attenuation axes: the allowed-isolation-tier
  set and `allow_writable_binds` (absent on the wire ⇒ `true`).
- `grant_kind_str` / `binding_kind_str` discriminants are append-only.
- `path_kind_str` / `backend_kind_str` are append-only AND the one mapping for
  their enum — never `{:?}` into a log line or a wire field.
- Capability templates are append-only; owner set = **8** (a fresh owner
  session's `capabilities_issued` = **7**); `SandboxExec` is NOT seeded —
  minted per-sandbox like `CredentialUse`.
- `CapabilityIssue` is intentionally UNBOUNDED in v1 (ADR 0007 D2); do NOT add
  a delegation bound to the wire RPC.
- `capability.*` audit kinds and `capability.denied` reason strings are
  append-only.
- Async jobs add no authority and no audit kinds: the submit doors run the
  sync internals verbatim; jobs are in-memory, session-scoped,
  restart-non-surviving.
- No daemon code path assumes a specific harness is the caller (Principle 17);
  harness-specifics live in adapter shims, never in dispatch/routing.
- The seat boundary is the mesh ingress, NOT the host listener: per-principal
  auth is the `Requestor::FleetPeer` signed envelope; the host listener never
  gains token/seat/RBAC logic (the IMDSv1 trap).

### Credentials
- `Secret` has no `Display` / `Serialize` / `PartialEq` / public-field access;
  `Debug` redacts.
- Inbound secret `bytes` are `std::mem::take`→`Zeroizing` at the dispatch
  boundary.
- Backend-first ordering for `enroll`/`rotate` (compensating delete if the
  metadata write fails after the backend write).
- The backend reference is OPAQUE to the broker: `account_for` is the ONE
  derivation, idempotent, and never re-implemented broker-side.
- `use_handle` re-validates `authorizing_capability` on every call; the check
  order is load-bearing.
- `ttl_seconds` is range-checked at the dispatch door and the broker's expiry
  arithmetic is CHECKED — never a panic, never an already-expired mint.
- Service-name segregation: prod `"proxenos"`, tests `"proxenos-test"`.
- `credential.*` / `handle.*` kinds, `handle.use_denied` reasons, and the
  `credential.resolved` consumer set are append-only; `resolve_for_daemon` is
  daemon-internal, never reachable from IPC dispatch.
- The broker never stores a subscription OAuth token: `enroll` AND `rotate`
  hard-refuse `sk-ant-oat*`; subscription auth is the config-dir MOUNT pattern,
  interactive-only / never strategos-driven.
- The interactive-broker recipe is the ONE scoped exception to "a brokered
  recipe takes no credential" (`future/0030`); `claude_code_variant` still
  refuses a credential on a normal brokered recipe.
- Credential bytes never reach the OCI spec env / kernel cmdline: routed via
  the post-handshake `CredentialEnv` control frame, enqueued before the channel
  is exposed to `exec_in`.

### Sandboxing
- v1.0 ships harnesses in sandboxes by default (Amendment 06); a sandbox's only
  daemon byte-path is its per-sandbox control-channel-only listener — the
  shared host socket is NEVER bind-mounted in (ADR 0007 D1).
- Tag 50 is reserved permanently; `SandboxControlFrame.body` tags are
  append-only.
- PTY attach (tag 91) adds no new authority: gated exactly like exec, refusals
  BEFORE the mode switch; no reattach in v1.0 (`docs/future/0019`).
- Writable ssh-hook binds and all state-dir binds (read-only included) WARN
  at create (N12), never refuse; lexical overlap, no symlink resolution.
- The seccomp profile is allow-list; adding a syscall is security-sensitive.
- Rootless is the default, root the auto-detected fallback (ADR 0008);
  degraded-host warn/ack is a pre-release step.
- `TerminationReason` is observation-based (`exit_code = -1` the sentinel);
  `SandboxControlHello.nonce` is never persisted.
- `reconcile_at_startup` orphans ALL Linux daemon-restart survivors; kills are
  ALWAYS cgroup-scoped AND the cgroup is identity-checked — never a raw
  `kill(pid)`, and never a path merely derived from a possibly-recycled PID.
- Supervisor-vs-`destroy()` cleanup ownership is claimed under the per-sandbox
  `ExitGate`; the winner owns the ROW, not uniformly the stop. Firecracker's
  potentially unbounded reap is deliberately outside; other backend-specific
  awaited cleanup remains inside, including Windows helper shutdown
  (`docs/future/0090`).
- Each Unix IPC listener and the three per-sandbox listeners hold one spare
  descriptor across `accept(2)` — best effort, never a guarantee (invariants.md).
- The `sandbox.*` / `network.*` / `backend.*`+`pool.*` audit kinds and their
  reason/discriminant sets are append-only.
- The 2 `agent.*` kinds + the closed-reason set are append-only;
  `capability_denied` is single-sited; the presence cap is re-checked per
  REQUEST before any upstream contact, posture-blind; attribution is the
  listener's on EVERY tier, never a byte or a peer credential (the VM guest
  relay adds no authority, absent ⇒ fail-closed; the client files ride tag
  17; HCS refuses typed); no idle deadline by decision.
- Egress is the ONLY off-box path, **CONNECT-passthrough only** for every
  declared protocol (the label is a declaration; host+port enforced — ADR
  0037); the proxy terminates nothing; MITM refused at create (`future/0013`).
- Egress is bounded twice: `HEAD_READ_DEADLINE` on the CONNECT head, and one
  daemon-wide `MAX_INFLIGHT_EGRESS` semaphore taken in every accept loop
  (all four backends), held for the connection's whole life.
- macOS vsock splits control (52000) from data (52001 egress · 52002
  inference · 52007 SSH agent, ONE number shared with Firecracker's mux); a
  further data-plane port needs the same documented justification.
- AVF: spec mounts → virtio-fs + guest tmpfs via cmdline tokens; RO comes from
  `EROFS`, not in-guest landlock/seccomp; the guest image is SHA-256-validated
  at unpack.
- Daemon runtime needs `libseccomp.so.2`; the `libcontainer`/`libcgroups` and
  `arcbox-vz` version pins (vendored under `third_party/`) are each a security
  review.

### Backends, pools & recipes
(Full text: invariants.md §Sandboxing pool/adapter/recipe bullets; deep-dives
`backends.md` / `pool-registry.md` / `harness-recipes.md`.)
- Pool-registry contract: liveness is advisory, never ground truth; the three
  status axes are orthogonal; pools are created ONLY by the probe write
  surface; `endpoint_url` never crosses a node boundary.
- A probe NEVER faults a model in to measure it; a `BackendAdapter` is the
  ONLY component that talks to a backend endpoint; down-backend probes are
  no-churn.
- Hosted pools are always `Resident`; credential failure IS probe failure
  (retry ONCE); resolved secrets never reach logs/errors/audit; no static
  price tables.
- Destructive-empty binds EVERY adapter, and a PARTIAL catalog is the same
  fault: no probe client follows a redirect, and every non-terminal pagination
  exit is an `Err`.
- The local engines are `Local`; LM Studio / vLLM / llama.cpp are dual-flavor
  — admitted on BOTH `flavor_admits_kind` arms and routing without
  `allow_hosted` (guard tests each); per-adapter probe rules are normative in
  invariants.md.
- Harness recipes: `recipe_launch` pre-issues EXACTLY the recipe's declared
  grants — never an unbounded factory; the 3 `recipe.*` kinds are append-only;
  the default seed is silent + sentinel-gated.
- Tier-aware role mounts are per-ROLE; the seeded brokered recipes request the
  VM floor, the interactive + `register` variants pin container.

### Linux micro-VM sandbox — Firecracker
- The Firecracker backend (ADR 0023) is the fourth backend, third VM twin
  behind the frozen registry — one external micro-VM per sandbox; its
  reconcile is identity-checked `killpg` then orphan; no `unsafe`.
- Writable host `Bind`s ride the in-daemon 9p share plane (rw-only, ro refused
  typed); each connection serves on a dedicated landlocked thread — the SOLE
  fs boundary, refused at create where landlock cannot be ARMED (the LSM's
  answer, never a kernel-version parse); symlink policy per ADR 0027 via the
  vendored `p9`.
- The share ceiling and the descriptor budget are ONE change: the bounded fid
  table, the per-share reservation and `NOFILE_TARGET` move together, and a
  create that cannot reserve refuses with the existing `unavailable` code.

### Windows native sandbox — HCS Linux-UVM
- One Hyper-V micro-VM per sandbox via HCS behind the frozen registry (ADR
  0013, the AVF twin); three per-UVM HvSocket ports mirror the vsock split;
  `proxenos-hcs` is the sole NEW allowed-`unsafe` crate (Windows-only).
- Privilege split: the per-user daemon NEVER runs as SYSTEM/elevated for HCS —
  the narrow `proxenos-hcs-helper` (LocalSystem floor) owns the lifecycle over
  a scoped named pipe; HvSocket bind is SDDL-principal-gated.
- The HOST named pipe is SDDL-scoped too (owner SID + `LocalSystem`, never the
  default DACL); `PeerInfo.sid` carries the client principal and the `"0"`
  placeholder is retired — an unreadable credential drops the client.
- Windows reconcile shuts helper-owned UVMs down BEFORE orphaning; a pass that
  keeps failing is a bounded-retry DEGRADED START (rows stay active, one loud
  WARN, the daemon starts) — never a refusal to start.
- The guest boots a read-only ext4-in-VHDX rootdisk over SCSI (1 GiB floor);
  harness role = writable guest tmpfs, workspace = vp9fs share (the one 564
  port).

### Routing & inference endpoint
(Full text: invariants.md §Routing + §Inference endpoint; deep-dives
`routing.md` / `endpoint.md`.)
- The engine is the pure `decide()` (hard filters → six-factor scorer → ranked
  chain + explanations); the hosted gate is structural, not a preset;
  `AliasTarget::Any` declares NO class floor; the fleet factors stay
  neutrality-pinned per ADR 0017.
- `calibrate_pool` (tag 86) is throughput's only writer and the one
  dispatch-reachable `resolve_for_daemon` caller.
- The egress proxy is NOT on the inference path and is never modified; client
  auth dies at ingress; the model rewrite is the ONLY body mutation; NO
  mid-stream failover; `RouterState` counters balance on every exit path.
- The per-sandbox inference channel exists iff the recipe targets
  `proxenos://broker` (fail-closed on both backends); the host listener is
  loopback-only, no caller auth by design, gated only by the Origin/Host
  allow-list (`future/0021`); NO_PROXY is injected, never assumed.
- `route.decided` attribution is structural (an append-only payload field, not
  a kind); the resolver consumer set
  (`backend_probe`/`pool_calibrate`/`endpoint_dispatch`/`mesh_dispatch`) is
  append-only.
- ONE inference body cap (`proxenos_types::MAX_REQUEST_BODY_BYTES`) across all
  three planes, request AND response; the over-cap refusal is flavor-shaped.

### Control-plane app + distribution
- The app is an ordinary IPC client (Principle 17, no authority); Rust↔TS DTO
  drift is a build error (ts-rs codegen, CI-checked).
- No UI element shifts already-placed elements (no-CLS): transient content
  fills a reserved slot or goes out-of-flow.
- `<state_dir>/config.toml` is the ONE sanctioned daemon-behaviour addition
  (precedence flag ▸ env ▸ file ▸ default; launch-defaults only); the app's
  config write surface is KEY-SCOPED and enumerated: `http_listen` +
  `[mesh].relay_selection` (format-preserving `toml_edit`, app core only).
- The Fleet + Grants panes are ordinary READ surfaces (tags 98/99) — no new
  authority, nothing persisted; Grants decodes with the enforcement codecs.
- Updater: pinned pubkey, https-only endpoint, download+verify in the Rust
  core; the daemon helper updates with the app (one bundle, one version); no
  Mac App Store.
- macOS signing is inside-out (`proxd` signed first with its entitlements);
  the release embeds the REAL guest image; the codesign self-probe is
  startup-logging only.

### Linux packaging — AppImage + systemd user service
- `proxd` never runs inside a sandbox-packaged app: the unsandboxed AppImage is
  the sole vehicle; Flatpak is a structural non-goal; `deb` a build
  convenience only.
- The `desktop` cargo feature stays OFF by default (the webkit2gtk-less `linux`
  `--workspace` gate stays types-only) and never regresses macOS.
- `proxd` resolution is installed-then-bundled; a bundled `proxd` is copied to
  `<state_dir>/bin/proxd` — the unit never ExecStart's the `$APPDIR` FUSE
  mount.
- The shipped AppImage is REPACKED to exclude bundled
  `libwayland-*`/`libepoxy` (a HARD build step); updater artifacts are signed
  AFTER the repack.
- The Linux "daemon-updates-with-the-app" realization is a
  version-check-and-refresh OFFER on the systemd user service (no-op for an
  externally-managed `proxd`).

### Build, image & versioning
- The macOS guest image is a multi-stage Debian-trixie Containerfile pinned by
  digest in lockstep with `assets/base-image/`.
- Docs don't drift from code: the audit-kind count + workspace version cited in
  the docs are CI-checked (`docs_cite_current_*` in `proxenos-audit`);
  milestone/phase status lives in the phase summary / PRD header + `git log`.
- Doc citations are checked against the tree (`tracker.mjs cite`, run from
  `tracker.mjs lint`; scope CLAUDE.md + `docs/architecture/**` +
  `docs/decisions/**`): cited snake_case names must resolve, a cited `.sh`
  enforcer must contain its bullet's tokens, a doc-cited `` `CONST = N` `` must
  equal the code's. It never REQUIRES a citation.
- Tracked-doc headers (`docs/decisions/` + `docs/future/`) are machine-read and
  lint-enforced (`tools/tracker`); README index tables are generated regions;
  GitHub issues are a one-way generated mirror (ADR 0025).

### Licensing & contribution
- Public core is **AGPL-3.0-only** (SPDX `license` field, never
  `license-file`); relicensing is an ADR-level decision (ADR 0009); every
  authored source file carries the SPDX + copyright header (CI `license` job).
- All contributions are **CLA-covered** (Harmony HA-CAA now; coverage is the
  invariant, not the flavor); a DCO alone is insufficient. CLA outbound-license
  = "any terms" (§2.3) — load-bearing for the dual-license.
- The `ee/` boundary is a **one-way edge**: `ee/` may depend on AGPL crates,
  no AGPL crate on `ee/`; the zero-knowledge floor (cert/discovery/relay)
  stays AGPL; the root gate stays green with `ee/` deleted.
- Deps must be AGPL-outbound-compatible (`deny.toml` allow-list; no
  `GPL-2.0-only`); mobile apps ship AGPL-3.0-only with the HA-CAA as a
  distribution prerequisite.

### Mesh coordinator & device identity
- The mesh address IS the Ed25519 iroh `EndpointId`; a name binding is
  authoritative ONLY via a phone-rooted-chain signature — the coordinator
  publishes, never signs.
- Transport is iroh behind the `MeshTransport` seam — the `mesh` feature ON by
  default, runtime `[mesh]`-table-gated; the membership gate applies
  symmetrically (dial-side too); relays are self-hosted only.
- Cert/snapshot formats are v3 (ADRs 0019/0030), strict v3-only verifiers;
  the byzantion/1.2 freeze discipline stands; verifier policy is
  strictness-only.
- The supervisor sweeps revoked live connections every tick; the ALPN registry
  is append-only (`proxenos/ssh/1`'s sweep clause is guarded at the
  admitted-services WRITE site, not by conn-kind scoping); `[mesh]` config is
  file-only, `verifier_policy` absent = Production.
- `proxenos-agora` is distribution + naming, never enforcement/signing —
  RAM-only ZDR state, verify-on-ingest, install-iff-greater, the directory
  advisory-only.
- fsn1 is GRADUATED: the durable SE root under `Production`, permanently.
- External-signer minting keeps the ⑥ stamping discipline; the iOS shim is
  marshaling-only; the committed mesh-cert vectors are the cross-language
  conformance contract.
- Proxenos Root's egress is BOUNDED and the nine ceremony/signing files stay
  byte-unchanged — asserted by `ios/tools/assert-bounded-egress.sh`.
- The ceremony request schema is v5 (ADR 0030 + the Chunk-E grant block):
  the structural `existing`/`new` split, phone-allocated uuids, REQUIRED
  `installed_epoch` AND `grants` (a closed `op`; signer-owned fields refuse
  by presence; the grant-seq floor refuse-never-skip-ahead); Proxenos Root
  accepts v5 ONLY.
- The relay ceiling is seat-side: effective = authorized ∩ `relay_selection`,
  never widens; out-of-ceiling dial hints STRIP, never refuse.
- The coordinator serving half is EMBEDDED in proxd (ADR 0020),
  `serve_coordinator` default-false; served traffic never audited; the RELAY
  half never enters proxd. `mesh.snapshot_rejected` emission is bounded
  per source AT THE GATE (memo + tick-refilled budget, `suppressed` rolled up).
- The hosted multi-tenant relay is entitlement-gated (ADR 0028): paid voucher
  AND verified-snapshot membership, NO exempt path; RAM-only, ZDR-green.
- The seat boundary is ENFORCED at the mesh ingress (envelope-gated dispatch,
  `FleetPeer` attribution); the host listener gained nothing.
- A FIRST bind on the Apple rail confirms liveness with the App Store Server
  API and fails CLOSED; only signed fields decide.
- The mesh-status read (tag 98) is RAM-only advisory; `gate_reason` is the ONE
  relay-authored field — UNTRUSTED, length-bounded twice, classified into
  project-authored copy.
- The app's ceremony composer is ceiling-only over unchanged membership; the
  phone's diff + replay ledger remain the gate — the app never signs.
- The fleet inference data plane is envelope-gated and sweep-covered
  (`proxenos/inference/1`, grant 25); hosted never offered cross-node.
- The ssh dial door (tag 102) refuses ENTIRELY pre-switch (tag-91 contract);
  the pin store (`<state_dir>/ssh/host-pins`, known_hosts format) pins first
  connect, refuses a mismatch pre-splice naming the seat, re-pins on removal;
  unset ⇒ `unavailable`; refusal reasons relay only from the registered 12.
- The cert binds authorization; mutable operational policy lives in the
  coordinator/`ee/` layer (ADR 0012).
- Self-host has no plaintext mode: backends are localhost-only behind the
  encrypted mesh; a non-loopback local `endpoint_url` refuses `bad_request`.
- A `device_uuid` is permanently bound to its first enrollment — re-enrolling
  means a NEW identity, never a retired one (ADR 0030; tombstones detect
  reuse).
- Device/root signing is P-256/ECDSA, hardware-resident, exactly one algorithm
  per cert `format_version`; three keys kept distinct.
- A cert's Ed25519 key slots are validated by the validator, not by their
  consumers: canonical and **exactly prime order** at mint AND `verify_cert`;
  envelope clause 3 uses `verify_strict` — a low-order slot admits a forgery
  needing no private key.

### Factor-signed grant plane (gortyn/phase-1, ADR 0029)
- Enforcement is `off`/`audit`/`on`, default off; arming without `[mesh]`
  refuses startup.
- Install is iff-strictly-greater on `seq`, a park is not a rejection, and a
  strictly-newer install wakes the mesh sweep (the tick is the backstop); the
  seat names itself by SOLE binding (a tie resolves to none) and an unownable
  seat authorizes nothing.
- ONE staleness predicate serves the verdict and the read; the 3 `grant.*`
  kinds are append-only; `set_installed` carries the anchor + the revoked ids.
- Tag 99 is a local `SystemMetadata` read returning the whole set in signed
  order, never a verdict; `GrantObserve` is the recorded split with two
  triggers, one of which (an a2a grant-read op) fails open.

## Workflow conventions

- For any new milestone or non-trivial change, **propose a plan first** and
  wait for explicit greenlight before writing code. Call out: scope, normative
  specs touched, dep additions, decisions worth vetoing, and the acceptance
  criteria you'll verify against. The skeleton and its **hard-requirement**
  blocks — data inventory · custody table · approval surface (any signed format
  or human authorization) · disclosure · session plan (multi-session work) — are
  [`docs/plan-template.md`](docs/plan-template.md); read it before drafting.
- After implementation, run the acceptance gate locally before claiming ready.
- A batch big enough to parallelise across agents follows
  [`docs/parallel-batch-protocol.md`](docs/parallel-batch-protocol.md): fan out
  to author (a PR each, merging nothing), then integrate into ONE branch — a
  fan-out is not a stack, and `main` still moves once.
- **A numbered normative item (H1..Hn, a PRD decision, an ADR clause) does not
  close without a per-item close-text line:** what shipped, how it differs from
  the spec, and which test pins it — *and that the test was proved to
  discriminate* (splice it onto the pre-fix code and watch it fail). A named
  test alone is not proof; green-but-wrong-shape tests are the expensive class.
  Where the proof is mutant-shaped, run it as
  `panoptest check integrity-file --param file=<glob>` instead of hand-splicing
  (registry: `panoptest.toml`; caveats: the `testing` skill) — semantic
  mutations no generator emits stay hand-spliced, observed through the
  `discriminate` suite.
- **Show the commit message for review before running `git commit`.** Commit
  bodies are deliberately verbose: what changed, what tests cover it, what deps
  were added, any noted deviations.
- **Draft commit messages on a local model by default** (dogfooding):
  the `local-draft` skill (the user's `/draft-commit`) drafts from the staged
  diff; review per the rule above. Locally-drafted messages add a
  `Draft-Provenance:` trailer; `Co-Authored-By` stays for the code. Tooling:
  `tools/offload/README.md`.
- Run `/code-review` and other review workflows from an **Opus 5** session
  unless the review is what the budget is for — workflow agents inherit the
  session model (129 security-review agents ran on Fable in 30 days).
- One commit per logical unit of work.

## Code conventions

- **No premature abstraction.** No traits before a second implementer; no
  generic parameters before a second call site; no helper functions before a
  second user. Three similar lines beats a one-off macro.
- Comments explain *why*, not *what*. Names carry the *what*.
- Flag new deps before adding. Already-registered `[workspace.dependencies]`
  entries are fine to wire in via `workspace = true`.
- `unsafe` is disallowed outside the four crates the README enumerates
  (`proxenos-ipc`, `proxenos-sandbox`, `proxenos-agent-entrypoint`,
  `proxenos-hcs`); each block carries a `// SAFETY:` comment.
- `time` crate (not `chrono`); RFC 3339 with the `Z` suffix via
  `OffsetDateTime::now_utc().format(&Rfc3339)` — the audit hash and the
  `audit_entries.timestamp` column commit to the same byte string.
- Test fixtures in `src/` are named `Rig`, never `Harness` — `Harness` is a
  shipped domain type in this codebase.
- App-frontend conventions (Svelte 5 runes, Bun, generated bindings, Tauri
  hardening) are a path-scoped rule — `.claude/rules/app-frontend.md`, loaded
  automatically when working under `app/` or `crates/proxenos-app/`.

## Tooling notes

- **sqlx is configured without the compile-time query macros** (they'd require
  `DATABASE_URL` at build time). Use the runtime API; the `sqlx::migrate!`
  macro IS used and works without a live database.
- `Store::open` (in `proxenos-store`) is the only path that takes a Sqlite lock
  and runs migrations; tests use it via a `tempfile::TempDir`.
- `SqliteAuditLog::open` does the genesis-hash startup check; never bypass it
  by constructing the struct directly.
- **Property tests** (proptest) live in `crates/<name>/tests/*_proptest.rs`;
  case count set in code (`ProptestConfig::cases`, currently 1024;
  `PROPTEST_CASES` overrides). Commit `proptest-regressions/` seeds.
  Deterministic table-driven twins live in sibling `*_table.rs`; both kinds
  should exist for any non-trivial invariant.
- **Run the full affected crate (or `cargo test --workspace`) before claiming
  the gate is green — never just `--lib`** (integration tests in `tests/*.rs`
  are skipped by `--lib` and have bitten CI before).

## Where to look

- `README.md` — project overview, crate layout, dependency choices, MSRV, the
  build-prerequisite install matrix.
- `docs/foundation/` — substrate phase PRDs + per-phase summaries
  (`phase-N-summary.md`, the durable "what shipped + invariants").
- `docs/architecture/principles.md` + `amendments/01–07-*.md` — the canonical
  design principles and their refinements.
- `docs/architecture/{identity,capabilities,credentials,sandboxing,network-policy,pool-registry,backends,harness-recipes,routing,endpoint,app,linux-packaging}.md`
  — per-subsystem deep-dives. `docs/architecture/invariants.md` — the
  consolidated normative rules (full text behind this file's checklist).
- `docs/architecture/mesh-cert-crypto-review.md` — the mesh trust crypto mapped
  to established prior art; `landscape.md` — external systems + the
  architectural-validation ledger; `licensing-and-contribution.md` — the
  open-core/AGPL boundary + CLA rules.
- `docs/decisions/` — ADRs (indexed in `docs/decisions/README.md`).
- `docs/prds/v1.0/README.md` + `docs/prds/byzantion/README.md` — the phase
  plans; phase PRDs beside them.
- `docs/build/base-image.md` — sandbox base-image build, Debian-trixie pin,
  byte reproducibility.
- `docs/future/` — minor issues not blocking any release (consult before
  assuming an issue is unknown; header schema in `tools/tracker/README.md`).
  `docs/release-engineering-followups.md` — pre-1.0 release blockers.
- `tools/tracker/README.md` — the docs-as-source-of-truth tracker grammar +
  the GitHub-issue mirror (ADR 0025).
- `docs/naming.md` — naming story + the poleis generation-codename convention.
- `docs/versioning.md` — the SemVer convention + the phase↔version table.
- Per-crate `crates/*/README.md`; `git log --oneline` + `git show <sha>` —
  milestone progress and rationale (verbose by design).
