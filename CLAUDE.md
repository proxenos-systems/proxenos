# Project Proxenos — agent guide

This file is loaded automatically into every agent session in this repo, so
**keep it lean** (under the ~40k-character editor warning): it carries the
operational rules and a one-line-per-item index into the real specs, not the
specs themselves. The authoritative material lives in `README.md`,
`docs/foundation/phase-*-*.md` + `phase-*-summary.md` (substrate),
`docs/architecture/principles.md` and `docs/architecture/amendments/`
(design-level), `docs/architecture/invariants.md` (the complete normative
"do-not-break" rules — this file keeps only a checklist pointing there),
`docs/decisions/` (ADRs), and `docs/prds/v1.0/` (product PRDs). Read those
before making non-trivial changes.

## Status (snapshot — `git log --oneline` is authoritative)

**Foundation phases 1–4 closed; the v1.0 product phases (`docs/prds/v1.0/`) are
next.** Phase 1 (identity, sessions, daemon, hash-chained audit, IPC), Phase 2
(capability system), Phase 3 (credential broker; macOS 3.1–3.10 + Linux/WSL
validation 3.11–3.12), and Phase 4 (sandboxing substrate) all shipped. Phase 4:
**4.1–4.5 + 4.7 + the ADR-0007 hardening + 4.8 + 4.9 (Linux + macOS-AVF live e2e) +
the AVF virtio-fs/writable-scratch milestone + 4.10 (phase close)** — native-Linux
(`libcontainer =0.6.0`, rootless-by-default per ADR-0008) and macOS AVF backends,
composed behind `SandboxRegistry` on the kernel; per-sandbox control-channel-only
listeners (no in-sandbox daemon session); host-facing sandbox-management IPC RPCs at
tags 40–45; on AVF, spec mounts realize as virtio-fs shares + a guest tmpfs.
**Remaining:** 4.6 (WASM backend, deferred to v1.x — now positioned as the sibling component-host primitive + `strategos` resident orchestrator; see `docs/future/0017`) and a pre-release degraded-host
warn/ack + root-mode coverage pass (`docs/release-engineering-followups.md`).

**v1.0 product work has begun:** `v1.0/phase-3` (network policy) is built through
milestone 3.8 — egress proxy (`97c7dab`) + Linux backend wiring (`a85f924`) + macOS AVF
backend (vsock **52001**). The **allow AND deny paths are proven on BOTH backends** (Linux:
youki-0010 resolved — egress socket hard-linked into the per-sandbox control dir + netns
`lo` up via a transient `CAP_NET_ADMIN` grant+drop; macOS/3.5: a second per-VM egress
listener on vsock 52001 + an in-guest relay, with the cap-drop gated to the Linux path so
the AVF guest root keeps its caps). **3.7 shipped** — a real `NetworkPolicy` capability is
threaded through sandbox-create (`SandboxCreateRequest.network_policy_capability_id`, field 4)
and gated: a create-time `requested ⊆ grant` attenuation check plus the proxy's per-connection
re-check; the allow-path live E2E on both backends asserts `network.connection_allowed`
(authorized by the issued cap) + a spliced tunnel. **3.6 reconciled** — the as-built empty-netns +
HTTPS_PROXY-relay egress subsumes the planned DNS resolver (allow-listing is enforced at the
proxy by hostname; no daemon-side resolver / nftables ship in v1.0; a DNS transparent proxy +
`network.dns_query` are reserved for v1.x). **3.8 observability shipped** — the egress proxy
now writes the `network_connections` table (INSERT at the allow/deny decision, UPDATE at close;
fail-closed) and `list_recent_network_events` (tag 61, owner-scoped via a `sandboxes` JOIN, no
cap gate) pages over it, plus the `proxenos-test-client network events` subcommand. **3.8
real-internet validation shipped** — a `git clone` over verified HTTPS allow/deny E2E on BOTH
backends (opt-in `PROXENOS_LIVE_INTERNET_TESTS`, layered on the youki/AVF skips) + the macOS AVF
guest image gaining `ca-certificates`+`git` (the Linux base already shipped them), closing the
3.7 `-k` gap; full Claude-Code-in-sandbox dogfooding deferred to v1.0/phase-4 (harness recipes
+ a Node image layer + phase-2 inference — delivered there up to the in-sandbox plain-http
inference hop, `docs/future/0016`). **3.9 reconciled** — the MITM deep-audit *engine*
(a TLS-terminating proxy) is deferred to v1.x; the create-time **guardrail shipped** (a
`SandboxCreate` whose policy sets `mitm_enabled=true` is refused at the gate, never silently
downgraded to plaintext — `docs/future/0013`). **3.10 shipped** — the phase-3 docs pass +
close-out (the `docs/architecture/network-policy.md` subsystem deep-dive + this doc/invariant
reconciliation). The one item it left open — `get_network_policy_for_recipe` (tag 60), a
**v1.0/phase-4** deliverable by nature (it needs the recipe registry) — **resolved at v1.0/4.5**
(the handler now returns a recipe's declared `NetworkPolicy`, `RecipeManage`-gated like its
`GetRecipe` sibling), so **v1.0/phase-3 is now fully closed (3.1–3.10) and the workspace is
stamped `0.3.0`** — the early-shipped network-policy reconcile the versioning convention
anticipated.

**`v1.0/phase-1` (pool registry) closed (1.1–1.7, version `0.1.0`)** — the `proxenos-pools` crate
+ `0004` migration, `SqlitePoolRegistry` (read/write/management surfaces), the `PoolManage`
capability (grant tag 23, owner-seeded), the ten `PoolManage`-gated IPC RPCs (tags 70–79) with
daemon-stamped node identity, and the `proxenos-test-client` `backend`/`pool` subcommands. The
durable contract the inference pipeline routes over (phase-2 probes populate it; phase-6 routes;
phase-5 prices hosted pools); subsystem deep-dive in `docs/architecture/pool-registry.md`. The
other v1.0 phases are PRD-staged in `docs/prds/v1.0/`.

