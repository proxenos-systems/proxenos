# Project Proxenos — agent guide

This file is loaded automatically into every agent session in this repo, so
**keep it lean** (target ≤ ~40k bytes; `scripts/gate.sh` prints a warning
when the file exceeds that): it carries the operational rules and a
one-line-per-item index into the real specs, not the specs themselves. The
authoritative material lives in `README.md`, `docs/foundation/phase-*-*.md` +
`phase-*-summary.md` (substrate), `docs/architecture/principles.md` and
`docs/architecture/amendments/` (design-level),
`docs/architecture/invariants.md` (the complete normative "do-not-break" rules
— this file keeps only a checklist pointing there), `docs/decisions/` (ADRs),
and `docs/prds/` (product PRDs). Read those before making non-trivial changes.

## Status (snapshot — `git log --oneline` is authoritative)

> Maintenance: one SHORT entry per phase (2–4 lines). Close-out detail belongs
> in the phase summary / PRD as-built / subsystem deep-dive / commit bodies —
> link, don't restate. When a phase closes, replace its in-progress entry with
> a short closed one; never grow a paragraph back into this section.

**Closed: foundation phases 1–4** — identity/sessions/hash-chained audit/IPC;
the capability system; the credential broker; the sandboxing substrate
(rootless youki + macOS AVF behind `SandboxRegistry`). Deferred: 4.6 WASM
(`future/0017`) and the degraded-host warn/ack + root-mode pass. Detail:
`docs/foundation/phase-N-summary.md`.

**Closed v1.0 phases** (each: PRD in `docs/prds/v1.0/`, close detail in the PRD
as-built + commit bodies, deep-dive named per entry):

- **1 — pool registry** (`0.1.0`): `proxenos-pools`, the `PoolManage`
  capability, IPC tags 70–79 — the durable contract the inference pipeline
  routes over. Deep-dive: `pool-registry.md`.
- **2 — oMLX adapter** (`0.2.0`): the `BackendAdapter` trait + `MlxAdapter`;
  `reconcile_pools` as the daemon's first periodic task, failure-isolated per
  backend. Deep-dive: `backends.md`.
- **3 — network policy** (`0.3.0`): the egress CONNECT proxy on both backends,
  the `NetworkPolicy` capability through sandbox-create, hostname allow-listing
  at the proxy. Deep-dive: `network-policy.md`.
- **4 — harness recipes** (`0.4.0`): `proxenos-recipes`, `recipe_launch` with
  capability pre-issuance over the shared create core, the seeded Claude Code
  recipe. Deep-dive: `harness-recipes.md`.
- **5 — hosted adapters** (`0.5.0`): Anthropic + OpenRouter adapters, the
  daemon-internal credential resolver, the `sk-ant-oat*` refusal + the
  claude-code recipe arc. Deep-dive: `backends.md`.
- **6 — routing engine** (`0.6.0`): the pure `decide()` engine, preset weight
  tables, the operator-editable route-alias table, IPC 85–90. Deep-dive:
  `routing.md`.
- **7 — unified inference endpoint** (`0.7.0`): `proxenos-endpoint` — both API
  flavors on the loopback host listener AND the per-sandbox inference channel;
  the model rewrite as the only body mutation. Deep-dive: `endpoint.md`.
- **8 — control-plane app + distribution** (`0.8.0`): the Tauri app (five
  surfaces + Settings) over PTY attach (tag 91) and async jobs (92–95);
  signed/notarized DMG, updater, launchd helper, `<state_dir>/config.toml`.
  Deep-dive: `app.md`.
- **9 — LM Studio backend** (`0.9.0`): `LmStudioAdapter` (Local, dual-flavor)
  — the second local engine, the first on Linux. Deep-dive: `backends.md`.
- **10 — Linux app + AppImage** (`0.10.1`–`0.10.4`): the app on Linux behind
  the OFF-by-default `desktop` feature + a systemd user-service lifecycle,
  shipped as the repacked AppImage. Deep-dive: `linux-packaging.md`.
