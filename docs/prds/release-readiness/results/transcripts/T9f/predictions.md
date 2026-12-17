# phone-review-b1, the cited batch at 72d953ea0bb6892d8ed3219c2cf3efd73eae09bf (to be frozen before the runs)

For t9/50's close: the plan's three deliberate faults (docs/prds/phone-ux/composer-and-review-plan.md, "Deliberate
faults"), each with a control of its test, through panoptest's discriminate-ios. Five runs, one after the other, in one
mac-dev lock hold, in the worktree phone-review-b1, clean at the head above and dirty only by the patch of the run in hand.

Driver: run-cited-batch.sh f07a5be37b4169072081efc3c1203b209a2808b51bdfa0e9ce7d3779424ad2b6. It stops at a wrong
head, a dirty tree, a patch that does not apply, any verdict or count other than the one below, or a file that does not
come back to its hash. It takes the patch out again on every stop.

Hashes at the head: ChangeDetailView.swift a088fbfc0588c0c2c099bb85da8ee34e425085b43fdadbb4390e0af6e522e065;
MembershipRows.swift 0883bffd129a7fb3272528d8e44754943ad809891a06ea38cf6229db2bd69be6;
ApprovalShortCopy.swift 7643482f1326148846ff8ef4dde14677a3c462c58057bc9b12a7ab1a28428bb4;
ApprovalScreenGlyphs.swift (the tests) 21a58c51107559468434da472570c2570fe0dca3c0e1bf51cfe8884178d4f12b.

## Patches, each applied on a copy of the head with git apply -v: cleanly, no offset

- a, a-detail-language.patch ba0f0b4e1c7207f7751a12eda076d32a5820c9bd34e587c7be37fa0c6e45cf1e. Takes the typesetting
  language off the detail screen. Spliced ChangeDetailView.swift
  dc2b02183ae08ec3e041a56e0e1a530c254e15d9e0909e3bd5515d48fe106c88. Re-cut: its hunk moved from line 241 to 244.
- b, b-line-limit.patch dc1855a596c0a732961f65acfedc9d6de901c472ec461c6e253ac59e7dedf005. Limits a member row's and a
  relay row's title to one line. Spliced MembershipRows.swift
  9e5fb7de953576182571983b7143ead3169ad09f6ead447c24fbe4a99426f269. Not moved: the uncited patch, byte for byte.
- c, c-literal-short-copy.patch 84df572b6eeafa24245709d26ec5a0bbcf6767193942a20dddd25c0bc9088a02. Makes the warning's text
  a localizable literal. Spliced ApprovalShortCopy.swift
  aaab6100e60769495cc1d8dba467e7735872ec964e845eae54ccd3112de014c6. Re-cut: its hunk moved from line 86 to 100.

a and c change the same lines as the patches that ran uncited before their commits.

## Runs and predictions, in this order

Glyph test: ProxenosRootTests/ApprovalScreenGlyphs/noRowShowsAGlyphItsValueDoesNotHold()
Source test: ProxenosRootTests/ApprovalRowSources/theRowFilesBuildNoLocalizedText()

1. C1, no patch, the glyph test: VIOLATED, 1 run, 1 passed.
2. A, patch a, the glyph test: MET, 1 run, 1 failed. 143 issues, every one "glyph(s) added" at a ", detail N" point; no
   "texts cut". 17 cases, at 320 and 393 pt and all three text sizes (large, accessibility1, accessibility5).
3. B, patch b, the glyph test: MET, 1 run, 1 failed. 66 issues, every one "texts cut" on the review's rows; none at a
   detail and no "glyph(s) added". 11 cases (the eight changes to a known or returning member's row and the three relay
   rows), each at both widths and all three text sizes.
4. C2, no patch, the source test: VIOLATED, 1 run, 1 passed.
5. C, patch c, the source test: MET, 1 run, 1 failed. One issue: "ApprovalShortCopy.swift: localized text: line 103:
   Text("If you only expected a renewal, check with the sender first.")".

For this suite MET means the test failed with the patch in, and VIOLATED is the control passing. Another verdict, count,
kind of issue or place is a miss and a stop to the arbiter. The issue counts 143 and 66 are from the rehearsal; another
count with the same kinds and places is reported as a difference, for the arbiter to rule on.

## Rehearsal, uncited, 2026-12-16

The same patches ran once at this head, with the driver's first version (61dfc841), to check it and to measure the counts: rehearsal.log
1fe33b33a2639423f71afbf9dbb4f0510c83c5b184c515c5f72f6fbee49276c7. All five verdicts and counts as above, 3 min 12 s, the
tree clean after. Its run ids are not cited.
The driver now reads the run id from `panoptest run --json` with jq; nothing else changed. One uncited control through its
run function read the id and gave VIOLATED, 1 run, 1 passed: control-check.log
3710c28892641f415408258137cc00cf9fcab5b8ed02e0e491cda9ea8298cffa.
