# offload — delegate summaries & drafts to local models via Proxenos

A small, dependency-free CLI (plus Claude Code skills and slash-commands) that offloads
two categories of work — **summaries/digests** and **user-facing drafts** (commit
messages, PR descriptions) — to local oMLX models or a fleet seat's GPU units, routed
through Proxenos's own inference endpoint. It dogfoods the path (host listener / broker →
routing → aliases → oMLX adapter, or the mesh to another seat's vLLM) on real daily work,
and keeps large sources and diffs **out of the main model's context** (and off metered
tokens): content is piped straight to the model, and only the result comes back.

> Why a CLI and not a subagent? Claude Code has no per-subagent base-URL override
> (`ANTHROPIC_BASE_URL` is session-global), so "send *this* to a local model while the
> main loop stays on Claude" can't be a `.claude/agents/*.md`. It's a tool the session
> calls instead — surfaced as skills + slash-commands.

See **[`PROMPTING.md`](PROMPTING.md)** for the local-model prompting patterns the
`templates/` apply — and the failure modes to expect when driving smaller models.

## How it works

```
Claude Code (main loop = Claude)
   │  skill / slash-command runs:
   ▼
offload.mjs ──POST /v1/messages──► PROXENOS_ENDPOINT (default 127.0.0.1:8645)
   │  candidates + knobs               flavor filter → alias routing → model rewrite
   │  from offload.models            → oMLX :8000 (local models)
   └─ prints result / side-by-side   → mesh → another seat's vLLM (fleet GPU units)
```

The endpoint is **env-driven** (`PROXENOS_ENDPOINT`), never hardcoded — on the host it's
the loopback listener `:8645`; inside a brokered Proxenos sandbox it's the per-sandbox
broker `:52002`, same code.

## Prerequisites

1. **proxd running with the host listener on.** Set it once in
   `<state_dir>/config.toml` (macOS: `~/Library/Application Support/proxenos/`):
   ```toml
   http_listen = "127.0.0.1:8645"
   route_policy = "prefer_local"
   ```
   (or `PROXENOS_HTTP_LISTEN=127.0.0.1:8645`, or `proxd --http-listen 127.0.0.1:8645`).
   The endpoint asks for a key. offload reads it from `PROXENOS_HTTP_KEY_FILE`, else
   from `http-listen.key` in the state folder of `tools/selfhost`, else in proxd's own,
   and sends it to a loopback address only.
2. **An oMLX backend registered + reachable.** Check `proxenos-test-client backend list`;
   if absent:
   ```
   proxenos-test-client backend register --kind mlx --paging-policy demand-paged \
     --endpoint http://127.0.0.1:8000/v1 --concurrency-budget 4 --concurrency-profile concurrent-ok
   ```
3. **`bun`** (preferred) or **`node`** on `PATH`. No npm install — zero deps.

## Which model serves a task — `offload.models`

Nothing model-specific lives in the CLI or in the commands that call it. **`offload.models`**
(beside the CLI) is the one place model names live, in two kinds of line:

```
profile gpt-oss-*-vllm   output_config.effort=medium max_tokens=4096
profile *qwen3*          chat_template_kwargs.enable_thinking=false
task    draft-commit     gpt-oss-120b-vllm  qwen3.8-27b-vllm  *-vllm  local/draft
```

- **`task <name>[.<variant>] <candidate> …`** — candidates in preference order; the first
  that serves wins. A candidate is a Proxenos alias, an exact model id, or a **glob over
  the endpoint's live model list** (`*-vllm`, expanded in list order), so a GPU unit that
  nobody listed joins on its own. The defaults put the fleet's vLLM units first and the
  Mac's oMLX alias last.
- **`profile <glob> key=value …`** — the request-body knobs a model family needs, defined
  once and applied to every matching id (dotted keys nest; every matching profile stacks,
  then any inline `id@k=v` on top). A profile's `max_tokens` is a **floor** over the task
  budget; `--max-tokens` always wins. An alias hides its model, so an alias gets a profile
  under its own name (`profile local/draft …`).
- **Globs are path-style**: `*` stays within one `/`-segment and `**` crosses them — so
  `*-vllm` never matches an alias like `local/critic-vllm`.

