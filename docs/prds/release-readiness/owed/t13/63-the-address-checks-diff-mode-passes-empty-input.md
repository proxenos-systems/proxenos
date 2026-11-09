# owed/release-readiness/t13/63 — the address check's `--diff` mode passes empty input

> **Status:** Owed
> **Kind:** defect
> **Severity:** low
> **Owed-because:** cost
> **Blocking:** **Gate RELEASE** (track T13's gate).
> **Filed:** 2026-11-09 — the rr-owed-filing builder; found 2026-11-08 on #821, in the arbiter's review of a commit message there; owed, not fixed in #821, by operator ruling rr-addr-check-1; number assigned by proxenos-cf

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
