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

## After (S2) — 2026-09-16, fresh `claude -p` sessions, Opus 5

CLAUDE.md is now 21,144 B / 371 lines (was 39,991 B); five subtree H3s moved
to `.claude/rules/` (path-scoped, loaded only when a matching file is read).

`/context` at startup (its per-item figures are estimates; the first-turn
figures below are measured):

| Category | Tokens |
|---|---|
| System prompt | 2.1k |
| System tools (loaded / deferred) | 4.8k / 14k |
| MCP tools (loaded / deferred) | 0.7k / 3.7k |
| Memory files: CLAUDE.md / MEMORY.md | 8.2k / 7.1k |
| Skills (30 listed) | 4.7k |
| **Total** | **27.6k** |

First-turn input tokens, before (the discrimination-proof table above) and
after:

| Context | before | after | Δ | expected Δ |
|---|---|---|---|---|
| main | 45,545 | 36,785 | −8,760 | −8,709 (18,847 B × 0.462) |
| general-purpose | 38,548 | 28,491 | −10,057 | −8,709 ± 15 % |
| Explore (built-in, Opus 5) | 10.4k median | 11,329 | — | 0 (omits CLAUDE.md) |

- general-purpose dropped ~1.3k more than the band's centre: the check is
  that nothing regrew, and it did not.
- Explore does not load CLAUDE.md. 11,329 is inside the range of the 138
  earlier Opus Explore first turns (4.4k–11.5k, median 10.3k); the brief and
  tool list set it, not S2.

Before/after, per API message, API-list weighting (`measure.py --claude-md`
for the CLAUDE.md line):

| | before | after |
|---|---|---|
| CLAUDE.md tokens | 18.5k | 9.8k |
| CLAUDE.md $/month (startup, all contexts that load it) | $146 | $80 |
| main first turn | 45.5k | 36.8k |
| general-purpose first turn | 38.5k | 28.5k |

Projected monthly saving per lever, each with the measurement behind it:

| Lever | saving | measurement |
|---|---|---|
| CLAUDE.md path rules + compression (S2) | ≈ $66 | `measure.py --claude-md`; main −8.8k, general-purpose −10.1k above |
| Explore model (D3) | $0: stays on Opus | the replay: [`replay-2026-09.md`](replay-2026-09.md) (every cheaper arm makes wrong claims) |
| Explore project override | ≈ $3, not taken (3.5k startup tokens × 93 runs × Opus 1-h cache write) | E2 above: 6,939 vs 10.4k |
| `CLAUDE_CODE_SUBAGENT_MODEL=opus` for Fable sessions' workflows | up to ≈ $158 (half of the workflow row's $316: Opus is half Fable's price per token), per launch | the before-table's workflow row; the env-var check in `replay-2026-09.md` |
| MEMORY.md index trim (proposal, operator-applied) | ≈ $21 (16.6 KB → 11.1 KB ≈ −2.6k tokens × the CLAUDE.md line's $8.21/1k) | `/context` above (7.1k); not applied in this change |