**Fallback.** When a candidate can't serve *right now*, the run notes it on stderr and
hands over to the next: no eligible pool (a vLLM unit stopped — a millisecond 404), every
backend unreachable (502), a grant denial or saturation, an engine's own 5xx, a
context-window refusal (a 32K GPU unit handing a big summary to a longer-context model),
or an error event before the first streamed token. It does **not** hand over on a
malformed request (400/413/422 — every candidate would refuse it), when proxd itself is
unreachable, or once any output has been written. One gap to know: if a seat vanishes
before the mesh notices (~40–70 s), a request can wait out the 30 s dial timeout before it
hands over.

**Layers.** The repo default, then `${XDG_CONFIG_HOME:-~/.config}/proxenos/offload.models`
per machine on top — its task lines replace, its profiles add (a seat whose aliases differ
overrides only what differs). `OFFLOAD_MODELS_FILE` names one file used instead of both;
`--model a,b` or `OFFLOAD_MODEL` overrides a single run's candidates.

**Check it without sending anything:** `offload which --task draft-commit` prints the
config files consulted and every candidate in order with the knobs it would get.

**What it can't see.** Selection is by name: the endpoint's model list carries ids only —
no seat, backend, class, context window, or speed. The same id served by several seats is
fine (Proxenos routing picks the pool, local first, and walks on before the first byte).
But a different model on another seat or backend is reachable only through an explicit id
or a glob that matches a naming convention; several glob matches are tried in list order,
not by speed or quality; and a glob can't tell a remote GPU model from a local one of the
same family. So a new seat or backend needs a config line — a llama.cpp seat's
`gpt-oss-20b`, say, sits in the list without matching any default line. That one is
deliberate: measured against the defaults it scored lower on every task and was slower on
large inputs, and it runs 2–8× slower than the Mac's own `gpt-oss-20b` — add it in the
per-machine layer when keeping inference off a laptop (heat, battery) matters more than
speed. Why the list carries no seat, backend, or speed metadata to select on instead:
[`docs/future/0115`](../../docs/future/0115-model-listing-metadata-for-client-side-selection.md).

## One-time setup: the local aliases & pinning

The local floor routes by **alias**. Point the curated `local/*` aliases at your models
(`route-alias set` upserts; `--model` is the exact oMLX model id from `pool routable`):

```
proxenos-test-client route-alias set local/digest      --model Qwen3.6-35B-A3B-OptiQ-4bit
proxenos-test-client route-alias set local/digest-long --model Qwen3-30B-A3B-Instruct-2507-8bit
proxenos-test-client route-alias set local/draft       --model Qwen3.8-27B-bf16
proxenos-test-client route local/digest        # dry-run: confirm a local, decided chain
```

| Alias | Model | For |
|---|---|---|
| `local/digest` | Qwen3.6-35B-A3B-OptiQ-4bit | Summaries — top local summarizer (stage-validated); needs oMLX thinking-off |
| `local/digest-long` | Qwen3-30B-A3B-Instruct-2507-8bit | Very long inputs (256K ctx, intrinsically non-thinking) |
| `local/draft` | Qwen3.8-27B-bf16 | Commit/PR drafts (thinking model — the `local/draft` profile forces thinking off per-request; see below) |

All `local/*` aliases keep `allow_hosted = false` (the default), so offloaded work
**never** leaks to a hosted backend even if one is registered. Prefer **non-thinking
instruct** models — thinking models dump their reasoning into the output. Pinning the
alias targets in oMLX keeps them warm (removes first-call load latency).

**Qwen3.8-27B-bf16** backs `local/draft` (2026-08-23): materially more accurate drafts
than the 4-bit 35B MoE on the same diffs. It is a thinking model with thinking ON by
default, and oMLX's only working switch is the nested
`chat_template_kwargs.enable_thinking` — proxd passes it through on both flavor planes
(the model rewrite is the only body mutation), so the `local/draft` profile in
`offload.models` forces it off per-request. With thinking on it burns the whole token cap
on chain-of-thought and emits no draft. **Qwen3.6-35B-A3B** stays the summarize champion
(stage-validated against opus/sonnet/haiku) and backs `local/digest`; it needs oMLX-side
thinking off, so `local/digest-long` stays on `Qwen3-30B-A3B-Instruct-2507`
(intrinsically non-thinking, 256K ctx), serving as both the long-input tier and the
thinking-off fallback. (`Llama-3.3-70B` was the prior `local/digest` model; the summarize
stage retired it — slow, and it produced near-nothing on a dense doc.) `offload run` prints
the **resolved** model behind an alias (e.g. `[local/draft → Qwen3.8-27B-bf16 …]`),
so a `Draft-Provenance` trailer always names the real model, not the alias.