- **11 — Pi + OpenCode harnesses** (`0.11.0`): two more brokered,
  local-model-only recipes; each `setup_command` writes the harness config from
  the injected `$OPENAI_BASE_URL`. Deep-dive: `harness-recipes.md`.
- **12 — windows-native** (`0.12.0`): the HCS Linux-UVM sandbox backend (ADR
  0013) with the `proxenos-hcs-helper` privilege split; flagship recorded on
  Mjolnir. Deep-dive: `invariants.md` "Windows native sandbox".

**Closed byzantion phases** (each: PRD in `docs/prds/byzantion/`, close texts
in the PRD milestone sections, capstone evidence in
`docs/prds/byzantion/results/`):

- **1 — mesh transport** (`0.13.0`): the iroh substrate — custom-relay entry
  gate, cert-format freeze, the daemon mesh supervisor, four-seat validation,
  the iOS Secure-Enclave root (`ios/`).
- **2 — fleet coordination** (`0.14.0`): `proxenos-agora` + the daemon consumer
  (kinds 43→46), the fsn1 cutover, the epoch>1 ceremony; fsn1 graduated —
  permanently SE + `Production`.
- **3 — cross-machine identity** (`0.15.0`): the capability envelope, the typed
  `Requestor` + the envelope-gated mesh ingress (tag 96, kinds 46→49), ceremony
  request v2.
- **4 — fleet-aware routing** (`0.16.0`; ADRs 0017/0018): the engine's fleet
  factors, the RAM-only fleet view (tag 97), inference over the mesh
  (`MeshInference` grant 25, kinds 49→51).
- **5 — fleet discovery & the embedded coordinator** (`0.17.0`; ADRs
  0019/0020): cert/snapshot format v2, ceremony request v3, the seat-side relay
  ceiling, the coordinator serving half embedded in proxd.
- **6 — fleet UI & relay selection** (`0.18.0`; ADR 0021): the mesh-status read
  (tag 98), the Fleet pane, the relay-selection editor, in-app ceiling-only
  ceremony compose.
- **7 — the Windows seat** (`0.19.0`): the control-channel-host extraction,
  Windows credential custody + the first Windows mesh compile (`future/0036`
  closed in full); Mjolnir a permanent seat.
- **8 — the Firecracker micro-VM tier** (`0.20.0`; ADR 0023):
  `FirecrackerBackend`, the virtio-delta guest, capability-scoped tier
  selection (grant 26) + the VM-floor seed flip.
- **9 — writable workspace** (`0.21.0`; ADRs 0026/0027): writable role mounts
  on all four backends — the landlocked in-daemon 9p share plane, vp9fs + the
  VHDX rootdisk on Windows, the `allow_writable_binds` axis.
- **10 — billing & subscription** (`0.22.0`; ADR 0028): relay entitlement with
  zero customer identity — the root-signed voucher, the hosted multi-tenant
  agora gate, `ee/` goes live (`proxenos-entitlementd`), the StoreKit rail;
  fsn1 flipped 2026-08-06.

**Open: gortyn phases 1–3** (generation Γ — grant plane + fleet SSH;
open-ended). PRDs in `docs/prds/gortyn/`; ADR 0029 flips Accepted at
spike close. 1.1 B1–B4 shipped; fleet re-enrolled under UUIDs at epoch
18 (ADR 0030 Accepted; `results/M1.1-b4.jsonl`).

**v1.0 is feature-complete at `0.8.0`** (phases 9–12 are post-feature-complete
extensions of the v1.0 track — additive, still pre-1.0). The remaining work to
a tagged public release is the soft-public-availability gate — checklists in
[`docs/release-engineering-followups.md`](docs/release-engineering-followups.md)
and [`docs/prds/v1.0/phase-8.6-close-checklist.md`](docs/prds/v1.0/phase-8.6-close-checklist.md).

