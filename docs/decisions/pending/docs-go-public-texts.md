| Id | Date | Decision |
|---|---|---|
| rr-pr1-round1-picks-1 | 2026-12-12 | Operator, on two review findings in text approved earlier: the mobile-app licensing text says "the CLA check", not "the required CLA check"; the hosted-cache revisit names every `main` cache and the workflows that write it, and says a fork's pull request runs "every lane it runs" hosted. [§](#rr-pr1-round1-picks-1--the-cla-check-is-not-called-required-the-cache-revisit-lists-every-cache) |
| rr-docs-golive-pr1-round1-triage-1 | 2026-12-12 | Spent. Arbiter: the local review round's text findings on the go-public texts go into one fix commit: CONTRIBUTING says how an employer's agreement is filed, future/0056's Blocking line drops the fixes that shipped, and two findings on text the operator approved go to the operator. |
| rr-invariants-apps-cla-1 | 2026-12-12 | Operator: the mobile-app licensing text in the invariants and the licensing doc keeps the decision and its scope, and its enforcement is the required CLA check on each pull request, armed when the repository goes public. [§](#rr-invariants-apps-cla-1--the-mobile-app-licensing-text-keeps-its-decision-and-scope) |
| rr-1212-picks-batch-2 | 2026-12-12 | Spent. Operator: the go-public lines on the self-hosted Apple-Silicon AVF lane and on `preflight`'s hosted-cache revisit are approved as drafted, and the signatory details for the agreement texts are given. |
| rr-go-public-picks-2 | 2026-12-11 | Operator: the last go-public picks. Owed t9/94 and future/0305 do not block the flip; every non-main branch is reviewed one by one before the flip, with no bulk delete; the follow-ups fleet item's never-approve sentence is REL-3's written rule, with one line in the agent workflow doc; the accepted-risk lines for REL-10 and SRC-6 and CONTRIBUTING's line are approved as worded. [§](#rr-go-public-picks-2--the-last-go-public-picks) |
| rr-go-public-stop1-1 | 2026-12-11 | Arbiter: REL-3's fork-PR approval setting is GitHub's "Require approval for all external contributors" control, the REST value `all_external_contributors`, under its current label. [§](#rr-go-public-stop1-1--rel-3s-approval-setting-is-the-all-external-contributors-control) |

### rr-pr1-round1-picks-1 — the CLA check is not called required; the cache revisit lists every cache

- **Date:** 2026-12-12
- **Decided by:** operator
- **Status:** in force
- **Question:** A review round found two texts the operator had approved inexact. The invariants and the licensing doc say outside app contributions are gated by "the required CLA check", while the follow-ups make requiring that check conditional on it reporting on merge-queue runs. The follow-ups' go-public cache revisit lists three of `main`'s caches, and the workflow files hold more. What do the texts say?
- **Decision:** The invariants and the licensing doc say "gated by the CLA check on each pull request, armed when the repository goes public"; whether the check is made a required one stays the follow-ups' step. The cache revisit names every `main` cache and the workflows that write it, as read on 2026-12-12, and says a fork's pull request runs "every lane it runs" hosted.
- **Why:** The shorter sentence is true whichever way the merge-queue test turns out. The cache line is the dated record of the revisit, so it lists what the revisit read.
- **Supersedes:** the words "the required CLA check" in rr-invariants-apps-cla-1, and the cache list approved under rr-1212-picks-batch-2; both entries otherwise stand.

### rr-invariants-apps-cla-1 — the mobile-app licensing text keeps its decision and scope

- **Date:** 2026-12-12
- **Decided by:** operator; the invariants text was approved by name, the licensing doc's section is approved by name before it lands
- **Status:** in force
- **Question:** What do the mobile-app licensing paragraph in the invariants and the "Mobile app licensing" section of the licensing doc say, and what enforces the app-repo contribution rule?
- **Decision:** Both keep the decision (the apps ship AGPL-3.0-only, and the HA-CAA is a distribution prerequisite for an app repo) and the scope (attested-build gating for the managed mesh tier only; auditability by engineering). Enforcement is the required CLA check on each pull request, armed when the repository goes public.
- **Why:** deferred.
- **Supersedes:** none

### rr-go-public-picks-2 — the last go-public picks

- **Date:** 2026-12-11
- **Decided by:** operator; the three texts were drafted by the arbiter and approved by name
- **Status:** in force
- **Question:** For the source gate: do owed t9/94 and future/0305 block the flip; what happens to the repository's non-main branches before it; does the follow-ups fleet item's sentence count as REL-3's written never-approve rule; and what do the accepted-risk lines for REL-10 and SRC-6 and CONTRIBUTING's line say?
- **Decision:** Owed t9/94 and future/0305 do not block the flip. Each non-main branch is reviewed one by one before the flip, for anything worth keeping and as a check that pull requests and history are fine; each branch's fate is the operator's own pick, and there is no bulk delete. The follow-ups fleet item's sentence (a fork's run is never approved while a self-hosted label exists) is REL-3's written never-approve rule, and `docs/build/agent-workflow.md` gains one line saying so. The texts, landed verbatim: REL-10, "Accepted risk: the founder's personal email appears in .mailmap and as author on about 495 early commits. History is not rewritten, because evidence records pin commits that must stay ancestors."; SRC-6, "Accepted risk: old commits contain home-directory paths and machine names. The current tree is scrubbed; history is not rewritten, for the same reason."; CONTRIBUTING, "Outside pull requests are not accepted yet. Issues are welcome: open one to report a bug or suggest a change. To report a security problem, use GitHub's private vulnerability reporting."
- **Why:** The operator gave no reason of their own beyond the branch review's purpose stated above.
- **Supersedes:** none

### rr-go-public-stop1-1 — REL-3's approval setting is the "all external contributors" control

- **Date:** 2026-12-11
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The PRD's REL-3 and the follow-ups' fleet step 6 name the fork-PR approval setting "Require approval for all outside collaborators"; GitHub's settings now name it "Require approval for all external contributors". Is that the setting REL-3 means?
- **Decision:** Yes. It is one control under a new label. Its REST value, `all_external_contributors`, is the stable name and meets REL-3's intent that no fork pull request from a non-member runs a workflow without approval. The PRD and the follow-ups name the control by its current label and cite the REST value.
- **Why:** GitHub's documentation describes the control as covering every user who is not a member or owner of the organization, which is what REL-3 asks for.
- **Supersedes:** none
