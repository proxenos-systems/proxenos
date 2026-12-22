| Id | Date | Decision |
|---|---|---|
| rr-review-findings-plan-1 | 2026-12-22 | Operator: the review's Report step keeps its reader of a fenced JSON block and points it at the review agent's own last message; a review whose list cannot be read is red. [§](#rr-review-findings-plan-1--where-the-reviews-findings-are-read-from) |

### rr-review-findings-plan-1 — where the review's findings are read from

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** Since the action moved to v1.0.298, the CLI rewrites a review's findings, a JSON array, as a numbered list in the final message, and every review showed 0 findings and stayed green. May the Report step (`tools/review/report.py`) keep its hand-written reader of a fenced JSON block, on another message, or should the findings come another way?
- **Decision:** It keeps the reader. One more CLI flag, `--forward-subagent-text`, puts the review agent's own last message into the session's record, and the findings are read there and nowhere else, never from the numbered list. The check of each entry is stricter. A missing message or list, a damaged entry or more than one review agent makes the run red, without the marker the next `delta` starts from; only an explicit empty list means no findings. Such a run does not count as the pull request's review: its findings are answered by number and the review is asked for once more.
- **Why:** The two typed ways do not work with `/code-review` at this pin: the skill forbids the findings tool, and a JSON schema is never answered. A second session that copies the list could drop or change a finding unseen. A later pin can break this source again, but then the run is red instead of showing no findings.
- **Supersedes:** none
