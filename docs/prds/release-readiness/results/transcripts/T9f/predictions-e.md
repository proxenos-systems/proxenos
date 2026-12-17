# phone-review-b1, one more cited run at 72d953ea0bb6892d8ed3219c2cf3efd73eae09bf (to be frozen before the run)

Why: t9/50 closes when the glyph check and the source check "cover both texts, each proved to discriminate by a splice".
Splice a is the glyph check on the disclosed text, b on the short text, and c is the source check on the short text. This is
the fourth: the source check on the disclosed text. It ran uncited before C5's commit (20261217-001729Z-75724-000000).

Driver: run-cited-e.sh b7f98d624e155d9059ff1fb2c38f11d086c9eeaeee4ad5394dc7098dae634529: run D's frozen driver
(4579e9bb) with this splice, this file and the source test.

Hashes at the head: ChangeDetailView.swift a088fbfc0588c0c2c099bb85da8ee34e425085b43fdadbb4390e0af6e522e065;
ApprovalScreenGlyphs.swift 21a58c51107559468434da472570c2570fe0dca3c0e1bf51cfe8884178d4f12b.

Patch e, e-literal-detail.patch 63fd3c58f270c7d10c59ca24c782244326264443f55fd556183678ab3ec01082. Makes the detail
screen's "Before" heading a localizable literal. Spliced ChangeDetailView.swift
86659eb189be0115f70057e255e17394035b0d759d273e5021410939139655f0. Applies with no offset; re-cut, its hunk moved from line
219 to 222; the changed line is the uncited patch's.

Run E, patch e, ProxenosRootTests/ApprovalRowSources/theRowFilesBuildNoLocalizedText(): MET, 1 run, 1 failed. One issue:
"ChangeDetailView.swift: localized text: line 225: Text("Before")".

Its control is the batch's C2, the same test at the same head: 20261217-045750Z-54776-000000, violated, 1 run, 1 passed.
Another verdict, count, file or line is a miss and a stop to the arbiter.

Rehearsal, uncited: rehearsal-e.log fc3dc7a511127b4d038bf29be07d0c582660316cbbd164a6f75d516c21e80768, as predicted, the
tree clean after.
