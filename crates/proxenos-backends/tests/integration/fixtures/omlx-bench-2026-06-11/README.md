<!-- SPDX-License-Identifier: AGPL-3.0-only -->
<!-- Copyright 2026 Proxenos Systems PBC -->

# oMLX 0.4.2 on-demand bench fixtures (v1.0/6.4)

Real captures from a running oMLX **0.4.2** instance (`jundot/omlx`,
Apache-2.0), taken to ground the milestone-6.4 bench trigger
(`BackendAdapter::trigger_bench`). They feed the adapter unit tests
(`src/mlx.rs`) and the `wiremock` bench integration test
(`tests/bench_wiremock.rs`).

Unlike the periodic probe (which never benchmarks — normative), an on-demand
calibration **faults the model into memory** and runs real inference, so these
were captured by triggering an actual run against the operator's instance
(`/active` reported nothing else resident; the load is reclaimed by oMLX's
TTL/LRU).

## The bench surface

The throughput bench is a **trigger → poll** surface (the accuracy-bench
routes under `/admin/api/bench/accuracy/*` are a separate feature the adapter
does not use):

| Route | Method | Role |
|---|---|---|
| `/admin/api/bench/start` | POST | trigger; returns a `bench_id` |
| `/admin/api/bench/{bench_id}/results` | GET | poll; the persisted state + result rows |
| `/admin/api/bench/{bench_id}/stream` | GET (SSE) | live progress (the admin UI's path) |
| `/admin/api/bench/{bench_id}/cancel` | POST | cancel |
| `/admin/api/bench/active` | GET | `{running, bench_id, model_id}` |

The adapter drives **`start` + poll `results`** (plain JSON, no SSE parse). The
SSE transcript is committed (`stream.sse`) for reference only — the `result`
event's `data` object is byte-identical to a `results[]` row.

| File | Endpoint | Role |
|---|---|---|
| `start.json` | `POST /admin/api/bench/start` | the trigger response (`bench_id`) |
| `results.completed.json` | `GET /…/results` | a finished run: `status:"completed"` + one `single` result row |
| `results.error.json` | `GET /…/results` | a failed run: `status:"error"` + the `error` message, empty `results` |
| `stream.sse` | `GET /…/stream` | the SSE transcript (reference only; the adapter polls `results`) |

## The request body and the mapping

The adapter sends the minimal idle-calibration body — one prompt length, no
batch sizes, so exactly one single-request result row:

```
POST /admin/api/bench/start
{"model_id": "<model_variant_id>", "prompt_lengths": [1024],
 "generation_length": 128, "batch_sizes": []}
```

The `single` result row carries both throughput numbers; the adapter maps
**`gen_tps`** (text-generation / decode tok/s — what the routing scorer weighs)
to `ThroughputSample.tok_per_s`, at `measured_at_concurrency = 1` (a single,
non-batched request). `processing_tps` (prefill / PP) is captured but unused in
v1 — prefill/decode-ratio scoring is reserved-unscored (Amendment 01); a PP
field on `ThroughputSample` would be a clean additive change.

## Capture commands

```sh
BASE=http://127.0.0.1:8000
# enumerate the throughput-bench routes (no run triggered)
curl -s $BASE/openapi.json | jq '.paths | keys[] | select(startswith("/admin/api/bench")) | select(contains("accuracy") | not)'

# trigger (smallest standard llm; this DOES load the model)
BID=$(curl -s -X POST $BASE/admin/api/bench/start -H 'Content-Type: application/json' \
  -d '{"model_id":"<model>","prompt_lengths":[1024],"generation_length":128,"batch_sizes":[]}' | jq -r .bench_id)

# poll to completion
curl -s $BASE/admin/api/bench/$BID/results | jq .
```

## Fidelity

Every field the adapter reads (`bench_id`, `status`, `error`, and per result row
`test_type` / `gen_tps`) is **verbatim** from the live capture. The only edits:
the community-upload `owner_hash`, upload `id`, and `url` were neutralized to
`<…-redacted>` (the adapter never reads `upload_state`, and committing the
operator's owner hash / a public leaderboard link serves no purpose). The
`<model>` token in `stream.sse` replaces the live model name in the human
progress strings (also not read by the adapter).
