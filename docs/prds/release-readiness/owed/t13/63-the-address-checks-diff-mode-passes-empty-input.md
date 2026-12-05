# owed/release-readiness/t13/63 — the address check's `--diff` mode passes empty input

> **Status:** Fixed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** **The source gate**, under PRD REL-2 (rr-source-gate-split-1; track T13's gate).
> **Filed:** 2026-11-09 — the rr-owed-filing builder; found 2026-11-08 on #821, in the arbiter's review of a commit message there; owed, not fixed in #821, by operator ruling rr-addr-check-1; number assigned by proxenos-cf
> **Fixed:** 27673e622e7aa606647c34b14e075f125328ae7b and 6ead81882bbd56079779e150c6dc39be25f59d17
> (2026-11-26) — `scripts/check-private-addresses.py --diff` refuses input with no `diff --git`
> header, an empty input included, as nothing checked, and the pre-push hook skips the diff check
> for a pushed range that changes no file (`git diff --quiet` over the range) with a line saying
> there is nothing to check, so it never pipes the check an empty diff; it still reads that range's
> commits' messages. 27673e62 skipped the whole range; 6ead8188 narrowed the skip to the diff check
> (the hook's comment: "Its commits' messages are still read below."; the skip is the
> `if git diff --quiet …` branch, the lint the `elif ! git diff -U0 …` one, and the message loop
> follows both) (rr-seat-refusal-push-refused-1, rr-tooling-t1363-1). Deviation from the candidate
> fix: no `--diff-range`; the hook tells "no change" apart before it pipes, and `--diff` on stdin
> refuses empty input. The callers this item names: the pre-push hook, its one `--diff` call,
> checked (above); `.githooks/pre-push-table.sh`'s fixtures, checked: row 21, an empty-commit push,
> passes and says so; row 22, an empty commit whose message carries a literal, is blocked; a merge
> that changes no content, checked by reading only, no fixture: the hook's `git diff --quiet`
> compares the range's two trees, so such a merge takes the same skip. Pins proved to discriminate,
> at the shipped hook: private-address-self-test, the two empty-input rows (control
> 20261127-001223Z-60458-000000 met; S4, the empty diff passing, 20261127-001224Z-60546-000000
> violated); pre-push-table rows 21 and 22 (control 20261127-001224Z-60691-000000 met; S5r2 (S5
> re-cut: 6ead8188 moved its context), the hook sending an empty range,
> 20261127-001234Z-61765-000000 violated at row 21; S9, the whole range skipped again (`continue`
> restored), 20261127-001243Z-62693-000000 violated at row 22).

## The gap

`scripts/check-private-addresses.py --diff` reads a `git diff -U0` on stdin and refuses any new
private or denylisted address literal. With empty stdin it checks nothing, prints no refusal
and exits 0. Measured 2026-11-09 at `b74a47ae`: `printf '' | python3 -I
scripts/check-private-addresses.py --diff` exits 0.

`check_diff` (`scripts/check-private-addresses.py:418-428`) refuses input that has a `+` line
before any `diff --git` header, with "nothing was checked". Input with no lines at all never
reaches that branch.

**How it surfaced:** a commit message on #821 claimed a clean `--diff` run, but nothing had been
piped into it. A later message and the PR body corrected the claim.

## Bounds

- **The hook's own call is not affected.** The pre-push hook (`.githooks/pre-push:105-119`) pipes
  a real `git diff` for each pushed range. The false pass needs a hand run with nothing piped in.
- **An empty diff is not always a mistake.** The pre-push hook can legitimately pipe one: for
  example, a range whose tip changes no content against its base (`.githooks/pre-push:79-94`
  builds the ranges). So "zero lines" alone cannot be the refusal.
- The CI lane runs `--test` (`.github/workflows/ci.yml:3059-3060`), not `--diff`.

## Candidate fix (not built)

The fix must tell no input apart from an empty diff, and the pre-push hook cannot know ahead of
time whether its range is empty. One shape: the hook passes the range (`--diff-range A..B`) and
the script runs the pinned `git diff -U0` itself, so an empty result is a real empty diff, while
`--diff` on stdin refuses empty input.
Before choosing, check every caller, the pre-push hook and `.githooks/pre-push-table.sh`'s
fixtures, for a legitimately empty diff: an empty push range, or a merge that changes no content.
Add a self-test row for each arm.
