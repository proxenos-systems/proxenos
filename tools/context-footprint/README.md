# context-footprint

Measures where Claude Code usage goes in this repo: per agent type and model,
the startup (first-turn) context, turns, input/output tokens, and an API-list
price equivalent. Use it before and after changing anything that loads into
every session: `CLAUDE.md`, `.claude/rules`, `.claude/agents`, skills.
Re-measure in a **fresh** session: a running session keeps its startup context.

```
python3 tools/context-footprint/measure.py [--days 30] [--project DIR] [--json]
python3 tools/context-footprint/measure.py --claude-md   # size + monthly startup cost
```

**Data:** reads local transcripts (`~/.claude/projects/<checkout>/`); writes nothing;
nothing leaves the machine; prints aggregates only, never content.

**Weighting.** The subscription meter's formula is undocumented, so `API-$`
applies list prices (1-h cache write ×2, cache read ×0.1 of input) as an
*indicative* weight; the plan also used a flat one (tokens × input-price ratio).

**Counting.** One API response is logged as several transcript lines sharing
`message.id`. The tool counts each message once. `--per-line` reproduces
the naive sum, which inflates input, output and turns by about 2.5×; the
2026-09 plan's first baseline was a per-line figure.

Before-table (30 d to 2026-09-16, per API message, API-$):

| Context | n | start median | turns | raw input (M) | API-$ | startup-$ |
|---|---|---|---|---|---|---|
| main (Fable 5.1 / 5, Opus 5, Sonnet 5) | 67 | 62–66k | 7,836 | 2,477 | $2,170 (68 %) | $230 |
| workflow-subagent (Fable 5.1) | 129 | 55.7k | 1,175 | 116 | $316 (10 %) | $153 |
| Explore (Opus 5) | 93 | 10.4k | 2,659 | 275 | $297 (9 %) | $22 |
| general-purpose | 51 | 44–49k | 1,449 | 183 | $222 (7 %) | $59 |
| Plan | 21 | 11–13k | 520 | 68 | $134 (4 %) | $7 |
| fork (Opus 5) | 7 | 489k | 169 | 83 | $60 (2 %) | $69 |
| **total** | 372 | | 13,844 | 3,204 | **$3,201** | **$541** |

CLAUDE.md at 39,991 B = 18.5k tokens ≈ $146/month. Cache
writes (all 1-h) are $929 of main's $2,170; rewrites of a >50k context cost
$475: $128 after >60 min idle (expiry), $348 within the TTL (compaction etc.).

## Discrimination proof (2026-09-16, fresh `claude -p` sessions, Opus 5)

First-turn input tokens:

| Context | tokens | what differs |
|---|---|---|
| main, with / without CLAUDE.md | 45,545 / 27,066 | **CLAUDE.md = 18.5k** |
| general-purpose subagent | 38,548 | built-in |
| `cf-full` (custom, all tools) | 38,125 | general-purpose − 0.4k |
| `cf-omit` (`omitClaudeMd`) | 14,214 | −23.9k: CLAUDE.md + ~5.4k (memory, git status) |
| `cf-narrow` (`omitClaudeMd`, `tools: Read`) | 2,594 | tool definitions ≈ 11.6k |
| Explore (project override, Sonnet 5) | 6,939 | — |

- **E2:** the project `.claude/agents/Explore.md` replaces the built-in: the
  listing shows one `Explore` with the project's tool list; the model was `claude-sonnet-5`.
- **E1:** path rules fire for subagents. Two `path_glob_match` events for
  `.claude/rules/app-frontend.md`, both triggered by `app/package.json` reads
  made only by subagents (Explore and general-purpose); the rule text appears
  in both subagent transcripts and in none of the other four.