**`v1.0/phase-2` (oMLX backend adapter) closed (2.1–2.5, version `0.2.0`)** — the
`proxenos-backends` crate: a `BackendAdapter` trait + `MlxAdapter` that probes a registered oMLX
backend (`/health` liveness, `/openapi.json` → `.info.version`, `/v1/models/status` per-model
load state) and maps it onto the phase-1 registry — backend reachability/version/ceiling, one
pool per generative model with residency + facts. `reconcile_pools` (a pure fn over a registry
handle + an adapter slice, so the `wiremock` E2E drives it directly) is the daemon's **first
periodic background task** (`PROXENOS_POOL_PROBE_INTERVAL`, default 30s; the `tokio::interval`'s
immediate first tick doubles as the startup probe), failure-isolated per backend. The first
*producer* of pool-registry data (phase-1 defined the contract, phase-6 will route over it). The
2.2 write-surface extension (`record_backend_probe` replacing `set_backend_reachability`;
`last_probed_at` stamping) was the only touch to closed phase-1 code — blob-only, no migration,
no IPC tag. Five load-bearing invariants (never-fault-in-to-measure; the adapter is the only
component that talks to a backend; generative-only `{llm,vlm}` allow-list pools; down-backend
no-churn; registry-stamped `last_probed_at`). Subsystem deep-dive: `docs/architecture/backends.md`
(generalized from `omlx-adapter.md` at v1.0/5.5 — the trait, all three adapters, the resolver).

