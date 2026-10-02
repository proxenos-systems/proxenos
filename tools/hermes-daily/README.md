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

## `s2.sh <stage>` and `s2-launch.sh <tag> <stage>...` (S2)

`s2.sh` runs in the guest, one stage per call. Copy it to `<workspace>/.hermes-daily/` first. Each
stage writes `<stage>.log` and appends a `STAGE <name> <PASS|FAIL> <secs>` line to `stages.txt`, both
under `/workspace/.hermes-daily/s2-out`. The stages:

- `rustup`, `zig`, `wire` build the userland toolchain under `/harness`. That is rustup, ziglang from
  PyPI, the filtered `zigcc` wrapper, `.cargo/config.toml` and the `.local/bin` symlinks.
- The other stages probe it, time the builds, and drive Hermes.

`s2-launch.sh` runs on the host. It makes one `recipe launch --exec` per batch of stages, and writes the
launch JSON to the gitignored `.claude/hermes-daily/s2/`.

`s2-prompts/` holds the `hermes -z` prompts the MCP and target stages read.

## `egress.py <events.json> [sandbox]`

It summarizes `test-client network events` output by host, decision, count and bytes downloaded.
