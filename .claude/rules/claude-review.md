---
paths:
  - ".github/workflows/claude-code-review.yml"
  - "tools/review/**"
---

# On-demand Claude PR review — headlines (path-scoped)

Headlines only. Full text: the comments in
`.github/workflows/claude-code-review.yml` and
`docs/release-engineering-followups.md` § "Claude Code PR review — on demand".
The process around it (the local round, the thread lifecycle, the yield
metrics): `docs/build/review-process.md`.

- It runs ONLY on a write-access maintainer's PR comment: `/review [delta |
  <sha>..] [effort] [model]`, `/review help`. Never an automatic trigger,
  `pull_request_target`, `allowed_non_write_users` or `allowed_bots`; `review`
  is never a required check.
- The fork-head posture is three rules, each probe-proven: no build, test or
  package-manager command and NO `Bash(git …:*)` rule in `--allowedTools` (a
  git prefix admits `--output`, a file write, and `--contents`, a read past
  every deny); Read/Grep/Glob stay scoped to `./**`; hooks off, the subprocess
  env scrub on (bubblewrap is installed by the workflow, not continue-on-error).
- `tools/review/probe-permissions.py` asserts the posture against the CLI the
  pin bundles (the CLI's own command vetting is half of it and moves with the
  pin); ci.yml's `review-probe` lane runs it on every PR touching the review
  workflow, `tools/review/`, `.claude/settings.json`, `.claude/skills` or
  `.mcp.json`. No `Skill` tool: a project skill's `allowed-tools` would widen
  the session.
- Every review reads a pinned diff, `git diff <base>..<sha>` (whole PR: the
  merge base), never the live PR diff. The session never posts: it prints the
  skill's findings JSON, and the Report step (`tools/review/report.py`, fetched
  from the default branch, never run from the PR's checkout) posts every
  finding anchored inside the pinned diff as ONE review pinned to the reviewed
  sha, sanitized as the action's inline tool would, each body ending in a
  hidden `<!-- claude-review finding=<run>/<n> -->` marker; the rest are
  listed in the status comment. No session-derived text it posts (`file`
  included) can contain `<!--`, so none can forge a marker. Green means CERTIFIED coverage: the Report
  step lists the changed files itself and finds each one's `diff --git` header
  in the session's transcript, counted by PROVENANCE only — a `git diff` /
  `gh pr diff` command's own output (a chained command when it starts with a
  diff, as before, or when every segment is a diff, a header-free listing or
  a bare `echo` — the leading-diff clause goes once the workflow writes the
  per-file diffs itself; nothing from a `cd`/`pushd`/`popd` on until a call
  starts `cd <workspace> &&`, and no `git -C`, since a PR can commit a bare
  repository; a `gh pr diff` only of THIS PR by number, never `-R`/`--repo`,
  a URL or another PR, which any fork can open), or a Read of the exact
  file the CLI saved that output to — never a header in another file (a PR
  can carry fake ones), never the model's prose. Only a certified whole-PR or
  `delta` review writes the `<!-- claude-review reviewed=<sha> -->` marker
  the next `delta` reads; a `delta` with no marker reviews the whole PR and
  says so. `tools/review/test_report.py` pins the rules (ci.yml
  `agent-hooks`, unfiltered).
- The 👀 reaction happens in the review job, after the concurrency wait;
  the concurrency group lives on the review job only, so
  `/review help`, a typo or a refusal never cancels a queued review, and a
  request GitHub replaces while pending is never acknowledged.
- `show_full_output` follows `github.event.repository.private` — for new
  runs only: the full transcripts already in review-run logs must be deleted
  before the public flip (follow-ups doc, beside the scrub commit). The
  default model is a pinned ID (`vars.CLAUDE_REVIEW_MODEL` overrides) — an
  alias would move silently with the pin.
