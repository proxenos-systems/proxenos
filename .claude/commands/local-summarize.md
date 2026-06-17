---
description: Summarize a file/path on a local model (via Proxenos), keeping it out of context.
argument-hint: <path> [--long]
---
Summarize `$ARGUMENTS` using the LOCAL model — do not read the file into your own
context first.

Run: `tools/offload/offload run --task summarize --model local/digest --input <path>`
(substitute the path from `$ARGUMENTS`). If the input is very large, or I passed
`--long`, use `--model local/digest-long` instead.

Show me the summary. If it errors with "cannot reach Proxenos", remind me to start proxd
with the host listener on.