## Usage — the CLI

```
offload models                                            # list routable aliases/ids
offload which --task draft-commit                         # the candidates + knobs a run would use
offload run --task summarize --input FILE                 # candidates from offload.models
offload run --task summarize --variant long --input FILE  # the summarize.long line
offload run --task draft-commit --input -                 # read stdin
offload run --task draft-commit --model 'qwen3.8-27b-vllm,local/draft' --input -   # one-off list
offload stage --task draft-commit --models a,b --reference claude-cli --input -
```

`run` prints the result to stdout (stats and fallback notes to stderr), so it pipes
cleanly. Tasks map to `templates/<task>.md` system prompts: `summarize`, `draft-commit`,
`draft-pr`. `--stream` streams tokens; `--max-tokens`, `--temperature`, `--endpoint` as
expected. `node --test tools/offload/` (or `bun test tools/offload/`) runs the CLI's
black-box tests against a stub endpoint.

## Usage — Claude Code surfaces

These live in the repo's `.claude/` and are auto-active when working in this repo. For
global use, symlink them into `~/.claude/` (`ln -s "$PWD/.claude/skills/local-draft" ~/.claude/skills/`).

- **Skills** (Claude invokes them when relevant): `local-summarize`, `local-draft`.
- **Slash-commands** (you invoke): `/local-summarize <path>`, `/draft-commit`,
  `/draft-pr [base]`, `/draft-critic [task]`.

The draft commands assemble context via `tools/offload/git-context` (recent commits as
labeled STYLE EXAMPLES + the diff as THE CHANGE TO DESCRIBE), so they auto-adapt per repo
*and* the few-shot examples aren't conflated with the change being drafted.

## Stage & critic (calibration)

`/draft-critic` (or `offload stage`) runs one task across several local models **and**
a Claude reference, side-by-side, so you can calibrate how close local is to Claude on
*your* corpus. The reference uses your **subscription** via `claude -p` (`--reference
claude-cli`, the default) — not the metered API. Other modes: `--reference <proxenos-alias>`
(routes the reference through Proxenos; the sandbox-compatible path) or `--reference none`.
Pass several Claude tiers in one run with `--reference-model opus,sonnet,haiku` to
calibrate the locals against the whole ladder at once. Commit drafts get a deterministic
**style-lint** (conventional prefix, subject length, body, no-trailer) as an objective
layer under the human read. Add **`--critic`** (on by default in `/draft-critic`) to have
the frontier model rate and rank **every** response — locals and references together —
via `claude -p`; the critic itself runs on `--critic-model` (default: your Claude Code
model), never the comma-list passed to `--reference-model`.

The models compared come from **`tools/offload/stage.models`** (one id/alias per line —
edit it as new models land); override per-run with `--models a,b,c` or
`OFFLOAD_STAGE_MODELS`. Keep it to ~3–4 for a readable side-by-side. Reasoning models
(e.g. gpt-oss) need `--max-tokens ≥ ~1500` (the default 2048 is fine), or they spend the
whole budget reasoning and return no text (the CLI surfaces that explicitly).

**Machine-readable output:** `offload stage --json …` streams NDJSON to stdout (progress
still on stderr): one `{type:"response", response:{…}}` line per model the moment it
completes, then a final `{type:"result", …}` line with the canonical full object —
`{schema, task, lintCommit, models[], reference:{mode,models[]}, responses:[{label, kind,
resolvedModel, text, latencyMs, inputTokens, outputTokens, truncated, error, lint}],
critic:{model, resolvedModel, text, error}|null}`. `resolvedModel` is the backend model id
for locals and the resolved Claude version (e.g. `claude-opus-4-8-…`) for references — so
alias runs (`opus`) show exactly what ran. The critic winner stays inside `critic.text`
("Winner: …"). The Proxenos app's critic pane consumes this to populate boxes as they land.

**Loop:** run a few real diffs through the stage → read side-by-side + lint → promote the
model you trust to the `local/draft` (or `local/digest`) alias.

## Commit-message provenance

Drafts come back **trailer-free** (the templates forbid trailers, so a local model can't
copy the Opus `Co-Authored-By` from the few-shot and falsely self-attribute). When you
commit a message a **local** model drafted, add a `Draft-Provenance` trailer recording
the decision — and keep it honest about two things:

- **Edits you made** to the draft after selecting it (subject trimmed, quotes
  straightened, a fact corrected, …), so the trailer doesn't over-credit the model.
