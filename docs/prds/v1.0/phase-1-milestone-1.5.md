# Milestone 1.5 — IPC surface + kernel gate (+ versioning pre-work, node identity)

> **Status:** **SHIPPED 2026-06-07** (PR #20 → `710c2b9`). Expands milestone 1.5 of [`phase-1-pool-registry.md`](phase-1-pool-registry.md). Consumes [`phase-1-design-notes.md`](phase-1-design-notes.md), the 1.3/1.4 as-built state, and two decisions from the post-1.4 design review: **Option A on versioning** (the pre-1.0 minor tracks the v1.0 phase number) and the **pinned-label node identity**.
> **Target executor:** Claude Code (Opus 4.8, xhigh; no max-reasoning turns — the dispatch work is mechanical against the sandbox precedent; the decisions below are settled).
> **Estimated effort:** 3–4 days including pre-work.
> **Sequencing:** Lands after 1.4 (`0060235`), before 1.6 (test-client). Workspace version stays `0.0.4` (the `0.1.0` bump is phase close, 1.7). Audit kinds stay 36 — 1.5 adds none.

## Scope

1. **Pre-work A — versioning Option A**: CLAUDE.md's versioning convention rewritten to the phase-tracked scheme; the `PoolManage` template stamp flipped to `"0.1.0"`; the 1.4 recon and PRD text re-corrected; a dev-database note.
2. **Pre-work B — node identity**: `NodeId` tightened to a DNS-label with lowercase normalization; the daemon resolves and **pins** its node name (flag/env → pin file → sanitized hostname → `local`); the kernel carries it.
3. **The IPC surface**: ten request/response pairs at tags **70–79** in `proto/ipc.proto` (a reconciliation against the PRD's eight at 70–77 — see §"Tag layout"), the pool messages referencing `proto/pools.proto`, and the `CapabilityClassProto` codec (due at last — its first consumer).
4. **Kernel + dispatch**: `Kernel.pool_registry: Option<Arc<dyn PoolRegistry>>` + the daemon constructing `SqlitePoolRegistry`; handlers per the `handle_sandbox_*` template; **all ten RPCs PoolManage-gated, reads included**, with reads and writes gated through two distinguishable wrappers (the future-`PoolObserve` seam).
5. **Registry-level hardening**: the `(node, endpoint_url)` register conflict check (first live `PoolError::Conflict` caller), `endpoint_url` URL-parse/normalize at insert, `model_variant_id` trim at the class-override paths.

**Not in 1.5:** test-client subcommands (1.6); the `0.1.0` workspace bump, `docs/architecture/pool-registry.md`, and the PRD SHIPPED pass (1.7); any probe (phase-2 — whose PRD must pick up the standing ledger: the `last_probed_at` writer, residency-respects-`paging_policy`, and `Err(Audit)` retry semantics); `PoolObserve` itself (minted when its first consumer exists — 1.5 only shapes the seam).

## Pre-work A — versioning Option A

Context: 1.4's as-built recon #1 stamped the template `0.0.4`, correctly following CLAUDE.md — which still carried the old convention because the phase-tracked decision was never written into it. The decision stands: **within `0.x`, the minor digit tracks the v1.0 phase number, bumping `0.N.0` when phase-N closes.** Make the tree consistent with it:

1. **CLAUDE.md §"Versioning conventions"** — replace the "bump minor when a feature set lands … The next minor `0.1.0` lands with the first real product feature (the inference backend, `v1.0/phase-2`)" content with the phase-tracked scheme. Keep the SemVer framing and the existing history bullet; the new rules to state:
   - Within `0.x`, the **minor tracks the v1.0 phase number**: bump to `0.N.0` when v1.0/phase-N **closes**; patches (`0.N.x`) are fixes/housekeeping during that phase's development. The version is a progress ledger — `0.5.0` means phase-5 is done.
   - One-time artifact: **phase-3 shipped early** (landed during the `0.0.x` line, before phases 1–2, under the older scheme; that history stands). The minor catches up as phases close in order: phase-1 close → `0.1.0`, phase-2 → `0.2.0`, and `0.3.0` is a retroactive marker (phase-3's code is already present; the number reconciles there). Between `0.1.0` and `0.3.0` the version understates progress by the one already-shipped phase — expected, self-resolving at `0.3.0`.
   - The convention **retires at `1.0.0`**; after that, strict SemVer with roadmap-aligned minors (v1.1 → `1.1.0`, etc. — the existing bullet already says this; keep it).
   - The `capability_templates.introduced_in_version` bullet: phase-work templates are stamped with **the owning phase's close version** (so `PoolManage` carries `"0.1.0"`), not the in-development workspace version; update the bullet's `PoolManage`/"future templates take the then-current version" wording accordingly.
2. **`seed.rs`**: `POOL_REGISTRY_BASELINE` → `"0.1.0"`; rewrite the const's doc comment (currently arguing for `0.0.4`) to the convention rationale: phase-1 work is `0.1.0`-era regardless of when during the phase it lands. Update the template entry's section comment, the skip-list comment in `pre_versioned_templates_carry_baseline_version`, and rename `pool_manage_seeded_owner_only_at_0_0_4` → `..._at_0_1_0` with its assertions. Reword the module doc's version sentence to "the version era the template belongs to — for pre-1.0 phase work, the owning phase's close version per CLAUDE.md."
3. **`phase-1-milestone-1.4.md`**: do not erase recon #1 — append a dated note to the recon section: the convention decision (Option A) landed post-1.4; CLAUDE.md now carries the phase-tracked scheme and the stamp flipped to `"0.1.0"` in 1.5. The recon was correct against the tree it saw.
4. **`phase-1-pool-registry.md`** (one pass, also covering §"Tag layout" below): §"Capability grant" seeded-template line → `"0.1.0"` with the convention parenthetical; milestone-1.4 task-list line and acceptance criterion #3 likewise; the "**`0.1.0` bump placement — settled**" risk bullet → re-settled: phase-1 close = `0.1.0`; milestone-1.7's CLAUDE.md bullet → the bump happens there.
5. **Dev databases**: the seeder's idempotency key excludes `introduced_in_version`, so existing rows never self-correct. Note in the commit message: wipe dev state, or `UPDATE capability_templates SET introduced_in_version = '0.1.0' WHERE grant_kind = 'pool_manage';`. (Tests use fresh temp DBs and are unaffected.)

## Pre-work B — node identity

Decision (post-1.4 review): a node's identity is an **operator-pinned logical name**, never an address and never live-resolved. Addresses are locators and live elsewhere (the v2 `nodes` table maps name → Tailscale/IP). `"local"` remains a valid label — the pre-1.5 default and test fixture; no row migration.

1. **`NodeId` validation** (`proxenos-types`): tighten `new`/`TryFrom`/`FromStr` to a DNS label, with normalization at construction (the `DnsHostPattern` precedent): lowercase ASCII letters mapped down, then validate — only `[a-z0-9-]`, length 1–63, no leading/trailing hyphen. Extend `NodeIdError` (hand-written, no new dep on this crate): `Empty`, `TooLong`, `InvalidCharacter`, `HyphenEdge` (or a compact equivalent). Update the serde path comment; add validation tests; `"local"` passes unchanged.
2. **Daemon resolution + pinning** (`proxenos-daemon`): the daemon resolves its node name once at startup, then **pins** it in a single-line state file `<state_dir>/node-name`:
   - Pin file exists → it is authoritative. If `--node-name`/`PROXENOS_NODE_NAME` is *also* supplied and differs → **startup error** with guidance ("node identity is pinned as `X`; renaming requires migrating registry rows" ) — fail closed beats silent split-brain.
   - No pin file (first run) → take `--node-name`/`PROXENOS_NODE_NAME` if supplied; else derive from the OS hostname: strip a trailing `.` and a trailing `.local` (macOS mDNS), lowercase, map invalid chars to `-`, collapse/trim hyphens, truncate to 63; if the result is empty, fall back to `local`. Validate through `NodeId::new`, then **write the pin file**.
   - CLI per the `cli.rs` house pattern (`#[arg(long)]` + env). Hostname source: use `nix::unistd::gethostname` **if `nix` is already a workspace dependency** (likely, via the sandbox work); otherwise add the small `gethostname` crate — flag whichever in the commit message as a dep note.
3. **Kernel carries it**: `Kernel` gains `node: NodeId` (not optional — it's core identity), threaded through `Kernel::new` alongside the registry handles. The register handler stamps it (§"Wire decisions").
4. **Design-notes entry** (`phase-1-design-notes.md`, new numbered decision): the pinned-label model, the resolution chain, mismatch-is-an-error, and the legacy note — with node identity daemon-authoritative from 1.5 and no pre-1.5 production rows (the IPC surface didn't exist), the mesh-join rename migration is reduced to a footnote for test databases; `"local"` stays a valid label.

## Tag layout (reconciliation against the PRD)

The PRD sketched eight pairs at 70–77 including `SetPoolOverrideRequest` — written before 1.3's decision 6 dropped `set_pool_override` (sovereignty/isolation live on the backend) and before `get_backend`/`get_class_override` existed on the trait. Nothing has shipped at 70+, so the layout is free to change (append-only binds only shipped tags). The 1.5 surface is **ten pairs at 70–79**, mirroring the as-built trait:

| Tag | RPC | Trait method | Gate |
|---|---|---|---|
| 70 | `register_backend` | `register_backend` | manage |
| 71 | `remove_backend` | `remove_backend` | manage |
| 72 | `list_backends` | `list_backends` | read |
| 73 | `get_backend` | `get_backend` | read |
| 74 | `list_pools` | `list_pools(include_disabled)` | read |
| 75 | `get_pool` | `get_pool` | read |
| 76 | `list_routable_pools` | `list_routable_pools(filter)` | read |
| 77 | `set_pool_enablement` | `set_pool_enablement` | manage |
| 78 | `get_class_override` | `get_class_override` | read |
| 79 | `set_class_override` | `set_class_override` | manage |

`list_routable_pools` is exposed deliberately: "routable" is normative (enabled ∧ reachable, residency NOT filtered), and a client re-deriving it from `list_pools` + `list_backends` would drift from the canonical JOIN. Update the PRD's §"IPC additions" table and acceptance criterion #5 (70–77 → 70–79) in the same PRD pass as pre-work A item 4.

## Wire decisions

- **`ipc.proto` imports `pools.proto`** (the `capabilities.proto` import precedent; both compile in the same prost group). Request/response messages live in `ipc.proto`; descriptor types (`PoolProto`, `BackendInstanceProto`, enums) come from `proxenos.pools.v1`.
- **`RegisterBackendRequest` carries NO node field.** The dispatch handler stamps `kernel.node` into `BackendConfig.node`. Clients never assert node identity; cross-node registration is a v2 question. (The registry's `BackendConfig` keeps its `node` field — the registry stays node-agnostic for tests.)
- **Every request carries `string capability_id = 1`** (the gated-RPC house pattern), then payload fields.
- **Class-override clear/absent encodings use explicit bools**, not an `UNSPECIFIED`-means-something exception:
  - `SetClassOverrideRequest { capability_id, model_variant_id, bool clear, CapabilityClassProto class }` — `clear = true` requires `class = UNSPECIFIED` (reject otherwise); `clear = false` requires a valid class. The decoder enforces both directions.
  - `GetClassOverrideResponse { bool present, CapabilityClassProto class }` — `present = false` ⇒ `class = UNSPECIFIED`.
- **`ListRoutablePoolsRequest`** carries the `PoolFilter` inline: `string model_variant_id` / `string node`, `""` = unset (the Option-sentinel house pattern).
- **`CapabilityClassProto` codec** lands in `proxenos-pools/src/codec.rs` (`capability_class_to_proto` / `proto_to_capability_class`, `UNSPECIFIED` rejected on decode, round-trip test) — deferred from 1.1 → 1.3 → here; these messages are its first consumer.
- Responses mirror the sandbox pattern: full descriptor protos in list/get responses (`PoolProto`, `BackendInstanceProto` — the codec's encode side already exists); `RegisterBackendResponse { string backend_id }`; empty-ack responses for the mutations.

## Kernel + dispatch

- `Kernel.pool_registry: Option<Arc<dyn PoolRegistry>>`, wired in `Kernel::new` after `sandbox_registry`; the daemon constructs `SqlitePoolRegistry::new(store.pool().clone(), audit.clone())` at startup (unconditionally — SQLite is always present; the `Option` is for kernel-level tests and parity with the sandbox pattern).
- Every handler opens with the registry-absent guard → `UNAVAILABLE` ("pool registry not available"), exactly the `handle_sandbox_list` shape.
- **Gating: two thin wrappers, both → `PoolManage` today.** `gate_pool_read(...)` and `gate_pool_manage(...)`, each delegating to `check_supplied_capability(..., &CapabilityGrant::PoolManage, op_summary)`. Read handlers call the first, write handlers the second. This is the deliberate divergence from the ungated owner-scoped sandbox/credential lists (the registry is global infrastructure — design-note decision 4), and the seam that makes a future `PoolObserve` split a one-function edit. Comment both wrappers to that effect.
- **Error mapping** — `map_pool_error_to_wire`, keeping the eight append-only codes:
  - `InvalidDescriptor` / `InvalidEncoding` / `Conflict` → `bad_request` (Conflict's message names the duplicate: "backend already registered for this endpoint on this node")
  - `NotFound` → `not_found`
  - `Decode` / `Storage` / `Audit` → `internal` (an `Audit` error means the row persisted — include that in the message so an operator doesn't blind-retry)
- Dispatch arms for tags 70–79 in the frame `match`, delegating to `handle_pool_*` / `handle_backend_*` functions grouped after the network handlers.

## Registry-level hardening (`proxenos-pools`)

1. **Register conflict check.** Inside `insert_backend`'s transaction (extend it to `BEGIN IMMEDIATE` + select-then-insert): load the node's existing backend blobs (at most a handful), decode, compare normalized `endpoint_url`; on match return `PoolError::Conflict("backend (node, endpoint_url)")`. No migration, no new column — the blob-decode scan is fine at v1 scale, and this closes the `Err(Audit)`-retry twin-backend hole while giving `Conflict` its first live caller. Test: second register of the same endpoint on the same node → `Conflict`; same endpoint on a *different* node → allowed.
2. **`endpoint_url` parse/normalize at insert.** Add the `url` crate (workspace dep — **new dependency, flag it in the commit message**): parse, require `http`/`https` scheme and a host, store `Url::to_string()`'s normalized form (lowercased host, resolved default-port handling); reject otherwise with `InvalidDescriptor`. The conflict check in (1) compares these normalized forms. `BackendInstance::validate`'s non-empty check stays as the type-level floor; the parse lives in the store's insert path so every caller gets it.
3. **`model_variant_id` trim at the class-override paths.** `set_class_override`/`get_class_override` trim their input and reject empty-after-trim (`InvalidDescriptor`) — the override table is exact-string-keyed and a stray space silently never matches. (`ProbedPool` hygiene is phase-2's call; out of scope here.)

## Testing strategy

- **Pre-work A**: seed tests green at `"0.1.0"`; grep-level check that CLAUDE.md no longer says "first real product feature" for `0.1.0`.
- **Pre-work B**: `NodeId` validation table (valid labels incl. `local`; rejects uppercase-unnormalized? — no: normalizes; rejects `-x`, `x-`, 64 chars, `a.b`, empty); daemon pin-file lifecycle (first run writes; second run reads; conflicting flag errors); hostname sanitization unit cases (`Dustins-MacBook-Pro.local` → `dustins-macbook-pro`).
- **e2e through the daemon socket** (the `sandbox_e2e` pattern): mint a `PoolManage` capability from the seeded owner template, then per-RPC: denied without it (`permission_denied`), denied with a wrong-grant capability, allowed with it; `register → list/get` round-trip with the daemon's node stamped (request carries none); enablement flip visible in `list_routable_pools` but not `list_pools(include_disabled=true)`; class-override set/get/clear through the explicit-bool encodings; duplicate register → `bad_request` naming the conflict; malformed `endpoint_url` → `bad_request`; registry-absent kernel → `unavailable` (kernel-level test).
- **Codec**: `CapabilityClassProto` round-trip + `UNSPECIFIED` rejection; the Set/Get bool-invariant rejections (clear+class, present-false+class).
- **Registry**: conflict-check unit tests per §hardening (1); URL normalization equivalence (`HTTP://Host:80/v1` vs `http://host/v1` — document which forms collide).

## Acceptance criteria

1. Pre-work A landed in full: CLAUDE.md carries the phase-tracked convention; the template stamp, seed tests, 1.4-recon note, and PRD text are consistent with it; the dev-DB note is in the commit message.
2. Pre-work B landed: DNS-label `NodeId` with construction-time normalization; the daemon pins its name with the documented resolution chain and mismatch-is-an-error; `Kernel.node` exists; the design-notes entry is written.
3. Ten RPC pairs at tags 70–79 per the table; `ipc.proto` imports `pools.proto`; the PRD's IPC section and acceptance text updated to match.
4. `RegisterBackendRequest` has no node field; the handler stamps `kernel.node` — proven by an e2e assertion.
5. All ten handlers gate on `PoolManage` through `gate_pool_read`/`gate_pool_manage`; the registry-absent `UNAVAILABLE` arm exists; `map_pool_error_to_wire` covers every `PoolError` variant with no wildcard that could swallow a future variant silently (an explicit match).
6. The `(node, endpoint_url)` conflict check, URL normalization (`url` dep flagged), and class-override trim are in with their tests; `PoolError::Conflict` has a live caller.
7. `CapabilityClassProto` codec shipped with round-trip + rejection tests.
8. No new audit kinds (36); no prover changes; workspace version `0.0.4`.
9. Standard gate green (`fmt`, `clippy --workspace --all-targets -D warnings`, `test --workspace`, `doc -D warnings`).

## Stop-and-ask conditions

- Tags in 70–79 are occupied in the live `proto/ipc.proto`.
- `nix` is absent from the workspace AND adding `gethostname` (or `url`) conflicts with a dependency-policy concern visible in the tree (e.g. a pinning/vendoring note that suggests deps need explicit sign-off).
- The pin-file location conflicts with how the daemon actually resolves its state dir (if state-dir handling differs from the assumption above, surface the actual mechanism before inventing a parallel one).
- `check_supplied_capability`'s `CapabilityCheckPass` return is load-bearing for audit attribution in ways the pool handlers can't satisfy with `SessionId` alone — surface rather than improvise.
