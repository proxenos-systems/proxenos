# owed/release-readiness/t9/12 — no age check on a newly pinned action SHA or image digest
> **Status:** Owed
> **Kind:** hardening
> **Owed-because:** cost
> **Blocking:** after 1.0: A newly pinned action SHA or image digest younger than 3 days gets no
> automatic check; such an edit is rare, plain in the diff, and a person reviews it
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-21 — rr-advisories builder (advisories signed-autofix PR), by the operator ruling of 2026-10-21

## The gap

GitHub Actions uses are SHA-pinned (099b86aa) and the guest Containerfiles are pinned by digest, so
neither moves on its own: every change is a human edit or a Dependabot security PR for actions.
Neither ecosystem has a native minimum-age setting, and nothing checks that a newly pinned SHA or
digest is at least 3 days old (the package-age rule, operator ruling 2026-10-21).

## Candidate fix

A CI step, like `scripts/check-cargo-lock-age.sh`, over the changed `uses:` SHAs (the commit date
from the GitHub API) and the changed `FROM … @sha256:` digests (the registry's created time), with
the same exceptions file shape for a security fix. Cost: more network reads in CI for a rare edit
that a person already reviews.
