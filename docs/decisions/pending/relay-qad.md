| Id | Date | Decision |
|---|---|---|
| rr-relay-m1a-pin-1 | 2026-11-21 | Arbiter: the non-member candidate pin asserts that every refused dial ends with the admission refusal and that at least one of ten received a candidate frame, not an exact count, because the order is a race; the measured rate stays a dated fact in the test's doc. [§](#rr-relay-m1a-pin-1--the-candidate-pin-asserts-the-leak-exists-not-a-rate) |

### rr-relay-m1a-pin-1 — the candidate pin asserts the leak exists, not a rate

- **Date:** 2026-11-21
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The non-member candidate test's dials were mixed (most received a candidate frame before the refusal, a few did not), so an exact count would be flaky. What does the pin assert?
- **Decision:** Every refused dial ends with the admission refusal, and at least one of ten received a candidate frame. No floor on the rate. The measured rate is a dated fact in the test's doc, and a red on another platform is a result to report, not a fix.
- **Why:** the order is a scheduling race; the pin is meant to fail when the order changes so that no candidate reaches a refused dialer, not to pin one machine's scheduler.
- **Supersedes:** none
