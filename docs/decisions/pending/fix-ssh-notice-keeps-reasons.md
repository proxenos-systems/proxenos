| Id | Date | Decision |
|---|---|---|
| rr-0214-notice-reasons-1 | 2026-12-27 | Operator: the sandbox's SSH refusal notice keeps every reason instead of the latest one, and the words for a declined request say not to retry it or use the key for the same destination again. [§](#rr-0214-notice-reasons-1--the-ssh-refusal-notice-keeps-every-reason) |

### rr-0214-notice-reasons-1 — the SSH refusal notice keeps every reason

- **Date:** 2026-12-27
- **Decided by:** operator
- **Status:** in force
- **Question:** `/run/proxenos/agent-refusal` held one line, the latest refusal. In the attended runs of future/0214 a second refusal replaced the operator's decline, and one agent reported the wrong reason; another read the decline and then asked for the same key through another command. What changes first?
- **Decision:**
  1. The file holds one line for each key and reason, the newest first. At most 16 keys that a grant covers have lines of their own; all other refusals share one line for each reason.
  2. The words for a declined request become: "the operator declined this request; do not retry it or use this key for the same destination again, in any command, without asking your user". The operator ruled on these words twice that day: the first form did not say "do not retry it", and the review of #1126 showed that a commit or tag signature has no destination.
- **Why:** The reasons shown: a decline must stay readable after a later refusal, and a sandbox must not be able to push it out. The operator gave none of their own.
- **Supersedes:** none
