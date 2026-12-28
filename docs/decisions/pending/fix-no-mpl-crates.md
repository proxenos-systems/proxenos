| Id | Date | Decision |
|---|---|---|
| rr-licence-list-empty-2 | 2026-12-28 | Operator: the packing of the sources we publish accepts an empty list of MPL-2.0 crates; a missing file and an empty package list still stop it. [§](#rr-licence-list-empty-2--a-build-with-no-mpl-20-crate) |

### rr-licence-list-empty-2 — a build with no MPL-2.0 crate

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** The packing of the third-party sources we publish refuses every empty list. Since #1135 the proxd bundles
  link no crate under the MPL-2.0, so their crate list is rightly empty and the step stops. What may be empty?
- **Decision:** The crates' list alone, in both places that check it (`source-archive.sh` and `source-archive.py`). A file
  that is missing still stops the packing, and so does an empty package list of a guest image or of the AppImage.
- **Why:** On record: a build that links no such crate owes no crate's source, while a guest image and the AppImage always
  hold packages, so an empty list of those means that the list was not made.
- **Supersedes:** none
