| Id | Date | Decision |
|---|---|---|
| rr-341-answer-1 | 2026-12-27 | Spent. Operator: approved, by name, three sentences that fit the wait of rr-337-answer-1: two in the release guide, one of them corrected, and one in a comment of `release.yml`. |
| rr-337-answer-1 | 2026-12-27 | Spent. Operator: approved, by name, that the two signing jobs of `release.yml` wait for the two jobs that rebuild the guest images, and the two sentences on it in the release guide. |
| rr-273-answer-1 | 2026-12-27 | Spent. Operator: approved, by name, a check in the release guide that the shipped macOS app holds the guest rebuilt on a Mac, and a sentence in `invariants.md` that `release.yml` makes no draft without the equal rebuilds. |
| rr-t9-163-snapshot-2 | 2026-12-24 | Operator: tagged releases build their guest images from Debian's snapshot archive, at one committed day, and publish the hashes too. [§](#rr-t9-163-snapshot-2--releases-build-their-guests-from-debians-snapshot-archive) |
| rr-253-answer-1 | 2026-12-27 | Spent. Operator: approved, by name, the changes of `release.yml`, the draft's text, two rule sentences and the release guide's points for rebuildable guest images, with one sentence reworded: the one on the old container image. |

### rr-t9-163-snapshot-2 — releases build their guests from Debian's snapshot archive

- **Date:** 2026-12-24
- **Decided by:** operator
- **Status:** in force
- **Question:** Two answers stood side by side: the plan of 2026-12-22, by which a tag builds its guests so that others can rebuild them (owed release-readiness/t9/163), and rr-release-guest-hashes-1, by which a release builds from the live mirror and publishes its hashes. Which one holds?
- **Decision:** Both parts: a tagged release builds its guest images from Debian's snapshot archive, at the one day committed in `assets/guest-snapshot`, and its hashes are published. The hashes stand in one file on the release and no longer in its text, and the text says how to rebuild with the project's own command.
- **Why:** The operator gave no reasons of their own. Shown beforehand: the first release waits for one more PR; a tag's job fails and is run again while the archive is down; a release ships what no pull request built, which the equal rebuild on fresh machines and the boot on a Mac make up for; and packages can be up to 14 days old.
- **Supersedes:** rr-release-guest-hashes-1 (in part: where the hashes stand, and the two sentences on a rebuild with podman; that no path remap is added for `rust-src` stays); rr-owed-t9-03-1 (in part: that what a release publishes for a rebuild names podman and a toolchain without `rust-src`)
