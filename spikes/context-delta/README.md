# context-delta spike

A **quarantined** evaluation of hash-anchored context-delta transport for mesh
inference — the initiator sends a content-addressed anchor for the transcript
prefix the serving node already holds, plus only the new suffix. Full plan,
resolved-decisions ledger, hypotheses (H1–H6), gates (G1–G6), and the
**2026-07-31 kill/keep decision date**:
[`docs/spikes/context-delta-transport.md`](../../docs/spikes/context-delta-transport.md)
(the executable spec — this README only carries run instructions).

Template lineage: the iroh vetting pattern (`spikes/iroh-mesh`), applied
exactly — quarantined workspace → instrumented implementation → JSONL evidence
against numeric gates → dated kill/keep decision → terminal ADR draft.

## Quarantine

This is its **own workspace root** (own `Cargo.toml`/`Cargo.lock`,
`publish = false` throughout), mirroring `spikes/iroh-mesh`. It is **not** a
member of the root workspace, so the main acceptance gate
(`cargo build/clippy/test --workspace`) and root `cargo deny` never touch it,
and the spike deps (blake3, serde_jcs; iroh + `unstable-custom-transports` and
zstd, in since milestone 3) stay out of the root dependency graph unless the
canon crate graduates on a keep decision. The spike path-deps INTO
`crates/proxenos-ipc` (feature `mesh`) + `crates/proxenos-mesh-cert` — the
iroh-spike precedent — never edit them. The CI `license` sweep does walk
`spikes/` (since the gortyn/2.4 close): every `.rs` here carries the SPDX + PBC
header. Build explicitly:

```sh
cd spikes/context-delta && cargo build && cargo test
```

## What's here

| Piece | Role |
|---|---|
| `canon/` — `proxenos-context-canon` | **THE GRADUATING ARTIFACT**: canonical semantic transcript form + BLAKE3 msg/chain hashing (`pxn-msg-v0`/`pxn-chain-v0`), zero protocol deps, property-tested, committed domain-separation vectors |
| `harness/` | spike-only bins (retire at decision): `m0` first-hour verifies; `capture` tap + `analyze` corpus analysis (M1–2); `provision` software root + `node` + `initiator` + `replay` — the live delta protocol on the spike ALPN (M3+) |
| `scripts/check_evidence.sh` | token-hygiene sweep over `results/` (no Authorization/api-key material, ever) — part of every run |
| `results/` | append-only JSONL evidence (`pass` computed at runtime from observed values; deferred criteria never mask as pass — verdict `PARTIAL`) |

## Evidence rules (normative, from the PRD)

- **Synthetic conversations only** — nothing real ever enters the capture tap,
  the transcript store, or an evidence file.
- Bearer tokens are stripped at write (`check_evidence.sh` greps as part of
  every run).
- The spike touches **no production surface**: its own ALPN
  (`proxenos-spike-context-delta/0`, milestone 3+), its own disposable relay,
  never fsn1, never the live fleet's membership or epochs.
- One-liner criteria check: `jq -e 'all(.criteria[]; .pass==true)' results/<f>.jsonl`

## Run it

```sh
cd spikes/context-delta

# M0 — first-hour verifies (needs LM Studio live; override with
# PROXENOS_SPIKE_LMSTUDIO=http://host:port; PROXENOS_SPIKE_WRITE_FIXTURES=1
# to refresh the committed fixtures):
cargo run --bin m0

# M1 — the corpus capture tap (an OpenAI-compatible reverse proxy; point any
# client's base URL at it; Authorization/x-api-key are never written or
# forwarded; SSE passes through while a tee assembles the full assistant
# message; --listen 0.0.0.0:8940 to accept LAN/iOS clients — synthetic only):
cargo run --bin capture -- --client <label> --case <case> \
  [--listen 127.0.0.1:8940] [--backend http://127.0.0.1:1234]
#   switch case mid-session (resets the turn counter):
#   curl -X POST localhost:8940/spike/case -d '{"case":"multimodal"}'

# Canon vectors (a vector change is a canonical-form change — review the diff):
CANON_REGEN_VECTORS=1 cargo test -p proxenos-context-canon --test vectors

# Evidence hygiene (run after anything that writes results/):
scripts/check_evidence.sh
```

Backend note for corpus runs: `google/gemma-4-e2b` with `"reasoning": "off"`
in the request body is the fast path to non-empty assistant content (the
qwen3.6/gemma reasoning default spends small `max_tokens` budgets entirely on
`reasoning_content`, and an empty-content echo makes a degenerate corpus).

