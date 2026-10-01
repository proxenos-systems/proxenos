# tools/hermes-daily

These are the drivers for the Hermes daily prove-out. The record they feed is
[`docs/prds/gortyn/results/hermes-daily.md`](../../docs/prds/gortyn/results/hermes-daily.md).

## `ladder.py`

It runs in the guest, on the Hermes venv's Python, and talks to `$OPENAI_BASE_URL`. It uses the
standard library only.

- `d1 [reps]` is the streaming tool-call discriminator (upstream Hermes #72901).
- `rung <C> <short|agent> <max_tokens> [reps]` sends C concurrent streaming requests per rep. Output
  length is pinned with vLLM's `ignore_eos`.

## `sample.sh <out.jsonl> [interval_s]`

It runs on the host and writes one JSON line per tick until it is killed. Each line holds:

- odin's vLLM gauges, read over a short mesh SSH call;
- proxd CPU and RSS on both seats;
- the mesh `conn_registered`/`conn_closed` counts between the two seats.
