| Id | Date | Decision |
|---|---|---|
| rr-review-findings-plan-1 | 2026-12-22 | Operator: the review's Report step keeps its reader of a fenced JSON block and points it at the review agent's own last message; a review whose list cannot be read is red. [§](#rr-review-findings-plan-1--where-the-reviews-findings-are-read-from) |
| rr-review-findings-round-1 | 2026-12-22 | Operator: the review agent's last message must hold exactly one JSON block and no other code fence; anything else makes the review red. [§](#rr-review-findings-round-1--one-block-and-no-other-code-fence) |

### rr-review-findings-plan-1 — where the review's findings are read from

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** Since the action moved to v1.0.298, the CLI rewrites a review's findings, a JSON array, as a numbered list in the final message, and every review showed 0 findings and stayed green. May the Report step (`tools/review/report.py`) keep its hand-written reader of a fenced JSON block, on another message, or should the findings come another way?
- **Decision:** It keeps the reader. One more CLI flag, `--forward-subagent-text`, puts the review agent's own last message into the session's record, and the findings are read there and nowhere else, never from the numbered list. The check of each entry is stricter. A missing message or list, a damaged entry or more than one review agent makes the run red, without the marker the next `delta` starts from; only an explicit empty list means no findings. Such a run does not count as the pull request's review: its findings are answered by number and the review is asked for once more.
- **Why:** The two typed ways do not work with `/code-review` at this pin: the skill forbids the findings tool, and a JSON schema is never answered. A second session that copies the list could drop or change a finding unseen. A later pin can break this source again, but then the run is red instead of showing no findings.
- **Supersedes:** none

### rr-review-findings-round-1 — one block and no other code fence

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** The reader took the last complete JSON block of the review agent's last message. If the message held an empty list first and then a findings list whose code fence was cut or not labelled, the review was green with 0 findings. May the hand-written reader refuse such a message?
- **Decision:** Yes. The message must hold exactly one JSON block and no other code fence, or the run is red. The pattern that finds the block does not change, and nothing more is read out of the message.
- **Why:** A lost list must not look like "no findings". Such a message was made up, not seen: all six recorded ones hold one block and no other fence. The cost is one more review when an agent shows a code sample beside its list. A Markdown library would be a new dependency in the step that holds the token that posts to pull requests, and the check for exactly one block would still be ours.
- **Supersedes:** none
