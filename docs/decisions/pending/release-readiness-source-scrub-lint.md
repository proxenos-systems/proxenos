| Id | Date | Decision |
|---|---|---|
| rr-classb-plain-text-1 | 2026-11-28 | Operator: the go-forward check for the seats' private domain names the domain in plain text in the tracked lint script; no salted hash. [§](#rr-classb-plain-text-1--the-private-domain-check-names-the-domain-in-plain-text) |
| rr-rel3-split-1 | 2026-11-28 | Operator: REL-3 splits. At the flip no fork's pull request can reach a self-hosted runner; before outside contributions are accepted, the full runner cutover or disposable per-job runners, which may hold a seat on a dedicated test mesh under stated conditions. [§](#rr-rel3-split-1--rel-3-splits-into-a-flip-part-and-a-contributions-part) |
| rr-source-gate-split-1 | 2026-11-28 | Operator: the repository going public becomes its own gate, the source gate, ahead of Gate RELEASE, which becomes the product release. [§](#rr-source-gate-split-1--the-repository-going-public-is-its-own-gate) |

### rr-classb-plain-text-1 — the private-domain check names the domain in plain text

- **Date:** 2026-11-28
- **Decided by:** operator
- **Status:** in force
- **Question:** The tracked lint is to refuse the seats' private DNS domain (class B of owed t13/86) going forward. Does the tracked script name the domain in plain text, or match it against a salted hash?
- **Decision:** Plain text in the tracked lint script; no salted hash. The files whose evidence records pin their bytes keep the domain under a tracked path exception, built with the scrub.
- **Why:** With those files kept, the domain stays in the tree, so a hash would hide nothing.
- **Supersedes:** rr-addr-check-4 (in part: only its reading that the private domain suffix stays out of new text, and only for the lint's own constant; every other new text is still refused, now by the check)

### rr-rel3-split-1 — REL-3 splits into a flip part and a contributions part

- **Date:** 2026-11-28
- **Decided by:** operator, choosing the option recommended to them; the test-mesh seat is the operator's own condition
- **Status:** in force
- **Question:** REL-3 asked for the full self-hosted runner cutover before the repository goes public. With the source gate split out, what must hold at the flip, and what can wait until outside contributions are accepted?
- **Decision:** At the flip (the source gate): fork-PR workflow approval is required for all outside collaborators; every pull-request and merge-queue job routes a fork's pull request to a GitHub-hosted runner and only a same-repository branch to a self-hosted one; no `pull_request_target` job checks out the pull request's code; a fork's run is never approved while a self-hosted label exists; `CONTRIBUTING.md` says outside pull requests are not taken yet, its wording approved by the operator; a synthetic fork pull request is the proof. Before outside contributions are accepted (Gate RELEASE): the full cutover, or disposable per-job runners on an isolated network with no credentials and no fleet-mesh seat; such a runner may hold a seat on a dedicated test mesh with its own root, sharing no key, grant, credential or relay entitlement with the fleet mesh or the operator's seats, with no reach to the home network or the fleet, and with the seat's key re-minted or made per job. A limit of the self-hosted runner group to workflows pinned to main was considered and is left out pending a trial.
- **Why:** The operator picked the recommended option and gave no reason of their own. They added the test-mesh condition themselves.
- **Supersedes:** none

### rr-source-gate-split-1 — the repository going public is its own gate

- **Date:** 2026-11-28
- **Decided by:** operator, choosing the options recommended to them; REL-4 is taken whole on the operator's own word; the accepted-risk line for home paths and machine names was the arbiter's proposal, shown to the operator and not vetoed
- **Status:** in force
- **Question:** Gate RELEASE bundled the repository going public with the first tagged release. Should the repository going public be a gate of its own, and which criteria does it take?
- **Decision:** The source gate comes ahead of Gate RELEASE. It takes REL-2, REL-4 and REL-10 whole; REL-3's flip part (rr-rel3-split-1); REL-1's follow-ups items that concern a public repository; owed t9/75; the sweep of still-open security items; private vulnerability reporting live and tested; the one go-public disclosure scan; a secret scan over all history on every ref; an accepted-risk line for home paths and machine names in old history; and the Actions run logs and artifacts handled before the flip as the operator decides. Gate RELEASE keeps REL-1's other items, REL-3's contributions part, and REL-5 to REL-9.
- **Why:** For the options recommended to them, the operator gave no reason of their own.
- **Supersedes:** none
