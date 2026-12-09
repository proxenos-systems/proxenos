# owed/release-readiness/t1/04 — The W2 saga placeholder check reads its pass value on a wrong path
> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** later-phase
> **Filed:** 2026-11-05 — PR #817's review (run 42162201654, finding 8), rr-beta2-sync builder
> **Fixed:** PR #820 (2026-11-07) — merged at `d04b9e0f` (the date is UTC); the operator's ruled fix (rr-beta2-sync-13), the first candidate in the approved wording (rr-w3-ceremony-fixes-1): `docs/beta/operator-runbook.md`'s saga line runs a `Test-Path -LiteralPath … -PathType Leaf` guard that prints `MISSING` on a wrong path, and counts only on a present file (`e16a8563`); deviation: the filed premise was wrong through `win-pwsh` (the old line printed nothing and exited 1, not `0`), corrected in the dated note below with the title kept as filed; proof: shown on mjolnir, read-only, PowerShell 5.1.26100.9711 through `win-pwsh`, 2026-11-06: the guard printed `MISSING` on a missing path and `0` on the seat's real `config.toml`, and the old line printed nothing on the missing path; W2's saga step ran on 2026-11-11 (12:22–12:25 PST, W2's private S2 record: the seat config installed with `Compare-Object` showing only the beta lines added, then saga healthy with its coordinator connected) without a recorded run of the guarded line (W2's private records FINAL, S2 and S3 show none), a deviation from the ruling that the guard gates that step; on saga, the seat the line is for, the line was run on 2026-11-15 at 20:27:31 PST by the arbiter on the operator's ruling rr-r6-t1-04-1, read-only, exactly as at `docs/beta/operator-runbook.md` :473 through `win-pwsh`, and printed `0`, exit 0 (the present-file arm); the `MISSING` arm was not exercised on saga (shown on mjolnir only), and saga's PowerShell version was not read; no pin: a manual runbook line, and its run is its evidence.

*The severity (low), whether this gates W2, the runbook wording and the fix are the operator's calls, pending; low is the filer's proposal.* *(Ruled 2026-11-06: the dated note below.)*

*2026-11-06, ruled by the operator (rr-beta2-sync-13): severity low; it gates W2's saga step, not W3. The fix is the first candidate below, a `Test-Path -LiteralPath` guard that prints `MISSING`, then the count (the operator approved the exact wording, rr-w3-ceremony-fixes-1).*

*2026-11-06, measured on mjolnir (read-only; PowerShell 5.1.26100.9711, through `win-pwsh`, whose `strip_clixml` drops PowerShell's CLIXML-serialized stderr): on a missing path the old line printed nothing on stdout or stderr and exited 1, and `.Count` printed empty, not `0`. So through this transport the wrong-path reading is a blank line with no visible error, not the pass value `0` the title and the gap below expected; what the reading looks like depends on the transport, and an interactive PowerShell console was not measured. The gap (no error reaches the operator through `win-pwsh`) stands. The new guard printed `MISSING` on the missing path and `0` on the seat's real `config.toml`. saga's PowerShell version was not read. The filed title and text are kept as filed; this note corrects them.*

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
