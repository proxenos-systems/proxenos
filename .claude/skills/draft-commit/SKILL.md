---
name: draft-commit
description: Draft a commit message for the staged diff on a local/fleet model (for review).
disable-model-invocation: true
---
Draft a commit message for the currently staged changes using the offload models, then
show it to me for review. Do NOT commit.

Run this one pipeline (the diff is sent straight to the model — keep it out of your
context):

```
tools/offload/git-context | tools/offload/offload run --task draft-commit --input -
```

Which model drafts comes from `tools/offload/offload.models` (a fleet GPU unit when one
is up, else the local alias); stderr names the one that served, after any fallback notes.
The recent log is the few-shot for this repo's commit style; the staged diff is what it
drafts from. If the staged diff is empty, tell me to stage changes first. Show the
drafted message verbatim — I'll review and commit it myself.
