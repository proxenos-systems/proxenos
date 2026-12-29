| Id | Date | Decision |
|---|---|---|
| rr-operator-3449 | 2026-12-28 | Operator: before a root exists, LLM Root opens when Apple cannot give an age; an age under 18, declining and a network fault keep it closed. Approved with it: the notice on the age question in `docs/beta/README.md`. [§](#rr-operator-3449--llm-root-opens-when-apple-cannot-give-an-age) |
| rr-operator-3431 | 2026-12-28 | Spent. Operator: approved the sentence in `docs/architecture/invariants.md`, the note at criterion 8 of `byzantion/phase-10` and the printed line of `ios/tools/assert-bounded-egress.sh` that say LLM Root asks Apple about the age until the phone holds a root. |

### rr-operator-3449 — LLM Root opens when Apple cannot give an age

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** By rr-operator-3370 every error to the question for the age keeps LLM Root closed. In a simulator without an Apple account, Apple says that a check is required and then gives an error without showing its question. May the app open when Apple cannot give an age?
- **Decision:** Yes. An age under 18, declining and a network fault keep the app closed; any other error opens it. The screen's words stay. If declining opens the app in the attended run on a device, the change does not merge.
- **Why:** What was shown: an adult without an Apple account, or with a company account, could be shut out for good. The price was shown too: somebody under 18 who signs out of the Apple account first gets in, and before iOS 27 perhaps somebody who is offline.
- **Supersedes:** the part of rr-operator-3370 by which an error to the question for the age shows the screen
