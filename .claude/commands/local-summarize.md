---
description: Summarize a file/path on a local/fleet model (via Proxenos), keeping it out of context.
argument-hint: <path> [--long]
---
Summarize `$ARGUMENTS` using the offload models — do not read the file into your own
context first.

Run: `tools/offload/offload run --task summarize --input <path>` (substitute the path
from `$ARGUMENTS`). If the input is very large, or I passed `--long`, add
`--variant long` (the long-context line in `tools/offload/offload.models`).

Show me the summary. If it errors with "cannot reach Proxenos", remind me to start proxd
with the host listener on.
