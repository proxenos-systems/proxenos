| Id | Date | Decision |
|---|---|---|
| rr-operator-3264 | 2026-12-28 | Operator: the version in a built-in recipe is a minimum: the one that its launch was tested with. A newer one that is installed stays. [§](#rr-operator-3264--the-version-as-a-minimum) |
| rr-operator-3275 | 2026-12-28 | Operator: the recipes of Pi and OpenCode name the user's own local model as the default. [§](#rr-operator-3275--the-default-model-of-pi-and-opencode) |
| rr-operator-3289 | 2026-12-28 | Operator: the built-in Claude Code recipe sets a placeholder token, so that it starts without a key. [§](#rr-operator-3289--a-placeholder-token-for-claude-code) |
| rr-operator-3276 | 2026-12-28 | Operator: the first release waits until Pi and OpenCode answer when opened from the app. [§](#rr-operator-3276--the-release-waits-for-pi-and-opencode) |
| rr-operator-3336 | 2026-12-28 | Operator: the launch adds Claude Code's placeholder token, only where no real key is; the recipe does not hold it. [§](#rr-operator-3336--the-launch-adds-claude-codes-placeholder-token) |
| rr-operator-3398 | 2026-12-28 | Operator: the Linux guest's system-call list allows the four inotify calls. [§](#rr-operator-3398--the-linux-guest-allows-inotify) |

### rr-operator-3264 — the version as a minimum

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** The recipes of Pi and OpenCode installed one exact version, and a launch put it back over a newer one. Should our version be the only one or the lowest one?
- **Decision:** The lowest one: it is the version that the launch was tested with, and an installed newer one stays across launches. Not part of it: a way to update recipes that are already stored, and a limit for Claude Code, which stays on the newest version.
- **Why:** None given beyond the decision.
- **Supersedes:** none

### rr-operator-3275 — the default model of Pi and OpenCode

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** Opened in a terminal, both agents start on an OpenAI model and give no answer. May their setups name the user's own local model as the default?
- **Decision:** Yes, for both, in the change that brings the new versions, with one repeat of the local terminal test. Not part of it: recipes that are already stored.
- **Why:** None given beyond the decision.
- **Supersedes:** none

### rr-operator-3289 — a placeholder token for Claude Code

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** With a placeholder in `ANTHROPIC_AUTH_TOKEN`, Claude Code started in a terminal and answered from a local model without a key. May the built-in recipe set it?
- **Decision:** Yes, with the placeholder that Proxenos already uses, as a commit of its own, with a test that it never enters a recipe with a real key and one round of Claude Code in the next terminal test. Not part of it: recipes that are already stored.
- **Why:** None given beyond the decision.
- **Supersedes:** none

### rr-operator-3276 — the release waits for Pi and OpenCode

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** Pi and OpenCode do not answer when a user opens them from the app. Does the first release wait for that?
- **Decision:** Yes, both must answer. Claude Code does not hold the release; Setup says that it does not work yet and does not recommend it.
- **Why:** None given beyond the decision.
- **Supersedes:** none

### rr-operator-3336 — the launch adds Claude Code's placeholder token

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** The built-in Claude Code recipe carried the placeholder token itself. A key that a user added to that recipe then stood beside it. Where should the token come from?
- **Decision:** From the launch, only for a recipe that uses our own endpoint and has no real key. The recipe does not hold it. With a test and one more short terminal round of Claude Code.
- **Why:** What was shown: Claude Code may use a placeholder beside a real key instead of the key. From the launch it goes only where no key is, and it also reaches recipes that are already stored.
- **Supersedes:** rr-operator-3289, as far as the recipe itself sets the token

### rr-operator-3398 — the Linux guest allows inotify

- **Date:** 2026-12-28
- **Decided by:** operator
- **Status:** in force
- **Question:** OpenCode 2 watches its files and gives no answer in a Linux sandbox, because the guest's system-call list refuses inotify. May the list allow it?
- **Decision:** Yes, for `inotify_init`, `inotify_init1`, `inotify_add_watch` and `inotify_rm_watch`, in the Linux guest only. Not part of it: any other call, `fanotify`, and the guests on macOS and Windows.
- **Why:** What was shown: a watch needs only read permission on the path and no capability, it stays inside the sandbox's own virtual machine, and the default profiles of Docker and Podman allow the same four calls.
- **Supersedes:** none
