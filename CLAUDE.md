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

> Maintenance: one SHORT entry per phase (2–6 lines). Close-out detail belongs
> in the phase summary / PRD as-built / subsystem deep-dive / commit bodies —
> link, don't restate. When a phase closes, replace its in-progress entry with
> a short closed one; never grow a paragraph back into this section.

**Closed: foundation phases 1–4** — identity/sessions/daemon/hash-chained
audit/IPC; the capability system; the credential broker (macOS + Linux/WSL
validation); the sandboxing substrate (native-Linux `libcontainer =0.6.0`
rootless-by-default per ADR-0008 + macOS AVF, composed behind
`SandboxRegistry`; per-sandbox control-channel-only listeners; sandbox IPC tags
40–45; AVF spec mounts as virtio-fs + guest tmpfs). Deferred from foundation:
4.6 WASM backend (v1.x — the component-host primitive + `strategos`,
`docs/future/0017`) and the pre-release degraded-host warn/ack + root-mode
pass (`docs/release-engineering-followups.md`). Detail:
`docs/foundation/phase-N-summary.md`.

**Closed v1.0 phases** (each: PRD in `docs/prds/v1.0/`, subsystem deep-dive
under `docs/architecture/`, close detail in commit bodies):

- **1 — pool registry** (`0.1.0`): `proxenos-pools` + migration `0004`,
  `SqlitePoolRegistry`, the `PoolManage` capability (grant tag 23,
  owner-seeded), IPC tags 70–79 with daemon-stamped node identity. The durable
  contract the inference pipeline routes over. Deep-dive: `pool-registry.md`.
- **2 — oMLX adapter** (`0.2.0`): `proxenos-backends` — the `BackendAdapter`
  trait + `MlxAdapter`; `reconcile_pools` as the daemon's first periodic task
  (`PROXENOS_POOL_PROBE_INTERVAL`, default 30s; the immediate first tick is the
  startup probe), failure-isolated per backend. Deep-dive: `backends.md`.
- **3 — network policy** (`0.3.0`, stamped at v1.0/4.5 when tag-60 resolved —
  the early-shipped phase the versioning convention anticipated): the egress
  CONNECT proxy on BOTH backends (Linux UDS / AVF vsock 52001), the
  `NetworkPolicy` capability threaded through sandbox-create (3.7), the
  `network_connections` table + tag 61 + `network events` CLI (3.8) and the
  real-internet `git clone` allow/deny E2E, MITM refused at create (v1.x,
  `future/0013`), DNS allow-listing enforced at the proxy by hostname (no
  resolver/nftables in v1.0). Deep-dive: `network-policy.md`.
- **4 — harness recipes** (`0.4.0`): `proxenos-recipes` + migration `0005`,
  `RecipeManage` (grant tag 24), IPC 80–84 + the tag-60 closure,
  `recipe_launch` with capability pre-issuance over the shared create core,
  the seeded Claude Code recipe + Node 24 in both guest images (artifact 68 MB).
  Live-proven on BOTH backends; in-sandbox plain-http inference was the
  documented limitation (`future/0016` — resolved-for-brokered at phase 7).
  Deep-dive: `harness-recipes.md`.
- **5 — hosted adapters** (`0.5.0`): `AnthropicAdapter` +
  `OpenAiCompatibleAdapter` (OpenRouter) on the phase-2 trait; the
  daemon-internal credential resolver (`credential.resolved`, kind 40); the
  `sk-ant-oat*` enroll/rotate refusal; recipe credential-handle wiring with
  the env-slot precedence (v1.0/5.4); the recipe arc — `claude-code-local`
  (seed), `claude-code-api` (registered programmatically via
  `claude_code_variant`), and the `claude-code-subscription` mount-pattern
  runbook (interactive-only / never-strategos, normative). The flagship live
  e2e (real `claude -p` against api.anthropic.com through the CONNECT egress)
  recorded 2026-06-11 on BOTH backends. Deep-dive: `backends.md`; runbooks in
  `harness-recipes.md`.
- **6 — routing engine** (`0.6.0`): `proxenos-routing` — the pure `decide()`
  engine (hard filters → six-factor scorer → ranked chain + explanations or
  `NoEligiblePool` near-misses), four preset weight tables behind `RouteScorer`
  (the `future/0017` seam; the hosted gate is structural, not a preset), the
  operator-editable route-alias table (migration `0006`, seeded
  `proxenos/{small,mid,large,frontier}`), `RouterState`, IPC 85–90 + the 6.4
  bench trigger (`calibrate_pool` tag 86 — throughput's only writer; the one
  dispatch-reachable `resolve_for_daemon` caller). Audit kinds
  `route.{decided,alias_set,alias_removed}`. Deep-dive: `routing.md`; the
  long-RPC async-status pattern is `future/0018`.
- **7 — unified inference endpoint** (`0.7.0`): `proxenos-endpoint` (axum, the
  one new dep) — both API flavors + `/v1/models` on the opt-in loopback-only
  host listener AND the per-sandbox inference channel
  (`Mount::InferenceSocket`, proto tag 4; Linux `inference.sock` / AVF vsock
  52002; injected iff the recipe targets `proxenos://broker`). Dispatch:
  flavor hard-filter → alias routing → the model rewrite as the ONLY body
  mutation → bind-time credential attach (consumer `endpoint_dispatch`) →
  before-first-byte-only failover → SSE pass-through with balanced
  `RouterState` counters; `route.decided` per request with structural
  attribution. Decision 7 as-built: the seed targets `proxenos/default` →
  `AliasTarget::Any` (a policy target, no class floor), so the seeded
  `claude-code` recipe works out-of-box. The brokered flagship recorded
  2026-06-12 on BOTH backends; the phase's egress-proxy diff is empty.
  Deep-dive: `endpoint.md`.

- **8 — control-plane app + distribution** (`0.8.0`): the operator's **Tauri**
  app (`app/` — Svelte 5 runes + the macOS-gated `proxenos-app` core; codegen'd
  command DTOs; a Principle-17 client) over two new daemon primitives — **PTY
  attach** (control frames 13–16 + tag 91; no new authority) and **async jobs**
  (IPC 92–95; session-scoped in-memory `JobRegistry`; two-door; `future/0018`
  resolved). Five surfaces (onboarding · status · routing · credentials ·
  recipes+terminal) + Settings. **Distribution:** signed + notarized DMG (proxd
  a bundled externalBin sidecar; inside-out signing) + a launchd login-item
  helper (launchctl) reading `<state_dir>/config.toml` (precedence flag ▸ env ▸
  file ▸ default — the sanctioned daemon-behaviour addition, decision 6) + a
  codesign self-probe; `tauri-plugin-updater` (pinned pubkey, GitHub Releases) +
  `release.yml`; pending-public Homebrew Cask. All ten acceptance criteria met
  (notarized DMG installs clean; the in-app 0.7.0→0.7.1 update e2e; onboarding
  ~40 s — live-proven 2026-06-13). Deep-dive: `app.md`. The youki PTY live
  twin (the deferred devbox item) ran 2026-06-14 on x86_64 — it found + fixed
  a two-layer PTY-substrate bug (missing `/dev/pts` devpts mount + a landlock
  device-ioctl/RW gap) that had left acceptance #1's "both platforms" false on
  Linux; base-image SHA recaptured. Open follow-up: reattach `future/0019`.

- **9 — LM Studio backend** (`0.9.0`): `proxenos-backends` gains `LmStudioAdapter`
  + `BackendKind::LmStudio` (Local, dual-flavor — OpenAI + native Anthropic
  `/v1/messages`); the second local engine, the first to run on Linux. No new
  audit kinds (stays 43), no new dep. macOS brokered flagship live-proven
  (recorded 2026-06-20); the Linux youki→LM Studio run is the next phase's hard
  gate. Deep-dive: `backends.md`.

- **10 — Linux app + AppImage** (`0.10.1`–`0.10.4`): the Tauri control-plane app
  brought to Linux behind an OFF-by-default `desktop` cargo feature (the macOS
  Tauri half moved off the target gate, not off macOS) + a new `systemd.rs`
  user-service lifecycle (installed-then-bundled `proxd`, the decision-4
  version-refresh offer); packaged as a self-contained **AppImage** (GUI +
  bundled `proxd` + webkit2gtk-4.1 — the sole vehicle; Flatpak a structural
  non-goal); the signed updater retained with Linux artifacts; a CI
  `linux-app-build` job on the ubuntu-22.04 glibc floor. Discharged phase-9's
  deferred hard gate — the Linux youki→LM Studio brokered flagship, live-recorded
  2026-06-21. Per-milestone version revs (`0.<phase>.<milestone>`). No
  daemon/transport/routing/credential/endpoint change; audit kinds stay 43; no
  new daemon dep. Deep-dive: `linux-packaging.md`.

