| Id | Date | Decision |
|---|---|---|
| rr-operator-3463 | 2026-12-28 | Spent. Operator: approved the note in section 5 of ADR 0028 and at requirement 10 of `byzantion/phase-10`, and a changed sentence in the note at that phase's criterion 8: LLM Root asks Apple about the age until the phone holds a root, and that adds no origin of the app's own. |
| rr-operator-3462 | 2026-12-28 | Operator: after somebody declines Apple's question for the age, only 18 or older opens LLM Root; a later error does not. [§](#rr-operator-3462--after-declining-only-18-or-older-opens-llm-root) |
| rr-operator-3449 | 2026-12-28 | Operator: before a root exists, LLM Root opens when Apple cannot give an age; an age under 18, declining and a network fault keep it closed. Approved with it: the notice on the age question in `docs/beta/README.md`. [§](#rr-operator-3449--llm-root-opens-when-apple-cannot-give-an-age) |
| rr-operator-3431 | 2026-12-28 | Spent. Operator: approved the sentence in `docs/architecture/invariants.md`, the note at criterion 8 of `byzantion/phase-10` and the printed line of `ios/tools/assert-bounded-egress.sh` that say LLM Root asks Apple about the age until the phone holds a root. |

### rr-operator-3462 — After declining, only 18 or older opens LLM Root

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** By rr-operator-3449 declining keeps LLM Root closed, and an error opens it. Somebody could decline, sign out of the Apple account and tap "Try again": Apple then gives an error. May that error open the app?
- **Decision:** No. After declining, only 18 or older opens the app, as after an age under 18.
- **Why:** The price was shown: an adult for whom Apple says "declined" without showing its question, and who then gets an error, has to close the app and open it again. A restart forgets the answer, since none is stored. Told with it: a start without a network may open the app on iOS 27 too.
- **Supersedes:** rr-operator-3449 (in part: an error after declining opens the app)

### rr-operator-3449 — LLM Root opens when Apple cannot give an age

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-3462
- **Question:** By rr-operator-3370 every error to the question for the age keeps LLM Root closed. In a simulator without an Apple account, Apple says that a check is required and then gives an error without showing its question. May the app open when Apple cannot give an age?
- **Decision:** Yes. An age under 18, declining and a network fault keep the app closed; any other error opens it. The screen's words stay. If declining opens the app in the attended run on a device, the change does not merge.
- **Why:** What was shown: an adult without an Apple account, or with a company account, could be shut out for good. The price was shown too: somebody under 18 who signs out of the Apple account first gets in, and before iOS 27 perhaps somebody who is offline.
- **Supersedes:** the part of rr-operator-3370 by which an error to the question for the age shows the screen
