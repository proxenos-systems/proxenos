# future/0117 — a scoped verifier agent and a local Explore offload

> **Status:** Open
> **Kind:** deferred-refinement
> **Blocking:** Not blocking. The 2026-09 context-footprint work measured
> two roster levers and took neither: a read-only project verifier agent
> (no trigger has fired) and a `local-explore` offload skill (the local arm
> did not pass the Explore replay). Both have a trigger below.
> **Related:** [`tools/context-footprint/README.md`](../../tools/context-footprint/README.md),
> [`tools/context-footprint/replay-2026-09.md`](../../tools/context-footprint/replay-2026-09.md),
> `tools/offload/README.md`

## (a) A narrowed read-only verifier agent

A `.claude/agents/verifier.md` would look like this: `tools: Bash, Glob,
Grep, Read`, `omitClaudeMd: true`, `model: opus`. Its body: it verifies a
finding against the tree, the brief carries the invariant headlines it
checks, it cites `path:line`, and it never edits. The measured saving per run
is the startup gap between a general-purpose agent (28.5k first-turn tokens
after S2) and an `omitClaudeMd` agent with a narrow tool list (the S1 probe
`cf-narrow`: 2.6k with `tools: Read`, 14.2k with all tools).

It is not added now for two reasons:
- Nothing shows that a workflow `agent()` call can target a project agent.
  S1 observed only that `CLAUDE_CODE_SUBAGENT_MODEL` reaches workflow agents.
- No context line is large enough to justify it. The largest subagent
  line, the Fable workflow row at $316/month, already has a per-launch
  lever (`CLAUDE_CODE_SUBAGENT_MODEL=opus`).

**Trigger:** `tools/context-footprint/measure.py` shows a general-purpose or
workflow line above **$200/month** that a narrowed read-only agent could
serve, and a workflow (or the parent) can be shown to launch a project agent.

## (b) A `local-explore` offload skill

The planned design runs Explore-shaped retrieval briefs on the fleet's
local model: the Pi broker recipe, `qwen3.6-35b-a3b-vllm`, the checkout as a
read-only workspace, and the JSON-mode final message returned to the parent.
It would be a skill, never an agent.

**Finding (gate E3, 2026-09-16): the qwen arm did not pass.** Over 8 real
briefs it made 34 wrong claims and 113 wrong anchors, against 0 and 7 for
Opus 5. Its usefulness score was 2.1/5 and its mean latency 730 s, against
193 s for Opus. One brief alone had 38 fabricated anchors, and six "does not
exist" claims named things that exist. The latency comes from a **0 % vLLM
prefix-cache hit rate**: every agent turn re-prefills the whole
conversation. KV capacity is not the limit (peak ~43 % after odin's unit
was raised to `--max-model-len 262144`). Details:
[`replay-2026-09.md`](../../tools/context-footprint/replay-2026-09.md).

**Trigger for a retry:**
- A local model passes the same eight-brief replay: no wrong claims that
  Opus avoids, and recall within 10 % of Opus.
- Prefix caching works on the serving unit, with a non-zero hit rate over
  a multi-turn agent run.

Only then is the skill designed: the launch, the read-only workspace, and an
"offload" row in the instrument built from the skill's stderr stats.
