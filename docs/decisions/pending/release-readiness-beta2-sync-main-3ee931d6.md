| Id | Date | Decision |
|---|---|---|
| rr-arb222-answered-1 | 2026-11-27 | Operator: the release plan's outside-distribution list gains a DIST-16 line for owed t13/107, approved by name, added in the next docs change against `release-readiness/beta-2` with no PR of its own. [§](#rr-arb222-answered-1--dist-16-records-owed-t13107-on-the-outside-distribution-list) |
| rr-arb225-answered-1 | 2026-11-27 | Operator: owed t13/106 and t13/107 are severity low; owed t13/108, asked in the same question, is medium. [§](#rr-arb225-answered-1--owed-t13106-and-t13107-are-severity-low) |

### rr-arb222-answered-1 — DIST-16 records owed t13/107 on the outside-distribution list

- **Date:** 2026-11-27
- **Decided by:** operator
- **Status:** in force
- **Question:** Owed t13/107 (two beta steps of the US move are not shown) is to be settled before any outside tester gets a build. Does the release plan's outside-distribution list gain a line for it, with what text, and in which change?
- **Decision:** Yes: a DIST-16 line, its text approved by name, added in the next docs change against `release-readiness/beta-2`, with no PR of its own.
- **Why:** The question carried the reason: the operator had set t13/107 to block any outside tester, but the outside-distribution list had no line for it, as DIST-14 and DIST-15 are for other owed items. The operator picked the recommended option. The line rides the next beta-2 docs change, with no PR of its own; until then the item's Blocking field carries the block.
- **Supersedes:** none

### rr-arb225-answered-1 — owed t13/106 and t13/107 are severity low

- **Date:** 2026-11-27
- **Decided by:** operator
- **Status:** in force
- **Question:** Owed t13/106, t13/107 and t13/108 were filed with the filer's proposed severity, the severity being the operator's call. Which severity does each take?
- **Decision:** t13/106 and t13/107 are low; t13/108 is medium.
- **Why:** The operator picked the option that was not recommended (the recommendation was medium for all three). That option's stated reason: t13/108, the security defect, stays medium, while t13/106 and t13/107 are documentation and evidence gaps, not product defects. As a consequence, the two items' pending notes are dropped.
- **Supersedes:** none
