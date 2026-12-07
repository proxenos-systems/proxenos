# owed/release-readiness/t13/120 — The address check writes its per-line check three times

> **Status:** Fixed
> **Kind:** deferred-refinement
> **Owed-because:** cost
> **Blocking:** No (the operator's pick: done in Part B, the scrub PR that adds the tree-mode arm)
> **Filed:** 2026-12-04 — the source-scrub lane (REL-2's address-lint PR, #895), from its first delta review; number assigned by the orchestrator
> **Fixed:** PR #901, at e7df39a83283cf865ec9736724ad8f3dfd49414b (2026-12-06) — candidate 1 with candidate 2's row: one helper, `line_hits(line, denylist, private)`, returns `(kind, label)` for each hit and is the per-line check of every caller: the message mode, a diff's added lines and paths, a binary section's blobs, and the tree and `--local-tree` reads (their domain and denylist reads through `kind_hits`); each caller keeps its own keys and wording. The self-test row "one line through every mode" runs one table of 11 lines through the message, diff, binary-section and tree modes, and the tree again on a file read both as text and raw, merged, and requires the same hits, counted, in the same words. Deviation: the helper takes the denylist and a private-range switch, not the path candidate 1 named; the binary arm still reads a true binary's bytes for the denylist and the domain only, not the private ranges, as before (its own row). Proved to discriminate by the cited batch at that head, suite `private-address-self-test`: F8 (the message mode lets the marker excuse every kind) `20261207-063403Z-8554-000000` VIOLATED, 3 of 284 rows failed, two of them the shared row's; F9 (the tree adds the raw reading to the text one, unmerged) `20261207-063432Z-15244-000000` VIOLATED, 11 failed, seven of them the shared row's; control `20261207-063348Z-6116-000000` MET, 0 of 284 failed; every failing row as predicted.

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
