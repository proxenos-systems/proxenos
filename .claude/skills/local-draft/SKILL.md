---
name: local-draft
description: Draft a git commit message or pull-request description on a LOCAL or fleet model (via Proxenos — a fleet vLLM GPU unit when one is up, else the Mac's oMLX) for the user to review. Use when about to commit or open a PR and a first draft from the diff would help. The diff is piped straight to the model (not your context). Always returns a draft for review — never commits.
---

# local-draft

Offload commit/PR drafting to a local or fleet model through Proxenos. The diff goes
straight to the model, not your context; you get back a draft to show the user.

## Commit message (from the staged diff)

```
tools/offload/git-context | tools/offload/offload run --task draft-commit --input -
```

`git-context` emits two labeled sections — recent commits as STYLE EXAMPLES (format only)
and the staged diff as THE CHANGE TO DESCRIBE — so the model doesn't conflate the few-shot
with the change. If the staged diff is empty, tell the user to stage changes first.

## PR description (from a base branch, default `main`)

```
tools/offload/git-context main | tools/offload/offload run --task draft-pr --input -
```

## Which model drafts

`tools/offload/offload.models` decides — never pass a model name from here. Its task line
lists candidates in preference order (fleet GPU units first, the local `local/draft` alias
as the floor); a candidate that can't serve right now (unit stopped, peer unreachable,
context too long) hands over to the next, with a note on stderr. Its profiles carry each
model family's request knobs (thinking off for the Qwens, reasoning effort + budget for
gpt-oss), so a draft never burns its budget on chain-of-thought.
`tools/offload/offload which --task draft-commit` shows the order without sending anything.

## Rules

- Show the draft **verbatim** for review. The skill itself never runs `git commit` or
  `gh pr create`; committing and opening the PR follow the session's own rules.
- No open model matches Claude's writing — for a side-by-side calibration against
  Claude, use `/draft-critic`.

## Provenance (honest attribution)

Drafts come back **trailer-free** (the templates forbid trailers, so a model can't copy
the Opus `Co-Authored-By` from the few-shot and self-attribute). When the user commits a
message a local or fleet model drafted and deemed sufficient, add a `Draft-Provenance`
trailer recording the decision, naming the model that **served** — the id on the last
stderr line (`[qwen3.8-27b-vllm · … ms …]`, or the backend id after the `→` when an
alias served, e.g. `[local/draft → Qwen3.8-27B-bf16 …]`) — and where it ran:

    Draft-Provenance: commit message by qwen3.8-27b-vllm (odin's vLLM over the mesh, via Proxenos), selected over the Opus reference

**PR descriptions carry the same line.** When a PR body a local or fleet model drafted
is used, put the line as the last line before the `🤖 Generated with` footer, with the
same rules (the model that served, where it ran, what you kept and edited):

    Draft-Provenance: description by qwen3.8-flash-next-vllm (odin's vLLM over the mesh, via Proxenos) — kept: summary and Changes; edited: added the Testing evidence

`Co-Authored-By:` still reflects who co-authored the *code*; absence of `Draft-Provenance`
⇒ the frontier model drafted the message or description. (When local *coding* models
later do real code work, this convention gets revisited.)
