# context-footprint

Measures where Claude Code usage goes in this repo: per agent type and model,
the startup (first-turn) context, turns, input/output tokens, and an API-list
price equivalent. Use it before and after changing anything that loads into
every session: `CLAUDE.md`, `.claude/rules`, `.claude/agents`, skills.
Re-measure in a **fresh** session: a running session keeps its startup context.

```
python3 tools/context-footprint/measure.py [--days 30] [--project DIR] [--json]
python3 tools/context-footprint/measure.py --claude-md   # size + monthly startup cost
python3 tools/context-footprint/measure.py --claude-md --since <ref>   # + bytes per section then/now
```

**Data:** reads local transcripts; writes nothing; nothing leaves the machine;
prints aggregate usage and diagnostics, never prompts or message content. The default
project directory derives from the primary Git checkout even in a worktree or
subdirectory. Use `--project` to select a separate worktree's transcript store.
`--claude-md` sizes the current worktree's file. `--since <ref>` adds, per `##` and
`###` section, its bytes at `<ref>` (`git show <ref>:CLAUDE.md`), now, and the
difference; each heading owns its lines up to the next one (a `##` line inside a
```` ``` ```` or `~~~` fence is not a heading, a fence closes only on its own character at
least as long as the opener, and lines split at LF only), so the rows sum to the
file in LF form (both sides count LF line endings, on every checkout; the headline size
stays the file's bytes on disk, so on a CRLF checkout it exceeds the TOTAL row). Repeated headings
are paired by their order of occurrence (the `[2]` suffix shows the pairing). A report
with no budget: besides the usage errors every mode shares (a bad argument, `--days` or
`--until`, no transcript directory, no dated usage in the window), it refuses a `<ref>`
that is empty or starts with `-`, and exits non-zero only when it cannot read CLAUDE.md at
the ref (git's `fatal:` or `error:` line is shown) or now, or either side is not UTF-8.

**Window:** `--days` counts response timestamps, not file modification times.
`--until 2026-09-16T19:49:25Z` pins an exclusive cutoff; the lower boundary is
inclusive. Original first-turn context is retained for sessions crossing the
boundary. Missing timestamps are excluded and reported, not guessed.
Deduplication runs before the window filter: `--until` pins which responses
count, not which copy of their usage wins (a same-id copy logged after the
cutoff still supplies the usage). An immutable baseline is a saved `--json`.

**Weighting:** indicative standard API-list prices, not subscription billing.
Five-minute writes cost 1.25× input; one-hour writes cost 2×. Cache reads cost
0.1× input except Opus 5.5 and Sonnet 5.5 (0.05×) and Fable 5.1 and 5.2
(0.025×); Fable 5 still uses 0.1×.
[Price source, checked 2026-12-02](https://platform.claude.com/docs/en/about-claude/pricing).
Unknown prices contribute zero to explicitly **incomplete** totals. Missing or
inconsistent cache-duration metadata falls back to one-hour writes with a diagnostic.
JSON includes `incomplete`, `unknown_models`, and diagnostic counts in both modes.
`incomplete` means missing or invalid metadata or prices, not "free of modelling
assumptions": the startup model's assumed one-hour write (below) never sets it.

**Counting:** one API response can span several lines sharing `message.id`.
The latest usage wins across the selected project, with the earliest occurrence
owning the response and its timestamp (ties use sorted file/line order). Synthetic
responses are excluded; no-ID records remain independent. Valid usage without a
subagent sidecar is retained as `unknown`, marking projections incomplete.
`--per-line` disables deduplication for diagnosis; other corrections still apply,
so it is not a reproduction of the old instrument. Model rows use each response's
model; one mixed-model transcript can appear in several rows, but totals count it once.

**Startup model:** one initial write, using its observed duration mix, then reads
at each response's model price. A first response with no cache write assumes a
one-hour write. This excludes expiry/compaction rewrites and is not an allocation
of the actual bill. The marginal monthly rate sums each response's per-token weight,
independent of its context size, then scales the window to 30 days. CLAUDE.md's
context list is an explicit loading assumption; it does not establish MEMORY.md coverage.

Checks: `python3 -m unittest discover -s tools/context-footprint -p 'test_*.py'`
(also run by `node tools/tracker/tracker.mjs lint`, hence by CI).

The original tables below used the superseded instrument. Their dollar figures
are historical observations, not corrected estimates; see the review snapshot below.

## Historical before-table — superseded instrument

Original 30-day report to 2026-09-16; retained for provenance, not current cost decisions:

| Context | n | start median | turns | raw input (M) | API-$ | startup-$ |
|---|---|---|---|---|---|---|
| main (Fable 5.1 / 5, Opus 5, Sonnet 5) | 67 | 62–66k | 7,836 | 2,477 | $2,170 (68 %) | $230 |
| workflow-subagent (Fable 5.1) | 129 | 55.7k | 1,175 | 116 | $316 (10 %) | $153 |
| Explore (Opus 5) | 93 | 10.4k | 2,659 | 275 | $297 (9 %) | $22 |
| general-purpose | 51 | 44–49k | 1,449 | 183 | $222 (7 %) | $59 |
| Plan | 21 | 11–13k | 520 | 68 | $134 (4 %) | $7 |
| fork (Opus 5) | 7 | 489k | 169 | 83 | $60 (2 %) | $69 |
| **reported total** | 372 | | 13,844 | 3,204 | **$3,201** | **$541** |
| **sum of displayed rows** | 368 | | 13,808 | 3,202 | **$3,199** | **$540** |

The displayed rows omit 4 transcripts and 36 turns from the reported total;
that difference cannot be rounding. The original cohort was not frozen, so its
omitted context cannot be established from this table. Rounded row dollars and
millions need not sum to the independently rounded total. Percentages reproduce
against $3,201: 67.79%, 9.87%, 9.28%, 6.94%, 4.19%, 1.87%.

The old report assigned 39,991 B / 18.5k tokens about $146/month and described
all cache writes as one-hour ($929 for main; $475 of >50k rewrites, split as
$128 expired / $348 within TTL). These are **superseded**, not independently
verified billing figures: the records contain both five-minute and one-hour
writes. The rounded rewrite components sum to $476; the unrounded historical
inputs were not retained. See the corrected, dated snapshot below.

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

At the S2 measurement, CLAUDE.md was 21,144 B / 371 lines (from 39,991 B);
eight subtree H3 sections moved into five files under `.claude/rules/` (path-scoped, loaded only when a matching file is read).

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
| main | 45,545 | 36,785 | −8,760 | −8,709 (18,847 B × 18,479 / 39,991) |
| general-purpose | 38,548 | 28,491 | −10,057 | −8,709 ± 15 % |
| Explore (built-in, Opus 5) | 10.4k median | 11,329 | — | 0 (omits CLAUDE.md) |

- The byte reduction is 18,847 B. The rounded 0.462 ratio gives 8,707 tokens;
  the instrument's exact empirical ratio gives 8,708.80, rounded to 8,709.
- general-purpose dropped 10,057 tokens, **15.48%** more than the expected
  8,709. It falls outside the ±15% band (7,402.65–10,015.35) by 41.65 tokens.
  The aggregate decreased, but this comparison alone cannot establish that
  no other context grew; the earlier interpretation overstated the evidence.
- Explore does not load CLAUDE.md. 11,329 is inside the range of the 138
  earlier Opus Explore first turns (4.4k–11.5k, median 10.3k); the brief and
  tool list set it, not S2.

Historical before/after report (the dollar row used the superseded instrument
and is not a same-rate comparison):

| | before | after |
|---|---|---|
| CLAUDE.md tokens | 18.5k | 9.8k |
| CLAUDE.md $/month (startup, all contexts that load it) | $146 | $80 |
| main first turn | 45.5k | 36.8k |
| general-purpose first turn | 38.5k | 28.5k |

The historical $146 → $80 and ~$66 saving are withdrawn as a controlled
comparison: at $8.21/1k, the measured sizes imply $151.71 → $80.21, a $71.50
difference. The following projections use the corrected snapshot or explicitly
state their unverified assumptions.

| Lever | saving | measurement |
|---|---|---|
| CLAUDE.md path rules + compression (S2) | ≈ $72.25/month under the corrected model | 18,847 B × 18,479 / 39,991 × $8.2958/1k; same rate on both sizes; incomplete metadata caveat below |
| Explore model (D3) | $0: stays on Opus | [`replay-2026-09.md`](replay-2026-09.md); cheaper arms made wrong claims in the original judgment |
| Explore project override | not taken; conditional first-write arithmetic only: $3.26 at one hour, $2.03 at five minutes | assumed 3.5k tokens × 93 runs × $10/$6.25 per MTok; the 6,939-token probe used Sonnet, so no same-model Opus saving was measured; excludes later reads |
| `CLAUDE_CODE_SUBAGENT_MODEL=opus` for Fable sessions' workflows | ≈ $68.13/month with identical token usage | corrected workflow $213.95 → $145.83; Opus halves input/write/output prices, but doubles Fable 5.1's read price; no claim that model substitution preserves usage |
| MEMORY.md index trim (applied 2026-09-16: one line per memory, ≤60-char labels) | measured: loads in main, general-purpose and workflow agents (not Explore); 16,628 → 11,256 B, ≈2,280 tokens per loading context ≈ $19/month (main $5.08 + general-purpose $1.49 + workflow $1.88 per 1k startup tokens per month, 30-d window to 2026-09-16) | four `claude -p` arms in the real checkout (no index / live / grouped / one-line, 2 reps, spread 0; grouped measured 2,446, one-line 2,318 before relabels); 20-prompt recall check below; the old $21 assumed 2.6k × $8.21/1k across every context |
| Feedback-memory structuralize (2026-09-16; S2 = `git-destructive-guard.py`, `running-script-guard.py`, `.githooks/commit-msg` deny at the point of action; S3 = the memories they and CLAUDE.md now enforce moved to `archive/`, MEMORY.md's Archive block collapsed to one pointer) | measured: −724 first-turn input tokens in main (27,993 → 27,269; MEMORY.md 11,410 → 9,833 B) | `claude -p --model opus` trivial prompt, 2 reps per arm, spread 0, auto-memory redirected per arm as in the coverage check above; recall on prompts 02 (trailers, relabelled live) + 10 (`--lib`, archived), 3 reps × 2 arms, blind Opus judge: no miss (02 open 3/3 + apply 2/3 in both arms, the same `/model`-check nit each time; 10 open 0/3 + apply 3/3 in both — CLAUDE.md answers it); inventory: 3 enforced today · 4 verbatim in CLAUDE.md · 3 guarded · 1 contradicted · 56 stay |

## MEMORY.md coverage — 2026-09-16

The MEMORY.md line above was measured with a settings redirect, not a probe
clone: fresh `claude -p --model opus` sessions in the real checkout on a clean
tree, one arm per index variant via `--settings '{"autoMemoryDirectory": …}'`
(a store copy with the variant index) and a no-index arm via
`CLAUDE_CODE_DISABLE_AUTO_MEMORY=1`. Each arm's index carries a sentinel line
naming a probe word, and the session, its general-purpose, Explore and
single-agent Workflow subagents are asked for that word; a context that loads
the index says the word, one that does not says NONE, and the first-turn token
delta against the no-index arm agrees with the sentinel in every cell. Result on
Claude Code 2.1.274: main, general-purpose and workflow agents load it; Explore
does not; `fork` is not offered under `-p` and inherits the parent's context by
construction. The published memory docs state main and fork only, so the
"contexts that load it" set is measured here, not assumed. The no-index → live
index delta in main is 7,887 tokens for a 16.7 KB index. Two of the arm-b
subagent reps carried two extra tool definitions (+1,267 tokens); the
comparison uses the tool-set-matched reps. The eleven probe sessions sit inside
the 30-day window that supplied the rates.

**Recall check before applying (2026-09-16).** Twenty scenario prompts, each
targeting one memory without naming it (fifteen feedback rules, two platform
traps, three archive entries), ran as fresh plan-only `claude -p --model opus`
sessions with read-only tools against the live index and the one-line index,
two reps each; a blind Opus judge with auto-memory disabled scored whether each
answer applied the memory's rule, answers shuffled per pair. The one-line index
opened the expected memory file at least as often as the live index on every
prompt: a short label sends the session to the file, where a long hook let it
answer from the index and miss details on two prompts. Three prompts scored one
rep lower on the one-line index; lengthening those three labels recovered one,
a third rep tied one, and the last stayed one rep behind with its failing
answer having performed the rule's check before offering to skip it. Judge
variance measured at one flip in six re-judged identical answers, so that gap
was accepted and the memory itself rewritten to a shorter imperative form. Ninety
recall and forty-eight judge sessions; aggregates only are kept.

## Corrected review snapshot — 2026-09-16

Source: [`review-2026-09.json`](review-2026-09.json), aggregates only, measured
from the primary checkout's store with `--days 30 --until 2026-09-16T19:49:25Z`.
This is a new response-timestamp cohort, **not** a reconstruction of the old
file-mtime cohort. Prices and startup rates are **incomplete estimates**: two
Opus 4.8 records lack part of the cache-duration split, and three have splits
inconsistent with their reported write total. The instrument uses the reported
total with a flagged one-hour fallback. No unknown model prices remain.

| Context | transcripts | turns | raw input (M) | API-$ | modeled startup-$ | $/1k/month |
|---|---|---|---|---|---|---|
| main | 69 | 7,674 | 2361.500 | $2,496.16 | $320.44 | $4.92705 |
| workflow-subagent | 124 | 1,162 | 116.013 | $213.95 | $100.96 | $1.81050 |
| Explore | 92 | 2,643 | 274.531 | $251.32 | $19.30 | $1.83950 |
| general-purpose | 60 | 1,599 | 197.960 | $230.35 | $65.87 | $1.42375 |
| Plan | 21 | 520 | 67.682 | $119.03 | $6.76 | $0.52750 |
| fork | 7 | 162 | 79.770 | $55.01 | $57.45 | $0.13450 |
| claude-code-guide | 5 | 45 | 2.468 | $0.67 | $0.34 | $0.01025 |
| **total** | **378** | **13,805** | **3099.925** | **$3,366.49** | **$571.13** | — |

Unrounded rows sum to the total; independently rounded columns may differ.
The rate for the four assumed CLAUDE.md-loading contexts is $8.2958/1k/month:
main + workflow-subagent + general-purpose + fork. Applied uniformly:

| Guide version | bytes | estimated tokens | modeled $/month |
|---|---|---|---|
| main baseline | 39,991 | 18,479 | $153.30 |
| S2 experiment | 21,144 | 9,770 | $81.05 |
| after convention restoration in this review | 21,334 | 9,858 | $81.78 |

These estimate startup-only costs. Path-scoped rules can load later, so the
startup reduction is not a measurement of net lifetime session savings.
The 0.462 estimate comes from Opus 5; applying it across models is an assumption.
The restored guide adds 190 B (~88 tokens, ~$0.73/month under this model) to S2.

## After (2026-12) — Claude Code 2.1.335, Opus 5.5

**Startup context per launch profile.** Fresh `claude -p` sessions, prompt `Reply with the one word: ok`,
the first model call's input + cache creation + cache read; two runs per arm in the table, identical in
every pair (A0 and A1 also ran an earlier pair; one of those A0 runs was 40 tokens higher).

| Launch | First-turn tokens | vs connectors off |
|---|---|---|
| default (claude.ai connectors attach) | 63,952 | +17,450 |
| `ENABLE_CLAUDEAI_MCP_SERVERS=false --strict-mcp-config --mcp-config .mcp.json` | 46,502 | 0 |
| + `--disallowedTools "Workflow,ScheduleWakeup,ReportFindings"` | 41,862 | −4,640 |
| + `--settings '{"skillListingMaxDescChars": 120}'` (both: builder profile) | 36,599 | −9,903 |
| + `--disallowedTools "Workflow,ScheduleWakeup,ReportFindings,Skill"` (coordination profile) | 33,894 | −12,608 |

- `-p` loads fewer tools than an interactive session. Read with `/context` after two turns in an
  interactive session, the total was 91.6k with connectors on and 45.4k with connectors off and
  `Workflow,ScheduleWakeup,ReportFindings,SendFeedback,Artifact,mcp__claude-artifacts__*` denied.
- Traps: denying `Skill` alone grows `Workflow`'s definition (net −1,682); with the
  `claude-artifacts` server denied and `Artifact` not, the built-in `Artifact` tool loads in its place
  (59,640 B against the server's 36,228 B of definitions), so the expected saving does not appear.
  Deny each pair together.
- A typed skill (`/flush-state`, `/flushcompact`) still runs with `Skill` denied.

**Fable 5.2 priced.** Before the 2026-12-02 price row (source checked 2026-12-02), `--days 30`
listed `claude-fable-5-2` as an unknown model priced at zero; after it, no model is unknown and the
total's incomplete flag comes from cache-duration metadata only. Main sessions' marginal rate moved
from $15.91 to $20.55 per month per 1k startup tokens (API-list equivalents, not a bill).

**CLAUDE.md growth.** `--claude-md --since f4cec056840b4bfa2937e6e9b6fb960e78648fa5` (the S2 restore,
2026-09-16): 21,144 → 29,107 B; Sandboxing +2,850, Workflow conventions +2,482, Audit & identity
+751, Status +525.

**Flush.** Before: 43 flushes by the two coordination roles took 2-8 model calls (median 4) and 37-258
s each. Of their state blocks, about 66% and 78% is hand-written, so a gather script can take over at
most about a third of the block output. With the gather-first skill text as commit 030bb7a0 has it
(before review reworded its steps 2 and 3), one test flush took 4 calls and 20 s: the three-call target
was not met, and a test block is too small to measure output against. After that compact the harness
re-attached the block the flush read last; the compact's summary alone did not carry the open question
or the unhandled message.
