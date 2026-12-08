# owed/release-readiness/t9/121 — stripFences toggles on either fence marker, so a citation after a mixed fence is hidden

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Blocking:** No (the arbiter's triage, rr-text-forms-r1-triage-1).
> **Filed:** 2026-12-06 — chore/text-forms local review round 1

## The gap

`stripFences` in `tools/tracker/tracker.mjs`, which blanks fenced code before the citation check reads a
doc, flips its fenced state on any line that opens with ``` or ~~~. A ``` line inside a ~~~ fence (or the
reverse) closes the fence early, so the rest of the block is read as prose, and the fence's real closing
line then opens a new one that blanks every line after it, citations included. A line that opens with
inline code (```x``` …) opens a fence the same way. The citation check then misses the hidden citations and
reads the code lines as citations.

## Bounds

The citation check's scope only (CLAUDE.md, `.claude/rules/**`, `docs/architecture/**`, `docs/decisions/**`).
No file in that scope holds a mixed fence today; the owed form's own parser already reads fences as
CommonMark does (chore/text-forms).

## Candidate fix

Read fences as `owedFormFindings` does: an opener of three or more of one character, indented at most three
spaces, a ` fence's info string holding no `; closed only by a run of the same character at least as long.
Add a citation test with a ``` line inside a ~~~ fence followed by a real citation.
