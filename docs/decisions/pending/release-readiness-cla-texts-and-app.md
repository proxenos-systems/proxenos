| Id | Date | Decision |
|---|---|---|
| rr-933-934-picks-and-recordcheck-1 | 2026-12-12 | Operator: the REL-4 line's CLA clause is evidenced as the flip's own step; both agreement texts stay unchanged after the pull-request review. [§](#rr-933-934-picks-and-recordcheck-1--the-rel-4-line-and-the-texts-after-review) |
| rr-b4-cla-approved-1 | 2026-12-12 | Operator: the two contributor agreement texts, `CLA-individual.md` and `CLA-entity.md`, are approved by name at their committed hashes. [§](#rr-b4-cla-approved-1--the-two-agreement-texts-approved) |
| rr-go-public-d7-tool-1 | 2026-12-11 | Operator: the hosted CLA Assistant GitHub App enforces the CLA, in place of the CLA Assistant Lite workflow. [§](#rr-go-public-d7-tool-1--the-hosted-cla-assistant-app) |
| rr-go-public-d7-repick-3 | 2026-12-11 | Operator: the CLA texts are the stock Harmony Contributor Assignment Agreements with Section 2.3 Option Five, armed at the flip. [§](#rr-go-public-d7-repick-3--the-stock-harmony-texts-armed-at-the-flip) |

### rr-933-934-picks-and-recordcheck-1 — the REL-4 line and the texts after review

- **Date:** 2026-12-12
- **Decided by:** operator
- **Status:** in force
- **Question:** After the pull-request review, how does the REL-4 line read, do the agreement texts change, and who decides the enforcement if the `license/cla` check cannot be required?
- **Decision:** The REL-4 line is approved as worded: the CLA clause is evidenced as the flip's own step, right after the repository goes public, and the rest of REL-4 is checked before the flip. Both agreement texts stay unchanged after the pull-request review. The follow-ups say that if the check does not report on merge-queue refs it cannot be required, and how the CLA is enforced is then the operator's decision before outside pull requests are accepted.
- **Why:** none recorded beyond the approval
- **Supersedes:** rr-b4-cla-approved-1, for the REL-4 line only

### rr-b4-cla-approved-1 — the two agreement texts approved

- **Date:** 2026-12-12
- **Decided by:** operator
- **Status:** in force
- **Question:** Are the two agreement texts generated under rr-go-public-d7-repick-3 final?
- **Decision:** Yes. The operator approved both by name: `CLA-individual.md` at sha256 `cfe1e222…` (the file as committed with this entry) and `CLA-entity.md` at sha256 `b7c8f532…` (the file as committed with this entry). A word diff against the Harmony template PDFs shows no change outside the listed edits (the filled placeholders, Section 2.3, the Media paragraph, the Affiliates bracket, the version line, the closing sections, the signature block and the attribution). The CONTRIBUTING passages on the agreement were approved with it and land with the go-public texts.
- **Why:** deferred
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
