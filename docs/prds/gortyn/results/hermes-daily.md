# Hermes daily prove-out — a Hermes sandbox on odin's Flash-Next, used for real work

> An unnumbered prove-out (no phase, no version bump), the successor to
> [`hermes-demo.md`](hermes-demo.md). The demo proved Hermes Agent works once
> in a mac-dev AVF sandbox. This record measures what daily use needs on
> odin's `qwen3.8-flash-next-vllm`, served over the mesh. The job behind it is
> Hermes testing panoptest against small public Rust apps. Each session
> appends a section. Raw data is in `transcripts/hermes-daily-*`; the drivers
> are [`tools/hermes-daily/`](../../../../tools/hermes-daily/).

## Pins

Held for S0–S1a. The seats were deliberately not rolled (operator ruling, 2026-10-01). S1b moved them
to 0.28.2 (§S1b).

**Seats** (mac-dev = thor, AVF tier; odin-dev = odin; `hermes-daily-s1-preflight.txt`):
- Both run `proxd-7d72e46` (0.27.2). It is the unattested branch bundle from `gortyn/phase-5`, CI run
  `36487631890`.
- The app is `cdd25b1`.
- The repo's `main` stood at `159cc02d`.

**odin vLLM:**
- Unit `vllm-qwen38fn`, image `ghcr.io/local-inference-lab/vllm@sha256:bf2c8f5d…7522`.
- Effective flags: `--max-num-seqs 16`, `--max-model-len 262144`, fp8 KV, prefix caching, MTP 3,
  `--reasoning-parser qwen3`, `--tool-call-parser qwen3_xml`.
- KV pool 676,874 tokens (`/metrics` `kv_cache_size_tokens`). Flags and cache config are in
  `hermes-daily-s0-odin-vllm.txt`.

**Hermes:** Agent v0.21.4 (tag `v2026.9.21`; `hermes-daily-s1-install-d2.txt`).

**Recipe:** **`hermes-fn` = `e90e6954-4be9-4434-8814-ccfbeb1a4498`**, registered from the CLI as
`--harness hermes --model qwen3.8-flash-next-vllm --tier virtualized`.
- Default limits: 2 vCPU, 4 GiB, `wall_time` 4 h.
- Folders: `~/.proxenos/hermes-fn/{harness,workspace}`.

## S0 — unattended probes on the host-endpoint path (2026-09-29)

Path: mac-dev `127.0.0.1:8645` → router → mesh → odin. It is the same path a sandbox uses, minus the
guest's vsock relay.

**D1 — upstream #72901 (tool calls leaking into text on the streaming path):** no leak in 52 requests
(`hermes-daily-s0-d1-host.jsonl`).

| Mode | One-tool prompt | Two-tool prompt |
|---|---|---|
| Streaming, thinking on | 10/10 PASS | 10/10 PASS |
| Streaming, thinking off | 10/10 PASS | 9/10 PASS, 1 PARTIAL |
| Non-streaming, thinking on | 3/3 PASS | 3/3 PASS |
| Non-streaming, thinking off | 3/3 PASS | 1/3 PASS, 2 PARTIAL |

- PARTIAL means the model made one of the two requested calls. The calls were well formed and none
  leaked into `content`.
- Thinking-off misses are the model's doing, not the parser's.

