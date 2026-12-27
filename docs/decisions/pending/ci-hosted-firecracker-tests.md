| Id | Date | Decision |
|---|---|---|
| rr-operator-hosted-fc-1 | 2026-12-26 | Operator: the live Firecracker tests also run on GitHub's hosted runners, as steps of the `linux` job that block nothing. [§](#rr-operator-hosted-fc-1--the-live-firecracker-tests-run-on-githubs-hosted-runners-and-block-nothing) |

### rr-operator-hosted-fc-1 — the live Firecracker tests run on GitHub's hosted runners and block nothing

- **Date:** 2026-12-26
- **Decided by:** operator
- **Status:** in force
- **Question:** A measurement showed that a GitHub-hosted Linux runner has a `/dev/kvm` that a job can open, and that `proxenos-sandbox`'s live Firecracker tests pass there. Should the `linux` job run them where it is hosted? A pull request's own run cannot show such steps, and the check that compares the hosted job's build lines with the cache workflow's counts them.
- **Decision:** Yes, as steps that block nothing. The tests are not required there, and `ci-gate` and the routing stay as they are. The steps run once on a throwaway branch first, which is never merged. The cache workflow carries its test-build line twice; the check that counts the lines does not change.
- **Why:** The operator gave no reason. The reasons shown: a fork's pull request otherwise runs no live micro-VM test. The throwaway run keeps the first real run from being a stranger's pull request. A doubled line is a smaller change than a change to a hand-written check.
- **Supersedes:** none
