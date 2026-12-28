| Id | Date | Decision |
|---|---|---|
| rr-operator-3272 | 2026-12-28 | Operator: LLM Root's "Renew certificates" button and its words are approved; the request it prepares is not defined in the shared Rust code. [§](#rr-operator-3272--renew-certificates-on-the-phone) |

### rr-operator-3272 — "Renew certificates" on the phone

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** LLM Root can prepare the request that renews every machine's certificate from its own record. Are the words right? The plan of 2026-12-16 also put the definition of that request into the shared Rust code, so that both phone apps prepare the same bytes: may that part be left out?
- **Decision:** The words are approved: the button, the line under it, "Prepared here" in the review, the three refusals and the changelog sentence. The shared definition is left out. The rules that an Android app has to follow are written down in the plan instead.
- **Why:** What was shown: the prepared request never leaves the phone, and nobody compares its bytes. Every phone passes it through the checks that a file gets.
- **Supersedes:** the answer to Q4 in `docs/prds/phone-ux/composer-and-review-plan.md` ("where the definition lives"), for Renew only
