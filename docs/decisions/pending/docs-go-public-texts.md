| Id | Date | Decision |
|---|---|---|
| rr-invariants-apps-cla-1 | 2026-12-12 | Operator: the mobile-app licensing text in the invariants and the licensing doc keeps the decision and its scope, and its enforcement is the required CLA check on each pull request, armed when the repository goes public. [§](#rr-invariants-apps-cla-1--the-mobile-app-licensing-text-keeps-its-decision-and-scope) |
| rr-b4-cla-approved-1 | 2026-12-12 | Operator: the two contributor agreement texts, `CLA-individual.md` and `CLA-entity.md`, are approved by name at their committed hashes. [§](#rr-b4-cla-approved-1--the-two-agreement-texts-approved) |
| rr-1212-picks-batch-2 | 2026-12-12 | Spent. Operator: the go-public lines on the self-hosted Apple-Silicon AVF lane and on `preflight`'s hosted-cache revisit are approved as drafted, and the signatory details for the agreement texts are given. |
| rr-docs-golive-plan-1 | 2026-12-12 | Spent. Arbiter: the go-public texts and owed docs batch plan is cleared as two pull requests, the owed batch first and the go-public texts after the fork-routing change merges; the accepted-risk lines land as a follow-ups item, CONTRIBUTING's line in a section of its own, the runbook takes the ceremony's follow-ups, and no owed item is filed for a re-bind that a later signing superseded. |
| rr-go-public-picks-2 | 2026-12-11 | Operator: the last go-public picks. Owed t9/94 and future/0305 do not block the flip; every non-main branch is reviewed one by one before the flip, with no bulk delete; the follow-ups fleet item's never-approve sentence is REL-3's written rule, with one line in the agent workflow doc; the accepted-risk lines for REL-10 and SRC-6 and CONTRIBUTING's line are approved as worded. [§](#rr-go-public-picks-2--the-last-go-public-picks) |
| rr-go-public-stop1-1 | 2026-12-11 | Arbiter: REL-3's fork-PR approval setting is GitHub's "Require approval for all external contributors" control, the REST value `all_external_contributors`, under its current label. [§](#rr-go-public-stop1-1--rel-3s-approval-setting-is-the-all-external-contributors-control) |
| rr-go-public-d7-tool-1 | 2026-12-11 | Operator: the hosted CLA Assistant GitHub App enforces the CLA, in place of the CLA Assistant Lite workflow. [§](#rr-go-public-d7-tool-1--the-hosted-cla-assistant-app) |
| rr-go-public-d7-repick-3 | 2026-12-11 | Operator: the CLA texts are the stock Harmony Contributor Assignment Agreements with Section 2.3 Option Five, armed at the flip. [§](#rr-go-public-d7-repick-3--the-stock-harmony-texts-armed-at-the-flip) |

### rr-invariants-apps-cla-1 — the mobile-app licensing text keeps its decision and scope

- **Date:** 2026-12-12
- **Decided by:** operator; the invariants text was approved by name, the licensing doc's section is approved by name before it lands
- **Status:** in force
- **Question:** What do the mobile-app licensing paragraph in the invariants and the "Mobile app licensing" section of the licensing doc say, and what enforces the app-repo contribution rule?
- **Decision:** Both keep the decision (the apps ship AGPL-3.0-only, and the HA-CAA is a distribution prerequisite for an app repo) and the scope (attested-build gating for the managed mesh tier only; auditability by engineering). Enforcement is the required CLA check on each pull request, armed when the repository goes public.
- **Why:** deferred.
- **Supersedes:** none

### rr-b4-cla-approved-1 — the two agreement texts approved

- **Date:** 2026-12-12
- **Decided by:** operator
- **Status:** in force
- **Question:** Are the two agreement texts generated under rr-go-public-d7-repick-3 final?
- **Decision:** Yes. The operator approved both by name: `CLA-individual.md` at sha256 `cfe1e222…` (the file as committed with this entry) and `CLA-entity.md` at sha256 `b7c8f532…` (the file as committed with this entry). A word diff against the Harmony template PDFs shows no change outside the listed edits (the filled placeholders, Section 2.3, the Media paragraph, the Affiliates bracket, the version line, the closing sections, the signature block and the attribution). The CONTRIBUTING passages on the agreement were approved with it and land with the go-public texts.
- **Why:** deferred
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

### rr-go-public-d7-tool-1 — the hosted CLA Assistant app

- **Date:** 2026-12-11
- **Decided by:** operator
- **Status:** in force
- **Question:** Which tool enforces the CLA, and where are the signer records held?
- **Decision:** The hosted CLA Assistant GitHub App (cla-assistant.io, operated by SAP), installed on the public repository only. The individual agreement sits in a Gist owned by a dedicated PBC-controlled GitHub account, with a `metadata` form whose agreement field is required; the `license/cla` check is required on `main` once its behaviour in the merge queue is verified; the app's hosted service holds the signer records, and signer-list exports are filed in the corporate records beside the agreement version signed. Each step is an operator act. `.github/cla-assistant.yml` is removed.
- **Why:** deferred
- **Supersedes:** the 2026-07-31 signature-store plumbing in `docs/release-engineering-followups.md` (the CLA Assistant Lite workflow with a private signature store)

### rr-go-public-d7-repick-3 — the stock Harmony texts, armed at the flip

- **Date:** 2026-12-11
- **Decided by:** operator
- **Status:** in force
- **Question:** The CLA texts were draft scaffolds. Which text does the project adopt, and when is the CLA armed?
- **Decision:** The stock Harmony Contributor Assignment Agreements (HA-CAA-I and HA-CAA-E, v1.0) with Section 2.3 Option Five, their placeholders filled with the operator's facts and the draft banner removed. The CLA is armed at the flip, in the source gate (REL-4); arming does not open outside pull requests.
- **Why:** deferred
- **Supersedes:** none
