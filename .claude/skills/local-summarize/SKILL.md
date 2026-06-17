---
name: local-summarize
description: Summarize or digest a large file, diff, log, or block of text on a LOCAL model (via Proxenos → oMLX) instead of spending main-context tokens. Use when asked to summarize/condense something sizable, or when you need the gist of a large file you don't need verbatim. The source is piped straight to the local model and never enters your context.
---

# local-summarize

Offload summarization to a local model through Proxenos, so the source never enters
your context and costs no main-model tokens. Dogfoods the v1.0 endpoint → routing →
oMLX path.

## How

Pipe the content straight to the CLI — do **not** read the file into your own context
first (that defeats the purpose). The command prints only the summary (stats go to
stderr).

- A file: `tools/offload/offload run --task summarize --model local/digest --input <path>`
- A very long input (≥ ~100k chars): use `--model local/digest-long` (256K context).
- Assembled/piped content: `… | tools/offload/offload run --task summarize --model local/digest --input -`

Then show the user the summary.

## Notes

- `local/digest` → Llama-3.3-70B-Instruct (most faithful). `local/digest-long` →
  Qwen3-30B-A3B-Instruct (256K, MoE-fast). Both are non-thinking instruct models.
- Needs proxd running with the host listener on (default `http://127.0.0.1:8645`;
  override via `PROXENOS_ENDPOINT`). On "cannot reach Proxenos", tell the user to start proxd.
- Local models are weaker than Claude — treat the result as a digest, not authoritative.
  For correctness-critical reading, do it yourself.
