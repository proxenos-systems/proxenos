# future/0025 — Customize the code-review plugin: substantive summary + tunable confidence bar

> **Status:** Resolved
> **Kind:** deferred-refinement
> **Resolved:** on-demand review, #533 + #536 (2026-10-07) — superseded: the
> review moved off the plugin to Claude Code's built-in `/code-review`; every
> request's status comment carries the session's own summary (what changed,
> what it was checked against, what it found), and `/review <effort>` is the
> recall dial (`low` → `max`). Seen on #533 (runs 37716496638, 37722083275).
> **Blocking:** Not blocking; the stock auto-review posts (0.8.2 fix, validated
> on #35). Enhancement — a substantive review comment (surface the discarded
> step-3 summary + a "checked against" line) and an optionally
> lower/retargeted confidence bar. In-repo plugin fork recommended; owner
> intends, not immediate.
> **Note:** Deferred — wanted, not immediate (per owner, 2026-06-17). This note
> records the root facts and the implementation options so a future session
> does not re-derive them. Tooling / developer-experience; not a correctness or
> security item. The stock automatic PR review *works and posts* as of
> v1.0/0.8.2-era (PR #34 fix, validated on PR #35, 2026-06-17 — see
> `docs/release-engineering-followups.md` and the `claude-pr-review-wiring`
> notes). This is an enhancement on top.

## Motivation

Two things about the stock `code-review@claude-code-plugins` behaviour are
unsatisfying:

1. **The output is too terse for the work done.** A clean PR gets exactly:
   `## Code review / No issues found. Checked for bugs and CLAUDE.md compliance.`
   — after a ~26-turn, ~$5.5 review that read the whole diff, the CLAUDE.md
   files, and ran four cross-validating agents. It feels wasteful not to surface
   *what* was reviewed and *what* it was checked against.
2. **The confidence bar is fixed and high.** The plugin deliberately only
   surfaces near-certain issues. The owner would like to optionally retarget it
   — e.g. include ~"75-grade" findings, or weight the Proxenos normative
   invariants more heavily — accepting a bit more recall for a bit more noise.

## Why it's baked in (the constraint)

Both are hard-coded in the plugin's command prompt
(`anthropics/claude-code` → `plugins/code-review/commands/code-review.md`), **not**
configurable via the action:

- **The no-issues text is prescribed.** Step 7: "If `--comment` IS provided and
  NO issues were found, post a summary comment…"; the Notes section gives the
  exact format to post. The command opens with "follow these steps precisely,"
  so appending a "post a richer summary" instruction to the action `prompt:` is
  *low-confidence* — the prescribed format will likely win.
- **The bar is qualitative, with no flag.** There is **no `--threshold`
  argument** (the command parses only `--comment` + the PR ref). The "80
  confidence" figure lives in the plugin's `README.md` as description; the
  operative logic is step 4 ("only flag HIGH SIGNAL issues; if not certain,
  don't flag") + step 5 validation subagents + step 6 "filter out unvalidated."
- **The summary already exists, unused.** Step 3 launches a sonnet agent to
  summarize the changes — but that summary is used only as *context* for the
  review agents and is never posted. A fork can simply surface it.

## Options (cheapest → most control)

1. **Prompt-append (cheap, low confidence).** Add e.g. `…--comment\n\nAlways
   include a 2–3 sentence summary of what changed and what you checked, even when
   no issues are found.` The *outer* agent does the posting and sees this text,
   so it has some chance — but "follow these steps precisely" + the prescribed
   format likely override it. One ~$5.5 run to confirm either way.
2. **Fork / vendor the plugin (recommended).** Keeps the 4-agent
   cross-validation (the main false-positive suppressor). Cleanest form is
   **in-repo**: vendor an edited `code-review` plugin under the repo with a
   `.claude-plugin/marketplace.json`, then set `plugin_marketplaces:` to the
   proxenos git URL and `plugins: code-review@<marketplace-name>` in
   `.github/workflows/claude-code-review.yml`. Edits: step 7 to post the step-3
   change summary + a "checked against: <CLAUDE.md invariants>" line; optionally
   relax step 4's bar. Cost: tracking upstream changes; record the vendored
   content's provenance/license.
3. **Custom prompt (max control, drop the plugin).** Full control of output
   format and bar; you lose the parallel cross-validation unless you rebuild it.
   Must post via `gh pr comment` / `mcp__github_inline_comment__create_inline_comment`
   **explicitly** — do not rely on the action's result-capture (the #1087 trap).

For this repo, **#2 (in-repo fork)** is the best fit: minimal change, keeps the
good machinery, and CLAUDE.md already drives the compliance agents. A lighter
parallel lever for recall — independent of any fork — is to make CLAUDE.md rules
more granular and quotable (the compliance agents check against them, so more
explicit rules → more high-confidence findings without lowering the global bar).

## Gotchas to carry into the implementation session

- **The allow-list must stay in sync.** `claude_args: --allowedTools`
  **replaces** the toolset, so the workflow must grant exactly what the forked
  command uses (today: `Bash(gh:*)`, `Bash(git:*)`,
  `mcp__github_inline_comment__create_inline_comment`, + the orchestration
  tools). Adding a tool to the forked command means adding it here too.
- **#1087 is still OPEN** (the action's result-capture returns empty on a
  `TodoWrite` final turn). Any approach must post via the plugin's own
  `--comment` path, not the action result.
- **Cost is ~$5.5/run, flat** (the 4-agent opus fan-out dominates, not diff
  size). Each test iteration is a real spend — currently Max-plan headroom, not
  API rates. Stage changes so only one validation run is needed.
- **Re-reviews self-skip.** Step 1 stops if the bot already commented on the PR,
  so iterating on the *same* PR won't re-review unless its prior comment is
  deleted. Use a fresh PR (with a real seeded ≥-confidence issue) per test.
- **Tie-in:** a validation run is also the moment to **enumerate + zero the 14
  residual non-comment tool denials** and **prove the inline-comment path**
  (both still unverified from the 0.8.2-era fix — add `show_full_output` for that
  single run, then remove it; it leaks all messages to public logs).

## References

- Fix that made it post: `.github/workflows/claude-code-review.yml` (the
  `--comment` + full `--allowedTools` allow-list + `issues: write` change);
  `docs/release-engineering-followups.md` (the "Claude Code PR-review Action"
  bullet); the `claude-pr-review-wiring` project memory.
- Plugin source: `anthropics/claude-code` → `plugins/code-review/`
  (`commands/code-review.md`, `README.md`, `.claude-plugin/plugin.json`).
- Upstream: `anthropics/claude-code-action#1087` (empty result-capture).

## Resolution (2026-10-07)

Neither option was taken: the plugin is all-rights-reserved, so it could not
be forked into this repository (option 2), and the built-in `/code-review`
made a custom prompt (option 3) unnecessary. `.github/workflows/claude-code-review.yml`
now runs the built-in skill on a maintainer's `/review [delta] [effort]
[model]`; its Report step posts one status comment per request with the
session's final summary, which is the substantive summary this item asked
for, and the effort level replaces a tunable confidence bar.

