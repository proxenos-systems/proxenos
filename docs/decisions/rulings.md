# Rulings ledger

Commit messages and docs cite rulings by id (`rr-process-4`, `grant-plane-19`,
`rr-avf-port-s1-7`). A ruling is a decision on one question that came up during
the work: a design choice, a review finding's fate, a process rule. It is
smaller than an ADR. This file is where every cited id resolves.

## Rules for this file

1. **One entry per ruling id, newest first.** The summary table and the
   sections are both ordered by the ruling's date, newest at the top; within one
   track on one date, the higher number goes first.
2. **Every id gets a table row. A section only where the decision still
   matters**, meaning it still constrains code, docs or process. A spent ruling
   (a plan greenlight, a commit-message approval, merge words, a one-round
   review triage) is a row only, and the row's Decision cell carries it.
3. **Entries are immutable once merged.** The one allowed edit is the `Status`
   value, from `in force` to `superseded by <id>`. A changed decision is a new
   entry whose `Supersedes` names the old id, and the same PR flips the old
   entry's Status. Nothing else in a merged entry is ever rewritten.
4. **Paraphrase only.** No quoted words from the person who ruled and no text
   copied from a chat. Leave out private values: email addresses, account, key
   or team identifiers, network addresses or hostnames beyond the fleet names
   the repo already uses, key or certificate bytes, vault or keychain names,
   session links. A ruling on a trademark, naming, distribution-region, legal,
   patent or commercial matter gets a neutral row with no reasons.
5. **Never invent a ruling.** An entry comes from the decision's own record. If
   that record is missing, the row says `source not recovered` and gives
   nothing else.
6. **An entry rides the PR that carries the ruling's change.** The PR that
   implements a ruling adds its entry; no later catch-up PR. The 2026-11 backfill
   of every id already cited in history is the one exception.
7. **Two PRs adding entries at once conflict at the top of the table and the
   sections.** Resolve by keeping both, newest above.
8. **A commit that rests on a ruling names it in a trailer**: `Ruling: <id>`,
   exactly one id per line, repeated for several. It goes after
   `Co-Authored-By:` and before `Draft-Provenance:` (which stays the last line,
   `.githooks/commit-msg`). Older commits carry a few free-text `Ruling:` lines
   that are not a single id; they stay as history.

Field meanings:
- **Decided by:** `operator` (the maintainer) or `arbiter` (the delegated
  reviewer: it rules on plan shape, evidence form and commit messages, and on
  operator questions while the operator is away; the operator can overrule it).
- **Status:** `in force`, `spent` (applied once, constrains nothing now),
  `superseded by <id>`, or `source not recovered`.
- **Lands in:** the PR(s) that carry the change. For a ruling first applied
  on a release branch: that PR, plus "reaches main with #NNN".

## Summary

| Id | Date | Decision | Lands in |
|---|---|---|---|

## Rulings

<!-- New sections go directly below this line, newest first:

### <id> — <short title>

- **Date:** YYYY-MM-DD
- **Decided by:** operator | arbiter
- **Status:** in force
- **Question:** <what was asked, self-contained>
- **Decision:** <what was decided, paraphrased>
- **Why:** <the deciding reason>
- **Lands in:** #NNN
- **Supersedes:** none | <id>
-->
