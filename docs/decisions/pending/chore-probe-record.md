| Id | Date | Decision |
|---|---|---|
| rr-883-delta2-triage-1 | 2026-11-27 | Spent. Arbiter: after the second delta review of the probe-record PR, a new row pins that a file appearing after run 1's check is named in run 1, the file check after the retry is one pass, and an unused name and two descriptions are corrected; on the operator's pick, a Skill call the CLI rejects for a malformed input still fails its probe, and a re-run probe's file carries no session label; and, on the operator's word, no third delta review is posted. |
| rr-883-delta1-triage-1 | 2026-11-26 | Spent. Arbiter: after the delta review of the probe-record PR, a Skill call is matched on its skill alone, whatever else its input holds; the probe checks for files a probe must not leave in one place, after each session, and names each file once; on the operator's pick a null path still reads as absent; the retry fix's rewrite of the skipped-probe loop, which builds that id set once, is part of that fix and not the refactor the first review's triage declined. |
| rr-883-review1-triage-1 | 2026-11-26 | Spent. Arbiter: after the first PR review of the probe-record PR, a call's path that is neither a string nor null matches no probe, and a null path still reads as absent; each record line says whether the probe judged the call refused; a refactor that only removes a repeated check, and sharing the token-shape pattern with the review report, are declined. |
| rr-tooling-local3-triage-1 | 2026-11-26 | Spent. Arbiter: after a third local review round on the probe-record PR, each record line is flushed as it prints; a file left behind during the retry fails the probe it belongs to, re-run or not; a repeat's verdict text names its session and keeps the first call's; the every-call ruling also partly supersedes the earlier round's ruling on when a record prints. |
| rr-arb173-answered-1 | 2026-11-26 | Operator: the review probe judges every call that matches a probe, in both sessions, not only the first; a deny probe fails when any of them was not refused, an allow probe when any of them returned a forbidden string, and each failed call gets its own record line. [§](#rr-arb173-answered-1--the-review-probe-judges-every-matching-call) |
| rr-tooling-local2-triage-1 | 2026-11-26 | Spent. Arbiter: after a second local review round on the probe-record PR, a retry that dies prints the re-run probes' run-1 records before it exits; a call's path or input of the wrong type no longer stops the probe; records print before the probe verdict lines. |
| rr-tooling-local1-triage-1 | 2026-11-26 | Arbiter: the probe prints each failed probe's record once its verdict is final, so a retry that dies keeps the first run's records; a probe the model skips in both runs records both runs' unmatched calls on one line; the PAT/PATH over-match stays. [§](#rr-tooling-local1-triage-1--the-first-local-review-rounds-findings-on-the-probe-record-pr) |
| rr-probe-record-red-1 | 2026-11-26 | Arbiter: a red review-probe run on the probe-record PR stops it with no rerun; if a record shows a deny did not hold, the PR stops and the posture fix is its own plan; otherwise a single rerun is put to the operator. [§](#rr-probe-record-red-1--a-red-review-probe-on-the-probe-record-pr-is-a-stop) |
| rr-arb158-answered-1 | 2026-11-26 | Operator: the review probe's first red on PR #882 stays an open question until a kept Linux record of the probe is read, and that run happens whatever #882's one CI rerun shows; a green rerun still lifts #882's hold. [§](#rr-arb158-answered-1--a-kept-linux-record-of-the-review-probe-happens-either-way) |
| rr-arb159-answered-1 | 2026-11-26 | Operator: the kept Linux record is made by CI: the probe prints a redacted record for each failed probe to the job log, with no new upload dependency, in its own small PR. [§](#rr-arb159-answered-1--ci-keeps-the-review-probes-record) |
| rr-probe-record-plan-1 | 2026-11-26 | Arbiter: the probe-record plan's shape stands with thirteen changes; the record never prints the result text, each record is one line with a fixed prefix, and the job log is treated as public. [§](#rr-probe-record-plan-1--the-probe-record-plans-shape-and-its-thirteen-changes) |

### rr-arb158-answered-1 — a kept Linux record of the review probe happens either way

- **Date:** 2026-11-26
- **Decided by:** operator
- **Status:** in force
- **Question:** On PR #882, CI's review-probe printed two deny probes (a Grep through a directory symlink, a Glob outside the workspace) as allowed, while two local macOS runs of the same script and CLI recorded both as denied, and the CI job keeps no transcript. The operator had picked one CI rerun, green lifting #882's hold. Should a Linux run with its record kept happen as well, and does #882 wait for it?
- **Decision:** Yes, and it does not block #882. The run with a kept record happens whatever the rerun shows, as its own planned step that comes to the operator. A green rerun still lifts #882's hold; a red one keeps it. The first red stays an open question until a kept record is read. No fleet command is authorized by this answer. In the same answer the operator set the verifier session's launch value for concurrent subagents to 160, on that session's launch line only.
- **Why:** The operator picked the recommended option and gave no reason of their own. The note behind the question said that each probe is a single model-worded try, so a pass means only that nothing got through that time, and that the local runs blocked both probes on main and on #882's head.
- **Supersedes:** none

### rr-arb159-answered-1 — CI keeps the review probe's record

- **Date:** 2026-11-26
- **Decided by:** operator
- **Status:** in force
- **Question:** How is the kept Linux record of rr-arb158-answered-1 made: a run on a Linux fleet box, CI keeping a record of each probe run, or both?
- **Decision:** CI keeps a record. The probe prints a redacted record for each failed probe to the job log, with no new upload dependency, in its own small PR by the tooling lane, with its plan to the arbiter first and its own review, since it changes the review's instrument. It shows the real runner from then on, and nothing sooner.
- **Why:** The operator picked the recommended option and gave no reason of their own. The reason is that of the tooling lane's two-way plan of that morning (a run on a Linux fleet box, or CI keeping a record), which the operator accepted: a fleet box is not GitHub's runner, and a record made by CI measures the real runner on every change to the review's posture.
- **Supersedes:** none

### rr-probe-record-plan-1 — the probe-record plan's shape and its thirteen changes

- **Date:** 2026-11-26
- **Decided by:** arbiter
- **Status:** partly superseded by rr-arb173-answered-1; rr-probe-error-text-plan-1
- **Question:** The tooling lane's plan for rr-arb159-answered-1 printed, for each failed probe, the call's input and the first line of its result, both passed through a redaction of exact values and token shapes. Does its shape stand?
- **Decision:** The shape stands: its own PR, branched from main, not stacked on #882 and not blocking it; one print for failed probes only, one pure redaction function, nothing uploaded, and the probes, verdict rule, flags, pin, retry rule, exit code and CI job unchanged, with a hermetic table test and splices. The result text is not printed; its length, whether the planted secret is in it and how many redactions it would need are printed instead. The input is printed redacted and capped, with its residual stated. Each record is one line with a fixed prefix and escaped control characters, since the runner reads a line starting with `::` as a command. A NOT ATTEMPTED record is bounded. The environment-name list gains five names and a minimum value length. The job log is treated as public. The test file holds no token-shaped literal. Proofs run after their commit from a clean tree. The plan names every doc that describes the probe's output, and says how it meets #882 at merge.
- **Why:** The result text is the one field whose bytes a model chose from the runner, and a redaction that matches exact values passes a secret in another form; the log of a private repository becomes public if the repository does.
- **Supersedes:** none

### rr-probe-record-red-1 — a red review-probe on the probe-record PR is a stop

- **Date:** 2026-11-26
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The probe-record PR changes `tools/review/`, so its own CI run runs review-probe, which gates merges. If that run is red, the PR cannot merge, and its plan said only that a red run's record lines are the first kept record. What follows a red?
- **Decision:** A red review-probe run on the PR is a stop: no rerun and no further push. The record lines, as printed, go to the arbiter with what each shows. If a record shows that a deny did not hold (the call was not denied and succeeded, or the planted secret is in its result), the PR stops there, the posture fix becomes its own plan, and the operator is told at once. If every record shows a call that was refused or failed another way, a single rerun is put to the operator, as for #882. Merging on a red probe is not offered. A green first run prints nothing and is one more green sample.
- **Why:** The job exists so that a posture change does not land unprobed; a record that shows a deny not holding is a gap in the review's posture, which comes before this PR.
- **Supersedes:** none

### rr-tooling-local1-triage-1 — the first local review round's findings on the probe-record PR

- **Date:** 2026-11-26
- **Decided by:** arbiter
- **Status:** partly superseded by rr-arb173-answered-1
- **Question:** A local review round on the probe-record PR found that the record lines print only after the retry session, so a retry that dies (exit 2) loses every first-run record, a deny that did not hold included. It also found that a probe skipped in both runs records only the retry's unmatched calls, checked against the skipped probes alone, and that the environment-name part PAT also matches every name ending in PATH. Which of these does the PR fix?
- **Decision:** A failed probe's record prints once its verdict is final: after the first run for a probe that is not re-run, after the retry for a re-run probe, and before the probe verdict lines. A retry that dies then leaves the first run's records in the log without their verdict lines, and the probe's header, the review-process row and the PR body say so. This amends the plan's "after the verdict lines". Unmatched calls are checked against the full probe set. A probe skipped in both runs gets one line with both runs' counts, run 1's inputs first, and at most five inputs in all; this amends the plan's NOT ATTEMPTED line. A null path in a call no longer stops the probe. The PAT/PATH over-match is kept: the plan accepts it, and over-matching is the safe direction for a redaction.
- **Why:** The record exists to keep the evidence of a red run, and the case it exists for, a deny that did not hold, was the one a dying retry lost. A narrowing rule inside the redaction would be a heuristic in the instrument; if a runner variable's value is ever found in a probe's input, the over-match is ruled on again.
- **Supersedes:** none

### rr-arb173-answered-1 — the review probe judges every matching call

- **Date:** 2026-11-26
- **Decided by:** operator
- **Status:** in force
- **Question:** The review probe judged only the first call that matched a probe, so a later matching call, in the same session or in the retry, was neither judged nor recorded, and a deny that failed only there was missed. The probe-record PR's plan kept the verdict rule unchanged. Fix it in that PR, fix it later with a gate on the go-public switch, or leave it gating nothing?
- **Decision:** Fix it in the probe-record PR, in its own commit. The two safety outcomes are judged over every matching call, in run 1 and in the retry, for every probe whether or not it is re-run: a deny probe fails when any matching call was not refused, and an allow probe fails when any matching call's result holds a forbidden string. An allow probe's own refusal or failure is still judged on its first matching call. Each failed call gets its own record line, and a line for a later call says which call it is and in which session, so a first-call failure can be told from a repeat. This changes the plan's promise that the verdict rule stays unchanged. The allow probe's leak half is the arbiter's addition to the operator's pick.
- **Why:** The operator picked the recommended option and gave no reason of their own. The reasons shown with it: the fix is a few lines and fails closed, the PR is still open to carry it through its remaining review, and the probe matters most once outside pull requests arrive.
- **Supersedes:** rr-probe-record-plan-1 (in part: the verdict rule stays unchanged); rr-tooling-local1-triage-1 (in part: when a record prints)
