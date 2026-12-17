| Id | Date | Decision |
|---|---|---|
| rr-phone-compose-plan-1 | 2026-12-16 | Operator: the phone's "Composer and review" plan is approved. The review is reworked first (closing owed t9/50), then a Renew composer; adding a relay comes later under its own plan; unchanged members stay a count. [§](#rr-phone-compose-plan-1--the-phones-composer-and-review-plan-is-approved) |

### rr-phone-compose-plan-1 — the phone's "Composer and review" plan is approved

- **Date:** 2026-12-16
- **Decided by:** operator
- **Status:** in force
- **Question:** The plan in `docs/prds/phone-ux/composer-and-review-plan.md` asked:
  - which composer the phone builds first, the earlier ruling having put renewals after adding a relay;
  - whether unchanged members show on the review as a count or as rows;
  - what becomes of the two phone-compose design branches;
  - whether owed t9/50 closes with the reworked review.
- **Decision:** The plan is approved:
  - the review is reworked first, then a renewal composer; adding a relay and its coordinator comes later, under its own plan;
  - unchanged members stay a count, with a read-only list one tap away;
  - the design branch stays local as the design record; the spike branch is folded in selectively with the renewal composer, and both retire on the operator's word after it;
  - t9/50 closes in the review PR with its evidence record.
- **Why:** The plan's reasons for the options it recommended, which the operator picked:
  - a renewal needs no new member, constant or guard-script edit, and nothing on the phone composes one today;
  - a count keeps the review a diff, as the approval-surface rule asks.
- **Supersedes:** rr-compose-scope-2 (in part: composing a renewal on the phone now comes before adding a relay ships; relay edits stay after it)
