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
and the spike deps (blake3, serde_jcs; iroh + `unstable-custom-transports`
from milestone 3) stay out of the root dependency graph unless the canon crate
graduates on a keep decision. The CI `license` sweep (`find crates
app/src-tauri`) never sees it. Build explicitly:

```sh
cd spikes/context-delta && cargo build && cargo test
```

## What's here

| Piece | Role |
|---|---|
| `canon/` — `proxenos-context-canon` | **THE GRADUATING ARTIFACT**: canonical semantic transcript form + BLAKE3 msg/chain hashing (`pxn-msg-v0`/`pxn-chain-v0`), zero protocol deps, property-tested, committed domain-separation vectors |
| `harness/` | spike-only bins (retire at decision): `m0` first-hour verifies; capture tap, corpus analysis, initiator/node/replay in later milestones |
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

Milestone status and per-milestone run instructions grow here as milestones
land (M1 canon+capture, M2 corpus — the deliberate cheap kill point — then
M3 delta protocol, M4 fault matrix, M5 forced-relay measurement).
