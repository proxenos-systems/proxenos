| Id | Date | Decision |
|---|---|---|
| rr-invariants-first-bind-1 | 2026-12-21 | Spent. Operator: approved the wording of one phrase in invariants.md's first-bind rule, which named a function that no longer exists; the rule is unchanged. |
| rr-op-answers-1221-5 | 2026-12-21 | Operator: a renewal-status notice for a later, running purchase restores a lapsed row also when a word on an earlier purchase was signed after it; and a purchase that ends before a refunded one is dealt with before the first offer shorter than a year. [§](#rr-op-answers-1221-5--a-renewal-status-notice-and-a-shorter-purchase) |
| rr-entitlement-refund-1 | 2026-12-21 | Operator: the defect that let a refunded subscription's row become active again is fixed now, in its own PR, and is required before the first paid public App Store release. [§](#rr-entitlement-refund-1--when-the-refunded-row-defect-is-fixed) |

### rr-op-answers-1221-5 — a renewal-status notice, and a shorter purchase

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** in force
- **Question:** The entitlement service now compares Apple's signing times only between words on the same purchase. Two questions followed. (1) rr-entitlement-notice-1 lets a renewal-status notice restore a lapsed row only when it is newer than anything the row has seen. Does a notice for a later purchase, still running when Apple signed it, also count when a word on an earlier purchase was signed after it? (2) A purchase made after a refund that ends before the refunded period would have is still ignored. What does that block?
- **Decision:** (1) Yes, it counts. A refunded purchase is never restored this way. (2) It must be settled before the first offer whose period is shorter than a year.
- **Why:** The operator picked the recommended options and gave no reasons of their own. The reasons on record are the builder's and the arbiter's: a word on an earlier purchase says nothing about the later one that was paid, and only an offer shorter than a year makes the second case likely.
- **Supersedes:** rr-entitlement-notice-1 (in part: its condition that the notice is newer than the row's stamp)

### rr-entitlement-refund-1 — when the refunded-row defect is fixed

- **Date:** 2026-12-21
- **Decided by:** operator
- **Status:** in force
- **Question:** A refund marks a subscription's row inactive, but the row could become active again although the refund stood, and the mesh then got paid relay vouchers for up to the rest of the refunded period. The defect was found while another fix was planned, and it predates that fix. Fix it now or later, what does it block, and what does the public record say before the fix?
- **Decision:** Fix it now, as its own PR. It is required before the first paid public App Store release, and it does not block opening the source. Until the fix is public, the public record says only that the defect exists and what it can cost; the details come with the fix.
- **Why:** The operator picked the recommended option and gave no reasons of their own. The reason on record: what is at stake is payment for relay use. No mesh key, subscriber data or traffic is exposed, and no paid release is out yet.
- **Supersedes:** none
