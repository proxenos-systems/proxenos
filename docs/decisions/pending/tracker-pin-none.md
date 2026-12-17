| Id | Date | Decision |
|---|---|---|
| rr-tracker-nopin-1 | 2026-12-17 | Operator: a Fixed close line may read `pin none <reason>; run none` for a fix no test can pin by design, its evidence written in the item; this one widening of the close-line reader is approved under the hand-parser ban, and no other. [§](#rr-tracker-nopin-1--a-fixed-close-line-for-a-fix-no-test-can-pin) |
| rr-963-ci-1 | 2026-12-17 | Arbiter: a join-leave test that passed only on its retry in one Windows CI job of #963's run is filed as an owed item for a cause look, with no retry setting, expected-flake mark, timeout or skip. [§](#rr-963-ci-1--a-retry-only-pass-is-filed-for-a-cause-look) |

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