Registered audit kinds total **57**; workspace version **0.22.0** (the
byzantion/phase-10 close). The full version history — every phase close and
patch batch back to `0.0.1` — is the phase↔version table in
[`docs/versioning.md`](docs/versioning.md).

## Release-engineering follow-ups (pre-1.0)

Deliberate pre-1.0 compromises (memory-backend gating, the launch-at-login
`launchctl`→SMAppService revisit, `cargo-semver-checks` baseline, rootless
operationalization, and the AGPL go-public licensing/legal items — ADR 0009)
must be revisited before a tagged release; detail + concrete steps in
[`docs/release-engineering-followups.md`](docs/release-engineering-followups.md).
Separately unscheduled and blocking nothing:
[`docs/prds/repo-correctness-hardening.md`](docs/prds/repo-correctness-hardening.md)
— 40 confirmed repo-wide findings from the 2026-08-01 audit, **1 critical + 6
high**, zero milestones implemented; the critical (fail-open landlock in the FC
9p share server) is byzantion/9.3 code and still live.

## Naming conventions

The project is **Proxenos** (Greek πρόξενος — a citizen of one polis who
brokers for visitors from another). Longer story + the
`project-solenoid`→`proxenos` rename history: [`docs/naming.md`](docs/naming.md)
(old commits and pre-rename audit entries still reference `solenoid-*`;
historical, not rewritten). The rules an agent must apply:

- **`Proxenos`** — prose, headers, narrative. Title-case.
- **`proxenos`** — code identifiers, paths, crate names; lower-case.
- **`PROXENOS_`** — environment-variable prefix.
- **`proxd`** — the daemon binary specifically; `proxd-*` for daemon-bootstrap
  helpers (e.g. `/sbin/proxd-init`).
- **`proxenos-*`** — every workspace crate, all other binaries, and in-guest
  system components the daemon launches.
- **`πρόξενος`** — acceptable in doc flavor; not in normative spec text.
- NOT `Proxenus` / `Proxeny` / `Proxenia` / `Proxen`. The spelling is fixed.
- **Generation codenames** — major generations are Greek **poleis in
  Greek-alphabet order**: `argos` (Α — v1.0; retro-mapped, the `v1.0/` label
  stands) · `byzantion` (Β — mesh). Lowercase in qualifiers/paths, Title-case
  in prose; `vX.Y` is reserved for SemVer. Full rules: `docs/naming.md`.

## Phase & milestone references

Multiple phase tracks share the low phase numbers, so **never write a bare
"Phase N"** — always qualify the track:

| Qualifier | Track | Phases |
|---|---|---|
| `foundation/phase-N` | substrate (closed) | 1 identity · 2 capabilities · 3 credentials · 4 sandboxing |
| `v1.0/phase-N` | v1.0 product — generation Α "argos", label retained (`docs/prds/v1.0/`) | 1 pool · 2 oMLX · 3 network · 4 recipes · 5 hosted · 6 routing · 7 endpoint · 8 mac-app · 9 lmstudio · 10 linux-app · 11 harnesses · 12 windows-native (9–12 post-feature-complete) |
| `byzantion/phase-N` | mesh product — generation Β (`docs/prds/byzantion/`) | 1 mesh-transport · 2 coordination · 3 identity · 4 routing · 5 discovery · 6 UI · 7 windows-seat · 8 firecracker · 9 writable-workspace · 10 billing (all closed) |
| `gortyn/phase-N` | grant plane + fleet SSH — generation Γ, open-ended (`docs/prds/gortyn/`) | 1 grant-model · 2 ssh-stream-bridge · 3 ssh-agent-brokering (all open; later phases append) |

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

On a **non-Linux host the privileged sandbox tests cfg-out and false-pass** — a
green local gate isn't a green Linux gate. To run the REAL gate on a
native-Linux devbox, see [`tools/fleet/README.md`](tools/fleet/README.md).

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
  total **57** (test `proto_audited_markers_match_registered_kinds`).
