---
description: Draft a PR description from HEAD vs a base branch, on a local model (for review).
argument-hint: [base-branch (default main)]
---
Draft a pull-request description for HEAD vs the base branch `$ARGUMENTS` (if blank, use
`main`) using the LOCAL model, then show it to me for review. Do NOT open a PR.

Run this pipeline (substitute `<base>` with the base branch; the diff goes straight to
the local model — keep it out of your context):

```
{ git log -n 8 --no-merges --format='=== %s%n%b' <base>..HEAD; printf '\n--- DIFF vs <base> ---\n'; git diff <base>...HEAD; } | tools/offload/offload run --task draft-pr --model local/draft --input -
```

Show me the draft verbatim.
