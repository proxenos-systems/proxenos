---
name: local-summarize
description: Summarize or digest a large file, diff, log, or block of text on a LOCAL or fleet model (via Proxenos — a fleet vLLM GPU unit when one is up, else the Mac's oMLX) instead of spending main-context tokens. Use when asked to summarize/condense something sizable, or when you need the gist of a large file you don't need verbatim. The source is piped straight to the model and never enters your context.
argument-hint: <path> [--long]
---

# local-summarize

Offload summarization to a local or fleet model through Proxenos, so the source never
enters your context and costs no main-model tokens. Dogfoods the endpoint → routing →
mesh / oMLX path.

## How

Pipe the content straight to the CLI — do **not** read the file into your own context
first (that defeats the purpose). The command prints only the summary (stats and any
fallback notes go to stderr).

- A file: `tools/offload/offload run --task summarize --input <path>`
- A very long input (≥ ~100k chars), or an explicit `--long` argument: add
  `--variant long` (the long-context line).
- Assembled/piped content: `… | tools/offload/offload run --task summarize --input -`

Then show the user the summary.

## Notes

- `tools/offload/offload.models` picks the model — never pass one from here. The
  `summarize` line prefers a fleet GPU unit and falls back to the local `local/digest`
  alias; an input too long for a GPU unit's context hands over to the next candidate on
  its own. `offload which --task summarize` shows the order.
- Needs proxd running with the host listener on (default `http://127.0.0.1:8645`;
  override via `PROXENOS_ENDPOINT`). On "cannot reach Proxenos", tell the user to start proxd.
- These models are weaker than Claude — treat the result as a digest, not authoritative.
  For correctness-critical reading, do it yourself.