**`v1.0/phase-4` (harness recipes) closed (4.1–4.7, version `0.4.0`)** — the `proxenos-recipes`
crate: `HarnessRecipe` (the declarative harness-launch spec: mounts, env, network policy,
endpoint config, lifetime) + migration `0005` + `RecipeStore`/`RecipeRegistry`, the
`RecipeManage` capability (grant tag 24, owner-seeded), recipe IPC at tags 80–84 (+ the tag-60
closure that stamped `0.3.0`), and `recipe_launch` — `resolve_launch` (the pure half; injects
the `DaemonSocket` control mount — platform plumbing, never recipe content) + **capability
pre-issuance** (the launch mints and returns the lifecycle/exec/network caps from the recipe's
declared grants; the caller cannot widen them) over the create core shared with sandbox-create.
The seeded Claude Code default recipe (stable id; `npm install -g @anthropic-ai/claude-code`
setup; `HOME`/`TMPDIR=/work`; `base_url` WITHOUT `/v1` — see the suffix convention in the
deep-dive) and Node 24 LTS in both guest images via a digest-pinned donor stage (Linux artifact
68 MB, well under the 200 MB ceiling — `future/0015` §1 stays deferred). **Live-proven on BOTH
backends** (AVF 3/3 + youki 2/2, incl. the real npm install through the egress proxy and
in-guest `claude --version` = 2.1.170 on each); the 4.7 validation: **host-level claude → oMLX
works, validated live**; in-sandbox plain-http inference is a documented v1.0 limitation
(`docs/future/0016` — phase-7's brokered endpoint is the designed resolution). Audit kinds
`recipe.{registered,removed,launched}` (36 → 39). Subsystem deep-dive:
`docs/architecture/harness-recipes.md`.

**`v1.0/phase-7` (unified inference endpoint) closed (7.1–7.5, version `0.7.0`)** — the
`proxenos-endpoint` crate (axum, the one new dep): both API flavors + `/v1/models` over
an opt-in loopback-only host listener AND the **per-sandbox inference channel**
(`Mount::InferenceSocket`, proto tag 4, injected iff the recipe targets
`proxenos://broker`: Linux `inference.sock` in the control dir; AVF the third per-VM
vsock port **52002**, no handshake — the listener is the attribution; in-guest the
agent's loopback pump at `127.0.0.1:52002`). Dispatch: flavor hard-filter → alias
routing → the model rewrite as the ONLY body mutation (headers verbatim minus the
ingress auth strip) → bind-time credential attach (consumer `endpoint_dispatch`) →
before-first-byte-only failover → SSE byte pass-through with balanced `RouterState`
counters (finally fed); `route.decided` per request with structural attribution.
**Decision 7 amended as-built:** the seed targets **`proxenos/default`** →
`AliasTarget::Any` (no class floor — a policy target; floors/gate/scorer untouched), so
the seeded **`claude-code`** recipe works out-of-box with zero operator action.
**The flagship (acceptance #8, no fallback) closed on BOTH backends, recorded
2026-06-12** (AVF: flagship + the hosted-bound variant, claude replied through the
channel to local oMLX with the pool left unclassified; youki: against oMLX over LAN,
zero Linux-side live-found bugs). Four AVF-live-found bugs fixed + pinned (`ce4a492`);
`future/0016` resolved-for-brokered; **the egress-proxy diff across the phase is
empty**. Deep-dive: `docs/architecture/endpoint.md`.

Registered audit kinds total **43**; workspace version **0.7.0**.

**`v1.0/phase-5` (hosted adapters) closed (5.1–5.5, version `0.5.0`)** —
5.1 (groundwork: `PagingPolicy::Hosted`, `BackendConfig.credential`/`model_filter`), 5.2
(the daemon-internal credential resolver: `Broker::resolve_for_daemon` + `CredentialResolver`
resolve-and-cache, `credential.resolved` kind 40, the `sk-ant-oat*` enroll/rotate refusal,
`--credential` flag), 5.3 (the two hosted adapters), 5.4 (recipe credential-handle wiring),
and 5.5 (recipes/live validation/close) — the flagship live e2e is proven on BOTH backends
(AVF + youki runs recorded below).
**5.3:** `AnthropicAdapter` (paginated `/v1/models`, `x-api-key`+`anthropic-version`) +
`OpenAiCompatibleAdapter` (OpenRouter first instance: `/models`, `Bearer`, opportunistic
`context_length`/`pricing`→cost-vector/`modality` enrichment) on the phase-2 `BackendAdapter`
trait; the probe gained `Option<&Secret>`; `DiscoveredPool` gained a `cost_vector`;
`AdapterError::Unauthorized` (401). The reconcile resolves the backend's credential through the
5.2 resolver, applies `model_filter` (prefix, before upsert; adapter stays filter-unaware), and
runs the 401 → invalidate → re-resolve → retry-once orchestration (credential failure IS probe
failure: `Unreachable` + fresh stamp, never an abort). **Grounding-forced revision (approved):**
the live `/v1/models` returns per-model `max_input_tokens` + a `capabilities` tree (the design
notes assumed neither), so `AnthropicAdapter` populates `context_window` from `max_input_tokens`
and Vision from `capabilities.image_input.supported`. No proto/wire/audit-kind change (kinds stay
40). Live-captured fixtures committed under `tests/fixtures/{anthropic,openrouter}-2026-06-10/`.
**5.4:** the phase-4 `RecipeError::Unsupported` credential rejection is gone — `recipe_launch`
issues a session-bound credential handle per `CredentialHandleRef` (mints a minimal `CredentialUse`
cap → checks it → `issue_handle`, mirroring the `NetworkPolicy` pre-issuance) and appends the
`EnvValue::Credential` spec entry; the supervisor's foundation-4.9 spawn-time injection does the
rest (zero new injection code). **Env precedence per name** (the flavor's api-key var is the
*credential slot*): `credential_handles` replaces the keyless placeholder (and any colliding
`extra_env`) as its sole source; `*_BASE_URL`/`*_MODEL` stay endpoint-controlled (a credential
targeting them is a launch error); duplicate credential `env_name`s are a launch error; `extra_env`
never carries a key past the placeholder (real keys go through the broker — a `recipe get` dump
never holds plaintext). `RecipeLaunchError::Credential` names the enroll step. The in-guest
exact-value env assertion rides the 5.5 `claude-code-api` live run.
**5.5:** the recipe arc (design-notes decision 3) — the seed renamed **`claude-code-local`**
(seed-name only; same stable id, no migration), **`claude-code-api`** documented + registered
programmatically (NOT seeded: a UUID `CredentialHandleRef` can't live in a seed row;
`claude_code_variant` builds it — base-url override derives the matching egress destination,
`--credential` fills the flavor's API-key slot — and `recipe register` gained
`--base-url`/`--model`/`--credential`), and the **`claude-code-subscription`** mount-pattern
runbook (config-dir mount + OAuth hosts allow-listed, NO `credential_handles`; date-stamped
policy basis; **interactive-only / never-strategos stated as normative**) — runbooks in
`docs/architecture/harness-recipes.md`. The **flagship live e2e**
(`drive_live_claude_code_api_flagship`, both-backend wrappers; gated
`PROXENOS_LIVE_INTERNET_TESTS` + `PROXENOS_LIVE_ANTHROPIC_API_KEY`, `claude-haiku-4-5`-pinned):
enroll a real key → register `claude-code-api` → AVF launch (real npm install through the
CONNECT egress) → the 5.4 in-guest exact-value `$ANTHROPIC_API_KEY` sha256 assertion → a real
`claude -p` round-trip against `api.anthropic.com` through the CONNECT egress (the first
fully-working in-sandbox harness; `future/0016` doesn't apply to a real-https endpoint) →
sandbox-attributed `handle.used` + `recipe.launched` + chain verify. **AVF run recorded
2026-06-11 UTC (22.2s wall): npm install OK through the egress, in-guest exact-value key,
claude replied `proxenos` via an allowed CONNECT to `api.anthropic.com:443`. Youki (x86_64)
run recorded 2026-06-11 UTC (~13s wall; suite 3/3 in 29.76s incl. the `claude-code-local`
rename re-verifications): the same three assertion lines, claude replied `proxenos`.** Docs: `omlx-adapter.md`
generalized → **`docs/architecture/backends.md`** (chosen over a sibling `hosted-adapters.md`
— the three adapters share the trait/reconcile/invariant text); invariants updated (hosted
semantics, `model_filter`, credential-failure-is-probe-failure, the 5.4 slot precedence, the
subscription rule).

**`v1.0/phase-6` (routing engine) closed (6.1–6.5, version `0.6.0`)** — the
`proxenos-routing` crate: the pure `decide()` engine (resolve target → hard
filters → six-factor scorer → ranked chain + per-candidate explanations, or
`NoEligiblePool` near-misses), the four documented preset weight tables behind the
`RouteScorer` trait (the `future/0017` seam; `HostedOnlyWhenFlagged` **retired** —
the hosted gate is structural/fail-closed, not a preset), the operator-editable
**route-alias** table (migration `0006`, seeded `proxenos/{small,mid,large,frontier}`,
deterministic alias ▸ exact-model ▸ not-found resolution with documented shadowing),
and `RouterState` (per-backend in-flight headroom, phase-7-fed). 6.1 types/derivation/
storage; 6.2 the engine (the scenario table is the phase's center of mass; the sixth
`capability` factor added here for `PreferLargestModel`); 6.3 kernel + IPC tags 85,
87–90 + the test-client; **6.4 the bench trigger** — `BackendAdapter::trigger_bench`
(throughput's only writer; the periodic probe still never benches), `MlxAdapter`
against oMLX's `/admin/api/bench/*` (grounded live: `start` → poll `/results` →
`gen_tps`), tag 86 `calibrate_pool` (`gate_pool_manage`), hosted → typed
`Unsupported`; the calibrate handler is the **one dispatch-reachable
`resolve_for_daemon` caller** (a narrowing — backend's own bind-time credential,
`PoolManage`-gated, plaintext never returned; honest `pool_calibrate` consumer); 6.5
docs + close. Audit kinds `route.{decided,alias_set,alias_removed}` (40 → 43, the
scorer set `default_v1` append-only). No new audit kind in 6.4 (advisory throughput
write). Subsystem deep-dive: `docs/architecture/routing.md`. The long-RPC async-status
pattern (`calibrate_pool` + `recipe_launch`) is recorded as `docs/future/0018`.

Per-milestone detail lives in `docs/foundation/phase-N-summary.md` and the commit
bodies (`git show <sha>` is verbose by design — what changed, tests added, deps,
and PRD deviations with rationale); this snapshot stays high-level on purpose.

## Release-engineering follow-ups (pre-1.0)

Deliberate pre-1.0 compromises (memory-backend gating, macOS code-sign detection,
`cargo-semver-checks` baseline, rootless operationalization, and the AGPL
go-public licensing/legal items — ADR 0009) must be revisited before a tagged
release. Detail + concrete steps in
[`docs/release-engineering-followups.md`](docs/release-engineering-followups.md).

## Naming conventions

The project is **Proxenos** (Greek πρόξενος — a citizen of one polis who brokers
for visitors from another). See [`docs/naming.md`](docs/naming.md) for the longer
story and the `project-solenoid`→`proxenos` rename history (old commits and
pre-rename audit-log entries still reference `solenoid-*`; those are historical and
intentionally not rewritten). The rules an agent must apply:

- **`Proxenos`** — prose, headers, narrative. Title-case.
- **`proxenos`** — code identifiers, paths, crate names; lower-case.
- **`PROXENOS_`** — environment-variable prefix.
- **`proxd`** — daemon binary specifically (Unix-daemon convention). Also
  `proxd-*` for daemon-bootstrap helpers (e.g. `/sbin/proxd-init`).
- **`proxenos-*`** — every workspace crate; all other binaries
  (`proxenos-test-client`, `proxenos-doctor`, `proxenos-agent-entrypoint`);
  in-guest system components the daemon launches (e.g.
  `/sbin/proxenos-agent-entrypoint`).
- **`πρόξενος`** — acceptable in doc flavor; not in normative spec text.
- NOT `Proxenus` / `Proxeny` / `Proxenia` / `Proxen`. The spelling is fixed.

## Phase & milestone references

Two phase tracks share the numbers 1–4, so **never write a bare "Phase N"** — always
qualify the track:

| Qualifier | Track | Phases |
|---|---|---|
| `foundation/phase-N` | substrate (closed) | 1 identity · 2 capabilities · 3 credentials · 4 sandboxing |
| `v1.0/phase-N` | v1.0 product (`docs/prds/v1.0/`) | 1 pool · 2 oMLX · 3 network · 4 recipes · 5 hosted · 6 routing · 7 endpoint · 8 mac-app |

- **Milestones are dotted `phase.milestone`**, qualified outside their own phase doc:
  `foundation/4.10`, `v1.0/3.4`. (Early `v1.0/phase-3` commits used the original
  `M.x`/`N.x` labels — `M.1`/`N.1`→`3.1`, `N.3`→`3.3`, `N.4`→`3.4`; history not rewritten.)
- **`v1.0` names the product generation / release target, not the current SemVer
  version** — per SemVer we are pre-`1.0` (`0.x` now), developing toward the v1.0 release
  at `1.0.0`; see Versioning conventions.

## Versioning conventions

- **We follow [SemVer](https://semver.org/): the version reflects API stability and
  compatibility, not the roadmap generation.** We are **pre-1.0 (`0.x`)** — the public
  surface (IPC/proto, broker/sandbox APIs) is still changing, which is exactly what
  `0.y.z` signals. **Within `0.x`, the minor digit tracks the v1.0 phase number:** bump to
  `0.N.0` when **v1.0/phase-N closes**; patches (`0.N.x`) are fixes / docs / housekeeping
  during that phase's development. The version is a progress ledger — `0.5.0` means
  v1.0/phase-5 is done. `1.0.0` is the
  **first stable public release** — the v1.0 product feature-complete and the API
  committed stable (the acceptance gate in `docs/prds/v1.0/README.md`). After `1.0.0`,
  strict SemVer: breaking → major, compatible feature → minor, fix → patch. Applies to
  every crate using `version.workspace = true`.
- **Roadmap generations align with SemVer releases by design,** so the two read
  together: **v1.0** ships as **`1.0.0`**; **v1.1** (Lemonade) / **v1.2** (vLLM) are
  backwards-compatible additions → **`1.1.0`** / **`1.2.0`** (minor); **v2.0** (mesh) is
  the next major generation → **`2.0.0`**. The `vX.Y` name is the roadmap label; the
  SemVer version is what ships.
- **Progression** (the foundation milestones predate this convention — they bumped
  patch-only per phase close, and that history stands): `0.0.1` (foundation 1–2) → `0.0.2`
  (foundation 3) → `0.0.3` (`v1-prelim-housekeeping`) → `0.0.4` (doc-census / housekeeping)
  → `0.1.0` (**v1.0/phase-1 close**, milestone 1.7 — the first **minor** under the
  phase-tracked scheme) → `0.2.0` (**v1.0/phase-2 close**, milestone 2.5 — the oMLX backend
  adapter) → `0.3.0` (**v1.0/phase-3 close**, stamped at v1.0/4.5 when tag-60 resolved — the
  early-shipped network-policy reconcile, see the one-time artifact below) → `0.4.0`
  (**v1.0/phase-4 close**, milestone 4.7 — harness recipes) → `0.5.0` (**v1.0/phase-5
  close**, milestone 5.5 — hosted adapters) → `0.6.0` (**v1.0/phase-6 close**,
  milestone 6.5 — routing engine + the bench trigger) → `0.7.0` (**v1.0/phase-7
  close**, milestone 7.5 — the unified inference endpoint + the brokered flagship).
  The next minor `0.8.0` lands at v1.0/phase-8 (mac app) close, and so on.
- **One-time artifact — v1.0/phase-3 shipped early** (the network-policy code landed during
  the `0.0.x` line, ahead of phases 1–2, under the older patch-per-close scheme; that history
  stands). The minor caught up as phases closed in order: `0.3.0` is the retroactive marker
  where phase-3's already-present code reconciled — stamped at v1.0/4.5, the milestone that
  closed phase-3's last open item (tag-60). Between `0.1.0` and `0.3.0` the version
  understated progress by that one already-shipped phase — expected, and **resolved at
  `0.3.0`** as anticipated.
- `capability_templates.introduced_in_version` records the version era a template belongs
  to (foundation phases 1+2 set carries `"0.0.1"` retroactively; 0.0.2 templates `"0.0.2"`;
  the `SandboxLifecycle` template `"0.0.3"`; the `PoolManage` template `"0.1.0"` and the
  `RecipeManage` template `"0.4.0"` — each its owning phase's close version; phase-work
  templates take the **owning phase's close version**). Forensic-only column — nothing
  branches on it at runtime.
- Migrations were squashed into `0001_initial.sql` at the 0.0.1 → 0.0.2 boundary;
  the append-only invariant resets there (see invariants.md).

## Prerequisites

- Rust toolchain pinned in `rust-toolchain.toml` (currently `stable`); workspace
  MSRV is **1.85** (the edition-2024 floor).
- Two system packages are required beyond the toolchain: `protoc` (prost codegen)
  and system `libz3` (for `proxenos-prover`, which links the system solver — the
  `z3` crate's `bundled` feature is deliberately off). The per-distro install matrix
  is in **README.md → "Building from source"**. With those two present,
  `cargo build --workspace` needs no further setup.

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

## Normative invariants (checklist)

These rules cannot be quietly changed. **If a normative spec looks wrong, stop and
ask before changing it.** Each line below is the *rule*; the full text, rationale,
and enforcement live in
[`docs/architecture/invariants.md`](docs/architecture/invariants.md). When you add
or change an invariant, write it **in full there** and add/update **one line** here
— never grow a multi-paragraph block back into this file.

### Audit & identity
- Normative specs (SQL schemas, public Rust signatures, `.proto` in
  `docs/foundation/phase-*.md`) are normative; internal impl shape is the agent's
  discretion.
- Migrations are append-only (squashed into `0001_initial.sql` at the 0.0.1→0.0.2
  boundary; new schema changes ship as new migrations).
- The audit hash format (`proxenos-audit/src/hash.rs::compute_entry_hash`) is
  permanent — new format ⇒ `audit_entries_v2`, never edit the function.
- `GENESIS_HASH` ↔ migration-0002 hex literal stay in lockstep
  (`genesis_hash_matches_computation` + `SqliteAuditLog::open` startup panic).
- Every `// AUDITED:` marker ↔ a registered `AuditPayload`; registered kinds total
  **43** (test `proto_audited_markers_match_registered_kinds`).
- IPC error codes are append-only — exactly the **8** strings (`unauthenticated`,
  `bad_request`, `session_expired`, `not_found`, `unavailable`, `internal`,
  `permission_denied`, `revoked`); every `*Error`→wire mapping targets these.
- `auth_methods.parameters` is canonical JSON from a `BTreeMap<&str,&str>`; don't
  change the producer.
- Every consequential audit event carries a `Requestor` (`#[non_exhaustive]`; v1 =
  `Session`/`Kernel`).

### Capabilities
- The capability framework is the architectural keystone (Principle 16): every
  consequential operation is capability-mediated — adding one without a check is a
  structural violation.
- `CapabilityCheckPass` has no public constructor (fields `pub(crate)`; only
  `CapabilityEngineImpl::check` builds it; a `compile_fail` doctest guards it).
- The `Attenuable` partial order is canonical (proptest + table tests in lockstep;
  `attenuate` is bounded child ≤ parent).
- `CapabilityGrant` / IPC `oneof body` tags are append-only: caps 20–24, creds
  30–36, sandbox 40–45, **46–49 RESERVED for 4.6 WASM (`future/0017`)**, network-policy mgmt RPCs
  60–61, pool registry 70–79, recipes 80–84, routing 85–90 (`route_dry_run` 85,
  `calibrate_pool` 86, route-alias CRUD 87–90 — no new grant, `PoolManage`-gated),
  PTY attach 91 (v1.0/8.1 — the one mode-switching RPC besides tag 50) (+ grant variants: `NetworkPolicyGrant`
  at 22, `pool_manage` at 23, `recipe_manage` at 24); `ExecCommandProto` /
  `ExecutionReportProto` proto tags too. Message-field tags are append-only as well
  (e.g. `SandboxCreateRequest.network_policy_capability_id = 4`, v1.0/3.7).
- `grant_kind_str` / `binding_kind_str` discriminants are append-only (row data +
  audit BLOBs).
- Capability templates are append-only; owner set = **8** (7 session-bound ⇒ a fresh
  owner session's `capabilities_issued` = **7**); `SandboxExec` is NOT seeded (minted
  per-sandbox via `IssueCapability`, like `CredentialUse`).
- `CapabilityIssue` is intentionally UNBOUNDED in v1 (ADR 0007 D2, an owner-admin
  primitive); do NOT add a delegation bound to the wire RPC.
- `capability.*` audit kinds and `capability.denied` reason strings are append-only.
- No daemon code path assumes a specific harness is the caller (Principle 17);
  harness-specifics live in adapter shims, never in dispatch/routing.

### Credentials
- `Secret` has no `Display` / `Serialize` / `PartialEq` / public-field access (four
  `compile_fail` doctests; `Debug` redacts).
- Inbound secret `bytes` are `std::mem::take`→`Zeroizing` at the dispatch boundary.
- Backend-first ordering for `enroll`/`rotate` (compensating delete + reconciliation
  if metadata write fails after the backend write).
- `use_handle` re-validates `authorizing_capability` on every call; the
  load→binding→operation→`engine.check`→increment→get order is load-bearing.
- Service-name segregation: prod `"proxenos"`, tests `"proxenos-test"`
  (`PRODUCTION_SERVICE` / `TEST_SERVICE`).
- `credential.*` / `handle.*` audit kinds, `handle.use_denied` reasons, and the
  `credential.resolved` `consumer` set (`CREDENTIAL_RESOLVE_CONSUMERS`) are append-only;
  `credential.resolved` fires per store egress (resolver cache miss), never per probe/hit,
  and `Broker::resolve_for_daemon` is daemon-internal — never reachable from IPC dispatch.
- The broker never stores a subscription OAuth token: `enroll` AND `rotate` hard-refuse
  `sk-ant-oat*` (leading-whitespace-trimmed prefix) naming the runbook; `sk-ant-api*`
  keys MUST pass. Subscription auth is the `claude-code-subscription` config-dir MOUNT
  pattern, **interactive-only / never strategos-driven** (v1.0/5.5, normative).
- Credential bytes never reach the OCI spec env / kernel cmdline: `split_env` routes
  `EnvValue::Credential` entries to `pending_credentials`, resolved post-handshake
  via the `CredentialEnv` control frame and zeroized (`split_env` unit tests
  enforce).
- The post-handshake `CredentialEnv` frame is enqueued before the control channel is
  exposed to `exec_in` (both backends), so an exec never runs with an injected env
  var unset (`accept_control_handshake` delivers-then-exposes; live-e2e proven).

### Sandboxing
- v1.0 ships harnesses in sandboxes by default (Amendment 06); the bind-mounted
  daemon socket is the only outbound surface.
- A sandbox's only daemon byte-path is a per-sandbox control-channel-only listener;
  the shared host socket is NEVER bind-mounted in (ADR 0007 D1) — in-sandbox code
  cannot open a daemon session.
- Tag 50 is reserved permanently (`SandboxControlHello` / `SandboxControlReady`).
- `SandboxControlFrame.body` tags are append-only: 1–7 set, 8–11 reserved (Phase 5
  syscall dispatcher), `credential_env = 12`, PTY frames 13–16 (v1.0/8.1 — the
  control-frame extension path, no new vsock port).
- PTY attach adds no new authority (v1.0/8.1): tag 91 gates exactly like exec
  (`SandboxExec` name patterns + owner opacity, refusals BEFORE the mode switch);
  the post-switch frames carry only terminal bytes/resizes; client disconnect =
  SIGHUP hangup, no reattach in v1.0 (`docs/future/0019`); audits via the
  existing `sandbox.exec_*` kinds + the append-only `tty` payload field.
- The seccomp profile is allow-list (`SCMP_ACT_ERRNO(EPERM)` default); the
  allow-list is `seccomp.rs::allowed_syscalls()` — adding a syscall is
  security-sensitive (must enable none of the denied categories).
- Cgroup path: root daemon → cgroupfs `/proxenos/<sandbox_id>`; rootless daemon →
  systemd `user.slice:proxenos:<id>` scope (supervisor derives the fs path from
  `/proc/<pid>/cgroup` for `memory.events`). Root mounts the rootfs RO; rootless
  relies on landlock alone (landlock-ABI-dependent: ≥6.2 for full parity).
  **Rootless is the default; root is the auto-detected fallback (ADR 0008).**
  Degraded-host warn/ack + root-mode coverage are a pre-release step.
- `TerminationReason` is observation-based, not exit-code-based; `exit_code = -1` is
  the documented sentinel.
- `SandboxControlHello.nonce` is never persisted (in-memory `pending_nonces`).
- `reconcile_at_startup` orphans ALL Linux daemon-restart survivors (4.7); kills are
  ALWAYS cgroup-scoped, never a raw `kill(pid)`; reasons `pid_dead` /
  `daemon_restart` / `backend_unreachable`.
- The 9 `sandbox.*` audit kinds and their reason/discriminant sets are append-only.
- The 4 `network.*` audit kinds (`connection_attempted/allowed/denied/closed`) and the
  `NETWORK_DENIAL_REASONS` strings are append-only (parity with `sandbox.*`); v1.0 egress is
  HTTPS-CONNECT-only (the policy type's HTTP/SSH/TCP + `allow_http` + `bandwidth_cap_bps` are
  lattice/forward-compat, inert at runtime). Subsystem deep-dive:
  `docs/architecture/network-policy.md`.
- The 7 `backend.*`/`pool.*` audit kinds (`backend.{registered,removed,reachability_changed}`,
  `pool.{discovered,removed,override_set,enablement_changed}`) and their discriminant +
  `POOL_REMOVAL_REASONS` strings are append-only (v1.0/phase-1 pool registry; parity with
  `sandbox.*`/`network.*`); advisory residency/throughput writes are NOT audited.
- Pool-registry contract (v1.0/phase-1): liveness (`residency`/`reachability`/
  `effective_throughput`/`last_probed_at`) is advisory, not ground truth;
  `reachability`/`residency`/`enabled` are three orthogonal axes (routable = enabled AND
  reachable); pools are created ONLY by the probe write surface (`PoolManage` never creates);
  `endpoint_url` is node-local and never crosses a node boundary (`CrossNodeBackendView`
  structurally omits it); unclassified models route conservatively. Subsystem deep-dive:
  `docs/architecture/pool-registry.md`.
- oMLX adapter / reconcile (v1.0/phase-2): a probe NEVER faults a model in to measure it
  (`effective_throughput` reads a prior bench or stays `None`; the probe triggers no load/bench
  — the load-bearing commitment); a `BackendAdapter` is the ONLY component that talks to a
  backend endpoint (registry/daemon make no network calls; probe → `ProbeResult` →
  `reconcile_pools` → write surface); pools are generative-only (`map_model` admits
  `model_type ∈ {llm,vlm}` via an allow-list — new types skipped, never wrongly admitted);
  down-backend no-churn (a `reachable:false` probe or an adapter `Err` records Unreachable and
  leaves pools; removal happens ONLY on a reachable probe for a vanished model, `probe_unserved`);
  `last_probed_at` is registry-stamped (`now()`) on every probe write incl. the failure path
  (`record_backend_probe(_, false, None, None)`), never threaded from the adapter, and `None`
  args keep last-known version/ceiling. Subsystem deep-dive: `docs/architecture/backends.md`.
- Hosted adapters (v1.0/phase-5): hosted pools are ALWAYS `Resident` under
  `PagingPolicy::Hosted` (no residency churn; the probe never measures hosted throughput;
  the `"hosted"` discriminant is append-only); `model_filter` is reconcile-applied BEFORE
  upsert (prefix match; adapters stay filter-unaware; filtered-out ⇒ unserved — narrowing
  removes pools next pass); credential failure IS probe failure (`Unreachable` + fresh stamp
  + pools intact, never an abort; 401 → invalidate → re-resolve → retry ONCE); the resolved
  secret is a short `Option<&Secret>` borrow + the resolver's `Zeroizing` cache, never in
  logs/errors/audit; hosted cost vectors are probe-derived or zeros — no static price tables.
  Subsystem deep-dive: `docs/architecture/backends.md`.
- Harness recipes (v1.0/phase-4): `recipe_launch` pre-issues EXACTLY the recipe's declared
  grants, `RecipeManage`-gated (`SandboxLifecycle` from the owner template + `NetworkPolicy`
  direct-scoped to the recipe's policy, before the shared create core validates them;
  since v1.0/5.4 also one session-bound credential handle per `CredentialHandleRef` — a
  minimal `CredentialUse` cap spent on `issue_handle`, failures abort BEFORE create; the
  flavor's API-key var is the credential slot with fixed precedence, see invariants.md;
  `SandboxExec` name-scoped after — never an unbounded factory; `recipe.launched` only on full
  provision); a recipe's `NetworkPolicy` is the single source for launches AND tag-60; phase-4
  maps onto the foundation lifecycle (shared `create_sandbox_in_process`; the setup exec
  absorbs `exec_in` `NotFound` with a bounded ready-wait — post-create it means "not ready",
  never "gone"); the endpoint target is operator-set + forward-compatible (phase-7 flips it,
  no schema change); `RecipeManage` has an explicit reflexive `Attenuable` arm and the recipe
  error maps warn on catch-all; the 3 `recipe.*` audit kinds are append-only and the default
  seed is silent + sentinel-gated (operator removal survives restart). Subsystem deep-dive:
  `docs/architecture/harness-recipes.md`.
- Daemon runtime needs `libseccomp.so.2`; `libcontainer`/`libcgroups` pinned
  `=0.6.0`; `arcbox-vz` pinned `=0.1.6` but **vendored under `third_party/arcbox-vz`
  via `[patch.crates-io]`** for a queue-affinity fix (upstream `stop()` SIGTRAPs
  off-queue; temporary, dropped on the fixed upstream release) — each is a security
  review.
- macOS vsock splits control-plane from data-plane: **52000 control** (new control
  ops extend control frames, never a port) + **52001 egress** (v1.0/3.5) + **52002
  inference** (v1.0/7.4) — each data-plane port a documented design decision; a
  further one needs the same justification. Egress AND inference have **no nonce
  handshake** — the guest never asserts an identity on them (the daemon attributes
  by the per-sandbox listener), so there's no claim to bind; both channels are
  per-sandbox by construction on both backends. Full text + revisit triggers in
  invariants.md.
- v1.0 egress is the **only** off-box path: empty netns (Linux) / NIC-less AVF guest
  (macOS) → in-guest `HTTPS_PROXY` relay → per-sandbox daemon proxy (UDS / vsock 52001).
  DNS allow-listing is enforced **at the proxy, by hostname** — NO daemon-side/in-guest
  resolver, NO nftables/veth in v1.0 (DNS fails closed by the no-route posture). A DNS
  transparent proxy for non-proxy-aware clients + a `network.dns_query` kind are v1.x.
  Full text in invariants.md.
- v1.0 egress is **CONNECT-passthrough only** — the proxy never terminates TLS, so it
  never sees Authorization headers/bodies (the credential-safety posture). MITM deep-audit
  (`NetworkPolicy.mitm_enabled`) is deferred to v1.x and **refused at sandbox-create** in
  v1.0; the wire field stays reserved. Full text + revisit trigger in invariants.md /
  `docs/future/0013`.
- macOS `backend_handle` = `vm_<cid>`; cmdline token `proxenos.transport=vsock`; AVF
  requires Apple Silicon; the embedded guest image is SHA-256-validated at unpack.
- On AVF, spec mounts → virtio-fs shares (`Bind`) + guest tmpfs (`Tmpfs`) via cmdline
  tokens + `mount_shares_from_cmdline`; `DaemonSocket` is skipped (vsock-only, ADR-0007);
  mount dests must be pre-baked guest mountpoints; RO is enforced by `EROFS` (RO rootdisk
  + RO virtio-fs share), NOT in-guest landlock/seccomp (deliberately absent — VM boundary
  is the isolation; in-guest defense-in-depth is a deferred decision, `docs/future/0011`).
- Inference endpoint (v1.0/phase-7): the egress proxy is NOT on the inference path and
  is never modified (CONNECT-only stands); client auth dies at ingress — backend auth
  only via the bind-time resolver narrowing (consumer set
  `["backend_probe","pool_calibrate","endpoint_dispatch"]`, append-only); the model
  rewrite is the ONLY body mutation (headers/body otherwise verbatim both directions);
  NO mid-stream failover; attribution is structural (an append-only `route.decided`
  payload field, not a kind); `RouterState` counters balance on every exit path; the
  channel exists iff the recipe targets `proxenos://broker` (fail-closed both
  backends); the host listener is opt-in loopback-only; NO_PROXY is injected, never
  assumed; the `/v1`-suffix convention is now FOUR sites; seed generations are
  sentinel-gated per-generation; `AliasTarget::Any` declares NO class floor — it never
  relaxes the unclassified-vs-floor rule. Deep-dive: `docs/architecture/endpoint.md`.

### Build, image & versioning
- The macOS guest image is a multi-stage Debian-trixie Containerfile pinned by
  digest in lockstep with `assets/base-image/`.
- **Docs don't drift from code:** the audit-kind count + workspace version cited in the
  docs are CI-checked (`docs_cite_current_*` in `proxenos-audit`); milestone/phase status
  lives in the phase summary / PRD header + `git log` (a milestone commit updates its
  status header); phase-summary LOC/counts are close-time snapshots.

### Licensing & contribution
- Public core is **AGPL-3.0-only** (`license.workspace = true`; SPDX `license` field,
  not `license-file` — setting both is a Cargo error); relicensing is an ADR-level
  decision (ADR 0009).
- Every authored `.rs` under `crates/` (incl. `build.rs`/fixtures) starts with a
  `// SPDX-License-Identifier: AGPL-3.0-only` + copyright header; `third_party/`
  excluded; the CI `license` job greps it.
- All contributions are **CLA-covered** (coverage is the invariant, not the flavor;
  Harmony **HA-CAA** now, may relax to HA-CLA; bot-gated). A DCO alone is insufficient.
- CLA **outbound-license = "any terms"** (Harmony §2.3), never OSI/FSF-only — ownership
  alone doesn't permit proprietary relicensing; load-bearing for the dual-license.
- Proprietary mesh/RoT service is a **separate repo**, talks to the core only over the
  IPC boundary, never links/vendors core source; no proprietary code in this repo.
- The core **never depends on the service** (arrow is service→core, over the wire).
- Deps must be **AGPL-outbound-compatible** (`deny.toml` allow-list; no `GPL-2.0-only`).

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
- `unsafe` is disallowed outside the three crates the README enumerates
  (`proxenos-ipc`, `proxenos-sandbox`, `proxenos-agent-entrypoint`); each block
  carries a `// SAFETY:` comment.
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
- **Property tests** (proptest) live in `crates/<name>/tests/*_proptest.rs` and run
  on every `cargo test`. The default case count is set in code
  (`ProptestConfig::cases`, currently 1024); `PROPTEST_CASES` overrides it (the
  planned nightly lane runs 10000). On failure proptest writes
  `proptest-regressions/<test>.txt` — commit it so the seed replays deterministically.
  Deterministic table-driven cases for the same path live in sibling `*_table.rs`;
  both kinds should exist for any non-trivial invariant.
- **Run the full affected crate (or `cargo test --workspace`) before claiming the
  gate is green — never just `--lib`.** Integration tests in `tests/*.rs` (counts,
  seed assertions, e2e) are skipped by `--lib` and have bitten a CI run before.

## Where to look

- `README.md` — project overview, crate layout, dependency choices, MSRV, and the
  build-prerequisite install matrix.
- `docs/foundation/` — substrate phase PRDs (`phase-1..4-*.md`; closed, but still
  the specs the implementation matches) plus per-phase summaries
  (`phase-N-summary.md`, the durable "what shipped + invariants" — read these for
  status detail rather than this file).
- `docs/architecture/principles.md` + `amendments/01–07-*.md` — the canonical design
  principles and their seven refinements (worker pools/provider boundary, inference
  backends, fleet product v1, harness-neutral platform, capability keystone,
  sandboxed harnesses, paging-policy/residency pool model).
- `docs/architecture/{identity,capabilities,credentials,sandboxing,network-policy,pool-registry,backends,harness-recipes,routing,endpoint}.md` —
  per-subsystem deep-dives. `docs/architecture/invariants.md` — the consolidated
  normative rules (full text behind this file's checklist).
- `docs/architecture/landscape.md` — external systems (MS MXC, NVIDIA OpenShell) and
  the architectural-validation ledger; `strong-isolation-{linux-microvm,windows}.md` —
  pre-ADR sketches for the Linux micro-VM tier and the phased Windows-native port.
- `docs/architecture/licensing-and-contribution.md` — open-core/AGPL boundary, the
  ownership + mere-aggregation shields, dual-license + CLA (HA-CAA, §2.3 "any terms"),
  and the cross-repo no-contamination rules (full rules in `invariants.md`).
- `docs/decisions/0001–0009-*.md` — ADRs (Rust; no local TCP; inference backends; v1
  product pivot; defer mesh to v2; sandboxed harnesses; sandbox-session authority
  hardening; rootless-by-default native-Linux backend; AGPL open-core + CLA).
- `docs/prds/v1.0/README.md` — canonical v1.0 phase plan; phase PRDs land at
  `docs/prds/v1.0/phase-N-*.md`.
- `docs/build/base-image.md` — sandbox base-image build, Debian-trixie pin, byte
  reproducibility.
- `docs/future/` — minor issues not blocking any release (consult before assuming an
  issue is unknown; add notes as `NNNN-<slug>.md` with a `Severity:` header).
  `docs/release-engineering-followups.md` — pre-1.0 release blockers.
- `docs/naming.md` — the Proxenos naming story (metaphor + rename history).
- Per-crate `crates/*/README.md` — usage docs, one crate at a time.
- `git log --oneline` + `git show <sha>` — milestone progress and rationale
  (verbose by design).