```sh
# M2 — the scripted reference corpus (tap up with --client openai-python-sdk):
python3 -m venv scripts/.venv && scripts/.venv/bin/pip install openai
scripts/.venv/bin/python scripts/corpus_reference.py

# M2 — the offline analysis (per-turn records -> results/M2-analysis.jsonl,
# the G1-root RunRecord -> results/M2.jsonl; kill banner on a G1-root FAIL):
cargo run --bin analyze

# M3 — the live delta protocol (initiator + node on the spike ALPN
# proxenos-spike-context-delta/0; software root, AllowDevSoftware). replay
# provisions mesh-fixtures/ (gitignored) on first run, spawns both bins,
# drives the five scripted legs, and computes results/M3.jsonl (per-turn
# evidence -> results/M3-turns.jsonl). Default backend = live LM Studio;
# --mock for the deterministic in-process backend:
cargo run --bin replay -- m3 [--mock] [--turns 50] [--verify-every 3]
#   bins also run standalone (see each bin's header docs):
#   cargo run --bin provision && cargo run --bin node -- … & cargo run --bin initiator -- …

# M4 — the fault matrix (G3) + the eviction-cap trial (G4): the PRD's six
# scenarios + a node-restart bonus, x20 trials, deterministic mock backend,
# verify-every-1 oracle -> results/M4.jsonl (+ M4-faults.jsonl per trial,
# M4-turns.jsonl per turn). --live = 1 trial/scenario against LM Studio
# -> the separate results/M4-live-* files (mock and live never mix):
cargo run --bin replay -- m4 [--trials 20]
cargo run --bin replay -- m4 --live

# M5 — the gated measurement series (G2/G5/G6), cross-machine: node on the
# Mac (relay-homed), initiator+replay on the conditioned host, ONE series
# arm per invocation; scripts/m5-window.sh (run as root on the initiator
# host) toggles the link conditions (a-on = netem cellular + the dual-stack
# UDP block w/ loopback exemption; b-on = UDP open, netem kept; off).
# python3 scripts/make_big_attachment.py mints the 1.5 MB attachment.
# Arms are lms-cache-reset between (cache-symmetric G5 pairing); m5-eval
# computes the gates from results/M5-turns.jsonl -> results/M5.jsonl:
cargo run --bin replay -- m5 --series paired-32k|paired-100k|attachment|zstd|direct-32k|h6 \
  --arm baseline|delta [--relay-url https://…] [--direct-block udp-firewall] …
cargo run --bin replay -- m5-eval
```

## GUI corpus runbook (the G1 ≥90% tier — operator-in-the-loop)

Per-client: start a dedicated tap session, point the client's custom
OpenAI-compatible endpoint at it, drive the five cases with SYNTHETIC content
only, then rerun `analyze` (it picks up every `<client>.jsonl` it finds).

```sh
# LAN-bound tap for iOS / remote clients (the Mac's LAN address; port per client):
cargo run --bin capture -- --client cumbersome --listen 0.0.0.0:8942 \
  --client-version <app version> --platform ios
# client config: base URL http://<mac-lan-ip>:8942/v1 — any API key (never logged)
# case switch between phases (resets the turn counter):
curl -X POST http://<mac-lan-ip>:8942/spike/case -d '{"case":"multimodal"}'
```

The five cases, manual form (mirror `scripts/corpus_reference.py`; synthetic
sentences of the same flavor — never a real conversation):

1. **long-text** — one conversation, ≥15 turns (50 where scriptable); short
   prompts ("say one short sentence mentioning 'basalt' and the number 7").
2. **multimodal** — attach `scripts/synthetic.png`, chat on, attach THE SAME
   file again a few turns later (repeat-attachment collapse).
3. **edited-history** — edit an EARLIER user message via the client's edit
   affordance and let it replay.
4. **regenerate** — use the client's regenerate button on the last reply.
5. **system-prompt-edit** — change the client's system-prompt setting
   mid-conversation (skip if the client has no such affordance; note it).

Roster status (GUI tier COMPLETE 2026-07-15, PASS 2/3): `openai-python-sdk`
CAPTURED (the reference; kill point survived). `open-webui-api` scripted leg
1.000. `cumbersome` (iOS 1.57.0) 0.950 — full-history, anchor-friendly.
`liquid-apollo` (iOS 2.2.3) 0.526 — below-threshold, cataloged (a ~24-message
sliding context window). `chatbox` (iOS) EXCLUDED — Ollama-only for custom
endpoints (a named non-goal; feeds the `future/0041` Track-C Ollama-flavor
decision). Per-client behavior catalog in `docs/spikes/context-delta-findings.md`.

Milestone status: M0 scaffold + verifies PASS · M1 canon + capture DONE ·
M2 corpus PASS (G1-root PASS on the reference; GUI tier PASS 2/3 as of
2026-07-15 — owui 1.000 / Cumbersome 0.950 / Apollo 0.526-below-cataloged) ·
M3 delta protocol PASS (live LM Studio leg: 48/48 steady-state anchor hits,
zero divergence, spec-hit 66/66 — local direct path; `results/M3.jsonl`) ·
M4 fault matrix PASS (G3: 140/140 mock trials + 7/7 live spot-checks
converged, ZERO divergence under the verify-every-1 oracle; G4: capped
index degrades to full-resend, never errors, ≤100 B/msg;
`results/M4.jsonl`) ·
M5 forced-relay measurement PASS (final RunRecord: all 18 criteria,
zero deferrals; disposable EU relay `delta-spike.relay.proxenos.systems`
+ netem 2 Mbps/70 ms + the dual-stack UDP block: G2 wire ratios
0.0067 @32K / 0.0022 @100K / 0.00059 repeat-attachment; G5 TTFT gain
900 ms @32K (prediction floor recast one-sided, operator-ratified — the
first RunRecord retains the two-sided FAIL); G6 prefill 2203→54 ms on
KV reuse; zstd A/B 0.997x ⇒ default off; `results/M5.jsonl`) ·
**M6 decision + report DONE — KEEP, called 2026-07-14** (decision date
2026-07-31; findings memo `docs/spikes/context-delta-findings.md`,
drafted spec section `docs/spikes/context-delta-spec-draft.md`,
ADR 0022 Draft `docs/decisions/0022-context-delta-transport.md`) ·
**GUI corpus tier completed 2026-07-15 — PASS 2/3** (the M6-close residual
discharged; the `analyze` GUI steady-state metric corrected to the long-text
window, consistent with the reference).
Graduation follows operator ratification; the GUI corpus tier stays
opportunistic (re-evaluate via `analyze` at 3 clients).
