| Id | Date | Decision |
|---|---|---|
| rr-operator-3380 | 2026-12-28 | Spent. Operator: approved check 7 of `ios/tools/assert-bounded-egress.sh`, which holds that one file alone asks Apple for an age range. |
| rr-operator-3370 | 2026-12-28 | Operator: LLM Root checks the age only until the phone holds a root, and only where Apple says that a law requires it; one screen for everything but a confirmed 18 or older. [§](#rr-operator-3370--llm-root-checks-the-age-only-until-the-phone-holds-a-root) |

### rr-operator-3370 — LLM Root checks the age only until the phone holds a root

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** Some regions require an app to ask Apple for its user's age range (`owed/release-readiness/t13/69`). When does LLM Root ask, and what does it do with each answer?
- **Decision:** At each start while the phone holds no root. A phone with a root is never asked. If Apple cannot say whether a check is required, the app opens. If one is required, 18 or older opens it and everything else shows one screen with approved words and "Try again". No answer is stored. This replaces the part of the decision of 2026-11-08 by which a minor signal always refuses. The privacy sentence is approved as a draft for counsel. Counsel is asked whether a check until the root exists is enough.
- **Why:** The least complicated way that meets the law was wanted; nearly all users are expected to be adults. What was shown: a closed app would keep an owner from removing a stolen machine.
- **Supersedes:** none