- IPC error codes are append-only — exactly the **8** strings; every
  `*Error`→wire mapping targets these.
- `auth_methods.parameters` is canonical JSON from a `BTreeMap<&str,&str>`;
  don't change the producer.
- Every consequential audit event carries a requestor — the threaded
  `(actor_user, …)` tuple + the typed `Requestor` enum
  (`Session`/`Kernel`/`FleetPeer`); no path collapses attribution to "the
  local operator" or assumes one user. `UserId` is the seat abstraction;
  multi-seat is additive, zero-migration.

### Capabilities
- The capability framework is the architectural keystone (Principle 16): every
  consequential operation is capability-mediated — adding one without a check
  is a structural violation.
- `CapabilityCheckPass` has no public constructor; only
  `CapabilityEngineImpl::check` builds it.
- The `Attenuable` partial order is canonical; `attenuate` is bounded (child ≤
  parent).
- `CapabilityGrant` / IPC `oneof body` tags are append-only: caps 20–24, creds
  30–36, sandbox 40–45, 46–49 RESERVED (WASM, `future/0017`), network 60–61,
  pools 70–79, recipes 80–84, routing 85–90, PTY attach 91, async jobs 92–95,
  mesh/fleet reads 96–98, installed-grants read 99; grant variants 22–26 (tag 6 retained decode-only →
  the maximal tier set); message-field and sandbox-proto tags too. The full
  tag map lives in invariants.md §Capabilities.
- `SandboxLifecycle` carries two attenuation axes: the allowed-isolation-tier
  set (empty = bottom; a `{SeparateKernel}`-attenuated grant makes the VM floor
  mandatory) and `allow_writable_binds` (gates writable host `Bind`s only;
  absent on the wire ⇒ `true`).
