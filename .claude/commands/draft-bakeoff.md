---
description: Side-by-side draft comparison across local models + a Claude reference (calibration).
argument-hint: [task: draft-commit (default) | summarize]
---
Run a side-by-side bake-off for the currently staged diff so I can calibrate the local
models against Claude. Task: `$ARGUMENTS` (default `draft-commit`).

Run this pipeline (it sends the diff to each local model AND a Claude reference via my
subscription, via `claude -p`):

```
{ git log -n 6 --no-merges --format='=== %s%n%b'; printf '\n--- STAGED DIFF ---\n'; git diff --staged; } | tools/offload/offload bakeoff --task draft-commit --models Qwen3-30B-A3B-Instruct-2507-8bit,Llama-3.3-70B-Instruct-4bit --reference claude-cli --input -
```

(Substitute the task if I named one other than `draft-commit`.) Show me the full
side-by-side output verbatim, including the per-model style-lint, so I can judge how
close the local drafts are to the Claude reference.
