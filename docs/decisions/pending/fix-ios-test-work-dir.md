| Id | Date | Decision |
|---|---|---|
| rr-ios-tests-1 | 2026-12-21 | Arbiter: owed `t9/39` closes with no refactor; an existing check already fails for a two-line limit on either line. [§](#rr-ios-tests-1--a-new-members-line-limit-is-pinned-by-an-existing-check) |
| rr-ios-plan-2 | 2026-12-21 | Arbiter: for `t13/91` the table pins the losing side of the work-dir race; the race itself is not run. [§](#rr-ios-plan-2--the-work-dir-race-is-pinned-from-its-losing-side) |

### rr-ios-tests-1 — a new member's line limit is pinned by an existing check

- **Date:** 2026-12-21
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Owed `t9/39` asks for a refactor of the new-member row, so that a test can catch a limit of two or more lines on its endpoint and key lines. Is that needed, if the approval screen's glyph check already fails for such a limit?
- **Decision:** No refactor. A two-line limit put on each line in turn makes `noRowShowsAGlyphItsValueDoesNotHold` fail because a text is cut, and it passes without one. The item closes on that check, and its close line names two things: that the pin is an existing check, and that it covers only the widths and text sizes the check draws. The comment that called the limit unpinned is corrected.
- **Why:** The proof the item asks for exists already, so changing an approval row's inputs would add risk and no cover.
- **Supersedes:** none

### rr-ios-plan-2 — the work-dir race is pinned from its losing side

- **Date:** 2026-12-21
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Owed `t13/91` asks for a test that two simulator runs given one fresh path cannot both claim it. Should the test race two runs, or pin what the losing run finds?
- **Decision:** Pin the losing side: a run given a dir that already exists, empty or not, is refused before anything is built. The item's close line names that as the deviation and says that the race is not tested.
- **Why:** A timed race could pass by luck on the old check, so it would prove little. That one `mkdir` has one winner is the operating system's promise.
- **Supersedes:** none
