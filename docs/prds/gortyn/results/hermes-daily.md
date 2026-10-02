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
