| Id | Date | Decision |
|---|---|---|
| rr-operator-3272 | 2026-12-28 | Operator: LLM Root's "Renew certificates" button and its words are approved; the request it prepares is not defined in the shared Rust code. [§](#rr-operator-3272--renew-certificates-on-the-phone) |
| rr-operator-3316-2 | 2026-12-28 | Operator: the message for a request that is out of date also fits one that was prepared on the phone. [§](#rr-operator-3316-2--a-request-that-is-out-of-date) |
| rr-operator-3366 | 2026-12-28 | Operator: LLM Root says what a phone without a record of its machines can do; invariants.md names it as a third composer. [§](#rr-operator-3366--a-phone-without-a-record-and-the-third-composer) |
| rr-operator-3374 | 2026-12-28 | Operator: invariants.md names the list of signed files too as what shows a rolled-back record on LLM Root, and mesh.md gets a headline on that composer. [§](#rr-operator-3374--the-list-of-signed-files-too-and-a-headline) |

### rr-operator-3272 — "Renew certificates" on the phone

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** LLM Root can prepare the request that renews every machine's certificate from its own record. Are the words right? The plan of 2026-12-16 also put the definition of that request into the shared Rust code, so that both phone apps prepare the same bytes: may that part be left out?
- **Decision:** The words are approved: the button, the line under it, "Prepared here" in the review, the three refusals and the changelog sentence. The shared definition is left out. The rules that an Android app has to follow are written down in the plan instead.
- **Why:** What was shown: the prepared request never leaves the phone, and nobody compares its bytes. Every phone passes it through the checks that a file gets.
- **Supersedes:** the answer to Q4 in `docs/prds/phone-ux/composer-and-review-plan.md` ("where the definition lives"), for Renew only

### rr-operator-3316-2 — a request that is out of date

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** When the phone's records change while a request is open, LLM Root signs nothing and tells the person to import the request again. A request that was prepared on the phone cannot be imported. May that sentence in the guarded signing code change, with its one line in the guard's list?
- **Decision:** Yes, letter for letter: that sentence and that one line, no other guarded line.
- **Why:** What was shown: the old sentence beside the new one, and the state in which it is read.
- **Supersedes:** none

### rr-operator-3366 — a phone without a record, and the third composer

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** When LLM Root has no readable record of the machines, "Renew certificates" told the person to import a request from a computer. The signing refuses that request too, because it names existing machines. May the sentence say what is possible instead, also where a machine is added? And may invariants.md say that the phone now prepares a renewal itself, and which protections hold on that path?
- **Decision:** Yes, letter for letter: both sentences (the one for adding a machine comes with that feature), and the paragraph on LLM Root as a third composer.
- **Why:** What was shown: the old sentence beside the new one, and the engine's refusal. The second half of the new sentence stands on the review screen already.
- **Supersedes:** the first of the three refusals approved in rr-operator-3272

### rr-operator-3374 — the list of signed files too, and a headline

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** The paragraph approved in rr-operator-3366 said that on a renewal only the restore witness and the anchor surface a restored or rolled-back record. A signing also refuses when the phone's list of signed files holds this epoch or a later one, signed by this root. May the sentence name all three? And may `.claude/rules/mesh.md` get one bullet that names LLM Root as a composer of renewals alone?
- **Decision:** Yes to both, letter for letter.
- **Why:** What was shown: the old words beside the new ones, and that the old sentence promised less protection than there is.
- **Supersedes:** the last sentence of the paragraph approved in rr-operator-3366
