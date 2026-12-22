| Id | Date | Decision |
|---|---|---|
| rr-review-findings-plan-1 | 2026-12-22 | Operator: the review's Report step keeps its reader of a fenced JSON block and points it at the review agent's own last message; a review whose list cannot be read is red. [§](#rr-review-findings-plan-1--where-the-reviews-findings-are-read-from) |
| rr-review-findings-round-1 | 2026-12-22 | Operator: the review agent's last message must hold exactly one JSON block and no other code fence; anything else makes the review red. [§](#rr-review-findings-round-1--one-block-and-no-other-code-fence) |
| rr-review-findings-round-2 | 2026-12-22 | Operator: `threads.sh close-round` looks at every status comment of a run, not only the first; the paragraph on a red review is made exact in two places. [§](#rr-review-findings-round-2--every-status-comment-of-a-run) |
| rr-1021-default-model-1 | 2026-12-22 | Operator: `/review` runs on `claude-opus-5-6` by default, named by its full id, once measured to work with the pinned tool. [§](#rr-1021-default-model-1--the-default-model-of-review) |
| rr-1021-low-1 | 2026-12-22 | Operator: `/review` refuses the effort `low` with a reply, and runs nothing. [§](#rr-1021-low-1--review-low-is-refused) |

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

### rr-review-findings-round-2 — every status comment of a run

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** A re-run on GitHub keeps the run id and posts a second status comment, and `tools/review/threads.sh close-round` took the number of inline findings from the first one only. A round whose second comment said that the findings were not read could close as clean. May the script look at each of them? And may two phrases of the paragraph on a red review in `docs/build/review-process.md` change?
- **Decision:** Yes to both. The same pattern reads the same field in every status comment of the run. The round is refused, unless `--legacy` is given, when one of them gives no count, or when a count is above 0 and no finding carries a marker. The paragraph now says that the final message is shown "if there is one", and names a run "none of whose findings got a thread".
- **Why:** The script already fetched every comment. The fault is older than this change and was not seen. One effect of this rule was not named in the question: a run whose Report step crashed after it had posted needs `--legacy` even when every thread is answered. It follows from the rule, and findings without a thread are lost in such a crash. The two phrases were inexact when there is no final message, and when GitHub refuses the posts.
- **Supersedes:** none

### rr-1021-default-model-1 — the default model of /review

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** `/review` ran on `claude-opus-5-5` when its request named no model. Should the default move to `claude-opus-5-6`?
- **Decision:** Yes, if it works with the CLI that the pinned action bundles. The default stays a full model id, not an alias.
- **Why:** CLI 2.1.345 does not name this model in its program, so it was measured first, outside GitHub, with the workflow's own flags. Six reviews at medium and high, on a planted fault, a clean change and a past pull request, each ended in a list that the Report step can read, an explicit empty one on the clean change. The alias `opus` resolves in that CLI and would move with the pin.
- **Supersedes:** none

### rr-1021-low-1 — /review low is refused

- **Date:** 2026-12-22
- **Decided by:** operator
- **Status:** in force
- **Question:** At effort `low` the pinned tool ends in plain lines, or in `(none)`, not in a JSON list, so every such review is red. That held in all eleven measured runs, on five models. Should the workflow refuse the request?
- **Decision:** Yes. The parse job answers that `low` is not available and names the levels that work, before a review job starts. Nothing else about how a request is read changes.
- **Why:** A review that can only end red costs a run and gives no threads. Reading the plain lines would need a new hand-written reader.
- **Supersedes:** none
