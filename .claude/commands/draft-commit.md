---
description: Draft a commit message for the staged diff on a local model (for review).
---
Draft a commit message for the currently staged changes using the LOCAL model, then
show it to me for review. Do NOT commit.

Run this one pipeline (the diff is sent straight to the local model — keep it out of
your context):

```
{ git log -n 6 --no-merges --format='=== %s%n%b'; printf '\n--- STAGED DIFF ---\n'; git diff --staged; } | tools/offload/offload run --task draft-commit --model local/draft --input -
```

The recent log is the few-shot for this repo's commit style; the staged diff is what it
drafts from. If the staged diff is empty, tell me to stage changes first. Show the
drafted message verbatim — I'll review and commit it myself.