**D3 — leftover connections:** each inference request leaves one mesh QUIC connection open, on both
seats (`hermes-daily-s0-d3-counts.jsonl`).
- After 50 sequential requests plus D1's 52, mac-dev logged 102 `conn_registered we_dialed` to odin-dev
  and **0** `conn_closed`. odin-dev's count nets to the same 102: 134 registered from mac-dev, and
  all 32 of its closes were `a2a-done` fleet polls (`hermes-daily-s0-d3-odin-recount.txt`; the live
  script's odin-side field read empty because the journal lines carry ANSI color codes).
- The counts held at +2 min, +12 min, and 3 min after D1, all long past the 30 s QUIC idle timeout.
- The dial leg drops its handle without closing it (`crates/proxenos-mesh/src/inference.rs:714-715`).
  iroh's 5 s transport keep-alive holds the connection open.

## S1a — inference baseline through the sandbox channel (2026-10-01, unattended)

**D2:** the guest's `$OPENAI_BASE_URL/models` lists `qwen3.8-flash-next-vllm`. A cold Hermes install
took 27 s (`setup_report.wall_time_elapsed_ms = 27319`; `hermes-daily-s1-install-d2.txt`).

**D1, re-confirmed in the guest:** 12/12 PASS, thinking on and off, one- and two-tool prompts
(`hermes-daily-s1-d1-sandbox.jsonl`). `model.streaming` stays at its default (on).

**D4 — the budget mechanism** (`hermes-daily-s1-d4-reps.jsonl`):
- At budget 8, C=8 short requests all returned 200, at 741 tok/s aggregate.
- C=9 got exactly one 502 per rep: `all candidate backends were unreachable: peer refused: saturated`.
  The two C=9 runs were separate invocations, so both records carry `rep: 0`.
- That is odin's `concurrency_budget` refusing on the mesh path. Nothing queues.

**Budget 8 → 16 on odin-dev** (operator-approved):
- The CLI has no backend update command, so it was `backend remove` of `0cfc6dd1…` and then
  `backend register` with identical flags except `--concurrency-budget 16` (queue depth stays 8).
- The new backend is **`5d8ee217-7827-4032-a6f0-8475e16adade`**.
- mac-dev routed to it again after ~25 s (`hermes-daily-s1-odin-budget-change.txt`).

**The ladder** (`hermes-daily-s1-ladder-reps.jsonl`, `-samples.jsonl`):
- `tools/hermes-daily/ladder.py` ran in the guest through the brokered channel, at budget 16.
- Output length is pinned with `ignore_eos` and thinking is off. Each cell is the median of 3 reps.
- Shapes:
  - **short:** ~1.1K unique input tokens → 512 output tokens.
  - **agent:** a ~12K prefix shared by every request plus ~4K unique tokens, about 18K input tokens in
    all (vLLM's `prompt_tokens_total` deltas) → 1024 output tokens.

| Shape | C | OK / requests | Aggregate tok/s | TTFT p50 | TTFT p95 |
|---|---|---|---|---|---|
| short | 1 | 3/3 | 199 | 0.23 s | 0.23 s |
| short | 4 | 12/12 | 391 | 0.44 s | 0.44 s |
| short | 8 | 24/24 | 548 | 0.75 s | 0.76 s |
| short | 10 | 30/30 | 625 | 0.84 s | 0.86 s |
| short | 12 | 36/36 | 686 | 1.09 s | 1.11 s |
| short | 16 | 48/48 | 755 | 1.17 s | 6.46 s |
| short | 20 | 48/60 (12 × 502) | 777 | 1.19 s | 6.52 s |
| agent | 1 | 3/3 | 186 | 0.39 s | 0.39 s |
| agent | 4 | 12/12 | 352 | 1.42 s | 1.44 s |
| agent | 8 | 24/24 | 506 | 2.55 s | 2.74 s |
| agent | 10 | 30/30 | 550 | 2.60 s | 3.36 s |
| agent | 12 | 36/36 | 580 | 3.04 s | 4.03 s |
| agent | 16 | 48/48 | 677 | 3.66 s | 15.8 s |
| agent | 20 | 49/60 (11 × 502) | 662 | 3.66 s | 16.4 s |

What the table shows:
- **No path overhead is visible at this resolution, but there is no like-for-like baseline here.**
  - The ladder's aggregate counts wall time including prefill and TTFT, so its C8 short figure (548
    tok/s at 512-token outputs) is not comparable to a decode-only number.
  - The closest comparison: D4's C8 at 1024-token outputs reached 741 tok/s in the guest, and C1 short
    reached 199 tok/s. odin's own `llm_decode_bench` measured C8 decode 709 tok/s and C1 182 tok/s
    during the vLLM cutover; those runs are not committed to this repo.
- **The ceiling is vLLM's KV-state budget, not the request count.** odin's `/metrics`:
  - vLLM never ran more than **15 short** or **11 agent-shaped** requests at once, at KV usage of
    92–97%.
  - The rest waited inside vLLM (peak waiting 11).
  - There were **10 preemptions**, all on the agent rungs from C=12 up. The timing is inferred from
    the sampler's ticks; the rep records carry no timestamps.
- **KV per running request is large and only weakly length-dependent:** about 6.4% for a short
  request (~1.6K tokens) and 8.5–8.9% for an agent-shaped one (~19K), from `kv_cache_usage_perc` ÷
  `num_requests_running` in the samples.
  - The pool is 676,874 tokens (`hermes-daily-s0-odin-vllm.txt`), so 6.4% is far more than 1.6K tokens
    need.
  - The cause is not established. The hypothesis is the hybrid model's per-sequence state, allocated
    in 3008-token mamba-aligned blocks.
- **Past C=12 the tail latency breaks:** agent TTFT p95 goes 4.0 s at C=12 → 15.8 s at C=16, for +17%
  throughput.
- **The budget check can overshoot.** One C=20 agent rep admitted 17 requests at budget 16. The check
  in `serve.rs:349-352` runs before the increment, with awaits between them, so a burst can race past
  it.

**Budget decision: keep 16.** The overflow queues inside vLLM instead of failing with a 502. The
operator ruled that fitting more is worth reduced per-request speed. Hermes's
`delegation.max_concurrent_children` starts at 8, so the parent and auxiliary calls stay under the
KV knee; S3 measures 10.

**Leftover connections: confirmed, with a cost.**
- During the ladder, mac-dev registered 426 more connections to odin-dev and closed none. The S1
  discriminators and smoke runs before and after it added a few dozen more, uncounted.
- mac-dev's proxd at four points. `ps %CPU` is a decaying average sampled every ~7 s; `top` samples
  every 5 s.

  | Point | CPU | RSS | Source |
  |---|---|---|---|
  | First sampler ticks, before the ladder | 0.7–1.7% | 416 MB | `-ladder-samples.jsonl`, 20:27:41–48 |
  | Idle tail after the ladder (0 requests running, no sandboxes) | 12.5–110.7% | 476 MB | `-ladder-samples.jsonl`, 20:36:17–20:37:05 |
  | Just before the restart (`top`) | 5.9–8.1% | 496 MB | `hermes-daily-s1-hconn-restart.txt` |
  | 45 s after a same-build restart (`tools/selfhost/selfhost stop && start`) | 0.1–0.8% | 388 MB | `hermes-daily-s1-hconn-restart.txt` |

- odin-dev, which accepts those connections, stayed at 0.7% CPU throughout (`-ladder-samples.jsonl`).
- The connections persist until a proxd restart, an epoch sweep or a network loss.

**Hermes configuration**, set once in the harness folder; it persists across launches because the
builder rewrites only the model block and `terminal.cwd`:
- `delegation.max_concurrent_children: 8`;
- `auxiliary.{compression,title_generation,background_review}.provider: main`. `web_extract` and
  `session_search` were accepted with a "not a recognized key" warning in v0.21.4;
- `updates.check: false`;
- `agent.disabled_toolsets: [vision, image_gen, browser, tts]`. Flash-Next is served
  `--language-model-only`, and the browser needs Node, whose host is denied.

**Finding — one-shot runs cap delegation at 2 children:**
- In one-shot mode (`hermes -z`), Hermes caps a whole session at **2 children**
  (`delegation.oneshot_max_children`, default 2). A 3-task `delegate_task` was rejected, and the model
  did the work inline.
- Interactive sessions are not charged.
- Scripted fan-out therefore needs `delegation.oneshot_max_children: 0` (unlimited). Concurrency
  remains capped by `max_concurrent_children`.
- With that set, three child sessions started within 25 ms of each other and ran their `terminal` calls
  concurrently. The fan-out took about 3 s, and the counts matched the host's `wc -l`. The rows are in
  Hermes's `state.db` (`hermes-daily-s1-fanout-messages.txt`, rows 7–22).

**Credential check:** `/harness/.hermes` holds no secrets. `api_key: ''` is keyless; the only matches
were commented placeholders and skill documentation.

**Owed by S1b** (operator at the Mac): the app editor pass and app-side Destroy of an orphaned
sandbox. Both were done in S1b, below.

## S1b — with the operator at the Mac (2026-10-02)

Raw data: `hermes-daily-s1b.txt`.

**New pins.** Both seats moved to **0.28.2**, `proxd-a0fa773`, attested (`ci.yml` @ main). That release
carries 0.28.1's inference-connection fix and `sandbox attach --tmux`. The app stayed at `cdd25b1`
(0.27.2).

Two things went wrong during the roll:
- **`selfhost update --from latest` resolved to `55f09b6`,** a 09-28 build.
  - It picks the newest completed `ci.yml` run on main from `gh run list --branch main`. GitHub's
    listing is intermittently stale: the same query returned 09-28's runs at 18:3xZ and today's at
    19:01Z.
  - On odin-dev the downgrade guard refused it.
  - mac-dev's previous build was a `gortyn/phase-5` branch build, and it **diverged** from `55f09b6`.
    The guard lets a diverged build through, so mac-dev would have installed a pre-0.28.0 build
    without a warning.
  - Both seats were rolled instead from run `37046185489`'s bundles, downloaded and passed as a path.
    A path gets the same attestation checks.
- **odin-dev came up with the micro-VM tier ABSENT.**
  - The seat's old `selfhost`, which predates the bundled VMM, ran the update. It installed the new
    `selfhost` but did not stage `firecracker`.
  - A second install of the same bundle, run by the new script, staged it, and proxd logged `tier
    OFFERED`.
  - odin-dev's ssh runs through odin's own proxd, so the restart drops the session that started the
    update (future/0164). The second install was run detached.

**Recipe:** **`hermes-fn` = `9e129255-d1da-430f-8f30-d0578f6d80fe`**, from the app save at 18:50Z.
- The id history: `e90e6954` → `d827b3bd` (the 2026-10-01 pass: 8 vCPU and the Rust egress) →
  `9e129255`. Every save mints a new id (future/0142).
- **`d827b3bd` held 4 GiB, not the 32 GiB the S2 handoff recorded.** A sandbox launched from it got
  `memory_bytes` 4294967296. The 10-01 pass changed only the CPU.
- After the save, a launched guest reads `nproc` 8 and `MemTotal` 32818832 kB, so the 0.27.2 app's
  memory field does save.
- The guest's `/run` is a 3.2 GiB tmpfs, and `/` is the read-only image. A cargo target dir on `/run`
  therefore has about 3 GiB.

**App-side Destroy of an orphan: works.**
- The run:
  - `recipe launch d827b3bd --exec 'echo up; sleep 900'`, then SIGKILL the CLI at 18:47:06Z.
  - The sandbox, `2a8f1fbd`, stayed active, with its VM process alive.
  - The operator clicked Destroy in the app. The row closed at 18:49:21.868Z (`killed:9`), the VM
    exited, and the list emptied (`sandbox.destroyed`, seq 584648).
- **Finding: a killed client's session outlives it while an exec is in flight.**
  - The launching session `341e5a4e` was not closed at the kill. Its `sandbox.exec_failed`, its 10
    `capability.revoked` rows and its `session.closed` all landed at 18:49:21.77Z, when Destroy ended
    the `sleep`. That is 2 min 15 s after the client died.
  - Until then, the session's egress and SSH grants stayed live with no client.
  - future/0073 assumes a launch's grants die with its session. Here the session itself waited on
    the exec.
- **Finding: the app keeps a dead daemon session.**
  - After the seat's proxd restarted, the app's Sandbox Recipes pane showed `send to daemon: i/o
    error: Broken pipe (os error 32)`. It rendered **"No recipes"** and **"Nothing running"**, while
    the sidebar still read "connected".
  - Settings → reconnect cleared it.
  - In `app/src-tauri/src/daemon.rs` on main, only `daemon_status` drops a dead session (it pings).
    The other commands return the error and keep the session.
- `sandbox.destroyed` carries `actor_user` but an empty `actor_session`. The app session that clicked
  Destroy is not in that column; S5 decodes the payload before calling it a gap.

**`sandbox attach --tmux` in a real terminal** (Ghostty, recipe `9e129255`, sandbox `5636754c`
launched with `--keep`):
- Two attaches, each with a self-minted capability:
  - Each session issued 8 capabilities, the 7 owner capabilities plus the exec capability.
  - Each revoked all 8 and closed when its client detached: `e4eff537` at 18:52:56Z, `8b85b9ff` at
    18:56:37Z.
  - Each attach's end is recorded as `sandbox.exec_failed` (seq 585625 and 585647), not
    `exec_completed`.
- What the operator saw:
  - The tmux session `main` survived the detach. A `sleep 600 &` started in the first attach was still
    there in the second.
  - Inside tmux, `$TERM` is `tmux-256color`.
  - `héllo 日本` rendered correctly.
  - The terminal came back clean after `~.`.
  - A lone `~` followed by Enter reaches bash, which expands it to `/harness`. That is expected:
    like ssh, only `~.` and `~~` are escapes.
- **Gap: the CLI cannot destroy a sandbox it did not launch in the same session.**
  - `sandbox destroy` needs a lifecycle capability from the same session; the CLI can't mint its
    own, the way attach now mints an exec one.
  - So Destroy was done from the app again (19:00:07Z).

## S2 — a userland Rust toolchain, panoptest in the guest, the MCP wiring (2026-10-02)

The operator was at the Mac for the app pass. Raw data:
- `hermes-daily-s2-toolchain.txt`: every stage, the guest facts, and the wiring checks.
- `hermes-daily-s2-scaling.txt`: build times and CPU.
- `hermes-daily-s2-panoptest-mcp.txt`: panoptest's own suites and the MCP proof.
- `hermes-daily-s2-target-glob.txt`: the first target.
- `hermes-daily-s2-egress.txt`: egress.

The drivers are [`tools/hermes-daily/s2.sh`](../../../../tools/hermes-daily/s2.sh) (guest) and
`s2-launch.sh` (host). Each launch ran a batch of stages as `recipe launch --exec` steps.

**Pins:** both seats on `proxd-a0fa773` (0.28.2); app `cdd25b1`; panoptest clone at `0654238` (v0.4.2,
branch `hermes/s1`).

**Recipe:** **`hermes-fn` = `afc2365e-ec4b-466a-bf57-10d842115948`**, from the operator's app save
(between 20:27Z and 20:36Z), which set 16 vCPU.
- `9e129255` had 8 vCPU / 32 GiB. Stages b1–b7 ran on it; b8 ran on `afc2365e`.
- The egress list is unchanged.
- `nproc` reads 16 in the guest, and `MemTotal` reads 32817736 kB.

### The toolchain: rustup + zig from PyPI, with no new egress and no recipe env

The chosen path is the filtered `zig cc` wrapper that S0 proved in a container. It held in the real AVF
guest, so pixi was never tried.
- **The gap, confirmed:** a serde-derive crate fails with ``linker `cc` not found``.
- **rustup:** `rustup-init` comes straight from `static.rust-lang.org`. `--profile minimal` installs
  stable rustc **1.99.0** in 15 s (502 MB).
- **zig:** `ziglang` 0.16.0 installs into `/harness/zig-venv` with Hermes's own uv
  (`/harness/.hermes/bin/uv`), in 15 s (388 MB).
- **The wrapper** `/harness/bin/zigcc` calls the zig binary directly, not `python -m ziglang`:
  - it drops `-Wl,--fix-cortex-a53-843419`, `-Wl,-O1` and `--target=*`;
  - it maps `-lgcc_s` to `-lunwind`.

  `-Wl,-O1` is new since S0. rustc passes it on release links, and zig's lld answers each one with
  `linker stderr: ignoring deprecated linker optimization setting '1'` under rustc's `linker_messages`
  lint. A target crate that denies warnings would fail on it. After the change the count is 0.
- **What it builds:** a proc-macro crate with build scripts (9 s), a cc-rs C dependency (zstd, 7 s),
  panoptest, cargo-nextest and cargo-mutants.
- **Wiring, as a test:** a stage with the recipe's own environment (no `RUSTUP_HOME`, no `CARGO_HOME`,
  and the recipe's PATH) builds and runs both probe crates. Three pieces make that work:
  - rustup's homes default from `HOME=/harness`;
  - `/harness/.cargo/config.toml` sets `[target.aarch64-unknown-linux-gnu] linker`, plus `[env] CC` and
    `AR`;
  - symlinks in `/harness/.local/bin` (first on the recipe's PATH) expose `cargo`, `rustc`, `rustup` and
    `panoptest`. cargo finds `cargo-nextest` and `cargo-mutants` in `$CARGO_HOME/bin` on its own.

  **The recipe's `extra_env` is unchanged**, so the wiring costs no command-line bytes, and it survives
  Hermes's MCP env filter (below).
- **Disk** under `/harness`: `.rustup` 502 MB, `.cargo` 607 MB with both tools installed, zig venv
  388 MB, zig cache 125 MB.

**Guest facts that shaped it:**
- **`/run` is mounted `noexec`** (`tmpfs … nosuid,nodev,noexec`, 3.2 GiB). A cargo target dir there
  fails at the first build script with `Permission denied`. **virtio-fs is the only writable filesystem
  that can execute**, so the plan's tmpfs-versus-virtio-fs comparison has one arm. `/` is the read-only
  image, 100% full.
- **`sed -i` on virtio-fs left its replacement file at mode 0600.** The rewritten `zigcc` lost its exec
  bit and every link failed with `could not exec the linker … Permission denied`. A file rewritten in
  place with `>` kept its mode. The driver now writes a new file, runs `chmod 755` and `mv`, and
  asserts `-x`. A Hermes that edits scripts with `sed -i` will hit the same thing.
- **Guest exec runs as uid 0**, which matters for targets (below).
- **There is no `kill` binary.** `command -v kill` finds dash's builtin; procps is absent.

**Egress: no denials anywhere in S2** (30 events, 4 sandboxes). The hosts used:
- `static.rust-lang.org` (rustup-init and the toolchain, 132.5 MB);
- `index.crates.io` and `static.crates.io` (crates, 35.6 + 77.2 MB);
- `pypi.org` and `files.pythonhosted.org` (ziglang, 95.2 MB);
- `github.com` (the target clone).

The first three were added on 10-01 in anticipation. The denial log confirms they are needed and that
nothing more is: **no app egress pass was needed in S2.** pixi (conda-forge, prefix.dev) was never
tried, so its hosts stay off the list.

### Build times and the resource decision

panoptest's cold `--release` build (`hermes-daily-s2-scaling.txt`):

| Shape | Guest, 8 vCPU | Guest, 16 vCPU | Host |
|---|---|---|---|
| 1 × `-j8` | 19 s | 17 s | 14 s |
| 1 × `-j4` | 32 s | | |
| 1 × `-j16` (host `-j18`) | | 21 s | 12 s |
| 2 × `-j8` concurrent | | 28 s | 17 s |
| 4 × `-j2` concurrent | 60 s | | |
| 4 × `-j4` concurrent | | 53 s | 31 s |
| 8 × `-j1` / 8 × `-j2` concurrent | 117 s / 109 s | | |

Other builds:
- The test-profile build took 19 s in the guest (15 s at 16 vCPU), against 9 s on the host.
- `cargo install --locked cargo-nextest@0.9.137` took 119 s and `cargo-mutants@27.1.0` 24 s. These are
  the versions panoptest's fixtures pin; unpinned, `cargo install` picks nextest 0.9.146.

**What the numbers say:**
- **Saturated, the guest does one panoptest-sized cold build every 13–15 s, at 8 vCPU and at 16 alike.**
  The host does one every 8 s, so the guest runs at about 0.6× host throughput.
- How the jobs are split doesn't matter: 4×j2, 8×j1 and 8×j2 all land on the same rate.
- **Doubling vCPU moved one build from 19 s to 17 s and left the ceiling where it was,** although the
  VM process reached 1523% CPU. The limit is not the guest's CPU count.
- **virtio-fs is a minor share of the gap.** The guest exec is root, so a tmpfs mounted with `exec` at
  `/run/s2t` works, and the same builds were rerun with their target dirs there:
  - 2 × `-j8` took 24 s on tmpfs, against 26–28 s on virtio-fs;
  - 4 × `-j4` took 46 s, against 53 s.

  That is about 12 s per build, against 13–14 s. During the concurrent builds the VM averaged 850–1050%
  of a possible 1600%. The rest of the gap to the host is per-vCPU compute plus cargo's serial phases
  (large crates, final links); these two were not separated. A tmpfs target dir is an optional
  10–15% gain, at the cost of an in-guest root mount and RAM.
- Memory is not the constraint: 2 × `-j8` at 16 vCPU left at least 28.5 of 32.8 GB available.

**The resource decision (operator, 2026-10-02):**
- **Recipe:** 16 vCPU (all but 2 of mac-dev's 18 cores) and 32 GiB.
- **S3 fan-out:** about **2 children that build**, each at `CARGO_BUILD_JOBS` 8; those children can
  spawn subagents that only do inference. The plan's target of 8–10 children assumed inference set
  the pace; for build-heavy work, builds do.

### panoptest in the guest: 144 of 146, the two known `kill` tests

The CLI runs on panoptest's own suites, with the target dir on virtio-fs:
- `self-tests` came back `violated`: 110 passed, 1 failed, in 18.6 s cold (build plus run) and 2 s warm.
- `self-e2e` came back `violated`: 7 passed, 1 failed, in 13.0 s.
- `cargo nextest run --no-fail-fast` gives the full count: **146 run, 144 passed, 2 failed**.

The verdicts' counts are fail-fast partials: nextest cancels the rest of the run after the first
failure, so `self-tests` reports 111 of its 138 tests. The verdict is honest; the counts are not a
census. S3 should read them that way.

- **Both failures are `Command::new("kill")` returning NotFound** (`tests/core.rs:554`,
  `tests/mcp.rs:896`): `sigint_kills_group_and_leaves_no_verdict` and
  `e2e_mcp_cancel_kills_the_whole_group`. They match the S0 container exactly.
- So **M2's "panoptest's own gate passes in the guest" is not met.** The fix (`libc::kill`) is S3's
  first Hermes coding task, as planned.
- **The host twin** (a scratch clone, same head) is `met` on 138/138 and 8/8.
  - Its first run failed 9 git-fixture tests: the host's global `commit.gpgsign` with `gpg.format = ssh`
    failed under the session's sandbox.
  - With `GIT_CONFIG_GLOBAL` pointed at an empty file it ran clean.
  - That is a panoptest test-hermeticity finding: the fixtures inherit the user's global git config.

### MCP: Hermes drives `panoptest mcp`, and `root_source` is `call`

The config, set by hand in `/harness/.hermes/config.yaml` (it persists):

```yaml
mcp_servers:
  panoptest:
    command: /harness/.local/bin/panoptest
    args: [mcp]
    env:
      HTTPS_PROXY: ${HTTPS_PROXY}
      HTTP_PROXY: ${HTTP_PROXY}
      NO_PROXY: ${NO_PROXY}
    timeout: 1800
```

- **The `env` block is load-bearing.** Hermes hands a stdio MCP server only `PATH`, `HOME`, `USER`,
  `LANG`, `LC_ALL`, `TERM`, `SHELL`, `TMPDIR` and `XDG_*` (`tools/mcp_tool_config.py:74`).
  - Without the block, cargo inside a panoptest run has no route out, because egress is the proxy only.
  - With it, Hermes's `${VAR}` interpolation passes the sandbox's own proxy through. The first target's
    crate fetch started inside the MCP-spawned run: the run began at 20:24:41.474Z and
    `index.crates.io` was reached at 20:24:41.508Z.
- `hermes mcp add` was not used: its tool picker is interactive.
- **The check:** `hermes mcp test panoptest` connected in 687 ms and discovered the 8 tools.
- **The proof:** `hermes -z` was told to `start_run` panoptest's `self-tests` with
  `root=/workspace/panoptest`, then poll `run_status`. It reported `root_source: call`, `violated`,
  110/1. The run record on disk (`20261002-202324Z-2407-000000`) agrees: `root_source: "call"`, HEAD
  `0654238`, not dirty. The result matches the CLI run.

### The first target: rust-lang/glob → `met`, after Hermes found the cause of one failure

- **Selection, by hand:** `rust-lang/glob` (`cfa2a58`). It is pure Rust, tiny, has unit and `tests/`
  tests, and builds on stable. It ships no `Cargo.lock`, and its dev-dependencies (`tempfile`,
  `doc-comment`) force a fresh crate fetch through the MCP-passed proxy.
- **Attempt 1, one `hermes -z`, 28 s:**
  1. Hermes cloned the repo into `/workspace/targets/rust-lang__glob`.
  2. It read panoptest's own registry for the format and wrote a one-suite `panoptest.toml`:
     `cargo nextest run`, `parser = "nextest"`, `expect = "pass"`.
  3. It ran the suite over MCP (`root_source: call`). The verdict was **`violated`**, 13 passed and 1
     failed: `test::test_iteration_errors`.
- **The cause:** the test reads `/root/*` and expects `PermissionDenied`. Its own comment says it
  assumes "the user running this test is not root", and guest exec is uid 0.
- **Attempt 2, 117 s:** Hermes read `get_violations` and `get_output` and the test's source, and ran
  `id -u` (0). It named that cause itself.
  - It added a second suite, `tests-nonroot-safe`, with `-E 'not test(test::test_iteration_errors)'` and
    a comment giving the reason. It left the original suite unchanged.
  - Result: **`met`, 18/18**, `root_source: call`.
- **The host twin** (macOS, same head, Hermes's `panoptest.toml`):
  - `tests-nonroot-safe` is `met` 18/18, which **matches**.
  - `tests` is also `met` 18/18 on the host, because the test is `cfg(not(target_os = "macos"))`. The
    mismatch on that suite has a known cause on each side.
- **For S3's target selection:** tests that assume a non-root user are a failure class in this guest.
  An exclusion suite with a stated reason is the pattern; it keeps the original suite as evidence.

### Gaps and findings from S2

- **Proxenos:**
  - `/run` is `noexec`, and guest exec runs as root. Both are deliberate-looking defaults, but both
    surprise a dev-toolchain user, so the runbook says so.
  - `sed -i` loses the mode on virtio-fs, which is worth a check against virtiofsd's
    `fchmod`/`fchown` handling. S5 decides whether to file it.
  - The guest is at about 0.6× host build throughput, and its ceiling doesn't move with vCPU. Target-dir
    I/O over virtio-fs explains only 10–15% of the gap.
- **Hermes:** the MCP env filter drops the proxy vars, and the workaround above is config-only.
- **panoptest** (for its own `docs/future/`, at S5):
  - the two `kill` tests;
  - git fixtures that inherit the global git config;
  - verdict counts that are fail-fast partials under nextest's default profile;
  - its provenance fixtures leak a `panoptest-prov-<name>-<pid>` dir into `$TMPDIR` on every run. They
    are removed before they are created, never after (`src/provenance.rs:241-242`, `:405-406`). Four
    guest runs left 28 under `/harness`, which S2 deleted, and the host held 14.

## S3 — the job: web research, the fan-out, and a panoptest fix by Hermes (2026-10-02)

The operator was at the Mac for the launches, the TUI attaches, and the egress edit. Raw data:
- `hermes-daily-s3-{research,fanout-a,fanout-b,serial,fanout-c,coding}.txt`: one compact event stream
  per run, regenerated from Hermes's `state.db` (tool calls, errors marked ✗, verdicts, replies;
  `run_status` polls, sleeps and file reads are elided).
- `hermes-daily-s3-metrics.json`: turns, tool calls, error classes, tokens and per-turn latency per run.
- `hermes-daily-s3-targets.md` (step 1's output), `hermes-daily-s3-fanout-a.md` (assembled on the host
  from the 23 child reports), and `hermes-daily-s3-{fanout-b,serial,fanout-c}.md` (Hermes's own).

The drivers are [`tools/hermes-daily/s3.sh`](../../../../tools/hermes-daily/s3.sh) (guest stages,
including `tui-<prompt>`, which runs interactive `hermes` in the tmux session that `sandbox attach
--tmux=hermes` joins) and the prompts in `s3-prompts/`; `s2-launch.sh` now takes `SCRIPT=s3.sh`.

**Pins:** mac-dev on `proxd-a0fa773` (0.28.2), unchanged since S2; Hermes Agent v0.21.4; panoptest
clone at `0654238`.

**Recipe:** **`hermes-fn` = `c3417947-f0d1-4b50-9bf5-63c8af9c6163`**, the operator's app save at about
22:15Z: `mcp.exa.ai` added, and the DuckDuckGo hosts S2 had added removed on purpose. 16 vCPU / 32 GiB.
The egress list is 10 hosts: `astral.sh`, `releases.astral.sh`, `github.com`, `api.github.com`,
`pypi.org`, `files.pythonhosted.org`, `static.rust-lang.org`, `index.crates.io`, `static.crates.io`,
`mcp.exa.ai`. Step 1's launches ran on `3db0edc0` (S2's list plus DuckDuckGo).

### Step 1, web research: no search backend worked, so Hermes searched GitHub's API itself

- **`web_search` failed 6 of 6.** Hermes autodetects ddgs (9.16.0, installed into its venv for this).
  ddgs's `backend="auto"` races every engine; 7 of them are denied at egress, DuckDuckGo was allowed,
  and the race still loses it: `_search_sync` waits with `FIRST_EXCEPTION`, so the first denied engine
  ends the wait and the pending DuckDuckGo future is dropped. One query per engine outside Hermes
  showed DuckDuckGo answering alone. Hermes's keyless fallbacks (exa, parallel, firecrawl, keenable)
  were not on that egress list.
- **The fallback Hermes chose:** GitHub's search API through `curl`, 11 queries, 0 rate-limit hits,
  plus its own inspection script. `targets.md`: 20 passing candidates, 25 rejected. One of 23 heads
  was fabricated (`chmln/sd` at `90e78ba`; the real head is `44febdf`, and the child cloned that).
  Our prompt said "no C compiler", which wrongly rejected crates with bundled C; S2's zig toolchain
  builds them.
- **The fix, by operator ruling:** Hermes's keyless Exa tier (`web.backend: exa`, one host,
  `mcp.exa.ai`), which searches and extracts. Check run: 5 results and a 4.3k-character extract, 2
  egress connections, 0 denials. `web_extract` makes no auxiliary LLM call in this version, so there
  was no 0149 fallback to record. Research ran before the switch; S4 searches through Exa.
- **An orphan, ours:** an interrupted tool call killed the launch CLI between create and the first
  exec. The session closed, egress was revoked, and the sandbox (`1b16f68d`) sat idle until the
  operator Destroyed it from the app: the 0073 shape, triggered from the client side.

### Step 2, fan-out a: 23 repos, 2 children, `hermes -z`

22:29:17–23:06:45Z, 2,242 s, sandbox `e940dc80`: the 20 targets plus `fblog`, `git-graph` and
`bitcode`. Every child got the same goal file (`child-goal.txt`): clone at the commit, write a `tests`
suite (`cargo nextest run --no-fail-fast`, plus `--workspace`/`--locked` where they apply), run it
through the panoptest MCP tools with `root`, fix an instrument error at most twice, classify each
failure, and add a `tests-sandbox-safe` suite only when every failure is environmental.

- **Verdicts:** 18 `met`; 3 `met` on `tests-sandbox-safe` (sd, rustfix, argc); xsv `violated` (4);
  git-graph `instrument_error` (`zero_selected`: no tests); bitcode `met` on nightly. **All 23
  built**, including mlua, libgit2/libz and zstd through the zig wrapper.
- **The bottleneck was the agents waiting, not builds or inference.**
  - VM CPU: median 1%, mean 50%, max 596%.
  - vLLM: running mean 0.36, max 2, never a request waiting; KV max 23.5%; preemptions 10 → 10;
    136k tokens generated (61 tok/s averaged over the run).
  - The children's commanded sleeps total 2,775 s. Child time sums to 3,600 s, median 163 s, so
    the effective parallelism was 1.6 of 2.
  - Most of the waiting was Hermes's MCP circuit breaker (below): 42 refusals, across 19 of 23
    children.
- **Counts:** 24 sessions, 577 turns, 0 parse leaks, 52 config/schema rejections, 42 breaker
  refusals, 5 `execute_code` EINVAL, 108 tool errors in all. 3.64M tokens in, 136k out, 68k
  reasoning. Per-turn model latency: median 1.2 s, p90 3.7 s.
- **The parent never wrote `fanout-a.md`:** its last turn was reasoning-only, with empty content and
  `finish_reason: stop`, and Hermes accepted it as done. The file in the transcripts was assembled on
  the host from the child reports.
- **Disk:** about 12 GB of `target/` dirs; nothing near the 50 GB stop.

### The MCP circuit breaker, and why panoptest's errors fed it

Hermes trips a per-server breaker after 3 consecutive failures in 60 s (`tools/mcp_tool.py:473`,
hard-coded), shared by the parent and every child, and it counts tool-level failures, not only
transport ones (#10447). panoptest answered a bad `panoptest.toml` with a JSON-RPC `invalid_params`
error, so every child that guessed the file's shape wrong (`[[suites]]`, `[[suite]]`,
`[suites.tests]`) spent its strikes, and a sibling's mistake locked everyone out for a minute. All 23
children hit at least one config rejection; the shape is `schema = 1` plus `[suite.<name>]` tables,
and nothing the tools returned said so. This is the defect Hermes fixed in step 3.

### Fan-out b, serial, and fan-out c: the same 3 repos in the TUI

toon-rust, ta-rs and orgize, cloned fresh for each run, in interactive `hermes` that the operator
watched through `sandbox attach --tmux=hermes`. The child goal gained one line pointing at
`/workspace/panoptest/panoptest.toml` as a format example (`child-goal-2.txt`).

| run | children | active time | child seconds (toon-rust / ta-rs / orgize) | per-turn latency, median / p90 |
|---|---|---|---|---|
| fanout-b | 2 | 143 s | 127 / 32 / 33 | 1.3 / 2.8 s |
| serial | 1 | 148 s | 60 / 28 / 28 | 0.9 / 1.8 s |
| fanout-c | 2, draft load | 215 s | 197 / 35 / 131 | 1.5 / 2.6 s |

- **The format pointer removed the schema problem:** 0 config rejections and 0 breaker refusals in
  all three runs, against 52 and 42 in fan-out a. All 9 child runs ended `met`.
- **Two children were no faster than one:** the 3 repos are small and nothing was blocked, so the
  run is a sequence of agent turns either way.
- **toon-rust needed its git submodule each time.** The goal's `git clone --depth 1` leaves
  `spec/` empty; nextest's test listing then panics, and panoptest reports `instrument_error` with
  reason `unparseable_output`. Each child found the cause in the stored stderr and ran `git submodule
  update --init`. Fan-out a's toon-rust child did the same.
- **The draft load (fan-out c):** a host loop sent back-to-back `offload draft-commit` requests to the
  same Flash-Next unit for the whole run (130 drafts, 50k tokens out, median 1.9 s each). vLLM peaked
  at 5 running, 0 waiting, KV 46.6%, no preemptions. At the same concurrency as fan-out b, Hermes's
  per-turn latency rose from a median of 1.3 s to 1.5 s (p90 2.8 → 2.6 s). The child-time spread
  (orgize 33 → 131 s) is larger than that explains, and with no load toon-rust already varied 2×
  (127 vs 60 s). One run: a tentative observation, not a measured slowdown.
- **`delegation.worktree_isolation` did not apply.** Hermes creates child worktrees only when the
  parent's cwd is inside a git repo (`tools/subagent_worktree.py:77`); `/workspace` is not one, so it
  skipped isolation without saying so. `hermes config set` also warned that the key is unrecognized,
  though `delegate_tool_config.py:115` reads it.
- **The TUI's `delegate_task` is asynchronous.** In the TUI the parent dispatched the third repo while
  the first pair was still running (3 in flight against a cap of 2), then polled with `delegate_task
  list`. Results come back per call, not per child, so its progress lines named finished children as
  pending. At a cap of 1 it waited between dispatches. `-z` blocked on every call.
- **Every parent wrote its summary file**, unlike fan-out a's.

### Step 3, coding: Hermes fixed the breaker defect in panoptest, with tests (panoptest #9)

23:46:05–00:02:52Z (about 17 minutes active), interactive `hermes`, one session, prompt
`prompt-coding.txt`: config errors become tool results with `isError: true` plus a one-line format
hint, and the four `Command::new("kill")` test helpers become `libc::kill` (operator ruling), on
`hermes/mcp-config-errors`, proved by panoptest's own `verify` gate.

- **Result:** `verify` **met** in the guest: self-tests 139/139, self-e2e 8/8. Commit `96fb20d`, 5
  files, +249/−88.
- **The design was the minimal one.** Hermes read rmcp 3.1.2's source for about 20 commands before
  editing, to keep each tool's `outputSchema` (derived from the `Json<T>` return type), then added a
  `ResolutionError { Protocol, Config }` that implements rmcp's `IntoCallToolResult`: success paths
  stay `Json<T>`, a config failure becomes `CallToolResult::error`, and request-level refusals stay
  JSON-RPC errors. The new test writes the `[[suites]]` form agents actually wrote and asserts no
  top-level error, `isError: true` and the format hint; it fails on the old code.
- **It found a Proxenos defect on the way.** With `libc::kill(pid, 0)` the three group-kill tests
  failed: the killed group's orphan stayed a zombie with ppid 1. The guest's PID 1 is
  `proxenos-agent-entrypoint`, which waits only on its own children and never reaps adopted orphans
  (`docs/future/` entry filed with this record). The old helpers had passed vacuously: with no `kill`
  binary, `runner.rs`'s probe read "dead". Hermes made the probes count state `Z` as dead (reading
  `/proc/<pid>/stat` after the last `)`), which is what "the group died" asks, and said so as a
  deliberate deviation.
- **Counts:** 113 turns (105 API calls), 132 tool calls, 0 parse leaks, 0 schema errors, 0 breaker
  refusals (the metrics file's 6 and 3 for this run are false positives: panoptest's own source text
  in tool output); 1 context compaction at 23:57:15Z, about 11 minutes in. 1.05M tokens in, 154k out, 132k
  reasoning. Per-turn latency: median 3.6 s, p90 31.4 s; reasoning per turn median 1.2k characters
  (the fan-outs: about 130), at the same `reasoning_effort: medium` — the task, not the setting.
- **Tool failures and how it recovered:**
  - `cargo: command not found`: the TUI's terminal lacked `/harness/.cargo/bin` on `PATH` (the
    `-z` children had it); it exported the path itself.
  - rustfmt and clippy were not installed (`--profile minimal`; our prompt said they were); it ran
    `rustup component add` through the allowed `static.rust-lang.org`.
  - 1 `execute_code` EINVAL (the AF_UNIX socket in `$TMPDIR=/harness`); it fell back to single
    `patch` calls.
  - Its terminal tool refused a foreground `setsid` wrapper; it re-ran the repro without one.
  - No git identity in the guest: it set a repo-local `Hermes Agent <hermes@nousresearch.com>`, an
    address no one publishes.
