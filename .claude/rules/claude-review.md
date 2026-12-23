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
- A pull request from a fork gets no review: the parse job refuses it with a
  reply before the review job starts, and the pinned action would skip it too
  (`allow_fork_prs` unset); a maintainer carries a fork's change onto a
  branch here.
- The PR-head posture is three rules, each probe-proven: no build, test or
  package-manager command and NO `Bash(git …:*)` rule in `--allowedTools` (a
  git prefix admits `--output`, a file write, and `--contents`, a read past
  every deny); Read/Grep/Glob stay scoped to `./**`; hooks off, the subprocess
  env scrub on (bubblewrap is installed by the workflow, not continue-on-error).
  The session stays in default mode: `--permission-mode default` is the last
  `claude_args` flag, because the pin's agent mode asks for auto mode, where a
  command no allow rule covers can run. Not probed (the probe runs the CLI,
  not the action): `report.py` withholds a review unless every init message
  in its record says `default`, and there is one, so a wrong mode is caught
  after the session ran, not before.
- `tools/review/probe-permissions.py` asserts the posture against the CLI the
  pin bundles (the CLI's own command vetting is half of it and moves with the
  pin); ci.yml's `review-probe` lane runs it on every PR touching the review
  workflow, `tools/review/`, `.claude/settings.json`, `.claude/skills` or
  `.mcp.json`. No `Skill` tool: a project skill's `allowed-tools` would widen
  the session.
- Instruction files are pinned to the default branch's: the action restores
  only root config paths, and an instruction file's `@path` imports load at
  startup past the Read scope (`.git/config`, `/proc/self/environ`), so a
  step before the session deletes every `CLAUDE.md`, `CLAUDE.local.md`,
  `AGENTS.md`, `REVIEW.md` (the built-in `/code-review` follows it) and
  `.claude` the PR supplies at any depth (outside `.git/`,
  links never followed) and puts back the default branch's root `AGENTS.md`
  (a regular file only; fetched into a throwaway repo, the checkout's `.git/`
  untouched), before the action's `.claude-pr/` snapshot; the root
  `CLAUDE.md`, `CLAUDE.local.md`, `AGENTS.md` and `.claude/` are the action's
  own unconditional restore after it. The probe runs that step on a planted
  fixture (P1–P4, P4 against GitHub's trees API; P6 an AGENTS.md that is a
  symlink, a tree or a gitlink refused). P5 is a tripwire on the read
  of that restore: the four action files are unchanged at the pin, by
  sha256; it proves nothing about what the restore does, and a bump re-reads
  and re-pins them. The pin step is
  the control; `report.py` is a backstop that withholds a review whose final
  message, or whose review agent's last message, holds the OAuth token
  (`REVIEW_OAUTH_TOKEN`, report.py only) or the
  job token as any 24 of its letters and digits in a row, or a
  `gh[opsur]_…`, `github_pat_…` or `sk-ant-…` shape with a body (a named
  prefix passes) — no findings posted, a "withheld" status, exit 1. A token
  chunked shorter or encoded passes it. Markdown is over-stripped on
  purpose (every `*`, `` ` ``, `~`, link destination and bracket, named
  entities decoded, invisible format characters gone; `_` removed in a
  second view and its runs collapsed in a third), so a glob that then reads
  as a shape (`` `sk-ant-oat*`-prefixed ``) is withheld: accepted
  (operator, 2026-10-28) until a GFM-renderer follow-up.
- The OAuth token is the repository secret `CLAUDE_CODE_OAUTH_TOKEN`, which the
  review job and ci.yml's `review-probe` lane share: a workflow run from any
  branch here can read it. The workflow's header says what keeps it from a
  fork's change.
- Every review reads a pinned diff, `git diff <base>..<sha>` (whole PR: the
  merge base), never the live PR diff: a step before the session writes it
  to `./.review-diffs/` (one file per changed path, parts ≤ 20 KB so one Read
  returns each whole, plus `index.txt`) with the default branch's
  `report.py --write-diffs`, after removing whatever the PR committed there,
  and the request names the directory (the skill's forked agent sees the
  request, not the appended system prompt); `--allowedTools` is unchanged,
  `Read(./**)` reaches it. The session never posts: the skill's
  review agent ends in its findings JSON, which `--forward-subagent-text` puts
  into the session's record (the CLI rewrites it as a numbered list in the
  final message), and the Report step (`tools/review/report.py`, fetched
  from the default branch, never run from the PR's checkout) takes the findings
  only from that agent's last message and posts every
  finding anchored inside the pinned diff as ONE review pinned to the reviewed
  sha, sanitized as the action's inline tool would, each body ending in a
  hidden `<!-- claude-review finding=<run>/<n> -->` marker; the rest are
  listed in the status comment. No session- or PR-derived text in a comment
  BODY it posts (a finding's `file`, the model id, an unread file's NAME) can
  contain `<!--`, so none can forge a marker; an inline comment's `path`
  field stays the raw diff path, since GitHub anchors on it, and is never a
  marker source: every marker reader (the `delta` lookup, `threads.sh`,
  `yield.sh`) takes markers only from comment bodies, and a path that
  anchors is a key of the pinned diff, where git C-quotes any control
  character. Green means a
  findings list the Report step could read, an explicit `[]` included, and
  CERTIFIED coverage (no list, a damaged entry or more than one review agent is
  red and writes no `reviewed=` marker): the Report step lists the changed
  files itself and
  credits each one by PROVENANCE only — Reads of every part of its per-file
  diff at that exact path, each line equal to what `report.py` recomputes
  (a partial cover credits nothing), or its `diff --git` header in a `git
  diff` / `gh pr diff` command's own output (a chained command only when
  every segment is a diff, a header-free listing or a bare `echo`; nothing
  from a `cd`/`pushd`/`popd` that RAN on until a call starts `cd <workspace>
  &&` — a refused one never ran — and no `git -C`, since a PR can commit a
  bare repository; a `gh pr diff` only of THIS PR by number, never
  `-R`/`--repo`, a URL or another PR, which any fork can open), or a Read of
  the exact file the CLI saved that output to — never a header in another
  file (a PR can carry fake ones), never the model's prose. The PR's
  `.gitattributes` is out of it: the writer diffs with an empty attribute
  source, and a `Binary files … differ` stanza counts only for a file that
  is binary without it. A path whose name is not valid UTF-8 never
  certifies: two such names can decode to the same text, and one file's
  diff would credit both. Only a certified whole-PR or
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
