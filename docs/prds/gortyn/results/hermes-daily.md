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
