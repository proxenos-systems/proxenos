# owed/release-readiness/t9/17 — a bot PR's fresh fixed release reaches the self-hosted PR CI with no human step
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Filed:** 2026-10-21 — rr-advisories builder (advisories signed-autofix PR), from its pre-push adversarial read, by the operator ruling of 2026-10-21

## The gap

The `proxenos-autofix` App's PRs trigger `pull_request` CI automatically, which is why the lane uses
an App and not GITHUB_TOKEN. That CI includes self-hosted lanes (`linux-app-build`, with a
persistent home directory) that install and build the PR's lockfile. The advisory package's fixed
release is exempt from the 3-day age rule by design, because the fix is the point. So a release
published minutes ago can run on a self-hosted runner before a person looks at the PR.

## Candidate fix

Gate the self-hosted lanes for PRs opened by the bot behind a label a maintainer adds (or run them
only on the merge queue for bot PRs), keeping the hosted lanes automatic. Each option needs ci-gate's
aggregation and the merge queue checked against it.
