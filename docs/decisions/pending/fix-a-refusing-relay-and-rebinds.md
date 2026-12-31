| Id | Date | Decision |
|---|---|---|
| rr-operator-3730-2 | 2026-12-31 | Spent. Operator: approved, word for word, the rule on when a seat rebinds its mesh endpoint and two corrections beside it in `docs/architecture/invariants.md`, and two changelog entries; and a dated note each in `docs/prds/byzantion/phase-10-billing-and-subscription.md`, `docs/prds/gortyn/threat-model-review.md` and `future/0325`. |
| rr-operator-3696 | 2026-12-31 | Operator: when a managed relay refuses a machine's voucher, a new one that differs in its times alone is worth a new mesh endpoint if it is valid at least 24 hours longer. The change comes before the first public release and holds no tester. [§](#rr-operator-3696--when-a-new-relay-voucher-is-worth-a-new-endpoint) |

### rr-operator-3696 — when a new relay voucher is worth a new endpoint

- **Date:** 2026-12-31
- **Decided by:** operator
- **Status:** in force
- **Question:** A machine whose voucher a managed relay refuses fetches a new one, and it can present that one only from a new mesh endpoint, which drops every live connection. If the new voucher differs in its times alone, how much longer must it be valid for that to be worth it? And does the change hold the first outside tester, or the first public release? The costs were named: a shorter time means more interruptions while a relay refuses; with a longer one, a machine that did nothing wrong can, in rare cases, stay refused longer.
- **Decision:** At least 24 hours longer. The change comes before the first public release and holds no tester.
- **Why:** The operator gave no reason of their own. Shown with the question: a voucher is valid for seven days, and a machine fetches one each day.
- **Supersedes:** none
