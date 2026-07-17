# PRD: vLLM backend integration (byzantion-arc patch item)

> **Status:** **CLOSED at `0.19.1`** (2026-07-16 — all four milestones, single
> session; close texts in the milestone sections below; the flagship recorded
> live on Odin).
> **Track/version (founder's call, 2026-07-16):** a **patch-scoped item under
> the byzantion arc — not a phase**. It closes at the **next patch** (e.g.
> `0.19.1`; the digit is whatever the patch counter says at close, bumped
> ONCE, in the closing commit, with the CLAUDE.md citation + `versioning.md`
> patch row in the same commit). The v1.0 README's `v1.2/phase-1` /
> `proxenos-backend-vllm`-separate-crate sketch is superseded — that section
> is updated at close. Cite milestones as `vllm/M1`–`vllm/M4`.
> **Priority:** the third local engine and the first CUDA-class GPU server
> backend — the fleet's GPU seat (Odin) gains a first-party serving engine
> that Claude Code reaches natively, extending the phase-9 generalization to
> the backend class the mesh inference plane most wants to route to.
> **Read first:** [`vllm-backend-design-notes.md`](vllm-backend-design-notes.md)
> — its nine decisions are locked and **already live-grounded** (vLLM 0.25.1
> on Odin, 2026-07-16); this PRD assumes them. The executor builds the
> detailed step plan from this pair (the established division: PRD → agent
> plan → agent execution).
> **Session plan (two sessions, the phase-9 shape; model/effort per the
> operator's call at kickoff):**
> - **Session A = M1 + M2** — the adapter + routing/dispatch wiring.
>   Fixture-driven and pattern-following (`lmstudio.rs`/`mlx.rs` are the
>   templates, and the fixtures' shapes are already captured live), so the
>   external-grounding risk phase-9 carried is largely pre-discharged.
> - **Session B = M3 + M4** — the live flagship on Odin + UI label +
>   docs/close. The sandbox transport is unchanged, so the risk profile is
>   the phase-5/9 daemon-side-HTTP one, not the live-guest one; stop-and-ask
>   remains the divergence rule (the phase-9 discipline).
> **Estimated effort:** ~0.5–1 week (below phase-9: third engine, established
> seam, degenerate residency mapping, fixtures pre-captured).

## Summary

Add vLLM as the third local inference engine. vLLM is a flavor-peer to oMLX
and LM Studio — since v0.11.1 it serves the native **Anthropic
`/v1/messages`** surface alongside OpenAI `/v1/chat/completions` on the same
default server — so Claude Code reaches it with no translation, and it brings
the CUDA GPU server class (NVIDIA boxes like Odin) into the fleet. The work
is activating the long-reserved `BackendKind::Vllm` (**zero wire change** —
proto tag 3, codec, and the `"vllm"` audit discriminant have been in place
since v1.0/phase-1), a new `VllmAdapter` (`crates/proxenos-backends/src/vllm.rs`)
probing `/health` + `/version` + `/v1/models`, the `flavor_admits_kind` fix
for the **silent-unroutability trap** (the kind is wired everywhere except
the flavor filter), and the live proof on Odin. Inference dispatch, the
sandbox transport, credentials, routing scoring, audit, and the app's panes
are reused unchanged; the per-engine surface stays the four specifics the
phase-9 seam established.

## Goals

1. `BackendKind::Vllm` activated end-to-end: `SovereigntyClass::Local`,
   `flavor_admits_kind(Vllm)` admitted on **both** flavors, and the direct
   guard test `flavor_admits_vllm_on_both_flavors` (the `matches!` allow-list
   is not compile-checked — the phase-9 trap); the stale "will extend the
   OpenAI-compatible arm" comment corrected.
2. `VllmAdapter` (new `vllm.rs`, modeled on `mlx.rs`/`lmstudio.rs`): the
   three-call probe via `origin()` (`/health` liveness · `/version`
   best-effort · mandatory `/v1/models`); normalization per design-notes
   decision 2 (alias dedupe by `root` keeping the first alias; LoRA entries
   via `parent != null`; `max_model_len` → `context_window`; `root` never
   stored; hoisted id-token quantization parse; Text-only modality);
   `trigger_bench` → `Unsupported`; `ensure_loaded` default no-op.
3. Residency per decision 3: `PagingPolicy::Pinned`, every listed model
   **`Resident`** — never `Evictable`/`PagedOut`; registration pairs
   `ConcurrencyProfile::SerializesWithQueue { depth ≥ 1 }`.
4. Optional credential per decision 5 (keyless default; **the probe attaches
   `Bearer`** when configured — vLLM guards `/v1/models`); the reconcile's
   401 → invalidate → retry-once path exercised by a local adapter for the
   first time (wiremock-pinned).
5. Wire `VllmAdapter` into the daemon's adapter set (one `Box::new` in
   `main.rs`); register a vLLM backend
   (`{kind: Vllm, endpoint_url: "http://<host>:8000/v1", credential: Option,
   model_filter}`) end-to-end; reconcile → pools with correct
   residency/sovereignty/flavor.
6. Inference dispatch to vLLM for **both** flavors, byte pass-through, no
   translation; the seeded `claude-code` recipe resolves to a vLLM pool in a
   dry-run with no edit.
7. **The live flagship on Odin** (`vllm/M3`): in-sandbox Claude Code → daemon
   → vLLM `/v1/messages`, `route.decided` sandbox attribution asserted, the
   alias default unedited; plus an OpenAI-flavor arm (Pi or OpenCode, the
   v1.0/phase-11 recipes) exercising `/v1/chat/completions`.
8. Minimal UI: the backend/pool panes render the `vllm` kind label (no new
   panes, **no detect-and-offer** — decision 8); docs + close (landscape.md
   entry, design-notes amendments, the v1.0 README v1.1/v1.2 update,
   `versioning.md` patch row, CLAUDE.md citation; the patch bump ONCE at
   close).

## Non-goals

- **Cross-flavor translation** — unneeded (vLLM is dual-flavor); the phase-7
  v1.x deferral stands.
- **A generic synthetic throughput calibrator** — already recorded as
  `future/0027`; `trigger_bench` stays `Unsupported` here (vLLM's 0.25.0
  per-request `metrics` field strengthens 0027's case; nothing new to file).
- **The LoRA dynamic-load surface** (`/v1/load_lora_adapter` — upstream
  dev-preview, env-gated) and any engine management: `vllm serve` owns the
  engine lifecycle; the app never starts/loads/quantizes anything.
- **Vision/modality facts** — vLLM's listing exposes none; pools are
  Text-only until upstream exposes capability facts (recorded limitation).
- **Ollama / llama.cpp / `Lemonade`** — same shape, future engines.
- **Any change to the sandbox transport, egress posture, credential model,
  routing scoring, or audit kinds** — all reused unchanged (kinds stay
  **51**; no IPC tag; no proto/migration; no new dep).

## Background

The backend layer has anticipated vLLM since v1.0/phase-1: `BackendKind::Vllm`
is a reserved variant wired through proto/codec/audit, `PagingPolicy::Pinned`'s
doc names vLLM verbatim, and the reconcile's no-adapter skip comment names "a
vLLM backend in a v1 build that only ships the oMLX adapter." What changed
since that sketch is upstream: **vLLM v0.11.1 (2025-11) shipped a native
Anthropic `/v1/messages` endpoint on the default server** (PRs #22627/#27882,
streaming in Anthropic's SSE vocabulary, an official Claude Code integration
page) — superseding the in-repo expectation that vLLM would be OpenAI-only
(the `flavor_admits_kind` comment). The one subtle finding the executor must
respect is the same **flavor fact** phase-9 named: `Vllm` is fully wired
everywhere *except* `flavor_admits_kind`, so today a registered vLLM backend
would probe, pool, and then be **silently unroutable** — get the two-arm
admission and the guard test right and Claude Code routes to the GPU engine
natively; the design-notes "two facts" carry the evidence (live-grounded
2026-07-16 against 0.25.1 on Odin).

## Architecture

`VllmAdapter` is a structural sibling of `MlxAdapter` (probe shape) with
LM-Studio-simpler mapping, differing only in the four per-engine specifics:

1. **Probe** (decision 2): `GET {origin}/health` → reachable (2xx, empty
   body; connection failure → clean `reachable: false`); `GET {origin}/version`
   → `backend_version` best-effort (`None` never `Err`); `GET
   {origin}/v1/models` **mandatory once live** (non-2xx/unparseable → `Err`,
   the destructive-empty rule; **parseable-but-empty → `Err` too** — under
   `Pinned` an empty list is structurally impossible, treat as anomaly).
   Normalize per the decision-2 table; `Bearer` attached when a credential is
   configured.
2. **Residency** (decision 3): the degenerate honest mapping — every listed
   model `Resident`; `NotServed`/removal is the registry's business. Register
   with `PagingPolicy::Pinned`.
3. **Flavor** (decision 1/4): `Vllm` in both `flavor_admits_kind` arms + the
   guard test + routing scenario rows (admitted for `/v1/messages` AND
   `/v1/chat/completions`; routes **without** `allow_hosted`).
4. **Calibration** (decision 6): `trigger_bench` inherits `Unsupported`.

Inference, transport, credentials: **no new code** — `inference_url` already
derives both flavor paths from the stored `/v1`-suffixed `endpoint_url` (the
four-site convention); the bind-time resolver attaches the optional backend
credential; the broker channel is untouched.

## Implementation plan (milestones — the executor refines into a step plan)

### Milestone vllm/M1 — The adapter + the kind/flavor/sovereignty wiring (Session A)
**First step: commit the dated fixture dir** (`tests/integration/fixtures/
vllm-2026-07-16/` + README, the `lmstudio-2026-06-20` discipline) from the
already-captured Odin bodies — re-capture fresh if anything is stale, and
**capture the LoRA arm live** (a real `--lora-modules` boot; the `parent !=
null` mapping is the one decision-2 row still resting on upstream source
only). Then: `flavor_admits_kind` both arms + comment fix + guard test;
`vllm.rs` with the three-call probe, normalization (alias dedupe, LoRA
entries, quantization hoist — move the oMLX token parse to a shared helper,
its second user), residency mapping, `Unsupported` bench; unit tests over the
fixtures (alias dedupe, LoRA discriminator, destructive-empty AND
empty-parsed-list → `Err`, quantization tokens, origin-path construction, the
401 → `Unauthorized` map); wire into the daemon adapter set.

> **CLOSED 2026-07-16.** The dated fixture dir landed first
> (`vllm-2026-07-16/` — three fresh boots on Odin against 0.25.1), including
> the LoRA arm live-captured for the first time: decision 2 CONFIRMED
> (`parent != null` discriminator; `root` = the adapter's host filesystem
> path, so the alias dedupe needs no LoRA carve-out; one as-built precision —
> `max_model_len` is present-but-`null` on LoRA entries, not absent, same
> `None` mapping). `flavor_admits_kind` admits `Vllm` on BOTH arms with the
> stale comment rewritten, pinned by the direct
> `flavor_admits_vllm_on_both_flavors` guard + the both-flavor and
> no-`allow_hosted` scenario rows. `VllmAdapter` shipped per decision 2/3
> (probe attaches `Bearer`; empty-parseable → `Err`; every pool `Resident`;
> bench inherits `Unsupported`; `ensure_loaded` stays the default no-op),
> with the oMLX id-token quantization parse hoisted to a shared `lib.rs`
> helper at its second user (`awq`/`gptq`/`fp8` tokens added per the
> decision-2 examples), and wired into the daemon adapter set. No shape
> divergence; zero amendments needed.

### Milestone vllm/M2 — Registration + dispatch end-to-end (Session A)
Register a vLLM backend through the daemon (confirm the test-client CLI's
`--kind vllm` parses — grep says it exists); reconcile → pools appear
`Resident`/`Local`/dual-flavor under `Pinned` +
`SerializesWithQueue` (add the `vllm_backend_config` helper to the tests'
`common/mod.rs`). Wiremock the dual-flavor dispatch (`/v1/messages` and
`/v1/chat/completions`): success, the model rewrite asserted at the mock, the
keyless AND Bearer paths, **the 401 → invalidate → re-resolve → retry-once
reconcile path**, failover, and the routing scenario rows (both-flavor
admission; routes without `allow_hosted`). Confirm the seeded `claude-code`
recipe resolves to a vLLM pool in a dry-run.

> **CLOSED 2026-07-16.** The test-client CLI already parsed `--kind vllm`
> (`BackendKindArg::Vllm`, confirmed — nothing to write). `vllm_backend_config`
> (`Pinned` + `SerializesWithQueue` + `RewardsBatch` + `Local`, optional
> credential) joined the tests' `common/mod.rs`; the nine-test
> `vllm_wiremock_e2e` (the `lmstudio_wiremock_e2e` twin over the real adapter +
> `reconcile_pools` + a real `SqlitePoolRegistry`) pins: the plain/alias/LoRA
> capture mappings through to the registry (`Resident`, version `0.25.1`
> recorded, alias dedupe to ONE pool, base+adapter pools), down-backend
> no-churn, the dead-engine 503 arm (liveness gates discovery), the
> destructive-empty AND the vLLM-specific **empty-parseable → `Err`** arms
> (pools survive both), keyless-sends-no-auth, **Bearer attached on
> `/v1/models` only** (`/health`/`/version` stay bare), and the
> **401 → invalidate → re-resolve → retry-once** recovery (exactly two
> `/v1/models` calls — the first local adapter on the hosted-only path).
> Four endpoint dispatch twins landed in `dispatch_wiremock.rs`: both flavors
> keyless (rewrite asserted at the mock, client auth dies at ingress, the
> live-grounded `chatcmpl-*`-id Anthropic body), the keyed arm (backend
> `Bearer` is the only auth on the wire), and vLLM-to-vLLM before-first-byte
> failover. The routing scenario rows + the `default_any_alias` dry-run proof
> landed with M1's flavor commit (same logical unit, noted there). Dispatch
> itself needed **zero code** — `build_request`'s non-Anthropic arm and
> `inference_url` already cover `Vllm`, as designed.

### Milestone vllm/M3 — The live flagship on Odin (Session B; the centerpiece)
vLLM 0.25.x serving a tool-capable model on Odin (the retained
`vllm/vllm-openai` image; `--security-opt=label=disable` under podman/SELinux;
`--enable-auto-tool-choice --tool-call-parser <parser>` for Claude Code;
explicit `--gpu-memory-utilization` — co-residency with LM Studio noted in
the design-notes runbook). Drive the founding loop: `recipe_launch` the
seeded `claude-code` → in-guest `claude -p` round-trip **through the daemon
to vLLM** → assert `route.decided` with `sandbox:<id>` attribution selecting
the vLLM pool, the alias default unedited, the keyless path (and the Bearer
path if cheap). Pin the Claude Code CLI version in the transcript (the
upstream #44000 validation-churn risk). Plus the OpenAI-flavor arm: Pi or
OpenCode brokered (`v1.0/phase-11` recipes) against the same pool. Env-gate
the live drives (`PROXENOS_LIVE_VLLM*`, reachability skip). **Stop-and-ask**
if the live shapes diverge from the fixtures (re-ground, don't paper over) or
anything would touch a normative posture. Device-bound arms that don't land
are named honestly in the close text and become the next hard gate (the
standing rule).

> **CLOSED 2026-07-16 — recorded live on Odin, both arms, first run (24.8 s).**
> vLLM 0.25.1 serving `openai/gpt-oss-120b` (RTX PRO 6000; `--served-model-name
> gpt-oss-120b-vllm --gpu-memory-utilization 0.85 --max-model-len 32768
> --enable-auto-tool-choice --tool-call-parser openai`; 83 GB resident). The
> live drives are the env-gated `live_recipe_launch_claude_code_broker_vllm` +
> `live_recipe_launch_pi_broker_vllm` (`PROXENOS_LIVE_VLLM_TESTS` +
> `PROXENOS_LIVE_VLLM_MODEL`, base-URL override idiom), riding the
> backend-neutral phase-9/11 drives:
>
> - **The founding loop on the CUDA class**: in-sandbox (rootless youki)
>   `claude -p` → pump → channel → daemon → vLLM `/v1/messages` replied
>   `proxenos`; `route.decided` attributed `sandbox:5a6dbd7b…` → the UNEDITED
>   `proxenos/default` alias → the vLLM pool; keyless end-to-end. **Claude
>   Code pinned in-guest at 2.1.212** (the shared drive now captures
>   `claude --version` — the #44000-churn defense, all engines benefit).
> - **The OpenAI-flavor arm (Pi)**: a real tool call (read the planted magic
>   word) over `/v1/chat/completions` against the same pool, sandbox-attributed,
>   with the cloud-egress probe (api.openai.com) DENIED at the policy gate.
>
> The Bearer live arm was skipped as not-cheap (a reboot of the 61 GB pinned
> engine); it is wiremock-pinned at M2 (probe + dispatch + 401-retry). As-built
> observation recorded in the design-notes amendments: gpt-oss DOES emit
> `thinking` blocks on vLLM's `/v1/messages` — a non-event under byte
> pass-through. The instance is left standing as Odin's primary serving engine
> (the operator's 2026-07-16 call: vLLM-first on Odin; LM Studio deprioritized).

### Milestone vllm/M4 — UI label + docs + close (Session B)
Confirm the backend/pool panes render `vllm` pools (kind label + `Resident`
residency; no new panes; **no detect-and-offer** — decision 8; engine ops
point out to `vllm serve`). `landscape.md` dual-flavor-consolidation update;
design-notes amendments dated; the v1.0 README "v1.1 and v1.2" section
updated (the relabel + the superseded separate-crate sketch); the byzantion
README line; `versioning.md` patch row + CLAUDE.md citation + **the patch
bump, once, in the closing commit**.

> **CLOSED 2026-07-16.** UI: confirm-only, as reserved — `backendKindLabel`
> has carried `"vllm" → "vLLM"` since the panes shipped (matching the wire
> discriminant; `PoolsPane`/`PoolsMemoryView` render kinds generically; no
> frontend test harness exists to pin it, noted); no detect-and-offer exists
> for vLLM (decision 8 by construction) and no pane change landed. Docs: the
> `landscape.md` dual-flavor entry now carries the vLLM server-class
> confirmation; the v1.0 README's `v1.2/phase-1` separate-crate sketch is
> superseded in place; the byzantion README gains a patch-items section;
> `versioning.md` gains the `0.19.1` row; CLAUDE.md's citation updated with
> the bump — once, in this closing commit. Beyond the plan: the operator's
> dogfood arm shipped alongside (both selfhosts on the branch build, the
> vLLM pool aliased, offload per-arm `@k=v` annotations —
> `gpt-oss-120b-vllm@reasoning_effort=high`, live-proven).

## Normative invariants (what reviewers must protect)

- **vLLM is `Local` and dual-flavor** — it routes without `allow_hosted`, and
  `flavor_admits_kind` admits it on BOTH arms with a direct guard test
  (mis-classifying it `Hosted`, or dropping an arm of the non-compile-checked
  `matches!`, silently severs Claude Code from the GPU engine).
- **Residency is honest the `Pinned` way** — every probed pool is `Resident`;
  the adapter NEVER emits `Evictable`/`PagedOut` (that would claim dynamics
  the engine doesn't have — the Amendment-07 rule cutting the opposite
  direction from LM Studio); the probe still never benchmarks and never
  faults a model in.
- **The probe's bad result is destructive, and empty is bad too** — a
  reachable vLLM with an unreadable `/v1/models` is `Err`, and so is a
  parseable-but-empty list (structurally impossible under one-model-per-
  process); never reachable-with-no-pools.
- **The generative assertion is registration-scoped for vLLM** (recorded,
  deliberate): `/v1/models` carries no type/task field, so the `{llm,vlm}`
  allow-list cannot apply at probe level; the operator's registration of a
  generation-serving instance is the generative claim, and a mis-registered
  embedding server fails dispatch cleanly → failover. This narrows the rule's
  mechanism, not its intent — do not silently generalize it to other
  backends.
- **`root` is never stored** (it can leak the serving host's filesystem
  paths — the `endpoint_url`-stays-node-local posture); it is read only to
  dedupe `--served-model-name` aliases.
- **The optional credential attaches at the probe** (`Bearer`; vLLM guards
  `/v1/models`) and flows to inference via the existing bind-time resolver —
  no new credential code, consumer set unchanged.
- **No translation, no transport change** — both flavors pass through
  byte-for-byte; the broker channel and egress posture untouched; audit kinds
  stay **51**; no IPC tag, no proto/migration, no new dep.
- (Generalization) the four per-backend specifics remain the *only*
  per-engine surface; downstream stays backend-generic.

## Testing strategy

The dated live-captured fixtures (`vllm-2026-07-16/`, refreshed + LoRA-extended
at M1) are the unit-test backbone: alias dedupe, the LoRA `parent`
discriminator, quantization-token extraction, the empty/unreadable → `Err`
arms, origin-path construction. Wiremock covers dual-flavor dispatch, the
keyless/Bearer/401-retry-once/failover paths, and reconcile e2e against a
real `SqlitePoolRegistry` (the `lmstudio_wiremock_e2e` twin). Routing
scenario rows pin both-flavor admission and Local-without-`allow_hosted`. The
live flagship on Odin is the integration truth (env-gated, reachability
skip). The design notes are already live-grounded (2026-07-16); M1 re-verifies
and M3 re-grounds — the phase-9 defense against fixture drift, one step
ahead this time.

## Acceptance criteria

1. `BackendKind::Vllm` `Local` + dual-flavor; the guard test + scenario rows
   pin both-flavor admission and Local-without-`allow_hosted`; the stale
   comment corrected.
2. `VllmAdapter` probes `/health` + `/version` + `/v1/models` via `origin()`,
   normalizes per decision 2 (alias dedupe, LoRA entries, no-`root`-stored,
   quantization hoist), maps every pool `Resident`, returns `Unsupported` for
   bench; unit-tested over live-captured fixtures including the LoRA arm.
3. A vLLM backend registers (`Pinned` + `SerializesWithQueue`) and reconciles
   to pools with correct residency/sovereignty/flavor; the seeded
   `claude-code` dry-run resolves to it.
4. Dual-flavor dispatch works (wiremock: rewrite asserted, keyless + Bearer,
   the 401-retry-once reconcile path, failover); the broker channel and
   egress show no diff.
5. **The live flagship passes on Odin**: in-sandbox Claude Code → daemon →
   vLLM `/v1/messages`, attribution + pool selection asserted via
   `route.decided`, alias default unedited, Claude Code version pinned in the
   transcript; the OpenAI-flavor arm (Pi/OpenCode) exercised against the same
   pool.
6. Panes render vLLM pools (kind label, `Resident`); no detect-and-offer;
   engine ops point out.
7. `landscape.md`, the design-notes amendments, the v1.0 README v1.1/v1.2
   update, the byzantion README line, the `versioning.md` patch row +
   CLAUDE.md citation; **the patch bump once at close**.
8. Standard gate green; audit kinds at **51**; no new IPC tag, proto,
   migration, or external dep.

## Risks and open questions

- **The LoRA-arm mapping is the one un-live-verified decision-2 row**
  (`parent != null`, absent `max_model_len`) — captured at M1 with a real
  `--lora-modules` boot before the mapping freezes; stop-and-ask on
  divergence.
- **Anthropic-surface churn upstream** — Claude Code CLI ≥ 2.1.154 briefly
  broke vLLM's `/v1/messages` validation (#44000); thinking blocks modeled
  but historically not emitted (#29915). Mitigation: M3 pins the Claude Code
  version; the flavor is byte-pass-through so nothing in Proxenos tracks the
  churn.
- **Tool use needs launch flags** (`--enable-auto-tool-choice
  --tool-call-parser <parser>`) — a runbook fact; a model/parser mismatch
  degrades Claude Code tool calls, not routing.
- **The opt-in Rust frontend lacks `/v1/messages`**
  (`VLLM_USE_RUST_FRONTEND=1`, default off; upstream #47753) — an operator
  running it 404s the Anthropic flavor; before-first-byte failover covers the
  instance; runbook names the env var.
- **GPU co-residency** — vLLM defaults `--gpu-memory-utilization 0.9` and
  will fight LM Studio on the same GPU; the runbook mandates an explicit
  fraction (0.25 worked live with LM Studio idle).
- **vLLM cadence** (~minor per 2–3 weeks, still 0.x) — never enumerate
  versions; `/version` is a recorded fact, parsed numerically only if a gate
  ever becomes necessary (none in this work; floor ≥ 0.11.1 is documentation,
  not code).

## What this work does NOT cover

Cross-flavor translation; the generic calibrator (`future/0027`); the LoRA
dynamic-load surface and all engine management; vision/modality facts (not
exposed upstream); other local engines (Ollama / llama.cpp / `Lemonade`); any
sandbox-transport, egress, credential-model, routing-score, or audit-kind
change; the mesh work (a vLLM pool crosses the mesh like any pool —
`CrossNodeBackendView` already omits `endpoint_url`; nothing vLLM-specific).
