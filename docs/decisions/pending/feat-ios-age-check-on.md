| Id | Date | Decision |
|---|---|---|
| rr-operator-3491 | 2026-12-29 | Operator: where an age check is required, LLM Root opens on every age of 18 or older that Apple reports, also on one that the person set. [§](#rr-operator-3491--every-18-or-older-that-apple-reports-opens-llm-root) |
| rr-operator-3474 | 2026-12-29 | Operator: where Apple says that an age check is required and the phone holds no root, only a confirmed 18 or older opens LLM Root. Approved with it: the note at item 3 of the data inventory of `byzantion/phase-10`. [§](#rr-operator-3474--only-a-confirmed-18-or-older-opens-llm-root) |
| rr-operator-3463 | 2026-12-28 | Spent. Operator: approved the note in section 5 of ADR 0028 and at requirement 10 of `byzantion/phase-10`, and a changed sentence in the note at that phase's criterion 8: LLM Root asks Apple about the age until the phone holds a root, and that adds no origin of the app's own. |
| rr-operator-3462 | 2026-12-28 | Operator: after somebody declines Apple's question for the age, only 18 or older opens LLM Root; a later error does not. [§](#rr-operator-3462--after-declining-only-18-or-older-opens-llm-root) |
| rr-operator-3449 | 2026-12-28 | Operator: before a root exists, LLM Root opens when Apple cannot give an age; an age under 18, declining and a network fault keep it closed. Approved with it: the notice on the age question in `docs/beta/README.md`. [§](#rr-operator-3449--llm-root-opens-when-apple-cannot-give-an-age) |
| rr-operator-3431 | 2026-12-28 | Spent. Operator: approved the sentence in `docs/architecture/invariants.md`, the note at criterion 8 of `byzantion/phase-10` and the printed line of `ios/tools/assert-bounded-egress.sh` that say LLM Root asks Apple about the age until the phone holds a root. |

### rr-operator-3491 — Every 18 or older that Apple reports opens LLM Root

- **Date:** 2026-12-29
- **Decided by:** operator
- **Status:** in force
- **Question:** By rr-operator-3474 only a confirmed 18 or older opens LLM Root. Apple also says how an age was set: by the person, or confirmed with a selfie, a credit card or a government ID. Does an age count that the person set?
- **Decision:** Yes. Every 18 or older that Apple reports opens the app. The rest of rr-operator-3474 stays.
- **Why:** The reasons shown: where the law applies, Apple confirms the age of the account's holder, and no adult is shut out because of how their age was set. The price was shown: if Apple passes on an age that the person set, somebody under 18 who set a wrong one gets in.
- **Supersedes:** rr-operator-3474 (in part: the word "confirmed")

### rr-operator-3474 — Only a confirmed 18 or older opens LLM Root

- **Date:** 2026-12-29
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-3491
- **Question:** By rr-operator-3449 an error to the question for the age opens LLM Root, and by rr-operator-3462 it does not after somebody declined. That takes special code for each error and for earlier answers. May the rule be strict instead?
- **Decision:** Yes. Where Apple says that a check is required and the phone holds no root, only a confirmed 18 or older opens the app. A decline, an error or no answer keeps the screen, and "Try again" asks Apple again. If Apple cannot say whether a check is required, the app opens, as before.
- **Why:** The reasons shown: it removes most of the special code. The price was shown: an adult whose Apple account cannot give an age stays out until they use another one.
- **Supersedes:** rr-operator-3462; rr-operator-3449 (in part: an error opens the app; the notice in `docs/beta/README.md` stays). The part of rr-operator-3370 that rr-operator-3449 replaced is in force again.

### rr-operator-3462 — After declining, only 18 or older opens LLM Root

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** superseded by rr-operator-3474
- **Question:** By rr-operator-3449 declining keeps LLM Root closed, and an error opens it. Somebody could decline, sign out of the Apple account and tap "Try again": Apple then gives an error. May that error open the app?
- **Decision:** No. After declining, only 18 or older opens the app, as after an age under 18.
- **Why:** The price was shown: an adult for whom Apple says "declined" without showing its question, and who then gets an error, has to close the app and open it again. A restart forgets the answer, since none is stored. Told with it: a start without a network may open the app on iOS 27 too.
- **Supersedes:** rr-operator-3449 (in part: an error after declining opens the app)

### rr-operator-3449 — LLM Root opens when Apple cannot give an age

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** partly superseded by rr-operator-3462; rr-operator-3474
- **Question:** By rr-operator-3370 every error to the question for the age keeps LLM Root closed. In a simulator without an Apple account, Apple says that a check is required and then gives an error without showing its question. May the app open when Apple cannot give an age?
- **Decision:** Yes. An age under 18, declining and a network fault keep the app closed; any other error opens it. The screen's words stay. If declining opens the app in the attended run on a device, the change does not merge.
- **Why:** What was shown: an adult without an Apple account, or with a company account, could be shut out for good. The price was shown too: somebody under 18 who signs out of the Apple account first gets in, and before iOS 27 perhaps somebody who is offline.
- **Supersedes:** the part of rr-operator-3370 by which an error to the question for the age shows the screen
