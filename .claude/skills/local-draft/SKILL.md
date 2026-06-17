---
name: local-draft
description: Draft a git commit message or pull-request description on a LOCAL model (via Proxenos → oMLX) for the user to review. Use when about to commit or open a PR and a first draft from the diff would help. The diff is piped straight to the local model (not your context). Always returns a draft for review — never commits.
---

# local-draft

Offload commit/PR drafting to a local model through Proxenos. The diff goes straight
to the model, not your context; you get back a draft to show the user.

## Commit message (from the staged diff)

```
{ git log -n 6 --no-merges --format='=== %s%n%b'; printf '\n--- STAGED DIFF ---\n'; git diff --staged; } | tools/offload/offload run --task draft-commit --model local/draft --input -
```

The recent log gives the model the repo's commit style as few-shot; the staged diff is
what it drafts from. If the staged diff is empty, tell the user to stage changes first.

## PR description (from a base branch, default `main`)

```
{ git log -n 8 --no-merges --format='=== %s%n%b' main..HEAD; printf '\n--- DIFF ---\n'; git diff main...HEAD; } | tools/offload/offload run --task draft-pr --model local/draft --input -
```

## Rules

- Show the draft **verbatim** for review. NEVER run `git commit` / `gh pr create` yourself.
- `local/draft` → Qwen3-30B-A3B-Instruct (non-thinking, MoE-fast, strong instruction-following).
- No open local model matches Claude's writing — for a side-by-side calibration against
  Claude, use `/draft-bakeoff`.

## Provenance (honest attribution)

Drafts come back **trailer-free** (the templates forbid trailers, so a local model can't
copy the Opus `Co-Authored-By` from the few-shot and self-attribute). When the user
commits a message a LOCAL model drafted and judged sufficient, add a `Draft-Provenance`
trailer recording the decision, e.g.:

    Draft-Provenance: commit message by Qwen3-30B-A3B-Instruct-2507 (local, via Proxenos), selected over the Opus reference

`Co-Authored-By:` still reflects who co-authored the *code*; absence of `Draft-Provenance`
⇒ the frontier model drafted the message. (When local *coding* models later do real code
work, this convention gets revisited.)
