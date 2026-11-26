| Id | Date | Decision |
|---|---|---|
| rr-tooling-merge-read-1 | 2026-11-26 | Arbiter: in `touched`, a merge after a pin's trailer is read by its own resolution only when every parent but the first is on the base; any other merge, a side branch's, is read as a plain change from its first parent. [§](#rr-tooling-merge-read-1--touched-reads-a-merge-by-its-own-resolution-only-when-it-merges-the-base) |
| rr-tooling-plan-2 | 2026-11-26 | Operator: approved by name the evidence README's `touched` rule sentence, under which a trailer re-verifies a pin only from a commit at or after the last commit that changes it; the primary-checkout guard is built as proposed; the CLAUDE.md commit-message bullet becomes two bullets, the approved sentences word for word. [§](#rr-tooling-plan-2--the-touched-rule-sentence-the-primary-checkout-guard-and-the-two-commit-message-bullets) |
| rr-tooling-plan-1 | 2026-11-26 | Arbiter: the tooling lane's plan proceeds: a `Re-verified:` trailer covers a pin's changes in its own commit and the commits before it, a merge is read as rr-tooling-merge-read-1 says, and future/0314 stays a separate item. [§](#rr-tooling-plan-1--a-trailer-covers-a-pins-changes-up-to-its-own-commit) |

### rr-tooling-merge-read-1 — touched reads a merge by its own resolution only when it merges the base

- **Date:** 2026-11-26
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Under the ordered cover, `touched` read every merge after a pin's trailer by the lines its result changes against every parent. A side branch that changes a pin, merged into the PR's branch after the trailer, changes only lines equal to that parent, so the earlier trailer would cover a change made after it. Which merges get that reading?
- **Decision:** Only a merge whose parents other than the first are all ancestors of the base the check runs against (a merge of the base) is read by its own resolution. Any other merge is read as a plain change from its first parent, so a pin change it brings in needs a trailer at or after it. A self-test row pins the side-branch case.
- **Why:** What a merge of the base brings in was the base's own PR's to answer; a side branch's change is the PR's own.
- **Supersedes:** none

### rr-tooling-plan-2 — the touched rule sentence, the primary-checkout guard and the two commit-message bullets

- **Date:** 2026-11-26
- **Decided by:** operator
- **Status:** in force
- **Question:** The tooling lane's plan put three things to the operator: the new wording of the approved `touched` rule sentence in `tools/evidence/README.md`; whether to build a guard against edits to the primary checkout, and its scope and escape; and the shape of the CLAUDE.md commit-message bullet, which at six wrapped lines would be the only Workflow-conventions bullet over four.
- **Decision:** (1) The sentence reads "unless a commit in the range, at or after the last commit that changes that pin, re-verifies it in one of three forms"; the parenthesis after it is unchanged, and a sentence on how a merge is read comes to the operator separately. (2) The guard is built as proposed: a PreToolUse hook on the edit tools that refuses an edit to a tracked file, or a new file git does not ignore, of the primary checkout while its HEAD is `main`; Bash is out of scope; a person's escape is a command typed with `!` in the prompt or a session launched with `PROXENOS_ALLOW_PRIMARY_EDIT=1`; it fails open on a git error. (3) The bullet becomes two: the bold lead alone, then a bullet holding the two approved sentences word for word.
- **Why:** The operator picked the recommended options and gave no reason of their own. The reasons are the plan's and the arbiter's, which the operator accepted: the rule sentence must say what the stricter check does; a recall rule against fixers landing in the primary had already failed once; the four-line shape holds across the section.
- **Supersedes:** none

### rr-tooling-plan-1 — a trailer covers a pin's changes up to its own commit

- **Date:** 2026-11-26
- **Decided by:** arbiter
- **Status:** in force
- **Question:** `evidence.mjs touched` passed a pin once any matching `Re-verified:` trailer sat in the range, so a later commit's change to an already-signed pin went unflagged. What counts as covered, and does future/0314 (a renamed pin loses its guard) fold in?
- **Decision:** A trailer covers a pin's changes in its own commit and the commits before it; a change in a later commit needs a trailer at or after that commit. Merges are read as rr-tooling-merge-read-1 says. The merged PRs and open branches the stricter check would flag are reported in the PR and none is acted on. future/0314 stays a separate item.
- **Why:** A trailer is written for the change in front of it; a later change to the same pin was never re-verified.
- **Supersedes:** none