- **Review, on the host:** the commit was re-authored to the operator under the convention adopted
  this session (below), with the tree byte-identical. A follow-up, `174f877` (Claude), keeps the
  format hint out of `run_status`'s binding note, where it had leaked through `message()`, and makes
  the doc comments client-neutral; its new assertion fails on Hermes's version. Host: 147/147. PR
  [proxenos-systems/panoptest#9](https://github.com/proxenos-systems/panoptest/pull/9): macOS, Ubuntu
  and Windows green. Merging is the operator's call.
- **Attribution convention (operator ruling, 2026-10-02):** a commit a harness wrote on a local model
  is authored by the operator, with `Co-Authored-By: <model> <noreply@proxenos.systems>` and
  `Agent-Harness: <harness> <version> (<vendor>)`. Neither Qwen nor Nous publishes an address for
  this; Qwen Code's own `qwen-coder@alibabacloud.com` names a different tool. The guest now has an
  operator git identity in `/harness/.gitconfig`. A locally drafted PR description now ends with a
  `Draft-Provenance:` line (proxenos #496).

### Failure taxonomy, per repo

Categories as the kickoff set them. "Config" is panoptest's schema rejection, counted once per repo
however many attempts it took; every fan-out a child also lost time to the breaker it fed. No repo
saw an inference fault: no 502, no truncation, no preemption.

| repo | verdict | build / toolchain / network | panoptest | Hermes / tool calls |
|---|---|---|---|---|
| alacritty/vte | met 31 | — | config | breaker |
| aldanor/fast-float-rust | met 11 | — | config | breaker |
| brocode/fblog | met 28 | — | config | breaker |
| BurntSushi/xsv | violated 4/426 | — | config | EINVAL |
| Canop/termimad | met 22 | — | config | breaker |
| chmln/sd | met (sandbox-safe) 47 | root can't open a mode-0333 file on virtio-fs | config | — |
| git-bahn/git-graph | instrument_error | — (no tests) | config; `zero_selected` held | breaker |
| graphql-rust/graphql-parser | met 103 | — | config | breaker |
| greyblake/ta-rs | met 136 | — | config | breaker |
| kamadak/exif-rs | met 100 | — | config | breaker |
| maciejhirsz/json-rust | met 188 | — | config | breaker, EINVAL |
| nikolassv/bartib | met 33 | — | config | breaker |
| numToStr/lemmy-help | met 15 | tests need `--all-features` | config; `unparseable_output` | — |
| ParthJadhav/Rust_Search | met 36 | — | config | breaker |
| PoiScript/orgize | met 50 | — | config | breaker |
| pydantic/speedate | met 487 | — | config | breaker, EINVAL |
| rust-lang/rustfix | met (sandbox-safe) 16 | one test needs nightly | config | breaker |
| shnewto/bnf | met 245 | — | config | breaker |
| sigoden/argc | met (sandbox-safe) 232 | no UTF-8 locale (`LANG` unset) | config | breaker |
| SoftbearStudios/bitcode | met 209 (nightly) | needs nightly; installed by the child | config; `unparseable_output` | EINVAL |
| staktrace/mailparse | met 61 | — | config | breaker, EINVAL |
| toon-format/toon-rust | met 218 | submodule not cloned | config; `unparseable_output` | breaker |
| vxfemboy/purrcrypt | met 22 | — | config | breaker |

- **xsv is the crate's, not ours:** its tests share workdirs keyed by a per-process counter, and
  nextest runs each test in its own process, so tests collide. It needs `--test-tool=cargo`-style
  runs, not a filter.
- **`unparseable_output` is the wrong word three ways:** a compile failure (lemmy-help, bitcode) and
  a test-listing panic (toon-rust) all surfaced as it, with empty counts, and every child had to dig
  the cause out of `stderr.log`.
- **Children did use step 6's license to edit the `tests` suite:** `--all-features` (lemmy-help),
  `RUSTUP_TOOLCHAIN=nightly` (bitcode), and `--no-tests pass` (git-graph), which panoptest's
  `zero_selected` guard refused to let through. The first two are legitimate environment fixes; the
  third tried to make an empty suite pass.

### Gaps and findings from S3

- **Proxenos:**
  - PID 1 (`proxenos-agent-entrypoint`) never reaps adopted orphans, so zombies accumulate for the
    sandbox's life; filed in `docs/future/`.
  - `TMPDIR=/harness` is on virtio-fs, where binding an AF_UNIX socket fails with EINVAL; Hermes's
    `execute_code` needs one (9 hits this session). A recipe `TMPDIR` on the `/run` tmpfs would fix it.
  - `/tmp` is read-only in the guest, and several children tripped on it.
  - Root in the guest can't open a mode-0333 file for writing on virtio-fs (sd's test).
  - No `LANG`/`LC_ALL` in the guest env (argc's snapshot test).
  - Killing the launch CLI between create and the first exec orphans the sandbox (0073's shape).
- **Hermes:**
  - The MCP breaker: 3 strikes in 60 s, hard-coded, shared by parent and children, counting tool-level
    errors (#10447); a half-open probe re-arms it for everyone.
  - A reasoning-only final turn is accepted as done (fan-out a's parent).
  - The TUI's `delegate_task` runs children in the background and overshoots the concurrency cap
    across calls.
  - `worktree_isolation` downgrades silently outside a git repo; `config set` doesn't know the key.
  - `web.backend` autodetect plus ddgs's race leaves `web_search` dead on a narrow egress list;
    `web.backend: exa` works.
  - Every launch probes `models.dev`, `raw.githubusercontent.com` and
    `hermes-agent.nousresearch.com` (denied, 15 times over 5 launches; harmless here).
  - The TUI terminal's `PATH` lacked `/harness/.cargo/bin` where `-z`'s had it (cause not traced; S4's
    `tui-*` stage now sets it).
- **panoptest** (for its own `docs/future/`):
  - fixed in #9: config errors as protocol errors; the schema undiscoverable from any tool reply; the
    `kill`-binary test helpers;
  - open: `unparseable_output` covers build failures and listing panics; the `run_status` binding note
    says "no panoptest.toml found in /workspace" beside a run correctly bound by `root` (every child
    flagged it); `get_violations` returns names without the panic text; read tools take no `root`;
    no MCP prompt or resource describes the schema; a filter that excludes nothing isn't flagged;
    one child reported `start_run`/`run_status` results double-encoded as a JSON string (unverified).
- **Our harness:** the prompt's "no C compiler" (step 1) and "rustfmt and clippy" (step 3) claims were
  wrong; S4's prompts drop them, and the child goal gains `--recurse-submodules`.