- **11 — Pi + OpenCode harnesses** (`0.11.0`): two more agentic harnesses as
  brokered, local-model-only recipes on the phase-4 machinery —
  `pi_broker_recipe` + `opencode_broker_recipe` (`proxenos-recipes/defaults.rs`),
  `ApiFlavor::OpenAiCompatible` over `proxenos://broker`, keyless. The one new
  mechanism: both ignore `OPENAI_BASE_URL`, so the `setup_command` WRITES the
  harness config (Pi `~/.pi/agent/models.json`, OpenCode
  `~/.config/opencode/opencode.json`) from the injected `$OPENAI_BASE_URL` via an
  `sh -c` heredoc — NO recipe-schema change (the `config_files` field stays a
  reversible future option; trigger = a 3rd config-file harness). BOTH seeded
  (own generations `default-recipes-{pi,opencode}.seeded`); OpenCode's seed was
  gated on its local tool-calling, **validated live in an AVF sandbox 2026-06-25**
  (the Vercel-AI-SDK risk disproven on capable local models) alongside the Pi
  flagship; the youki Linux twin is the deferred device milestone. A
  `--harness <claude-code|pi|opencode>` flag on `recipe register`. No new
  capability tags, audit kinds stay 43, no proto/migration change. Deep-dive:
  `harness-recipes.md`.

- **12 — windows-native** (`0.12.0`): the native-Windows **HCS Linux-UVM** sandbox
  backend — `NativeWindowsVmBackend` behind the frozen `SandboxRegistry`, the
  structural twin of macOS AVF (ADR 0013, Accepted). One Hyper-V micro-VM per
  sandbox via the Host Compute Service, reusing the Debian-trixie guest + in-guest
  seccomp/Landlock/cgroups; three per-UVM HvSocket ports mirror the AVF vsock split
  (52000 control · 52001 egress · 52002 inference); `create→bind→start` ordering;
  `VmId`→`SandboxId` + retained-nonce attribution. **Privilege split** (M12.5b): the
  per-user daemon NEVER runs as SYSTEM/elevated for HCS — a narrow
  `proxenos-hcs-helper` (LocalSystem) owns the HCS lifecycle over a scoped named pipe
  (`proxenos.hcs_helper.v1`, NO new ipc tag); HvSocket bind is SDDL-principal-gated,
  not elevation-gated; `vmcompute` set auto-start at install. The fat-**initramfs**
  Claude-Code/Node guest (not a VHDX — `future/0037`). **The merge-gate flagship is
  recorded on Mjolnir 2026-06-30**: Claude Code in an HCS UVM → daemon → host LM
  Studio (the existing `LmStudioAdapter`, keyless) replied `proxenos`, with
  `route.decided` attributed to the sandbox (→ the seeded `proxenos/default` `Any`
  alias → the LM Studio pool). `proxenos-hcs` is the sole new allowed-`unsafe` crate;
  no new audit kind (stays 43), no new IPC tag, no proto/migration. DPAPI credential
  custody (`future/0036`, PRD criterion 6 — daemon stays on
  `PROXENOS_SKIP_BACKEND_DOCTOR`) + Lemonade/LM-Studio Windows hardening (M12.7,
  criterion 8) are named-deferred. Deep-dive: `invariants.md` "Windows native
  sandbox" + the M12.x commit bodies.

**Closed: byzantion/phase-1 — mesh transport** (`0.13.0`; PRD
`docs/prds/byzantion/phase-1-mesh-transport.md`; generation Β): the iroh substrate
over five milestones — 1.1 custom-relay entry gate · 1.2 cert-format FREEZE ·
1.3 daemon mesh supervisor (`crates/proxenos-mesh`) · 1.4 four-seat fleet
validation (`results/M1.4.jsonl`) · 1.5 iOS Secure-Enclave root (`ios/` —
Proxenos Root + the quarantined mesh-cert-ffi shim; H6 discharged, the FIRST
`Production`-policy live evidence, `results/M1.5.jsonl`). Close texts in the PRD
milestone sections.

**Closed: byzantion/phase-2 — fleet coordination** (`0.14.0`; PRD
`docs/prds/byzantion/phase-2-fleet-coordination.md`): 2.1 `proxenos-agora` +
the daemon consumer (kinds 43→46) · 2.2 fsn1 cutover + the m22 run
(`results/M2.2.jsonl`) · 2.3 the Proxenos Root epoch>1 ceremony + QR · 2.4
the graduation capstone (`results/M2.4.jsonl` PASS: the SAME M1.5 SE root
signed epochs 2/3, agora distributed under `Production`, fsn1 PERMANENTLY
SE + `Production`). Close texts in the PRD milestone sections.

**Closed: byzantion/phase-3 — cross-machine identity** (`0.15.0`; PRD
`docs/prds/byzantion/phase-3-cross-machine-identity.md`): 3.1 the capability
envelope primitive (Ed25519, domain-separated, golden-vectored) · 3.2 the
typed `Requestor` + the envelope-gated mesh ingress (`proxenos/a2a/1`, tag
96, kinds 46→49) · 3.3 ceremony request v2 + the epoch-4 re-key · 3.4 the
m34 capstone (`results/M3.4.jsonl` PASS: cross-node audit reads attributed
via `FleetPeer`, refusal arms live, the fleet at epoch 5). Close texts in
the PRD milestone sections.

**Closed: byzantion/phase-4 — fleet-aware routing** (`0.16.0`; PRD
`docs/prds/byzantion/phase-4-fleet-aware-routing.md`; ADRs 0017/0018): 4.1
the engine's fleet factors (neutrality-pinned) · 4.2 `query_pools` + the
RAM-only fleet view · 4.3 inference over the mesh (`proxenos/inference/1`
BOUND, `MeshInference` grant tag 25, kinds 49→51) · 4.4 the m44 capstone
(`results/M4.4.jsonl` PASS on all 11: the AVF brokered flagship served by
odin cross-node under `Production` + the SE root; the fleet at epoch 8 —
epoch 7 = the `future/0044` phantom). Close texts in the PRD milestone
sections.

