| Id | Date | Decision |
|---|---|---|
| rr-937-review1-picks-1 | 2026-12-12 | Spent. Operator, on the pull request review of the go-public texts: CONTRIBUTING's CLA sentence says a bot checks each pull request for the signature; the SRC-6 accepted-risk line stays as worded; three findings are declined. |
| rr-937-review1-triage-1 | 2026-12-12 | Spent. Arbiter: the pull request review's text findings on the go-public texts go into one collected commit: a ledger row records the licensing section's approval, future/0056's header names the restart window that remains, REL-3's header cites the ruling that changed it, and CONTRIBUTING drops a repeated sentence; five findings go to the operator. |
| rr-pr1-licensing-section-approved-1 | 2026-12-12 | Spent. Operator: the licensing doc's "Mobile app licensing" section is approved by name as drafted, and it lands verbatim. |
| rr-pr1-round1-picks-1 | 2026-12-12 | Operator, on two review findings in text approved earlier: the mobile-app licensing text says "the CLA check", not "the required CLA check"; the hosted-cache revisit names every `main` cache and the workflows that write it, and says a fork's pull request runs "every lane it runs" hosted. [§](#rr-pr1-round1-picks-1--the-cla-check-is-not-called-required-the-cache-revisit-lists-every-cache) |
| rr-docs-golive-pr1-round1-triage-1 | 2026-12-12 | Spent. Arbiter: the local review round's text findings on the go-public texts go into one fix commit: CONTRIBUTING says how an employer's agreement is filed, future/0056's Blocking line drops the fixes that shipped, and two findings on text the operator approved go to the operator. |
| rr-invariants-apps-cla-1 | 2026-12-12 | Operator: the mobile-app licensing text in the invariants and the licensing doc keeps the decision and its scope, and its enforcement is the required CLA check on each pull request, armed when the repository goes public. [§](#rr-invariants-apps-cla-1--the-mobile-app-licensing-text-keeps-its-decision-and-scope) |
| rr-1212-picks-batch-2 | 2026-12-12 | Spent. Operator: the go-public lines on the self-hosted Apple-Silicon AVF lane and on `preflight`'s hosted-cache revisit are approved as drafted, and the signatory details for the agreement texts are given. |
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

### rr-go-public-stop1-1 — REL-3's approval setting is the "all external contributors" control

- **Date:** 2026-12-11
- **Decided by:** arbiter
- **Status:** in force
- **Question:** The PRD's REL-3 and the follow-ups' fleet step 6 name the fork-PR approval setting "Require approval for all outside collaborators"; GitHub's settings now name it "Require approval for all external contributors". Is that the setting REL-3 means?
- **Decision:** Yes. It is one control under a new label. Its REST value, `all_external_contributors`, is the stable name and meets REL-3's intent that no fork pull request from a non-member runs a workflow without approval. The PRD and the follow-ups name the control by its current label and cite the REST value.
- **Why:** GitHub's documentation describes the control as covering every user who is not a member or owner of the organization, which is what REL-3 asks for.
- **Supersedes:** none
