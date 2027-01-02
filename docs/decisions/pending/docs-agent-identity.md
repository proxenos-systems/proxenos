| Id | Date | Decision |
|---|---|---|
| rr-operator-3486 | 2026-12-29 | Operator: agent sessions get a GitHub user account of their own, with write access to the two public repositories only; a second tag ruleset lets only a repository admin create a `v*` tag. [§](#rr-operator-3486--agent-sessions-get-a-github-account-of-their-own) |

### rr-operator-3486 — agent sessions get a GitHub account of their own

- **Date:** 2026-12-29
- **Decided by:** operator
- **Status:** in force
- **Question:** By rr-go-public-set-2 a separate GitHub identity for agent sessions is due before the first tagged release or before outside pull requests open. Which kind of identity, with which rights, and when?
- **Decision:** A user account, not a GitHub App. It is an outside collaborator with the write role on `proxenos` and `panoptest` and has no access to any other repository. A second tag ruleset on `v*` lets only a repository admin create such a tag; the first one, without any bypass, stays. At the end the operator's own login is taken out of the sessions' reach, in a step with a go of its own. All of it comes before the first `v*` tag.
- **Why:** The reasons shown: every commit has to be signed, and an App could sign only commits made through GitHub's API; GitHub itself then refuses the sessions a new `v*` tag, the deployment approval and a change of the repository's rules. The price was shown: the write role also allows publishing a Release, so for that step the hook stays the only guard. Found in the review of this entry's pull request: the same holds for every other write to a Release and for the repository's own Actions secrets and variables.
- **Supersedes:** none; it carries out rr-go-public-set-2 and adds to rr-w1-3.
