---
name: draft-pr
description: Draft a PR description from HEAD vs a base branch, on a local/fleet model (for review).
argument-hint: [base-branch (default main)]
disable-model-invocation: true
---
Draft a pull-request description for HEAD vs the base branch supplied with this
invocation (default `main`) using the offload models, then show it to me for
review. Do NOT open a PR.

Run this pipeline (substitute `<base>` with the base branch; the diff goes straight to
the model — keep it out of your context):

```
tools/offload/git-context <base> | tools/offload/offload run --task draft-pr --input -
```

Which model drafts comes from `tools/offload/offload.models`. Show me the draft verbatim.
