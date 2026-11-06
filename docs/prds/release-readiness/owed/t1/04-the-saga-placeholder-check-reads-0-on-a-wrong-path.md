# owed/release-readiness/t1/04 — The W2 saga placeholder check reads its pass value on a wrong path
> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Filed:** 2026-11-05 — PR #817's review (run 42162201654, finding 8), rr-beta2-sync builder

*The severity (low), whether this gates W2, the runbook wording and the fix are the operator's calls, pending; low is the filer's proposal.*

## The gap

`docs/beta/operator-runbook.md:435` checks that saga's seat config no longer
holds the all-zero coordinator placeholder:

    (Select-String -SimpleMatch -Path <saga state dir>\config.toml -Pattern "000…000").Count

The expected reading is `0`. When the path is wrong, `Select-String` writes a
non-terminating error and returns nothing, and `$null.Count` is `0`. So the
pass value also appears on the failure path. The runbook's "an error instead
of a count means the path is wrong" depends on the operator seeing an error
line that the `win-pwsh` transport can scroll past or drop. The review cited
the finding at `:32`; the command is at `:435`.

## Bounds

This is a W2 manual check on one seat (saga). A missed wrong path lets saga
start with the placeholder coordinator `endpoint_id`, so it never reaches
agora-beta. That is visible later, as a seat that never joins, but not at
this step.

## Candidate fixes

- Fail on a missing file first: `Test-Path -LiteralPath <path>` (print
  `MISSING` and stop), then count. Or use `-ErrorAction Stop`, so a wrong path
  ends the command with a non-zero exit instead of printing `0`.
- The runbook's live-step wording is the operator's to approve.
