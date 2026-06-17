---
description: Side-by-side draft comparison across local models + a Claude reference (calibration).
argument-hint: [task: draft-commit (default) | summarize]
---
Run a side-by-side bake-off for the currently staged diff so I can calibrate the local
models against Claude. Task: `$ARGUMENTS` (default `draft-commit`).

Run this pipeline (it sends the diff to each local model AND a Claude reference via my
subscription, via `claude -p`):

```
tools/offload/git-context | tools/offload/offload bakeoff --task draft-commit --reference claude-cli --judge --input -
```

(Substitute the task if I named one other than `draft-commit`.) The models compared come
from `tools/offload/bakeoff.models` — add or remove one there, or pass `--models a,b,c`.
Show me the full side-by-side output verbatim, including the per-model style-lint and the
**frontier rating** (`--judge` has Claude rank the local candidates), so I can see which
local model won and how close it got to the Claude reference.
