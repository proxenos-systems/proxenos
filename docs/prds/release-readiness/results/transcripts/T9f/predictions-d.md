# phone-review-b1, one more cited run at 72d953ea0bb6892d8ed3219c2cf3efd73eae09bf (to be frozen before the run)

Why: t9/41 closes when a new machine's proposed name is shown whole under the screen-wide rule, pinned by a fixture with a
64-byte name and "proved through a splice that cuts it". Patches a, b and c of the frozen batch do not touch that line.
This splice ran uncited before C4's commit (20261216-233539Z-11952-000000).

Driver: run-cited-d.sh 4579e9bb3036d1c605b104bd2569d1cd970bebc28fc1c595146cf3abc05702ec: the frozen driver
(f07a5be3) with one splice instead of five runs, and its file list to match.

Hashes at the head: ApprovalRows.swift d782c874f43de5f34373c5c3e732a60ffa0474f42e6758d8bcbf71bb016d5250;
ApprovalScreenGlyphs.swift 21a58c51107559468434da472570c2570fe0dca3c0e1bf51cfe8884178d4f12b.

Patch d, d-readback-one-line.patch 1c94440e64e0731596e997be597acfbbc6bf48548ac01006679866cb5fe0bb20. Limits the
name repeated under its field to one line. Spliced ApprovalRows.swift
aa48ad8b9391e5e43d3570bee79c772bc93aa48870790aed8d51aeeb2c3ce63a. Applies with no offset; re-cut, its hunk moved from line
304 to 312; the changed line is the uncited patch's.

Run D, patch d, ProxenosRootTests/ApprovalScreenGlyphs/noRowShowsAGlyphItsValueDoesNotHold(): MET, 1 run, 1 failed. 6 issues,
every one "texts cut" in the case "new member, a long local name typed" on the review's rows, once at each of 320 and 393 pt
and large, accessibility1 and accessibility5. No "glyph(s) added" and no other case.

Its control is the frozen batch's C1, the same test at the same head: 20261217-045556Z-51460-000000, violated, 1 run, 1 passed.
Another verdict, count of tests, kind or place is a miss and a stop to the arbiter; another issue count with the same kind
and place is a difference for it to rule on.

Rehearsal, uncited: rehearsal-d.log 48b4da6d3f703cbfc3c47eb2db70b18d0f54bae730fd41cd94a904b18c0a8cf8, as predicted, the
tree clean after.
