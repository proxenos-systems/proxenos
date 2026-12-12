| Id | Date | Decision |
|---|---|---|
| rr-go-public-b2-2 | 2026-12-11 | Arbiter: routing a fork's pull request to hosted runners is a requirement of the visibility flip, not of opening outside contributions; `preflight` decides once with a `self_hosted_ok` output that every lever reads, merge-queue runs included; this repository's own pull requests keep the self-hosted lanes; `enqueue.sh` gains a cross-repository refusal; and the pull request says the expression is not the security control. [§](#rr-go-public-b2-2--fork-routing-is-a-flip-requirement) |
| rr-kickoffs-b2-archive-1 | 2026-12-11 | Arbiter: the merge-queue decision covers every pull request in the group's tree, fails closed on any that cannot be determined, and reads no commit-message text; one queue entry built at a time is out of scope. [§](#rr-kickoffs-b2-archive-1--the-queue-decision-covers-the-whole-group) |
| rr-b2-plan-1 | 2026-12-11 | Arbiter: the plan is cleared: the queue decision walks the group head's first-parent chain down to `main` and reads the pull request behind each queue merge commit; the hosted `linux` lane is checked once, by a throwaway draft pull request, before the routing merges. [§](#rr-b2-plan-1--the-first-parent-walk-and-the-hosted-linux-probe) |
| rr-b2-r1-triage-1 | 2026-12-11 | Arbiter: the first local review's findings are fixed in one commit: the workflow table's runner check becomes an allow-list, the queue walk also requires an open pull request at each entry's head, is capped and time-bounded and writes its answer only at the end, and a fork pull request at, or built on, a queued pull request's head downgrading its queue run to hosted stays as a stated residual. [§](#rr-b2-r1-triage-1--the-first-local-reviews-fixes) |
| rr-b2-r2-triage-1 | 2026-12-11 | Arbiter: the second local review's findings are fixed in one commit: the workflow table fails closed on any trigger form it does not parse, and a queue run routed hosted when the entry ahead merges mid-run is a stated residual. [§](#rr-b2-r2-triage-1--the-second-local-reviews-fixes) |
| rr-b2-option-a-1 | 2026-12-11 | Operator, via the arbiter: the workflow table's trigger-reading check on other workflows gives way to a plain line lint over every workflow file, stated as a check against mistakes and not a security boundary; the boundary at the flip is the repository's settings and review. [§](#rr-b2-option-a-1--a-line-lint-not-a-boundary) |
| rr-b2-option-a-2 | 2026-12-11 | Arbiter: the lint's self-hosted rule reads self-hosted as a runner label (a list item or a quoted value outside a comparison), not as a word in prose; its exceptions are named by file and exact line. [§](#rr-b2-option-a-2--self-hosted-as-a-label) |
| rr-931-review1-triage-2 | 2026-12-12 | Operator, via the arbiter: the merge queue stays on owned hardware and only a fork's pull request runs hosted, so the route step decides pull requests alone and the queue walk goes; the first review's lint fixes land with it. [§](#rr-931-review1-triage-2--the-queue-stays-on-owned-hardware) |
| rr-931-delta1-triage-1 | 2026-12-12 | Operator, via the arbiter: a fork's pull request is never enqueued, and preflight fails a merge-queue run whose newest entry is a fork's pull request or cannot be read; the PRD's REL-3 flip part is amended to say so, with the residual stated. [§](#rr-931-delta1-triage-1--a-forks-pull-request-is-never-enqueued) |
| rr-931-prd-amend-1 | 2026-12-12 | Arbiter: the REL-3 flip-part amendment is accepted with its headline narrowed to what the residual allows: a fork's pull request's own runs are GitHub-hosted, and a fork's pull request is never enqueued. [§](#rr-931-prd-amend-1--the-amended-headline-claims-no-more-than-the-residual-allows) |
| rr-931-delta2-triage-1 | 2026-12-12 | Arbiter: the second follow-up review's four findings are text: the queue residual is a window of minutes, not seconds; the tripwire holds only while a fork leaves the workflow files unedited, so never enqueueing a fork's pull request, with the self-hosted runner cutover, is the only control against a hostile one; only the newest entry is checked; and rr-rel3-split-1's flip-part text stands amended. [§](#rr-931-delta2-triage-1--the-tripwire-claims-only-what-it-checks) |
| rr-931-textround-triage-1 | 2026-12-12 | Arbiter: the local round on the text commit found no correctness finding; its minor and three of its nits are fixed in words, so every mirror names both controls against a hostile fork in the queue, and the residual's claim that a later entry's run goes to completion narrows, on the operator's pick, to its reaching owned hardware. [§](#rr-931-textround-triage-1--every-mirror-names-both-controls) |
| rr-931-s15-row-1 | 2026-12-12 | Operator, via the arbiter: the table check that fails a job outside LEVERS whose timeout reads a variable gets its own row before the proof batch is frozen, in one commit with its own local round. [§](#rr-931-s15-row-1--the-variable-timeout-check-gets-a-row) |
| rr-931-s15-round-triage-1 | 2026-12-12 | Arbiter: the round on the row commit found the check read only the dotted `vars.` form, so a job outside LEVERS now fails on any expression on its timeout key's own line, with rows for the index syntax and a non-variable expression, before the proof batch is frozen. [§](#rr-931-s15-round-triage-1--any-expression-on-an-unlisted-jobs-timeout-keys-own-line-fails) |
| rr-931-round2-triage-1 | 2026-12-12 | Operator, via the arbiter: the second round found both timeout checks read only the key's own line; the limit is stated, not fixed, and the lint is not hardened further. [§](#rr-931-round2-triage-1--the-timeout-checks-limit-is-stated-not-fixed) |

### rr-go-public-b2-2 — fork routing is a flip requirement

- **Date:** 2026-12-11
- **Decided by:** arbiter
- **Status:** in force; its merge-queue mechanism (the entry's own pull request, read from the queue ref) superseded by rr-kickoffs-b2-archive-1
- **Question:** The follow-ups' fleet item requires, at the visibility flip, that every pull-request and merge-queue job route a fork's pull request to a hosted runner, as the workflow files show. Is that work for the flip or for opening outside contributions, and what shape does it take?
- **Decision:** It is a flip requirement. `preflight` decides once and exports `self_hosted_ok`; each self-hosted lever and the timeout that reads it are guarded by it; merge-queue runs are decided too, on GitHub-hosted runners with a read-only token. This repository's own pull requests keep the self-hosted lanes. `enqueue.sh` refuses a cross-repository pull request as an extra. The pull request states that the expression is routing, and that the controls are the fork-approval setting and never approving a fork's run.
- **Why:** Relying on maintainers alone to keep fork pull requests out of the queue does not meet "as the workflow files show". A single decision that every lever reads keeps the nine lines consistent and pinned in one table.
- **Supersedes:** none

### rr-kickoffs-b2-archive-1 — the queue decision covers the whole group

- **Date:** 2026-12-11
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The queue builds up to three entries at once, and a group's tree holds every entry ahead of it. Is it enough to judge the entry's own pull request?
- **Decision:** No. A group may use self-hosted runners only if every pull request in its tree is from this repository; a cross-repository pull request, or one that cannot be determined, routes the group hosted. The mechanism is the plan's choice, but never commit-message text. Building one entry at a time is a ruleset change, out of scope, and goes to the operator if preferred.
- **Why:** A same-repository entry queued behind a fork's entry would otherwise run the fork's code on a self-hosted runner.
- **Supersedes:** the merge-queue mechanism of rr-go-public-b2-2

### rr-b2-plan-1 — the first-parent walk and the hosted linux probe

- **Date:** 2026-12-11
- **Decided by:** arbiter
- **Status:** in force
- **Question:** `merge_group.base_sha` is the entry just ahead, not `main`, so a range from it holds only the entry's own merge. Reading the queue's entries instead reads its state when `preflight` runs, not the tree under test. How is the group judged, and how is the hosted `linux` lane checked before forks route there?
- **Decision:** The `route` step walks the group head's first-parent chain down to `main`. Every commit on it must be a two-parent queue merge whose second parent's pull requests are all from this repository. Anything else routes hosted with a warning, and the step never fails the job. The table rows include a group of three with the fork's entry furthest ahead. The hosted `linux` lane is checked once by a draft pull request from `main` that forces it hosted, which is closed unmerged; a red result stops the lane. The pull request states the live gap: the rows prove the fork path before the flip, the pull request's own queue run is the first live read of the same-repository path, and the operator's fork pull request from an outside account after the flip is the fork path's live proof.
- **Why:** The walk reads only the immutable history of the commit under test, so an entry ejected after its group was built cannot hide a fork's code still in that tree.
- **Supersedes:** none

### rr-b2-r1-triage-1 — the first local review's fixes

- **Date:** 2026-12-11
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The first local review found that the workflow table's runner check was a deny-list on two strings, which a label-only list, a block list, a matrix value, a folded value or an alias slips past, and which missed workflows started by comments or other workflows; that the queue walk trusted the merge method without checking it, had no cap and no time bound; and that an outsider could downgrade a queue run to hosted with a fork pull request at, or built on, the same commit. Which are fixed?
- **Decision:** All but the last, in one commit. Every runner line in `ci.yml`, and in any workflow an event beyond push, schedule and dispatch can start, must be a GitHub-hosted image name or exactly that job's guarded lever; no self-hosted runner may carry a label of the hosted form, and none did when read. Each queue commit's pull requests must include an open one at exactly that commit, more than 10 queue commits route hosted, the step is bounded to 5 minutes without failing the job, and its answer is written once, last. That downgrade stays, stated as a residual.
- **Why:** An allow-list closes the class rather than one spelling at a time. A commit main already holds is no queue entry, so requiring an open pull request at it fails closed if the queue stops making merge commits. The downgrade only costs time, and telling the queued pull request from a fork that holds its commit would need the queue state the plan ruled out.
- **Supersedes:** none

### rr-b2-r2-triage-1 — the second local review's fixes

- **Date:** 2026-12-11
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The second local review found that the workflow table's check on other workflows could still be passed by how a workflow's trigger block is written (a list, another indent, a comment line, a comment after `on:`), and that an entry ahead merging during a queue run routes that run hosted while the text said it would not. Which are fixed?
- **Decision:** The table fails closed: a workflow counts as started only by push, schedule or dispatch in two narrow written forms, every other form has its runners checked, and a workflow whose jobs the table cannot find fails. The merge-during-the-run case keeps its code and is stated as a residual, with the text corrected; four wording fixes follow.
- **Why:** Failing closed on an unparsed form ends the chase after each new spelling. The race costs one slower run in a window of seconds, and closing it would need a second fetch and walk, or accepting merged pull requests, which weakens the check that a commit main already holds is no entry.
- **Supersedes:** none

### rr-b2-option-a-1 — a line lint, not a boundary

- **Date:** 2026-12-11
- **Decided by:** operator (relayed by the arbiter)
- **Status:** in force
- **Question:** Each local review found another way to write a workflow's triggers that the table's check misread. Should the table keep parsing triggers, or step back?
- **Decision:** Step back. The trigger reading and its trusted-event set go; a line lint over every `.yml` and `.yaml` workflow file takes their place: each `runs-on:` carries, on its own line, a hosted image name, one of `ci.yml`'s pinned lever lines or a named exception for the schedule and dispatch jobs on owned hardware today, and no other line names a runner variable or a self-hosted label. It is written down as a check against mistakes, not a security boundary, since a fork's pull request can edit it. The boundary at the flip is fork-run approval with no approval while self-hosted runners exist, review of workflow edits before enqueue, the enqueue script's refusal (which the web merge button bypasses), and the planned cutover before outside contributions. Two round-three fixes stay: the queue walk's lookup cannot read the walk's own list, and a walk that did not finish routes hosted.
- **Why:** A parser chased spellings without end and still could not be the control, because the code it checks is the code a fork changes. A lint catches a maintainer's slip at low cost and claims nothing more.
- **Supersedes:** the other-workflow parts of rr-b2-r1-triage-1 and rr-b2-r2-triage-1

### rr-b2-option-a-2 — self-hosted as a label

- **Date:** 2026-12-11
- **Decided by:** arbiter
- **Status:** in force
- **Question:** Read literally, the lint's rule that no line may name self-hosted would fail some sixty lines of step names, conditions and messages that select no runner. How is it read?
- **Decision:** A line fails when it names self-hosted as a runner label: in a flow list, as a block-list item, or as a quoted value, single or double, that is not one side of an equality or inequality comparison. Prose passes. The exceptions are named by file and exact line text.
- **Why:** The rule exists to catch a runner choice, and those forms are how one is written.
- **Supersedes:** none

### rr-931-review1-triage-2 — the queue stays on owned hardware

- **Date:** 2026-12-12
- **Decided by:** operator (relayed by the arbiter)
- **Status:** in force
- **Question:** The first review of #931 found that a queue run sent to hosted runners lands its tree without the Firecracker live tier, and that a third party could cause it after the flip by opening a fork pull request at a queued head. Should the queue keep its group walk?
- **Decision:** No. The merge queue stays on owned hardware so the tree that lands keeps that tier; a fork's code reaches it only when a maintainer enqueues it after review, which the enqueue script's refusal of a cross-repository pull request backs (the web merge button bypasses it). The route step decides pull requests alone, from the event, with no API call: a same-repository head keeps the levers, any other head routes hosted, and a fork's own run may fail on a check that needs owned hardware, accepted for now. A crash fails the run rather than routing hosted. The review's lint fixes land with it: an excepted line must still be in its file, an excepted file names no event beyond schedule and dispatch, and the hosted image names are an explicit list, with the never-a-hosted-label rule for owned runners written into the runner docs.
- **Why:** Routing a queue group hosted traded the live tier for a guard the queue does not need when only reviewed pull requests reach it, and it let an outsider choose that trade.
- **Supersedes:** rr-kickoffs-b2-archive-1 (the whole-group queue decision), and the queue-walk parts of rr-b2-plan-1, rr-b2-r1-triage-1 and rr-b2-r2-triage-1

### rr-931-delta1-triage-1 — a fork's pull request is never enqueued

- **Date:** 2026-12-12
- **Decided by:** operator (relayed by the arbiter)
- **Status:** in force
- **Question:** The follow-up review of #931 found that the PRD's REL-3 flip part still said every merge-queue job routes a fork's pull request to a hosted runner, while the queue now always runs on owned hardware, so a fork's pull request queued through the web merge button, which bypasses the enqueue script, would run its own code there. Amend the PRD, add a guard, or both?
- **Decision:** Both. The PRD's REL-3 flip part says what ships: merge-queue jobs run on owned hardware; a fork's pull request is never enqueued, a wanted outside change being re-pushed as an internal branch after review; the enqueue script refuses a fork's pull request; and preflight fails a merge-queue run whose newest entry is a fork's pull request, or cannot be read, before any job reaches owned hardware. Its residual is stated: a pull request queued within seconds behind a fork's, before that fork entry's own run fails, still runs. The guard reads the entry's number from the queue branch's name with an anchored pattern and makes one lookup; a failure of either fails the run, never a hosted downgrade. The flip part's proof becomes the synthetic fork pull request's own hosted run, with the table's rows as the guard's proof until the flip. Review findings on the doc wording, the excepted files' triggers (pinned exactly), the unchecked output write and two small fixes are fixed; the git-environment finding is declined, as main has no such line.
- **Why:** The written rule already kept fork pull requests out of the queue; the web button was the one way around it, and one lookup closes it without giving up the live tier. Saying so in the PRD keeps the REL-3 close honest.
- **Supersedes:** the part of rr-931-review1-triage-2 that lets a maintainer enqueue a fork's pull request after review. It amends rr-rel3-split-1's flip-part text in the PRD for the merge queue, and brings back, as a tripwire, the entry-number reading of rr-go-public-b2-2.

### rr-931-prd-amend-1 — the amended headline claims no more than the residual allows

- **Date:** 2026-12-12
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The drafted headline of the amended REL-3 flip part said a fork's pull request runs on GitHub-hosted runners only. Its own residual lets a fork's change run on owned hardware inside a later queue entry's tree. Does the headline stand?
- **Decision:** No. The headline reads that a fork's pull request's own runs are GitHub-hosted, and that a fork's pull request is never enqueued; the rest of the amendment stands as drafted. The docs that restate the flip part use the same words.
- **Why:** A headline that its own residual contradicts would make a REL-3 close false on the queue path.
- **Supersedes:** none

### rr-931-delta2-triage-1 — the tripwire claims only what it checks

- **Date:** 2026-12-12
- **Decided by:** arbiter; the PRD wording is the operator's pick
- **Status:** in force
- **Question:** The second follow-up review of #931 found four places where the text claimed more than the queue tripwire does. Fix the code or the words?
- **Decision:** The words, in one text-only commit. The residual is a window of minutes, from a fork entry's enqueue until its run's `ci-gate` fails (it waits for the jobs that do not need `preflight`), and a later entry's run in that window is not cancelled. The tripwire catches a fork's pull request enqueued by mistake only while the fork leaves the workflow files unedited: a queue run executes the workflow files in its own tree, so a fork that edits `preflight`, or adds a workflow, defeats it, and never enqueueing a fork's pull request, with the self-hosted runner cutover, is the only control against a hostile fork. The not-a-boundary text covers the queue run. The table's comment says only the newest entry is checked. Moving the step ahead of the checkout is a code change and is not taken here.
- **Why:** A tripwire against mistakes is worth having only if nobody reads it as a guard against a fork that means harm.
- **Supersedes:** none. It records that rr-rel3-split-1's flip-part text, kept as written in its own entry, is amended in the PRD by rr-931-delta1-triage-1 and rr-931-prd-amend-1, for the merge queue.

### rr-931-textround-triage-1 — every mirror names both controls

- **Date:** 2026-12-12
- **Decided by:** arbiter; the narrowed residual is the operator's pick
- **Status:** in force
- **Question:** The local review round on #931's text commit found two runner docs naming never enqueueing a fork's pull request as the only control against a hostile fork in the queue, while the PRD names it and the self-hosted runner cutover; a comment that read backwards; two residuals without "on owned hardware"; a fragment note pointing "above" at an entry in another file; and a residual claim, that a later entry's run goes to completion, which nothing shown supports. Which are fixed?
- **Decision:** The first four, in the arbiter's words, in one text-only commit with no further round. The last was the operator's, as the PRD sentence is their pick; they took the arbiter's recommended narrower form in every place, the PRD included: the later entry's run reaches owned hardware with the fork's change in its tree. The local rounds on #931 end here.
- **Why:** The round found no false statement about the code; the fixes make every copy say what the PRD says.
- **Supersedes:** none

### rr-931-s15-row-1 — the variable-timeout check gets a row

- **Date:** 2026-12-12
- **Decided by:** operator (relayed by the arbiter)
- **Status:** in force
- **Question:** The uncited pre-run at 52f6427d, #931's head before the row commit, found one check in `scripts/ci-gate-table.py` that no row exercises: a job outside LEVERS whose timeout reads a variable must fail. Removing it left every row passing. Should it be recorded as an untested check, or get a row before the proof batch is frozen?
- **Decision:** A row first, in one commit that changes nothing else. A local round runs on that commit, and the proof batch is then frozen at the new head with the check's splice in it. This reopens the local rounds that rr-931-textround-triage-1 closed, for this commit only.
- **Why:** The operator gave no reason beyond the pick.
- **Supersedes:** rr-931-textround-triage-1's closing of the local rounds, for this one commit

### rr-931-s15-round-triage-1 — any expression on an unlisted job's timeout key's own line fails

- **Date:** 2026-12-12
- **Decided by:** arbiter (the operator told, for veto)
- **Status:** in force
- **Question:** The local round on the row commit for rr-931-s15-row-1 found that the check it pins reads only the dotted form: `${{ vars['NEW_TIMEOUT'] || 30 }}` on a job outside LEVERS passed it, and the line lint does not catch it either. It also found the new entry naming its decider two ways, its question calling a since-superseded head final, and the checker's docstring naming only its runs-on rule. Are these owed or fixed?
- **Decision:** All are fixed in one commit before the freeze. A job outside LEVERS fails when its timeout-minutes holds any expression or variable on the key's own line, the same test the LEVERS constant-timeout branch uses, with rows for the index syntax and for a non-variable expression; the docstring names both rules; the entry's wording is corrected. A second local round runs on that commit.
- **Why:** The fix follows the operator's pick of a row first: a check proven only on one spelling is not the check it claims to be.
- **Supersedes:** none

### rr-931-round2-triage-1 — the timeout checks' limit is stated, not fixed

- **Date:** 2026-12-12
- **Decided by:** operator (relayed by the arbiter)
- **Status:** in force
- **Question:** The second local round, on the commit for rr-931-s15-round-triage-1, found that both timeout checks in `lever_problems` read only the `timeout-minutes` key's own line: an expression in a block scalar, on a following line or under an oddly spelled key passes both. Is the code fixed, or the limit stated?
- **Decision:** The limit is stated, and the lint is not hardened further. A value on a following line or an oddly spelled key is not seen. The check is a lint against mistakes; the controls against a hostile fork are the ones rr-931-delta2-triage-1 names. The text saying "any expression" now says "on the key's own line"; no owed item is filed.
- **Why:** A hand-written check over workflow text cannot be made complete, so the project does not try; that would take a well-supported library that gives the guarantee.
- **Supersedes:** none
