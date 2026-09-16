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

CLAUDE.md at 39,991 B ≈ 11.4k tokens ≈ $90/month (per-line: $140). Cache
writes (all 1-h) are $929 of main's $2,170; rewrites of a >50k context cost
$475: $128 after >60 min idle (expiry), $348 within the TTL (compaction etc.).