- **The frontier delta**, when you picked the local draft *over* a higher-ranked stage
  reference: name the gap (e.g. critic scores, what the frontier draft covered that the
  local one missed). The bias toward local is deliberate — prefer it when it's in the
  same ballpark of accuracy — so the trailer should make that judgement reviewable, not
  silent.

```
Co-Authored-By: Claude Opus 4.8 (1M context) <noreply@anthropic.com>
Ruling: <id>
Draft-Provenance: commit message body by Qwen3.6-35B-A3B-OptiQ-4bit (local, via Proxenos), selected over the Opus reference — same-ballpark accuracy (stage critic 8.7 vs 9.5; Opus additionally cited the ADRs and dates this body omits). Edited: trimmed subject to <=72, straightened smart quotes.
```

The block's shape is enforced by the committed `.githooks/commit-msg` hook (activated with
the pre-push hook by `git config core.hooksPath .githooks`; `--no-verify` bypasses, which
is the operator's call, never a session's): a
`Co-Authored-By:` trailer is the first trailer line, `Draft-Provenance:` is the last line
of the message, and no `Claude-Session:` line appears anywhere. A `Ruling:` line, when the
commit rests on a ruling, sits between them.

`Co-Authored-By:` still reflects who co-authored the *code*; absence of `Draft-Provenance`
⇒ the frontier model drafted the message. This makes "a local model sufficed here" a
visible, auditable calibration signal. (Scope: message drafting only — revisited when
local *coding* models do substantive code work.)

**PR descriptions** record it the same way, under the same key so one search finds both:
a `Draft-Provenance:` line as the last line before the `🤖 Generated with` footer, naming
the model that served, where it ran, and what was kept and edited. No hook checks a PR
body, so this half rests on the `local-draft` skill:

```
Draft-Provenance: description by qwen3.8-flash-next-vllm (odin's vLLM over the mesh, via Proxenos) — kept: summary and Changes; edited: added the Testing evidence

🤖 Generated with [Claude Code](https://claude.com/claude-code)
```

## Runtime & sandbox notes

`offload.mjs` is portable ESM (Web `fetch` + `node:` builtins only), launched by the
`offload` POSIX-sh shim which prefers `bun` and falls back to `node`. So it runs fast on
the host and verbatim in a Proxenos sandbox guest (every guest image ships Bun and Node
24). Nothing injects `PROXENOS_ENDPOINT` into a sandbox: a brokered recipe injects only its
flavor's variables (`ANTHROPIC_BASE_URL` or `OPENAI_BASE_URL`), and offload reads neither.
Add `PROXENOS_ENDPOINT=http://127.0.0.1:52002` to the recipe's `extra_env` (no `/v1`:
offload appends its own paths) and the same code routes through the broker; without it,
offload dials the guest's own `127.0.0.1:8645` and fails with `cannot reach …`.
The `claude -p` reference needs the subscription, which a sandbox has only in the
`claude-code-subscription` dev sandbox (`docs/architecture/harness-recipes.md`), and
there only when the operator starts it from that session. Elsewhere use a Proxenos
alias or `none`.

## Troubleshooting

- **"cannot reach Proxenos"** — proxd isn't running, or the host listener is off. Start
  proxd and confirm `config.toml` has `http_listen`. Test: `curl -s 127.0.0.1:8645/healthz`.
- **Output contains "Thinking Process" / `<think>` noise, or the run burns the whole
  token cap and emits nothing** — you routed to a *thinking* model with thinking on.
  Add a `profile` for the model (or its alias) in `offload.models` with
  `chat_template_kwargs.enable_thinking=false` — the only switch oMLX honors; top-level
  `enable_thinking` is silently ignored — or pass it inline for one run
  (`--model 'id@chat_template_kwargs.enable_thinking=false'`). `offload which` shows
  whether a candidate gets it. The CLI strips `<think>` tags but can't strip free-text
  reasoning.
- **`[gpt-oss-120b-vllm: HTTP 404: no eligible pool …]` before the result** — expected:
  that GPU unit is stopped, and the run handed over to the next candidate.
- **`NoEligiblePool` from `route <alias>`** — the alias' model isn't discovered yet (wait
  for the ≤30 s probe) or isn't enabled. Check `proxenos-test-client pool routable`.
- **First call is slow** — the model loads on demand (~0.16 s/GB). Pin the alias targets
  in oMLX to keep them warm.
