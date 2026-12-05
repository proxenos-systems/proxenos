# owed/release-readiness/t13/120 — The address check writes its per-line check three times

> **Status:** Owed
> **Kind:** deferred-refinement
> **Owed-because:** cost
> **Blocking:** No (the operator's pick: done in Part B, the scrub PR that adds the tree-mode arm)
> **Filed:** 2026-12-04 — the source-scrub lane (REL-2's address-lint PR, #895), from its first delta review; number assigned by the orchestrator

## The gap

`scripts/check-private-addresses.py` checks a line for a private-range literal, a denylisted
address and the private domain in three places: the `+`-line arm of `check_diff`, `check_message`,
and `blob_findings` (a binary section's blobs). The three have drifted in small ways: the binary
arm keys its findings by entry, channel and line, and reads the private ranges on decoded text
only. A new check class, or a change to one check's wording or exemption, has to be made three
times, and a missed copy is a silent gap in one mode.

## Bounds

- No mode is known to miss a denylisted address or the domain. The one known difference is the
  private ranges: the binary arm reads them on decoded text only (the gap above). Each copy is
  pinned by its own self-test rows.
- Part B (the scrub PR) adds the tree-mode arm for the private domain, a fourth caller of the same
  checks.

## Candidate fixes

1. One helper, `line_hits(line, path)`, returning `(kind, label)` for each hit, used by all three
   callers (and by the tree-mode arm). Each caller keeps its own keys and wording on top.
2. Leave the three copies, with a self-test row that runs one shared table of lines through every
   mode and requires the same verdicts.

Candidate 1 is the review's suggestion; it lands with the tree-mode arm, so the fourth caller is
written once.
