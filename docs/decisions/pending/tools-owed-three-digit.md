| Id | Date | Decision |
|---|---|---|
| rr-873-delta-1 | 2026-11-20 | Spent. Arbiter: after the review's fixes changed tests and code that t11/11's Fixed line cites, every cited splice is re-run at the final code head and the line records those runs; a splice whose context had moved is re-targeted with its changed lines unchanged, by a session that did not write the code. |
| rr-owed-3digit-c8-pass-1 | 2026-11-20 | Spent. Arbiter: after the fact-check pass on t11/11's Fixed line, the sentence naming the evidence tool's deviation is reworded to say what the fix commit changes, and the sentence pairing the splice run with its patch stays as written. |
| rr-owed-3digit-round1-1 | 2026-11-20 | Spent. Arbiter: a review finding on this PR is fixed in the evidence tool, whose lost-item check compares by position; the registry's widened patterns stay as they are, and the change under `tools/evidence/` is allowed in this PR's scope. On a second finding of the same round, the Why fields of rr-owed-partition-1 and rr-owed-partition-2 name the arbiter as the source of their reasons, in the arbiter's wording. |
| rr-owed-partition-text-2 | 2026-11-20 | Spent. Operator: approved by name the tracker README's filename line for three-digit owed numbers. |
| rr-owed-partition-text-1 | 2026-11-17 | Spent. Operator: approved by name the tracker README and release-readiness PRD texts for the owed partitioning: the number rule and the filing rule, the slot grid's clamp, the track table's T3 pointer and T14 row, and the §T14 stub. |
| rr-owed-partition-2 | 2026-11-17 | Operator: adds to rr-owed-partition-1 one phone home, T14, for every new phone owed item, with T3's owed items pointing there, and keeps t13 open for items no other track owns. [§](#rr-owed-partition-2--one-phone-home-t14-and-t13-stays-open) |
| rr-owed-partition-1 | 2026-11-17 | Operator: owed numbers widen to three digits in the same dir, and new items file by the track that owns their subject. [§](#rr-owed-partition-1--owed-numbers-widen-to-three-digits-and-items-file-by-subject) |

### rr-owed-partition-2 — one phone home, T14, and t13 stays open

- **Date:** 2026-11-17
- **Decided by:** operator
- **Status:** in force
- **Question:** With no owed dir for the phone app, where do new phone and ceremony owed items go, and does t13 stay open for items no other track owns?
- **Decision:** Adds to rr-owed-partition-1: a new track, T14, the phone app and its ceremonies, holds every new phone owed item, UX or not; T3 stays the UX-pass work track and its row points at T14 for owed items. t13 stays open for items no other track owns.
- **Why:** The arbiter's reasons for the options it recommended, which the operator picked: one phone dir means nobody judges UX or not at filing, and an unowned item needs a home. The operator gave no reason of their own.
- **Supersedes:** none

### rr-owed-partition-1 — owed numbers widen to three digits, and items file by subject

- **Date:** 2026-11-17
- **Decided by:** operator
- **Status:** in force
- **Question:** release-readiness t13 has reached 99 owed items and the tracker refuses a 100th. How are owed numbers and owed dirs partitioned from here?
- **Decision:** Owed numbers run to three digits from 100 in the same dir, through a tracker tooling PR on main. New release-readiness items are filed in the dir of the track that owns their subject, with a new track for the phone app and its ceremonies.
- **Why:** The arbiter's reasons for the recommendation the operator accepted: no dir is a hard wall, and t9 stops being a second catch-all. The operator gave no reason of their own.
- **Supersedes:** rr-owed-overflow-1 (in part: filing by subject is the standing rule, no longer a stopgap for a full t13; three-digit owed numbers are no longer owed)
