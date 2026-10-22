# owed/release-readiness/t9/16 — the autofix App's private key is a repo-wide Actions secret
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** later-phase
> **Filed:** 2026-10-21 — rr-advisories builder (advisories signed-autofix PR), from its pre-push adversarial read, by the operator ruling of 2026-10-21

## The gap

`AUTOFIX_APP_PRIVATE_KEY` is a repository-level Actions secret. Any workflow on any branch can read
it, so anyone who can push a branch can add an `on: push` workflow there, read the key, and keep it
after their access ends. With the key they can mint the `proxenos-autofix` App's token (contents +
pull-requests write on this repo). The advisories lane's own jobs no longer expose it to dependency
code; this is the path around the lane.

## Candidate fix

Move the secret into a GitHub Environment whose deployment branches are `main` and the drill branch
pattern, put `environment:` on `frontend-autofix-commit`, and mint the token with explicit
`permission-*` inputs so it carries no more than the job needs. The operator sets up the Environment
(a repository settings change) in the drill sitting; this item covers moving the secret and the
workflow change after that.