- `grant_kind_str` / `binding_kind_str` discriminants are append-only.
- Capability templates are append-only; owner set = **8** (a fresh owner
  session's `capabilities_issued` = **7**); `SandboxExec` is NOT seeded —
  minted per-sandbox like `CredentialUse`.
- `CapabilityIssue` is intentionally UNBOUNDED in v1 (ADR 0007 D2); do NOT add
  a delegation bound to the wire RPC.
- `capability.*` audit kinds and `capability.denied` reason strings are
  append-only.
- Async jobs add no authority and no audit kinds: the submit doors run the sync
  internals verbatim; jobs are in-memory, session-scoped, restart-non-surviving.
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
- `use_handle` re-validates `authorizing_capability` on every call; the check
  order is load-bearing.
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
  append-only (1–7 set, 8–11 reserved, `credential_env` 12, PTY 13–16).
- PTY attach (tag 91) adds no new authority: gated exactly like exec, refusals
  BEFORE the mode switch; no reattach in v1.0 (`docs/future/0019`).
- The seccomp profile is allow-list (`SCMP_ACT_ERRNO(EPERM)` default); adding a
  syscall is security-sensitive.
- Rootless is the default, root the auto-detected fallback (ADR 0008); cgroup
  pathing and RO-rootfs-vs-landlock differ per mode; degraded-host warn/ack is
  a pre-release step.
- `TerminationReason` is observation-based (`exit_code = -1` the sentinel);
  `SandboxControlHello.nonce` is never persisted.
- `reconcile_at_startup` orphans ALL Linux daemon-restart survivors; kills are
  ALWAYS cgroup-scoped, never a raw `kill(pid)`.
- The 9 `sandbox.*`, 4 `network.*`, and 7 `backend.*`/`pool.*` audit kinds and
  their reason/discriminant sets are append-only.
- v1.0 egress is the ONLY off-box path and is **CONNECT-passthrough only** —
  the proxy never terminates TLS; DNS allow-listing at the proxy by hostname
  (no resolver/nftables); MITM refused at sandbox-create (`future/0013`).
- macOS vsock splits control (52000) from data (52001 egress · 52002
  inference); a further data-plane port needs the same documented
  justification; egress/inference carry no nonce handshake by design.
- AVF: spec mounts → virtio-fs + guest tmpfs via cmdline tokens;
  `DaemonSocket` skipped (vsock-only); RO comes from `EROFS`, not in-guest
  landlock/seccomp (`docs/future/0011`); the guest image is SHA-256-validated
  at unpack.
- Daemon runtime needs `libseccomp.so.2`; `libcontainer`/`libcgroups` pinned
  `=0.6.0`; `arcbox-vz` pinned `=0.1.6` + vendored under `third_party/` — each
  pin is a security review.

### Backends, pools & recipes
(Full text: invariants.md §Sandboxing pool/adapter/recipe bullets; deep-dives
`backends.md` / `pool-registry.md` / `harness-recipes.md`.)
- Pool-registry contract: liveness is advisory, never ground truth;
  `reachability`/`residency`/`enabled` are orthogonal axes; pools are created
  ONLY by the probe write surface; `endpoint_url` is node-local and never
  crosses a node boundary; unclassified models route conservatively.
- A probe NEVER faults a model in to measure it; a `BackendAdapter` is the ONLY
  component that talks to a backend endpoint; pools are generative-only;
  down-backend probes are no-churn; `last_probed_at` is registry-stamped.
- Hosted pools are always `Resident` under `PagingPolicy::Hosted`;
  `model_filter` applies before upsert; credential failure IS probe failure
  (401 → invalidate → re-resolve → retry ONCE); resolved secrets never reach
  logs/errors/audit; no static price tables.
- The local engines (oMLX, LM Studio, vLLM, llama.cpp) are `Local`; LM Studio /
  vLLM / llama.cpp are dual-flavor — admitted on BOTH `flavor_admits_kind` arms
  and routing without `allow_hosted` (each has a direct guard test). Per-adapter
  probe rules (residency degeneracy, never storing server paths,
  destructive-empty, `Bearer` + retry-once) are normative in invariants.md.
- Harness recipes: `recipe_launch` pre-issues EXACTLY the recipe's declared
  grants (`RecipeManage`-gated; tier + network policy direct-scoped; credential
  handles issued before create; `SandboxExec` name-scoped) — never an unbounded
  factory; the 3 `recipe.*` kinds are append-only; the default seed is silent +
  sentinel-gated.
- Tier-aware role mounts are per-ROLE: on Linux × `NativeVm` the workspace role
  is a 9p share iff a path is supplied, the HARNESS role guest tmpfs ALWAYS;
  the seeded brokered recipes request the VM floor, the interactive +
  `register` variants pin container.

### Linux micro-VM sandbox — Firecracker
- The Firecracker backend (ADR 0023) is the fourth backend, third VM twin
  behind the frozen registry — one external micro-VM per sandbox, mux trio
  bound before `InstanceStart`; its reconcile is identity-checked `killpg`
  then orphan; no `unsafe`.
- Writable host `Bind`s ride the in-daemon 9p share plane (mux 52003–52006,
  max 4; rw-only, ro refused typed); each connection serves on a dedicated
  landlocked thread — the SOLE fs boundary, fail-closed on landlock-less
  kernels; symlink creation admitted under the ADR 0027 target-containment
  policy via the vendored `p9` (`third_party/p9`, `[patch.crates-io]`).

### Windows native sandbox — HCS Linux-UVM
- One Hyper-V micro-VM per sandbox via HCS behind the frozen registry (ADR
  0013, the AVF twin); three per-UVM HvSocket ports mirror the vsock split;
  `proxenos-hcs` is the sole NEW allowed-`unsafe` crate (Windows-only).
- Privilege split: the per-user daemon NEVER runs as SYSTEM/elevated for HCS —
  the narrow `proxenos-hcs-helper` (LocalSystem floor) owns the lifecycle over
  a scoped named pipe; HvSocket bind is SDDL-principal-gated.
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
- The mesh address IS the Ed25519 iroh `EndpointId` (no overlay IP); a name
  binding is authoritative ONLY via a phone-rooted-chain signature; the
  coordinator publishes but never signs.
- Transport is iroh (QUIC/TLS 1.3) behind the `MeshTransport` seam — the
  `mesh` feature ON by default (ADR 0015 addendum; runtime stays
  `[mesh]`-table-gated); admission is the `after_handshake` membership gate,
  applied symmetrically (dial-side too); relays are self-hosted (n0 never a
  production path).
- Cert/snapshot formats are v3 (ADRs 0019/0030): per-type domain labels, the
  signed relay set, the canonical device-UUID grammar at mint AND verify,
  duplicate endpoint/capability bindings refuse the snapshot; strict v3-only
  verifiers (v1/v2 retained refusal fixtures); the byzantion/1.2 freeze
  discipline stands; verifier policy is strictness-only.
- The mesh supervisor tears down revoked live connections on epoch advance
  (sweep every tick); `[mesh]` config is file-only, `verifier_policy` absent =
  Production; the ALPN registry is append-only (`proxenos/ssh/1` BOUND at
  gortyn/1.1 — its sweep clause is guarded at the admitted-services WRITE site,
  not by `ConnKind::Ssh` scoping); mDNS platform-default ON except macOS.
- `proxenos-agora` is distribution + naming, never enforcement/signing —
  RAM-only ZDR state, verify-on-ingest, caller-owned install-iff-greater, the
  directory advisory-only (no member IPs).
- fsn1 is GRADUATED: the durable SE root under `Production`, permanently —
  never a posture downgrade.
- External-signer minting keeps the ⑥ stamping discipline; the iOS shim is
  marshaling-only; the committed vectors under
  `crates/proxenos-mesh-cert/tests/vectors/` are the cross-language conformance
  contract.
- Proxenos Root's egress is BOUNDED (exactly two origins) and the eight
  ceremony/signing files stay byte-unchanged — asserted by
  `ios/tools/assert-bounded-egress.sh` (runbook-invoked; no iOS CI lane).
- The ceremony request schema is v4 (ADR 0030): the structural
  `existing`/`new` split — a `new` member never carries a uuid; the phone
  allocates — REQUIRED `installed_epoch` (refuse-never-skip-ahead floor);
  Proxenos Root accepts v4 ONLY.
- The relay ceiling is enforced seat-side: effective = authorized ∩
  `relay_selection` (never widens); config `relay_urls` is bootstrap-only
  (epoch 0); out-of-ceiling dial hints STRIP, never refuse; de-authorized
  relays sweep on selected-path attribution.
- The coordinator serving half is EMBEDDED in proxd (ADR 0020):
  `serve_coordinator` default-false, ONE state/ONE gate, served traffic never
  audited, no store/audit crate edge (the CI `cargo tree` deny-step); the
  RELAY half never enters proxd.
- The hosted multi-tenant relay is entitlement-gated (ADR 0028): admission is
  the singular predicate — a `tier=paid` voucher for root R AND membership in
  R's verified snapshot, NO exempt path; RAM-only, ZDR-green; a BYO relay is
  private by construction.
- The seat boundary is ENFORCED at the mesh ingress (envelope-gated dispatch
  with `FleetPeer` attribution); the host listener gained nothing.
- A FIRST bind on the Apple rail confirms liveness with the App Store Server
  API and fails CLOSED; only signed fields decide; existing subscribers never
  wait on Apple.
- The mesh-status read (tag 98) is RAM-only advisory and carries nothing about
  served coordinator traffic; `gate_reason` is the ONE relay-authored field —
  UNTRUSTED display text, length-bounded twice, classified into
  project-authored copy.
- The app's ceremony composer is ceiling-only over unchanged membership; the
  phone's diff + replay ledger remain the gate — the app never signs and holds
  no key custody.
- The fleet inference data plane is envelope-gated and sweep-covered
  (`proxenos/inference/1`, grant 25; ONE rewrite on the serving seat; hosted
  never offered cross-node).
- The cert binds authorization (`role`, `allowed_routes`, chain position);
  mutable operational policy lives in the coordinator/`ee/` layer (ADR 0012).
- Self-host has no plaintext mode: backends are localhost-only, reached
  through the encrypted mesh; a non-loopback `endpoint_url` on a local backend
  refuses `bad_request` (dev hatch `PROXENOS_ALLOW_NONLOCAL_BACKENDS`, never a
  shipped posture).
- A `device_uuid` is permanently bound to its first enrollment — re-enrolling
  means a NEW identity, never a retired one (a reused one silently revives
  every grant scoped to it); ADR 0030 (Accepted) returned it to ADR 0011's
  phone-minted UUID at cert/snapshot v3 (epoch-18; tombstones detect
  reuse).
- Device/root signing is P-256/ECDSA, hardware-resident, exactly one algorithm
  per cert `format_version` (the sole migration hook); three keys kept
  distinct (root · transport · capability). v1.0.0 ships NO device cert.
- A cert's Ed25519 key slots are validated by the validator, not by their
  consumers: a non-empty `capability_pubkey` is 32 bytes, canonical, and
  **exactly prime order** (mint AND `verify_cert`); `endpoint_id` is 32 bytes
  at `verify_cert`; envelope clause 3 uses `verify_strict`. A low-order slot
  admits a forgery needing no private key.

### Factor-signed grant plane (gortyn/phase-1, ADR 0029)
- Enforcement is `off`/`audit`/`on`, default off (arming without `[mesh]`
  refuses startup); install is iff-strictly-greater on `seq` and a park is not
  a rejection; the seat names itself by SOLE binding (a tie resolves to none)
  and an unownable seat authorizes nothing; ONE staleness predicate serves the
  verdict and the read; the 3 `grant.*` kinds are append-only and
  `set_installed` carries the anchor + the revoked ids; tag 99 is a local
  `SystemMetadata` read that returns the whole set in signed order, never a
  verdict — `GrantObserve` is the recorded split with two triggers, one of
  which (an a2a grant-read op) fails open.

## Workflow conventions

- For any new milestone or non-trivial change, **propose a plan first** and
  wait for explicit greenlight before writing code. Call out: scope, normative
  specs touched, dep additions, decisions worth vetoing, and the acceptance
  criteria you'll verify against. The skeleton and its **hard-requirement**
  blocks — data inventory · custody table · approval surface (any signed format
  or human authorization) · disclosure — are
  [`docs/plan-template.md`](docs/plan-template.md); read it before drafting.
- After implementation, run the acceptance gate locally before claiming ready.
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
  `/draft-commit` drafts from the staged diff; review per the rule above.
  Locally-drafted messages add a `Draft-Provenance:` trailer; `Co-Authored-By`
  stays for the code. Tooling: `tools/offload/README.md`.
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

### App frontend (`app/`, v1.0/8.3+)

- **Svelte 5 runes ONLY — no stores, no `$:`, no legacy reactivity**;
  `svelte-check` is in the gate (CI `app` job) beside the ts-rs codegen drift
  check.
- **Bun is package manager + script runner only** (pinned `.bun-version`;
  `bun.lock` committed); Vite stays the bundler; nothing shipped executes
  under Bun.
- **Frontend types are generated, never hand-written**: `cargo test -p
  proxenos-app --lib` regenerates `app/src/lib/bindings/`; commit the output
  (CI fails on drift). `app/src/lib/ipc.ts` is the only file naming
  invoke-command strings.
- Tauri hardening: CSP pinned, no remote content, permissions `core:default` +
  `dialog:default` only.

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