**Closed: byzantion/phase-5 — fleet discovery & the embedded coordinator**
(`0.17.0`; PRD `docs/prds/byzantion/phase-5-fleet-discovery-and-embedded-coordinator.md`;
ADRs 0019/0020): 5.1 mesh-cert format v2 — per-type domain labels + the signed
authorized-relay set (`future/0042` discharged) · 5.2 ceremony request v3 +
Proxenos Root (relays REQUIRED-may-be-empty; `future/0044` fixed) · 5.3 the
seat-side relay ceiling — bind ∩ selection, dial-time strip, epoch-0 bootstrap
window, the live-path de-authorization sweep · 5.4 the embedded coordinator —
the serving half lifts into `proxenos-mesh` (ADR 0020), ONE state/ONE gate under
the ZDR guard (the CI `cargo tree` deny-step), the phase-2 tripwire retired · 5.5
the m55 capstone (`results/M5.5.jsonl` PASS on all 12: three real SE ceremonies
9/10/11 under `Production` + the durable M1.5 root; a real second relay region
authorized then de-authorized by phone alone — zero seat config edits, zero
restarts; the embedded coordinator distributed epoch 10 with fsn1's agora
stopped; the serving seat's state dir byte-unchanged under serving). AS-BUILT
recasts in the PRD 5.5 close text (the laggard's v1-verifier bad-signature
refusal; the de-auth sweep's recorded map-removal fallback shape). Kinds stay
**51**; no IPC tags, no proto/migration.

**Closed: byzantion/phase-6 — fleet UI & relay selection** (`0.18.0`; PRD
`docs/prds/byzantion/phase-6-fleet-ui-and-relay-selection.md`; ADR 0021): 6.1
the mesh-status read (`query_mesh_status`, IPC tag 98 — the phase's ONE daemon
addition, `PoolManage`-gated, RAM-only advisory) · 6.2 the Fleet pane (the
app's read-only fleet surface, the tag-98 consumer) · 6.3 the relay-selection
editor (the app's ONE config-write surface — `[mesh].relay_selection`,
key-scoped `toml_edit` + the restart offer; `future/0043` §2 resolved,
live-reload recorded as `future/0045`) · 6.4 ceremony compose, ceiling-only
(the app's SECOND v3 composer; fixture-pinned parity; the phone stays the
gate) · 6.5 the m65 capstone (`results/M6.5.jsonl` PASS on all 10, ZERO
deferrals: the operator drove the real fleet from the app on macOS AND Linux
— tuned-keepalive offline demo, path attribution, the selection round-trip
through the REAL restart button on both platforms, and in-app epoch-12/13
ceiling ceremonies under `Production` + the M1.5 SE root; the fleet ends at
epoch 13, fsn1-only). Kinds stay **51**; one new IPC tag (98), no migration,
no new dep.

**Closed: byzantion/phase-7 — the Windows seat** (`0.19.0`; PRD
`docs/prds/byzantion/phase-7-windows-seat.md`; ADR 0013): Windows parity in
four moves — 7.1 the `future/0047` control-channel-host extraction (the three
sandbox-backend twins single-sourced in an always-compiled
`backend/control_host.rs` behind ONE `PeerAttribution` hook; net ≈ −670 LOC
of duplicated logic, wire-invisible) · 7.2 the credential half of
`future/0036` (keyring `windows-native` ON; the backend doctor real against
Mjolnir's Credential Manager; the DPAPI session-type matrix — key-SSH is
vault-dead, the interactive-token schtasks vehicle is the path; the per-user
custody proof) · 7.3 mesh on Windows (the first-ever Windows mesh compile —
ZERO debt; `future/0036` CLOSED IN FULL — `keyfile.rs`'s Windows arm enforces
owner-only DACLs via the new `proxenos-ipc/file_acl.rs`, mesh stays
`unsafe`-free; the hosted `windows` CI lane — clippy-only, now REQUIRED) ·
7.4 the m74 capstone (`results/M7.4.jsonl` PASS on all eight arms, ZERO
deferrals: Mjolnir joins by a phone-signed member-add ceremony — epoch 13→14
under `Production` + the M1.5 SE root — and the seat is proven BOTH
directions: presence + a2a with FleetPeer attribution, and mesh inference
consumed FROM an HCS sandbox on Mjolnir (served by odin) AND served BY
Mjolnir's LM Studio to a mac AVF sandbox with the ONE rewrite;
`hosted_never_offered` re-asserted both ways). The M12.5b privilege split
proved load-bearing at runtime (a helper on the interactive-token LIMITED
token fails `HcsCreateComputeSystem` — the narrow helper needs its LocalSystem
floor). Kinds stay **51**; ZERO new IPC tags, proto, migration, grants, deps
(keyring gains a feature; the m74 runners live in the spike workspace).
Deep-dive: `invariants.md` "Windows native sandbox" + the M7.x commit bodies.

**Closed: byzantion/phase-8 — the Firecracker micro-VM tier** (`0.20.0`; PRD
`docs/prds/byzantion/phase-8-firecracker-microvm.md`; ADR 0023): Linux
separate-kernel parity in six milestones — 8.1 `FirecrackerBackend` + the
first runtime two-backend registry composition · 8.2 the production
virtio-delta guest (linux-6.6.87) + the in-guest MAC stack · 8.3
capability-scoped tier selection (grant tag 26) + the VM-floor seed flip ·
8.4 the egress/inference data planes + VM-OOM classification · 8.4b the
app's tier-aware launch UX · 8.5 the m85 capstone
(`docs/prds/byzantion/results/M8.5.jsonl` **PASS on 10/10**: the recorded
flagship — in-sandbox Claude Code 2.1.214 → the per-sandbox inference mux →
local vLLM `gpt-oss-120b` replied `proxenos`, `route.decided`
sandbox-attributed; coexistence live, both typed refusals, orphan-kill of
the SIGKILL-surviving VMM, both gates full-PASS). Kinds stay **51**; the
wire footprint is exactly two append-only proto additions —
`SANDBOX_KIND_REQUEST_NATIVE_VM = 3` (sandbox.proto) and the tag-26
`sandbox_lifecycle_tiered` grant (capabilities.proto, the 8.3 as-built); no
new IPC RPC tag, no migration; two flagged deps (`seccompiler` —
guest-entrypoint-only; `nix =0.29.0` — the libcgroups `Pid` type shim, zero
new compiled code); no new `unsafe`. Deep-dive: `invariants.md` "Linux
micro-VM sandbox — Firecracker backend".

**Closed: byzantion/phase-9 — writable workspace** (`0.21.0`; PRD
`docs/prds/byzantion/phase-9-writable-workspace.md`; ADRs 0026/0027): host-visible
writable role mounts on all four backends over twelve milestones, none dropped —
9.1 the audited mount record + the loud Windows `Bind` refusal · 9.2 the youki/AVF
rw twins · 9.3–9.6 the Linux arc (the in-daemon landlocked `p9` server on mux
52003–52006, ADR 0027 symlink containment, the per-ROLE realization seam, the
recorded FC flagship + 9p benchmark `results/M9.6.jsonl`) · 9.7–9.10 the Windows
arc (vp9fs Plan9 shares on the one 564 port, the CaseSensitive rung-1 verdict, the
VHDX RO rootdisk at a 1 GiB floor, the recorded workspace-edit flagship
`results/M9.10.jsonl` — `future/0037` discharged, the fat-initramfs arm REMOVED) ·
9.11 the `allow_writable_binds` capability axis (the phase's ONE wire addition:
`optional bool` on the tag-26 grant, absent ⇒ maximal). Kinds stay **51**; no new
IPC tag, no migration; no new workspace dep (`p9` vendored via `[patch.crates-io]`).
Deep-dive: `invariants.md` capability + FC + Windows sections.

**Closed: byzantion/phase-10 — billing & subscription** (`0.22.0`; PRD
`docs/prds/byzantion/phase-10-billing-and-subscription.md`; ADR 0028): relay
entitlement with zero customer identity — the root-signed voucher artifact
(10.1) · the hosted multi-tenant agora gate (10.2, H1–H4 hardened) · the first
`ee/` crate `proxenos-entitlementd` (10.3) · the StoreKit-in-Root sandbox rail
(10.4) · the tag-98 gated/gate_reason append + Fleet-pane surface (10.5a) ·
the post-audit fleet refresh (10.5.1) · the device leg against real Apple
(10.5b, `results/M10.5b.jsonl`) · the production service (10.6a) · the fsn1
FLIP 2026-08-06 + the capstone (10.6b, `results/M10.6.jsonl` PASS on all 27,
ZERO deferrals — the flagship `paid_voucher_admitted` on a real sandbox
purchase; the one seat-side defect `74e9c47` = `future/0059` Resolved). Kinds
stay **51**; zero new IPC tag/grant/proto/migration in the root workspace.
Deep-dive: `invariants.md` "Mesh coordinator & device identity" (the
entitlement-gate + hosted-relay bullets).

**v1.0 is feature-complete at `0.8.0`** (the eight *planned* v1.0 phases, closed);
**phases 9 (LM Studio) and 10 (Linux app + AppImage) are post-feature-complete
extensions of the v1.0 phase track, shipped at `0.9.0` and `0.10.4`** — additive,
still pre-1.0, the v1.0 public-release acceptance gate unchanged. The
remaining work to a tagged public release (CI signing secrets, the
go-public / ADR-0009 licensing items, the launchctl→SMAppService revisit) is
the soft-public-availability gate — its own checklist in
[`docs/release-engineering-followups.md`](docs/release-engineering-followups.md)
and [`docs/prds/v1.0/phase-8.6-close-checklist.md`](docs/prds/v1.0/phase-8.6-close-checklist.md).

Registered audit kinds total **51**; workspace version **0.22.0** (the
byzantion/phase-10 close; the count moved 49→51 back at byzantion/4.3 with
the two `mesh.inference_*` kinds — the 0.19.1 vLLM-backend patch detail
lives in the versioning table + PRD `docs/prds/byzantion/vllm-backend.md`).
The full version history — every phase close and patch batch back to
`0.0.1` — is the phase↔version table in
[`docs/versioning.md`](docs/versioning.md).

Per-milestone detail lives in `docs/foundation/phase-N-summary.md`, the PRD
as-builts, and the commit bodies (`git show <sha>` is verbose by design); this
snapshot stays short on purpose.

## Release-engineering follow-ups (pre-1.0)

Deliberate pre-1.0 compromises (memory-backend gating, the launch-at-login
`launchctl`→SMAppService revisit, `cargo-semver-checks` baseline, rootless
operationalization, and the AGPL go-public licensing/legal items — ADR 0009)
must be revisited before a tagged release. (macOS code-sign detection is
RESOLVED at v1.0/8.6 — the codesign self-probe.) Detail + concrete steps in
[`docs/release-engineering-followups.md`](docs/release-engineering-followups.md).
Separately unscheduled and blocking nothing:
[`docs/prds/repo-correctness-hardening.md`](docs/prds/repo-correctness-hardening.md)
— 40 confirmed repo-wide findings from the 2026-08-01 audit, **1 critical + 6 high**,
zero milestones implemented; the critical (fail-open landlock in the FC 9p share
server) is byzantion/9.3 code and still live.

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
- **Generation codenames** — major product generations are Greek **poleis in
  Greek-alphabet order**: `argos` (Α — the v1.0 generation; retro-mapped, the `v1.0/`
  label stands) · `byzantion` (Β — mesh). Lowercase in qualifiers/paths
  (`byzantion/phase-1`), Title-case in prose; `vX.Y` is reserved for SemVer releases.
  Full rules + the 24-letter sketch: `docs/naming.md`.

## Phase & milestone references

Two phase tracks share the numbers 1–4, so **never write a bare "Phase N"** — always
qualify the track:

| Qualifier | Track | Phases |
|---|---|---|
| `foundation/phase-N` | substrate (closed) | 1 identity · 2 capabilities · 3 credentials · 4 sandboxing |
| `v1.0/phase-N` | v1.0 product — generation Α "argos", label retained (`docs/prds/v1.0/`) | 1 pool · 2 oMLX · 3 network · 4 recipes · 5 hosted · 6 routing · 7 endpoint · 8 mac-app · 9 lmstudio · 10 linux-app · 11 harnesses · 12 windows-native (9–12 post-feature-complete) |
| `byzantion/phase-N` | mesh product — generation Β, formerly labeled v2.0 (`docs/prds/byzantion/`) | 1 mesh-transport (closed) · 2 coordination (closed) · 3 identity (closed) · 4 routing (closed) · 5 discovery (closed) · 6 UI (closed) · 7 windows-seat (closed) · 8 firecracker (closed) · 9 writable-workspace (closed) · 10 billing (closed) |

- **Milestones are dotted `phase.milestone`**, qualified outside their own phase doc:
  `foundation/4.10`, `v1.0/3.4`. (Early `v1.0/phase-3` commits used the original
  `M.x`/`N.x` labels — `M.1`/`N.1`→`3.1`, `N.3`→`3.3`, `N.4`→`3.4`; history not rewritten.)
- **`v1.0` names the product generation / release target, not the current SemVer
  version** — per SemVer we are pre-`1.0` (`0.x` now), developing toward the v1.0 release
  at `1.0.0`; see Versioning conventions.

## Versioning conventions

Full text + the phase↔version history table: [`docs/versioning.md`](docs/versioning.md)
(recast 2026-07-03 — the `0.x` minor decoupled from the phase index). The rules an
agent must apply:

- **We follow [SemVer](https://semver.org/): the version reflects API stability, not
  the roadmap generation.** Pre-1.0 (`0.x`) until the first public release; every
  crate inherits the number via `version.workspace = true`. `1.0.0` is the **first
  stable public release** — NOT feature-completeness (reached at `0.8.0`); the cut is
  deliberately deferred to the first external API-stability promise (decision +
  trigger in `docs/prds/v1.0/pre-1.0-release-readiness.md`). After `1.0.0`, strict
  SemVer — and the `0.x` rules below end with it.
- **A phase close bumps the minor, once** — in the closing commit (merge to main),
  whichever track. **Patches (`0.N.x`) are fixes / docs / housekeeping between
  closes**, never per milestone (the v1.0/phase-10 per-milestone experiment is
  retired; a workspace bump is a full rebuild, so bumps stay rare).
- **The minor is a monotonic progress marker, NOT a phase index** — the "0.N.0 =
  v1.0/phase-N" reading ended at `0.12.0`. `byzantion/phase-1` closes at `0.13.0`,
  read as simply the next minor. The phase↔version map is the table in
  `docs/versioning.md`, never arithmetic on the digits.
- **Roadmap generations map to SemVer majors** (argos → `1.0.0`; v1.1/v1.2 →
  `1.1.0`/`1.2.0`; byzantion → `2.0.0`): the codename names the generation, the
  SemVer version is what ships.
- A version bump updates CLAUDE.md's status-snapshot citation in the same commit
  (CI-enforced: `docs_cite_current_workspace_version` in `proxenos-audit`).
- `capability_templates.introduced_in_version` records the version era a template
  belongs to (its owning phase's close version, hardcoded at authoring time).
  Forensic-only — nothing branches on it at runtime.
- Migrations were squashed into `0001_initial.sql` at the 0.0.1 → 0.0.2 boundary;
  the append-only invariant resets there (see invariants.md).

## Prerequisites

- Rust toolchain pinned in `rust-toolchain.toml` (currently `stable`); workspace
  MSRV is **1.91** (raised from the 1.85 edition-2024 floor: `time` ≥0.3.47
  / RUSTSEC-2026-0009 needs 1.88, and the mesh feature's `iroh 1.0.1`
  already required 1.91 — the old claim was stale for mesh builds).
- Two system packages are required beyond the toolchain: `protoc` (prost codegen)
  and system `libz3` (for `proxenos-prover`, which links the system solver — the
  `z3` crate's `bundled` feature is deliberately off). The per-distro install matrix
  is in **README.md → "Building from source"**. With those two present,
  `cargo build --workspace` needs no further setup.

## Acceptance gate

Every commit must leave the gate green. The canonical runner is `scripts/gate.sh`
(or `/gate`) — one PASS/FAIL line per gate, full output only on failure:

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

`gate.sh` falls back to `cargo test --workspace` (doctests included) when
cargo-nextest is not installed. See the `testing` skill for the full story
(serialization, the macOS VM-concurrency knob, and the live-test env gates).

On a **non-Linux host the privileged sandbox tests cfg-out and false-pass** — a
green local gate isn't a green Linux gate. To run the REAL gate on a native-Linux
devbox (rsync the working tree + host-native `scripts/gate.sh` over SSH), see
[`tools/fleet/README.md`](tools/fleet/README.md).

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
  **51** (test `proto_audited_markers_match_registered_kinds`).
- IPC error codes are append-only — exactly the **8** strings (`unauthenticated`,
  `bad_request`, `session_expired`, `not_found`, `unavailable`, `internal`,
  `permission_denied`, `revoked`); every `*Error`→wire mapping targets these.
- `auth_methods.parameters` is canonical JSON from a `BTreeMap<&str,&str>`; don't
  change the producer.
- Every consequential audit event carries a requestor (as built: the threaded
  `(actor_user, …)` tuple + the typed `Requestor` enum, a code type as of
  byzantion/3.2 — `Session`/`Kernel`/`FleetPeer`, `#[non_exhaustive]`; the actor
  tuple stays first-class, FleetPeer enrichment is append-only payload fields).
  The inference/endpoint path is attribution-bearing (v1.0/8r): the session-less
  `Requestor::Session(SessionId(Uuid::nil()))` is a single-user convenience, not
  licence to attribute without a principal — any refactor keeps a threading path
  for a real principal (the `Requestor::FleetPeer` envelope, live at the mesh
  ingress) to the routing decision + audit envelope.
- The `(actor_user, …)` identity tuple is first-class + threaded on every consequential
  record; no path collapses it to "the local operator" or assumes one user (Principle 1,
  v1.0/8r). `UserId` is the seat abstraction; multi-seat is additive, zero-migration.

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
  PTY attach 91 (v1.0/8.1 — the one mode-switching RPC besides tag 50), async
  jobs 92–95 (v1.0/8.2), mesh a2a `query_peer_audit` 96 (byzantion/3.2),
  fleet-view read `query_fleet_view` 97 (byzantion/4.2 — a local
  `PoolManage`-gated read, not a peer dial), mesh-status read
  `query_mesh_status` 98 (byzantion/6.1 — the tag-97 twin)
  (+ grant variants: `NetworkPolicyGrant`
  at 22, `pool_manage` at 23, `recipe_manage` at 24, `mesh_inference` at 25 —
  byzantion/4.3, never template-seeded — and `sandbox_lifecycle_tiered` at 26 —
  byzantion/8.3; tag 6 is RETAINED decode-only, legacy → the maximal tier set);
  `ExecCommandProto` /
  `ExecutionReportProto` proto tags too. Message-field tags are append-only as well
  (e.g. `SandboxCreateRequest.network_policy_capability_id = 4`, v1.0/3.7).
- `SandboxLifecycle` carries the allowed-isolation-tier bound (byzantion/8.3):
  set-subset attenuation, empty = bottom (destroy/signal only); create requires the
  requested tier, so a `{SeparateKernel}`-attenuated grant makes the VM floor
  MANDATORY (`grant_exceeded` → `permission_denied` — the standing denial idiom);
  legacy tag-6 blobs decode to the MAXIMAL set, by tag, never by overloading empty.
  Second axis `allow_writable_binds` (byzantion/9.11): boolean lattice gating
  writable host `Bind`s only, required iff the spec carries one; wire is
  `optional bool` on the tag-26 grant, ABSENT ⇒ `true` (pre-9.11 blobs were
  unrestricted; presence, never the proto3 default, distinguishes explicit-false).
- `grant_kind_str` / `binding_kind_str` discriminants are append-only (row data +
  audit BLOBs).
- Capability templates are append-only; owner set = **8** (7 session-bound ⇒ a fresh
  owner session's `capabilities_issued` = **7**); `SandboxExec` is NOT seeded (minted
  per-sandbox via `IssueCapability`, like `CredentialUse`).
- `CapabilityIssue` is intentionally UNBOUNDED in v1 (ADR 0007 D2, an owner-admin
  primitive); do NOT add a delegation bound to the wire RPC.
- `capability.*` audit kinds and `capability.denied` reason strings are append-only.
- Async jobs (v1.0/8.2) add no authority and no audit kinds: the submit doors
  run the sync internals verbatim (gates included, at execution); job failures
  use only the eight wire codes; `JobProto.kind`/`.state` discriminants are
  append-only; jobs are in-memory, session-scoped (opacity), dropped at session
  close, restart-non-surviving — recorded.
- No daemon code path assumes a specific harness is the caller (Principle 17);
  harness-specifics live in adapter shims, never in dispatch/routing. The Tier-3
  dispatch-module split (`future/0023` Part B — done; `run_dispatch` registry +
  per-subsystem submodules under `crates/proxenos-kernel/src/dispatch/`) added no
  caller-type/recipe-id branching to the attribution path.
- The seat boundary is the mesh ingress, NOT the host listener (v1.0/8r): per-principal
  auth is the `Requestor::FleetPeer` signed envelope (`future/0022` discharged — the
  five-clause serving gate on `proxenos/a2a/1`, byzantion/3.2; ENFORCED recorded-live
  at byzantion/3.4, `results/M3.4.jsonl`); a listener-local token can't attribute a
  seat, so the host listener never gains token/seat/RBAC logic and multi-seat infra
  disables it for mesh/UDS (the IMDSv1 trap).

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
- The interactive-broker recipe is the ONE scoped exception to "a brokered recipe takes
  no credential" (v1.0/0.10.5, `claude_code_interactive_broker_variant` / `recipe register
  --interactive`, `future/0030`): a real `sk-ant-api` handle is attached for interactive
  `claude`'s hardcoded preflight/auth gate, NOT the inference hop (which still strips
  client auth at ingress); `claude_code_variant` still refuses a credential on a normal
  brokered recipe. Full text in invariants.md.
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
- The Firecracker backend (byzantion/8.1, ADR 0023) is the fourth VM twin behind the
  frozen registry — `SandboxKind::NativeLinuxVm` (`'native_linux_vm'` store TEXT, zero
  migration), `SandboxKindRequest::NativeVm` (`SANDBOX_KIND_REQUEST_NATIVE_VM = 3`, the
  append-only floor). One external `firecracker` micro-VM per sandbox over the five-PUT
  API UDS; mux trio bound before `InstanceStart` (52000/52001/52002); control rides
  `control_host.rs` (`PeerAttribution` "cid", `lookup_vsock` now `Some` on Linux). Its
  reconcile diverges from the VM-twins' pure orphaning: identity-checked `killpg` (a
  VMM survives a daemon crash — spike S5) then orphan; no `unsafe`; no new audit kind.
  The first runtime two-backend registry composition (youki + Firecracker, kind-keyed).
  Full text: `invariants.md` "Linux micro-VM sandbox — Firecracker backend" (the
  phase-8 close's consolidated twin section).
- FC writable host `Bind`s ride a 9p share plane (byzantion/9.3, ADR 0026): each rw
  `Bind` served in-daemon as 9P2000.L (`p9` crate) over one more per-VM mux listener
  (`P9_SHARE_PORT_BASE = 52003`.._52006, `MAX_P9_SHARES = 4`), the standing
  data-plane justification; ro `Bind` refused typed (rw-only). The `p9` crate does NOT
  self-confine (`..`/symlink) — each connection serves on a dedicated landlocked
  `std::thread` (the SOLE fs boundary; `spawn_blocking` forbidden — pool-poisoning),
  asserted by our own escape tests; fail-closed on landlock-less kernels. Symlink
  CREATION is admitted (ADR 0027) via a VENDORED `p9` (`third_party/p9`, default-off
  `allow_symlinks` knob, on for the fc_shares call site) under a target-containment
  policy — absolute + lexically-root-escaping targets + out-of-root parent fids refuse,
  `mknod` stays refused; upstream's blanket `TSYMLINK` refusal broke `npm`/`bun` in a
  shared workspace. Landlock stays the sole server-op boundary (the check is
  creation-time/lexical; rename-TOCTOU residual recorded). `p9` is now `[patch.crates-io]`
  path-redirected (no new workspace dep; the pin stays `0.3`); kinds stay 51.
  Full text: `invariants.md` "Linux micro-VM sandbox — Firecracker backend"; ADR 0027.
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
- LM Studio adapter (v1.0/phase-9): `LmStudio` is **`Local` + dual-flavor** —
  `flavor_admits_kind` admits it on BOTH arms (a `matches!` allow-list, NOT
  compile-checked → guarded by a direct test), and it routes without `allow_hosted`;
  mis-classifying it `Hosted` severs Claude Code from local Linux inference. The probe
  hits the native `/api/v1/models` via the shared `origin()` helper (one call =
  liveness + discovery; no `/health`), residency from `loaded_instances` presence
  (non-empty→`Evictable`, empty→`PagedOut`, **`Resident` reserved** — no pin signal),
  native object `quantization.name` (not id-parsed), generative-only `type∈{llm,vlm}`
  with Vision from `capabilities.vision`, `key` as `model_variant_id`; the empty result
  is destructive (a reachable-but-unreadable `/api/v1/models` is `Err`); `trigger_bench`
  stays `Unsupported`; credential optional (keyless default). No new audit kinds, no
  transport/translation change. Deep-dive: `docs/architecture/backends.md`.
- vLLM adapter (byzantion-arc `0.19.1` patch): `Vllm` is **`Local` + dual-flavor**
  (both `flavor_admits_kind` arms + the direct guard test; routes without
  `allow_hosted`); the probe is the oMLX three-call shape with **`Pinned` degenerate
  residency — every listed model `Resident`, never `Evictable`/`PagedOut`**;
  destructive-empty AND **parseable-but-empty `/v1/models` → `Err`** (impossible
  under `Pinned`); alias dedupe by `root` keeping the FIRST, **`root` never stored**
  (leaks host paths — LoRA roots are paths); LoRA entries (`parent != null`) are own
  pools; the generative assertion is **registration-scoped** (no type field in the
  listing — a mechanism narrowing, never generalize it); **the probe attaches
  `Bearer`** (401 → `Unauthorized` → the reconcile retry-once); bench `Unsupported`;
  kinds stay 51, no tag/proto/migration/dep. Full text in `invariants.md`; deep-dive
  `docs/architecture/backends.md`.
- llama.cpp adapter: `LlamaCpp` is **`Local` + dual-flavor** (both
  `flavor_admits_kind` arms + the direct guard test; routes without `allow_hosted`) —
  the fourth local engine, earning its place on ACCELERATION BREADTH (the Vulkan
  build reaches Intel Arc/Battlemage, rootless, `/dev/dri/renderD128` only). The
  dual-flavor claim is live-probed, not doc-sourced: `/v1/messages` returns the
  Anthropic shape non-streaming, the COMPLETE streaming SSE event set, and
  `tool_use` + `stop_reason:"tool_use"`. Probe = `GET /v1/models`, whose body
  carries TWO views (Ollama `models[]` for `capabilities` + OpenAI `data[]` whose
  `meta` has the facts) — NOT reusable by `VllmAdapter`. **`model_variant_id` is the
  BASENAME minus `.gguf`, never the server path** (the vLLM never-store-`root` leak
  rule; safe only for the single-model deployment v1 claims); **context is the
  SERVED `n_ctx`, never `n_ctx_train`**; residency degenerate **`Resident`**;
  generative filter is capability-based (`completion`) — STRONGER than vLLM's
  registration-scoped narrowing; `Bearer` on the probe (401 → retry-once); bench
  `Unsupported`; destructive-empty holds. Kinds stay 51; the ONE wire addition is
  append-only `BACKEND_KIND_LLAMA_CPP = 5` (local range 1–99); no migration/dep.
  Full text in `invariants.md`; deep-dive `docs/architecture/backends.md`.
- Harness recipes (v1.0/phase-4): `recipe_launch` pre-issues EXACTLY the recipe's declared
  grants, `RecipeManage`-gated (`SandboxLifecycle` direct-scoped to the recipe's declared
  TIER — byzantion/8.3, formerly from the owner template — + `NetworkPolicy`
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
- Tier-aware role mounts + the VM-floor seeds (byzantion/8.3, per-ROLE as of
  byzantion/9.5): `launch_realization(linux, kind, role, path_supplied)` — on Linux ×
  `NativeVm` the workspace role is a 9p share when a path is supplied and guest tmpfs
  when not, while the HARNESS role is guest tmpfs ALWAYS (npm and bun both symlink
  `node_modules/.bin`, which the p9 server refuses — measured, not assumed); every
  other platform × tier ⇒ HostBind throughout. A supplied harness path is a typed
  `bad_request`, never a silent drop; the ro-role refusal survives as defense-in-depth;
  off-tier the supply stays all-or-nothing; the seeded brokered
  recipes request the VM floor, the interactive + `register` variants pin container
  (`--tier separate-kernel` opts in; `--interactive` × VM floor refused); existing
  installs flip via the `default-recipes-vm-floor.seeded` reseed generation —
  update-only-if-unmodified, never resurrecting. Full text in `invariants.md`.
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
  backends); the host listener is loopback-only + does NO caller auth by design,
  gated only by an Origin/Host allow-list on the `HostLoopback` path
  (`host_loopback_guard`, v1.0/8r — closes DNS-rebinding; a token is the wrong
  primitive, `future/0021`); NO_PROXY is injected, never
  assumed; the `/v1`-suffix convention is now FOUR sites; seed generations are
  sentinel-gated per-generation; `AliasTarget::Any` declares NO class floor — it never
  relaxes the unclassified-vs-floor rule. Deep-dive: `docs/architecture/endpoint.md`.

### Control-plane app + distribution (v1.0/phase-8)
- The app is an ordinary IPC client (Principle 17, no authority); the wire
  protocol has ONE client (the Rust crates); Rust↔TS DTO drift is a build error
  (ts-rs codegen, CI-checked). Svelte-5-runes-only; Bun is pm/script-runner only.
- No UI element shifts already-placed elements (no-CLS): transient/conditional
  content fills a *reserved* slot or goes out-of-flow; carving/filling space is
  fine, moving an on-screen element is not.
- `<state_dir>/config.toml` is the ONE sanctioned daemon-behaviour addition
  outside 8.1/8.2: precedence flag ▸ env ▸ file ▸ default; launch-defaults only;
  app UI prefs stay client-side. No new authority/audit kind.
- The app's config-file write surface is KEY-SCOPED and enumerated:
  `http_listen` (v1.0/8.6) + `[mesh].relay_selection` (byzantion/6.3, ADR 0021
  — format-preserving `toml_edit`, app core only; launch-defaults semantics,
  the daemon gains no write RPC and no config re-read — `future/0045`).
- The Fleet pane (byzantion/6.2) is an ordinary READ surface riding the owner
  session's `pool_manage` over tag 98 — no new authority, nothing retained.
- Updater: pinned pubkey; endpoint https-only (`dangerousInsecureTransportProtocol`
  is test-only); download+verify in the Rust core (CSP no-remote-content); the
  private key never in the repo; the daemon helper updates with the app (one
  bundle, one version); no Mac App Store.
- macOS signing is inside-out (`--deep` doesn't propagate nested entitlements —
  `proxd` signed first with `proxd.entitlements`); `externalBin` injected at
  bundle time (not committed config — `tauri-build` validates at compile time);
  the release embeds the REAL guest image (the `ci.yml` empty-file hatch is
  CI-test-only). The codesign self-probe is startup-logging only.
- Full text: `invariants.md` "Control-plane app + distribution"; deep-dive
  `docs/architecture/app.md`.

### Linux packaging — AppImage + systemd user service (v1.0/phase-10)
- `proxd` never runs inside a sandbox-packaged app: AppImage is unsandboxed (it
  bundles `proxd` + webkit2gtk-4.1); Flatpak is a non-goal (bubblewrap can't host
  rootless youki). `deb` is a build convenience only; no Snap/AUR/Windows.
- The cfg-flip is an OFF-by-default `desktop` cargo feature (the webkit2gtk-less
  `linux` `--workspace` gate stays types-only); it adds no authority and does not
  regress macOS (`macos`→add-Linux, never off-macOS; macOS keeps the half via
  `--features desktop`). Kinds stay 43.
- `proxd` resolution is installed-then-bundled (external wins + works identically
  + is never force-refreshed — the `future/0028` split seam); a BUNDLED `proxd` is
  copied to a stable XDG path (`<state_dir>/bin/proxd`) and the unit ExecStart's
  that copy, never the `$APPDIR` FUSE mount (external runs in place, never copied);
  the updater stays signed + single (Linux artifacts on the same minisign endpoint).
- The shipped AppImage is REPACKED to exclude bundled `libwayland-*`/`libepoxy` (a
  HARD build step — against a newer host Mesa the webkit web process aborts
  `EGL_BAD_PARAMETER`/blank webview, so the host's modern copies must load); the
  repack re-asserts the type-2 runtime (no libfuse2 → FUSE2-less Atomic hosts) and
  updater artifacts are signed AFTER it. Current builds set `VITE_PROXENOS_CRITIC=1`
  (dev Critic pane; temporary dogfooding, `=0` ships without it).
- The "daemon-updates-with-the-app" invariant is macOS-specific; the Linux
  realization is a version-check-and-refresh OFFER (`systemctl --user` user
  service, no-op for an externally-managed `proxd`).
- The inherited brokered flagship is real/recorded/devbox; the terminal-pane PTY
  path is devbox-proven, not hosted-CI (`future/0052`).
- Full text: `invariants.md` "Linux packaging — AppImage + systemd user
  service"; deep-dive `docs/architecture/linux-packaging.md`.

### Windows native sandbox — HCS Linux-UVM backend (v1.0/phase-12)
- One Hyper-V micro-VM per sandbox via HCS, behind the frozen `SandboxRegistry`
  (the AVF twin, ADR 0013 Accepted); reuses the Debian-trixie guest + in-guest
  seccomp/Landlock/cgroups. Adds no audit kind (stays 43), no new IPC tag, no
  proto/migration; `proxenos-hcs` the sole new allowed-`unsafe` crate.
- Three per-UVM HvSocket ports mirror the AVF vsock split (52000 control · 52001
  egress · 52002 inference); `create→bind→start` ordering; `VmId`→`SandboxId` + the
  retained `SandboxControlHello` nonce attribution.
- Privilege split: the per-user daemon NEVER runs as SYSTEM/elevated for HCS — a
  narrow `proxenos-hcs-helper` (LocalSystem floor) owns the lifecycle over a scoped
  named pipe (`proxenos.hcs_helper.v1`, no new ipc oneof tag); HvSocket bind is
  per-service-SDDL-principal-gated, not elevation-gated. `vmcompute` set auto-start
  at install; `proxenos-doctor virtualization` gates on capability not edition.
- The guest boots a read-only ext4-in-VHDX rootdisk over SCSI (`root=/dev/sda ro`,
  initrd-less, 1 GiB floor — byzantion/9.9–9.10; the phase-12 fat-initramfs arm
  REMOVED, `future/0037` discharged); harness role = writable guest tmpfs, workspace
  = vp9fs share (the 564 plane). The recorded brokered LM Studio flagship (M12.6b,
  Mjolnir 2026-06-30; re-proven on the VHDX guest at 9.10, `results/M9.10.jsonl`) is
  the merge gate. Lemonade/LM-Studio Windows hardening (M12.7, criterion 8) stays
  named-deferred (`future/0036` closed at byzantion/7.2–7.3).
- Full text: `invariants.md` "Windows native sandbox — HCS Linux-UVM backend".

### Build, image & versioning
- The macOS guest image is a multi-stage Debian-trixie Containerfile pinned by
  digest in lockstep with `assets/base-image/`.
- **Docs don't drift from code:** the audit-kind count + workspace version cited in the
  docs are CI-checked (`docs_cite_current_*` in `proxenos-audit`); milestone/phase status
  lives in the phase summary / PRD header + `git log` (a milestone commit updates its
  status header); phase-summary LOC/counts are close-time snapshots.
- Doc citations are checked against the tree: a backticked `snake_case` name after
  *pinned/tripwired/asserted/guarded/enforced/proven/covered by|in* must resolve (tests
  first, then any code symbol; the index is derived from `git ls-files`, with `spikes/` +
  `third_party/` tests excluded on purpose), a cited `.sh` enforcer must literally contain
  the tokens its bullet names, and a doc-cited `` `CONST = N` `` must equal the code's.
  `tracker.mjs cite`, run from `tracker.mjs lint`; scope is CLAUDE.md +
  `docs/architecture/**` + `docs/decisions/**` (PRDs are dated records, out of scope). It
  never REQUIRES a citation, and it cannot tell a real pin from a test that pins the wrong
  shape. Full text in invariants.md.
- Tracked-doc headers (`docs/decisions/` + `docs/future/`) are machine-read and
  lint-enforced (`tools/tracker`, the `docs-tracker` CI job); README index tables are
  generated regions — edit docs, run `tracker.mjs index`, never the table. GitHub
  issues are a one-way generated mirror (ADR 0025). Full text in invariants.md;
  grammar in `tools/tracker/README.md`.

### Licensing & contribution
- Public core is **AGPL-3.0-only** (`license.workspace = true`; SPDX `license` field,
  not `license-file` — setting both is a Cargo error); relicensing is an ADR-level
  decision (ADR 0009).
- Every authored `.rs` under `crates/` AND `app/src-tauri/` (incl.
  `build.rs`/fixtures) starts with a `// SPDX-License-Identifier: AGPL-3.0-only` +
  copyright header — authored `app/src` frontend sources too, in their comment
  flavor; `third_party/` + generated `app/src/lib/bindings/` excluded; the CI
  `license` job greps the `.rs` set.
- All contributions are **CLA-covered** (coverage is the invariant, not the flavor;
  Harmony **HA-CAA** now, may relax to HA-CLA; bot-gated). A DCO alone is insufficient.
- CLA **outbound-license = "any terms"** (Harmony §2.3), never OSI/FSF-only — ownership
  alone doesn't permit proprietary relicensing; load-bearing for the dual-license.
- Mesh/RoT coordinator is **in-repo** (ADR 0010): base coordinator AGPL in the
  workspace; the multi-user/enterprise tier in `ee/` (commercial `LicenseRef`,
  source-available, excluded from the default build). `ee/` is LIVE as of
  byzantion/10.3 — first crate `proxenos-entitlementd`, the tier's own workspace +
  committed lock + `ee/deny.toml`; CI = the boundary both directions + the positive
  commercial-header check + the ubuntu-only `ee` job; the activation gate stays
  Open (`future/0039` — self-gating the entitlement source is circular).
- License boundary is a **one-way edge**: `ee/` may depend on AGPL crates, **no AGPL
  crate may depend on `ee/`**; the zero-knowledge floor (cert/discovery/relay) stays
  AGPL, never in `ee/`. Both `deny.toml`s accept the `LicenseRef` (live at 10.3);
  the root gate stays green with `ee/` deleted.
- Deps must be **AGPL-outbound-compatible** (`deny.toml` allow-list; no `GPL-2.0-only`).
- Mobile apps ship **AGPL-3.0-only**; for app repos the HA-CAA is a **distribution
  prerequisite** (App Store terms are (A)GPL-incompatible — VLC precedent);
  attested-build gating is managed-tier-ONLY. Full text in invariants.md.

### Mesh coordinator & device identity (ADRs 0010–0012, 0014–0016, forthcoming v2)

- Addressing (ADRs 0012+0015): the mesh address IS the Ed25519 iroh `EndpointId` (no
  overlay IP; `mesh_ip` removed); a binding is authoritative ONLY via a
  phone-rooted-chain signature (`DeviceCert-signs-EndpointId`); the coordinator may
  *publish* a `name→EndpointId` map but never signs the binding. (The 0012 allocator
  rule is dissolved — no address allocation exists.)
- Transport (ADR 0015): iroh (QUIC/TLS 1.3, dial-by-`EndpointId`) behind the
  `MeshTransport` seam — `proxenos-ipc`'s `mesh` feature, ON by default since
  2026-08-07 (the ADR 0015 addendum: proxenos-daemon + proxenos-agora carry
  `default = ["mesh"]`; the compile opt-out is `--no-default-features`, kept
  honest by the ci.yml no-mesh check; runtime stays `[mesh]`-table-gated);
  admission =
  the `after_handshake` membership gate against the phone-rooted `AuthorizedSet`,
  enforced SYMMETRICALLY (dial-side too); presence is proxd's (iroh does no liveness);
  relays are self-hosted + access-controlled (n0 is never a production path; the
  Custom-relay round-trip is a mesh-phase entry gate — DISCHARGED 2026-07-03).
  The cert/snapshot formats are v2 as of byzantion/5.1 (ADR 0019 — per-type domain
  labels, the signed authorized-relay set at snapshot tag 6, strict v2-only
  verifiers with the v1 vectors as refusal fixtures; the byzantion/1.2 freeze
  discipline + all seven items stand, cert-hash revocation stays declined;
  authority/issuer refs are claims, never key sources; verifier policy is
  strictness-only — full text in invariants.md).
- The proxd mesh supervisor (byzantion/1.3) tears down revoked live connections both
  directions on epoch advance (sweep every tick) and owns observation-based advisory
  presence; M1.3 connections carry keepalive only; `[mesh]` config is file-only,
  `verifier_policy` absent = Production; ALPNs are `proxenos/<service>/<version>`,
  registry append-only (`proxenos/coord/1` BOUND at byzantion/2.1); the
  observability contract gained the periodic advisory `path_report` at
  byzantion/1.4 (debug-level telemetry; the event registry is append-only);
  byzantion/2.1 added the coordinator source beside the file source into the
  ONE install gate, derived dialing (membership ∩ directory; static list =
  override), and mDNS with a PLATFORM default (ON except macOS, where the
  private 5353 socket breaks system Bonjour — fix/macos-mdns; `lan_discovery`
  overrides either way; service name `proxenosv1`, append-only) — full text in
  invariants.md.
- The base coordinator `proxenos-agora` (byzantion/2.1) is distribution +
  naming, never enforcement/signing — ordinary-member admission, RAM-only ZDR
  state, verify-on-ingest + caller-owned install-iff-greater, push never the
  only path, the directory advisory-only (no member IPs) — full text in
  invariants.md.
- fsn1 is GRADUATED (byzantion/2.4): the standing relay runs the durable SE
  root under `Production`, membership distributed by agora — the M1.2/M1.5
  graduation trigger discharged (`results/M2.4.jsonl`); never a posture
  downgrade — full text in invariants.md.
- External-signer minting keeps the ⑥ stamping discipline (byzantion/1.5): custody
  is a closed enum, the shim (`ios/mesh-cert-ffi`, its own workspace) is
  marshaling-only, and the committed vectors under
  `crates/proxenos-mesh-cert/tests/vectors/` are the cross-language conformance
  contract — full text in invariants.md.
- Proxenos Root's egress is BOUNDED and the subscription pane is the scoped
  exception (byzantion/10.4): exactly two origins (the entitlement service +
  OS-mediated StoreKit), ONE network-bearing source file with a constant
  origin, no ATS exception, and the eight ceremony/signing files byte-unchanged
  — asserted by `ios/tools/assert-bounded-egress.sh` (runbook-invoked; there is
  no iOS CI lane). The subscribe-bind message is the ONE bounded native-Swift
  assembly (a challenge-response, vector-pinned); ARTIFACT assembly stays
  FFI-only — full text in invariants.md.
- The ceremony request schema is v3 (byzantion/5.2): `capability_pubkey` stays
  REQUIRED per member (the v2 rules) and **`relays` is REQUIRED, may be empty**
  (LAN-only explicit — a stale composer fails loudly); Proxenos Root accepts v3
  ONLY (v1/v2 refuse loudly naming the version); relay diffs render as their own
  rows; the replay digest folds the relay block; capability-key custody is the
  transport-key idiom (`<state_dir>/mesh/capability.key`, 0600) — full text in
  invariants.md.
- The relay ceiling is enforced seat-side (byzantion/5.3, ADR 0019): effective =
  authorized ∩ `relay_selection` (never widens); config `relay_urls` is
  BOOTSTRAP-ONLY (epoch 0; the boot install runs before bind); out-of-ceiling
  dial hints STRIP, never refuse (all three dial sites, coordinator included);
  self-publish derives from the effective set; within-posture changes apply live
  (0→n stages until rebind); de-authorized relays sweep on SELECTED-path
  attribution (close 5, `relay_deauthorized`) — full text in invariants.md.
- The coordinator serving half is EMBEDDED in proxd (byzantion/5.4, ADR 0020 —
  the shared `coord_server` in proxenos-mesh, both personas): `serve_coordinator`
  default-false binds `proxenos/coord/1` fail-closed; ONE state/gate over the
  seat's own Arcs (inbound Publish → `source="publish"`, append-only, immediate
  sweep); served traffic NEVER audited, NO MeshEvents, no store/audit crate edge
  (CI `cargo tree` deny-step); the RELAY half never enters proxd; directory
  service string `coord` published AND consumed (derived coordinator polling;
  static `[[mesh.coordinators]]` = bootstrap + manual override) — full text in
  invariants.md.
- The hosted multi-tenant relay is entitlement-gated (byzantion/10.2, ADR 0028
  dec 7): the standalone agora binary's `run_hosted` fork (absent
  `[relay.entitlement]` ⇒ single-mesh, byte-identical) is an N-slot registry keyed
  by `root_pub_hash`; admission is the SINGULAR predicate — a `tier=paid` voucher
  for root R AND membership in R's verified snapshot, NO exempt path/no universal
  key (the boot-seeded operator slot stays voucher-gated; the ONE structural
  self: the relay admits its OWN colocated coordinator endpoint, H2) — with a
  per-slot warming window (capped at 2 concurrent ENDPOINTS, H4 — bounded
  concurrency only, never a defence of the member; two residuals) + `AtomicU64`
  horizon ratchet + a prune-surviving per-root epoch floor (H3 — restart resets
  it, recorded) + no slot-existence oracle to non-members (H1); a BYO relay is
  private by construction (membership gates USE, existence stays discoverable);
  RAM-only, ZDR-green; kinds STAY 51, no tag/grant/proto/migration/dep — full
  text in invariants.md (incl. the 10.2 hardening bullet).
- The seat boundary is ENFORCED at the mesh ingress as of byzantion/3.4
  (`results/M3.4.jsonl` — envelope-gated cross-node dispatch with `FleetPeer`
  attribution under `Production` + the durable SE root, refusal arms live; the
  host listener gained nothing) — full text in invariants.md.
- A FIRST bind on the Apple rail confirms liveness with the App Store Server API
  and fails CLOSED (post-byzantion/10): the guard lives in the store's CREATE
  arm (`FirstBindLiveness`), the call sits outside the `BEGIN IMMEDIATE`
  transaction, only signed fields decide, the environment cannot diverge (one
  `Environment` builds policy AND client), the `storekit-dev` bypass is
  compile-gated, and existing subscribers never wait on Apple — full text in
  invariants.md.
- The mesh-status read (byzantion/6.1, ADR 0021): `query_mesh_status`, IPC tag
  98, `PoolManage`-gated — the seat's own state plus, since byzantion/10.5a,
  ONE relay-authored field (`gate_reason` — UNTRUSTED display text, length-
  bounded at the seat AND again at the pane, classified into project-authored
  copy; only the UI and the seat's rate-limited voucher refetch read it — the
  phase-10 PRD's H8, not ADR 0015's). RAM-only advisory, carries NOTHING about
  served coordinator traffic and no fetcher-identifying field (recorded-live at
  6.5, `results/M6.5.jsonl`) — full text in invariants.md.
- The app carries a SECOND v3 ceremony composer (byzantion/6.4, ceiling-only
  over unchanged membership; fixture-pinned parity with the spike reference;
  the phone's diff + replay ledger remain the gate — the app never signs and
  holds no key custody) — full text in invariants.md.
- The fleet inference data plane is envelope-gated and sweep-covered
  (byzantion/4.3, ADR 0017 — `proxenos/inference/1`, the `MeshInference` grant
  at tag 25, ONE rewrite on the serving seat, hosted never offered cross-node)
  and recorded-live at byzantion/4.4 (`results/M4.4.jsonl` — the brokered
  flagship served cross-node under `Production` + the SE root; the sweep killed
  a revoked peer's in-flight generation; the coordinator learned nothing) —
  full text in invariants.md (the routing-engine neutrality + presence-as-input
  lines live there too, from 4.1/4.2).
- Authorization vs policy (ADR 0012): the cert binds authorization (`role`,
  `allowed_routes`, chain position; rare, signed); mutable operational policy lives in
  the coordinator/`ee/` layer and changes without re-issue.
- Self-host / no-plaintext (ADR 0012): the coordinator control channel is
  mesh-trust-root-authenticated with no plaintext mode; backends are localhost-only and
  reached *through* the encrypted mesh (iroh QUIC/TLS 1.3); no supported config exposes
  a plaintext port. ENFORCED at registration since the 2026-07-16 addendum: a
  non-loopback `endpoint_url` on a local backend (either signal — local-engine kind OR
  sovereignty `Local`) refuses `bad_request`; dev hatch
  `PROXENOS_ALLOW_NONLOCAL_BACKENDS` (never a shipped posture).
- Signature algorithm (ADRs 0011+0015): device/root signing is P-256/ECDSA,
  hardware-resident in each platform's secure element, exactly one algorithm per cert
  `format_version` (no runtime agility); software signing uses RFC 6979;
  `format_version` is the sole algorithm-migration hook (PQC = a future version, likely
  a P-256+PQC hybrid). The transport key is a distinct, type-tagged Ed25519 iroh
  `EndpointId`; **three keys kept distinct** (root · transport · future/0022
  capability). (v1.0.0 ships NO device cert — the v1 trust artifact is the capability
  lattice.)

## Workflow conventions

- For any new milestone or non-trivial change, **propose a plan first**
  and wait for explicit greenlight before writing code. The plan should
  call out: scope, normative specs touched, dep additions, decisions
  worth vetoing, and the acceptance criteria you'll verify against.
- After implementation, run the acceptance gate locally. Don't claim a
  commit is ready unless all four checks are green.
- **A numbered normative item (H1..Hn, a PRD decision, an ADR clause) does not
  close without a per-item close-text line:** what shipped, how it differs from
  the spec, and which test pins it — *and that the test was proved to
  discriminate* (splice it onto the pre-fix code and watch it fail). The
  population is bounded (~8/phase) and the act is the mechanism: you cannot cite
  a test you do not have. Writing byzantion/10's P27 citation is what revealed
  `GATE_REASON_MAX` had no test at all — deleting the `truncate` call left the
  whole workspace green. But a named test is not proof: `2d7365f` wrote one test
  per H-item in the same commit as the prose and three of the four pinned the
  wrong shape.
- **Show the commit message for review before running `git commit`.**
  Commit bodies are deliberately verbose: what changed, what tests
  cover it, what deps were added, and any noted deviations.
- **Draft commit messages on a local model by default** (dogfooding):
  `/draft-commit` (→ the `local/draft` alias) drafts from the staged diff;
  review per the rule above before committing. Locally-drafted messages add a
  `Draft-Provenance:` trailer naming the resolved model (the CLI prints it);
  `Co-Authored-By` stays for the code. Needs proxd's host listener (else draft
  directly). Tooling/summaries: `tools/offload/README.md`.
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
- `unsafe` is disallowed outside the four crates the README enumerates
  (`proxenos-ipc`, `proxenos-sandbox`, `proxenos-agent-entrypoint`, and the
  Windows-only `proxenos-hcs`); each block carries a `// SAFETY:` comment. Full
  rule + rationale in `invariants.md` ("Build, image & versioning").
- `time` crate (not `chrono`). Format as RFC 3339 with the `Z` suffix
  via `OffsetDateTime::now_utc().format(&Rfc3339)`. The audit hash and
  the `audit_entries.timestamp` column commit to the exact same byte
  string.

### App frontend (`app/`, v1.0/8.3+)

- **Svelte 5 runes ONLY — no stores, no `$:`, no legacy reactivity** (`$state` /
  `$derived` / `$effect` / `$props`; the design-notes tripwire: runes-idiom drift
  at a pane review ⇒ the recorded React fallback fires). `svelte-check` is in the
  gate (CI `app` job) beside the ts-rs codegen drift check.
- **Bun is package manager + script runner only** (pinned `.bun-version`, CI
  installs exactly that; `bun.lock` committed; `bun audit` in the scheduled
  advisories lane). Vite stays the
  bundler; nothing shipped executes under Bun; never upgrade Bun across the
  Zig→Rust rewrite boundary until the Rust core is the soaked stable channel.
- **Frontend types are generated, never hand-written**: command DTOs live in
  `app/src-tauri/src/types.rs` (ts-rs); `cargo test -p proxenos-app --lib`
  regenerates `app/src/lib/bindings/`; commit the output (CI fails on drift).
  `app/src/lib/ipc.ts` is the only file that names invoke-command strings.
- The app is an ordinary daemon IPC client (no authority of its own; Principle
  17 — no daemon path assumes the app is the caller). Tauri hardening: CSP
  pinned, no remote content, permissions `core:default` + `dialog:default`
  (the 8.5 folder-picker plugin) only, `bundle.active` false until 8.6.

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
- `docs/architecture/{identity,capabilities,credentials,sandboxing,network-policy,pool-registry,backends,harness-recipes,routing,endpoint,app,linux-packaging}.md` —
  per-subsystem deep-dives. `docs/architecture/invariants.md` — the consolidated
  normative rules (full text behind this file's checklist).
- `docs/architecture/mesh-cert-crypto-review.md` — validation that the mesh
  device-trust crypto reuses standard, off-the-shelf primitives (no home-rolled
  crypto) and maps every trust construct to established prior art (TUF, Nebula,
  Tailnet Lock, iroh, FIDO2); carries the adversarial-review hardening notes.
- `docs/architecture/landscape.md` — external systems (MS MXC, NVIDIA OpenShell) and
  the architectural-validation ledger; `strong-isolation-{linux-microvm,windows}.md` —
  pre-ADR sketches for the Linux micro-VM tier and the phased Windows-native port.
- `docs/architecture/licensing-and-contribution.md` — open-core/AGPL boundary, the
  copyright-ownership shield, dual-license + CLA (HA-CAA, §2.3 "any terms"), and the
  in-repo `ee/` license boundary (ADR 0010; full rules in `invariants.md`).
- `docs/decisions/0001–0018-*.md` — ADRs (Rust; no local TCP; inference backends; v1
  product pivot; defer mesh to v2; sandboxed harnesses; sandbox-session authority
  hardening; rootless-by-default native-Linux backend; AGPL open-core + CLA;
  coordinator open/closed — the zero-knowledge licensing line; device-cert format +
  trust chain; zero-knowledge boundary; windows-native HCS UVM backend; trust
  posture + recovery reservation; mesh transport = iroh; cert-format reservations
  for multi-authority/multi-provenance roots — the freeze checklist is seven items;
  the fleet inference data plane; the cross-node model namespace).
- `docs/prds/v1.0/README.md` — canonical v1.0 phase plan; phase PRDs land at
  `docs/prds/v1.0/phase-N-*.md`. `docs/prds/byzantion/README.md` — the mesh
  (generation Β) phase plan (phases 1–10 closed).
- `docs/build/base-image.md` — sandbox base-image build, Debian-trixie pin, byte
  reproducibility.
- `docs/future/` — minor issues not blocking any release (consult before assuming an
  issue is unknown; add notes as `NNNN-<slug>.md` per the lint-enforced header schema
  in `tools/tracker/README.md` — Status/Kind/Blocking, `# future/NNNN — Title`).
  `docs/release-engineering-followups.md` — pre-1.0 release blockers.
- `tools/tracker/README.md` — the docs-as-source-of-truth tracker: the ADR/future
  header grammar, generated README indexes, and the GitHub-issue mirror (ADR 0025).
- `docs/naming.md` — the Proxenos naming story (metaphor + rename history) + the
  poleis generation-codename convention (rules, mapping, the 24-letter sketch).
- `docs/versioning.md` — the SemVer convention (pre-1.0 rules, the decoupled `0.x`
  minor) + the phase↔version history table.
- Per-crate `crates/*/README.md` — usage docs, one crate at a time.
- `git log --oneline` + `git show <sha>` — milestone progress and rationale
  (verbose by design).
