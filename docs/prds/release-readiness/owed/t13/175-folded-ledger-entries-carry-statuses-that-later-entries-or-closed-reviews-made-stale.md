# owed/release-readiness/t13/175 — folded ledger entries carry Statuses that later entries or closed reviews made stale

> **Status:** Owed
> **Kind:** defect
> **Severity:** minor
> **Owed-because:** cost
> **Blocking:** None (operator, 2026-12-18)
> **Filed:** 2026-12-18 — bump-0311, from PR #970's PR-open review (findings 1 and 2); number assigned by the orchestrator

## The gap

The rulings ledger's first fold on `main` (PR #970) moved every pending entry into
`docs/decisions/rulings.md` byte for byte, Statuses included, and some of those Statuses were
already stale in their fragments: entries that read `in force` although a later in-force entry
supersedes them in whole or in part (for example rr-kickoffs-b2-archive-1 against rr-931-review1-triage-2), and
entries still provisional pending a review round or a read that has since happened (for example
rr-863-delta-1 and rr-owed-verify-plan-1). A reader who looks up one id, as CLAUDE.md asks, can
act on a decision that no longer binds. The tracker lint checks only that a Supersedes id
exists, so nothing catches the mismatch.

## Bounds

Status is the one field the ledger's rule 3 lets a later change edit, so the fix changes no
Decision text. The review named examples, not a census: how many entries are stale is not yet
counted. The fold is not at fault: it moved the text unchanged, as it must.

## Candidate fix

1. A census: for each entry whose Status reads `in force` or provisional, the later entries
   that name it in a Supersedes line, and the PR or read its provisional wording waits on.
2. One docs change that sets each stale Status to what the census shows (`superseded by`,
   `partly superseded by`, `in force` or spent), each change with its source named.
3. Optionally, a lint that flags an entry still reading `in force` once a later in-force entry
   supersedes it; it extends the tracker's own reader, so it is proposed before it is built.
