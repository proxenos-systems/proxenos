| Id | Date | Decision |
|---|---|---|
| rr-tracker-nopin-1 | 2026-12-17 | Operator: a Fixed close line may read `pin none <reason>; run none` for a fix no test can pin by design, its evidence written in the item; this one widening of the close-line reader is approved under the hand-parser ban, and no other. [§](#rr-tracker-nopin-1--a-fixed-close-line-for-a-fix-no-test-can-pin) |
| rr-963-ci-1 | 2026-12-17 | Arbiter: a join-leave test that passed only on its retry in one Windows CI job of #963's run is filed as an owed item for a cause look, with no retry setting, expected-flake mark, timeout or skip. [§](#rr-963-ci-1--a-retry-only-pass-is-filed-for-a-cause-look) |
| rr-963-plan-2 | 2026-12-17 | Operator and arbiter: t13/170 is filed Fixed after #963 merges, in the tracker PR that adds the `pin none` close line, not in #963; this supersedes rr-t13-170-plan-1's clause that the item is filed as Fixed in the same PR. [§](#rr-963-plan-2--t13170-is-filed-fixed-in-the-tracker-pr-after-963) |

### rr-tracker-nopin-1 — a Fixed close line for a fix no test can pin

- **Date:** 2026-12-17
- **Decided by:** operator (the form and the approval); arbiter (the `record` refusal, as the form implies)
- **Status:** in force
- **Question:** The close-line lint requires a Fixed item's `pin` to name a test and its `run` to cite a panoptest run. A fix that no test can pin by design, such as a build setting that changes how long tests take but not their verdict, then had no honest Fixed form and could only be filed Owed, though it had shipped. How does such a fix close?
- **Decision:** `closeLineFindings` accepts `pin none <reason>` only together with `run none`; the evidence is written as words in the item. Every other `pin` and `run` value reads as before. `pin none` with no reason, `pin none` with a run, `run none` with a pin, and a `record` beside `run none` are each refused with a finding that says why. The operator approved exactly this widening under the hand-parser ban; moving the close fields into front matter read by a YAML or JSON library with a schema was named and declined.
- **Why:** A shipped fix is not Owed. Keeping `run` strictly `none` means no run ever reads as the proof of a pin that does not exist, and a fix a test could pin still needs that test.
- **Supersedes:** none

### rr-963-ci-1 — a retry-only pass is filed for a cause look

- **Date:** 2026-12-17
- **Decided by:** arbiter
- **Status:** in force
- **Question:** In #963's CI run, `leave_refuses_a_record_that_is_not_this_machines` read FLAKY on Windows: its first attempt failed, the retry passed, and the log holds no output from the failure. What happens to it?
- **Decision:** It is filed as an owed item in the tracker PR that follows #963, for a cause look. Nothing that would hide it (a retry setting, an expected-flake mark, a raised timeout or a skip) is added before a cause is named.
- **Why:** A suspected flake gets its cause named before any workaround; one retry-only pass with no output is not a cause.
- **Supersedes:** none

### rr-963-plan-2 — t13/170 is filed Fixed in the tracker PR, after #963

- **Date:** 2026-12-17
- **Decided by:** operator (a shipped fix is not filed Owed; a separate tracker PR, after #963 merges); arbiter (the lane and its scope)
- **Status:** in force
- **Question:** #963 ships t13/170's fix, a build setting no test can pin, so the close line's `pin` and `run` had nothing to name, and filing the item Owed was refused for a fix that had shipped. Where and in what form is t13/170 filed?
- **Decision:** #963 merges without the item. The tracker PR that adds `pin none <reason>; run none` (rr-tracker-nopin-1) then files t13/170 as Fixed in that form, citing #963, with the timing evidence written in the item. This supersedes rr-t13-170-plan-1's clause "The item is filed as Fixed in the same PR"; the rest of that ruling stands.
- **Why:** A shipped fix is not Owed, and the honest Fixed form needed the tracker change first; keeping the tracker change out of #963 kept #963 to its one setting.
- **Supersedes:** rr-t13-170-plan-1 (in part: the item is filed as Fixed in the same PR)
