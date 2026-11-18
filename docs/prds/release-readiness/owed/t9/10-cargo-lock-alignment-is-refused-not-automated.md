# owed/release-readiness/t9/10 — a url/IDNA bump in one Cargo.lock is refused, not carried to the other locks
> **Status:** Owed
> **Kind:** deferred-feature
> **Owed-because:** cost
> **Blocking:** None: Nothing: the refusal is the safety property and it holds; a person runs the
> printed `cargo update` lines on a Dependabot branch. Only the automation is owed
> (rr-owed-bulk-1117-1).
> **Filed:** 2026-10-21 — rr-advisories builder (advisories signed-autofix PR), by the operator ruling of 2026-10-21

## The gap

`scripts/check-lockfiles.sh` holds the url/IDNA stack of `proxenos-grants` in lockstep across every
checked-in `Cargo.lock` that builds it (root, the iOS FFI shim, the fuzz package, the spikes). A
Dependabot security PR updates one lock per directory, so a url, idna or unicode-data bump in one
of them fails that check, which prints the exact `cargo update --manifest-path … -p <crate>@<v>
--precise <v>` lines that bring the others along. A person runs them and pushes to the Dependabot
branch. Nothing does that automatically.

## Bounds

The refusal is the safety property and it holds today. What is owed is only the automation. The
advisories lane's Rust half has no autofix and no write token, and the bun autofix never touches a
Cargo lock.

## Candidate fix

A job that, on a Dependabot PR whose check-lockfiles step fails with alignment lines, runs those
lines and pushes a signed commit to the PR branch. That needs a writer for Dependabot branches: a
new privilege tier under the App policy (one App per privilege tier; a widening is a review
moment), the operator's to open. Until then the manual step stays.
