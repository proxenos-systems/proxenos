# future/0243 — The PR review posts no findings when the session leaves the JSON unfenced

> **Status:** Open
> **Kind:** defect
> **Severity:** minor
> **Blocking:** none. The findings are not lost: the status comment carries
> the session's final message as prose, array included. They are just not
> posted inline, so no finding has a thread or a marker to reply to.
> **Related:** `tools/review/report.py` (`extract_findings`, `JSON_BLOCK`),
> `.github/workflows/claude-code-review.yml` (the appended prompt asks for
> "the JSON array the skill specifies"), future/0218 (where this was seen).

## What happens

`extract_findings` reads the findings only from a fenced ```` ```json ````
block, the last one that parses as a list of finding objects. A session that
ends with the bare array, unfenced, gets 0 inline findings. Its status
comment prints the array as the summary text.

Seen once in eight local replays for future/0218 on 2026-10-12 (Opus 5.5,
CLI 2.1.293, the pinned workflow arguments): #584's range at effort medium
ended with a bare 10-finding array. The other seven fenced theirs. Whether
CI runs do this too has not been counted.

## The fix (sketch)

When no fenced block qualifies, fall back to a bare array that ends the
final message, held to the same shape check (a list of objects, each with
`file` and `summary`). The prose rule stays the same: the message minus that
array. Then a test with the old rule spliced back: the bare array posts
nothing.
