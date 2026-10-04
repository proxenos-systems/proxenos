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

## `s3.sh <stage>` (S3)

The same shape as `s2.sh`, writing under `/workspace/.hermes-daily/s3-out`; each stage also samples the
guest every 5 s into `<stage>.cpu` (the `/proc/stat` cpu line, loadavg, `MemAvailable`, and the
`/harness` and `/workspace` used kB). Launch it with `SCRIPT=s3.sh s2-launch.sh <tag> <stage>...`.

- `children-N`, `worktree-V`, `web-exa` set Hermes config (`delegation.*`, `web.backend`).
- `research`, `fanout-a`, `coding`, … run `hermes -z` on a prompt in `s3-prompts/`.
- `tui-<prompt>` runs interactive `hermes` in the tmux session `sandbox attach <id> --tmux=hermes`
  joins, pastes `s3-prompts/prompt-<prompt>.txt`, and waits for `/exit`.

`s3-prompts/child-goal*.txt` is the per-repo goal the fan-out children follow; `repos-*.txt` lists
`<owner>/<repo> <commit> <dir>` per run. `sample.sh` gained a `vm_cpu_rss_n` field (CPU and RSS summed
over the AVF `Virtualization.VirtualMachine` processes).

## `s4.sh <stage>` and `s4-watchdog.py` (S4)

The same shape as `s3.sh`, writing under `/workspace/.hermes-daily/s4-out`. The guest sample adds the
`/run` used kB and a `z=` zombie count. Each stage also runs `s4-watchdog.py`, which never forks and
`kill(-1, SIGKILL)`s every process but PID 1 when the guest passes 5,000 processes or holds a load
above 120 for three checks; the launch then fails fast and destroys the sandbox. Stage the script into
the guest with `cp` to a temporary name and `mv`: `sh` reads a script as it runs, so an in-place copy
breaks a running stage.

- `setup` checks the recipe env (`TMPDIR`, `LANG`), an AF_UNIX bind, and creates
  `/harness/mutants-tmp`; `iters-N` and `children-N` set `delegation.*`.
- `sweep` runs the 21-repo test sweep; `mut-<list>` runs the mutants prompt on `s4-prompts/<list>.txt`
  (`<owner>/<repo> <dir> <cmd JSON>` per line); `openvmm` onboards microsoft/openvmm.
- `argc-repro` runs argc's `export_argc_variables` mutants directly, with a 1 s process count.
- `leftovers`, `check` and `du` report the run store, mutants scratch, zombies, toolchain and sizes
  after a force-stop or restart.

## `egress.py <events.json> [sandbox]`

It summarizes `test-client network events` output by host, decision, count and bytes downloaded.
