---
name: local-draft
description: Draft a git commit message or pull-request description on a LOCAL model (via Proxenos → oMLX) for the user to review. Use when about to commit or open a PR and a first draft from the diff would help. The diff is piped straight to the local model (not your context). Always returns a draft for review — never commits.
---

# local-draft

Offload commit/PR drafting to a local model through Proxenos. The diff goes straight
to the model, not your context; you get back a draft to show the user.

## Commit message (from the staged diff)

```
tools/offload/git-context | tools/offload/offload run --task draft-commit --model 'local/draft@chat_template_kwargs.enable_thinking=false' --input -
```

`git-context` emits two labeled sections — recent commits as STYLE EXAMPLES (format only)
and the staged diff as THE CHANGE TO DESCRIBE — so the model doesn't conflate the few-shot
with the change. If the staged diff is empty, tell the user to stage changes first.

## PR description (from a base branch, default `main`)

```
tools/offload/git-context main | tools/offload/offload run --task draft-pr --model 'local/draft@chat_template_kwargs.enable_thinking=false' --input -
```

## Rules

- Show the draft **verbatim** for review. NEVER run `git commit` / `gh pr create` yourself.
- `local/draft` → Qwen3.8-27B-bf16, a THINKING model: keep the
  `@chat_template_kwargs.enable_thinking=false` annotation on the model arg exactly as
  written above — without it the model burns the whole token cap on chain-of-thought
  and emits no draft.
- No open local model matches Claude's writing — for a side-by-side calibration against
  Claude, use `/draft-critic`.

## Provenance (honest attribution)

Drafts come back **trailer-free** (the templates forbid trailers, so a local model can't
copy the Opus `Co-Authored-By` from the few-shot and self-attribute). When the user
commits a message a LOCAL model drafted and deemed sufficient, add a `Draft-Provenance`
trailer recording the decision, e.g.:

    Draft-Provenance: commit message by Qwen3.8-27B-bf16 (local, via Proxenos), selected over the Opus reference

Name the **resolved** model (the one `offload run` prints after the `→`, e.g.
`[local/draft → Qwen3.8-27B-bf16 …]`), not the alias. `Co-Authored-By:` still
reflects who co-authored the *code*; absence of `Draft-Provenance`
⇒ the frontier model drafted the message. (When local *coding* models later do real code
work, this convention gets revisited.)
